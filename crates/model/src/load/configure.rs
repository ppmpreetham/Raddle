use std::collections::BTreeMap;

use indexmap::IndexMap;
use raddle_rows::Rows;
use typed_index_collections::{TiSlice, TiVec};

use super::{
    Catalog, Configuration, ConfigurationId, Configurations, Dependency, FilePattern, LoadError, LoadErrorKind,
    Options, Path, ProjectId, Projects, ReferenceError, Repository,
    config::DEFAULT_CONFIGURATION,
    dependencies::StrategyFile,
    dependencies::{CatalogEntry, ComponentFile, ConfigurationFile, DependencyFile, DependencyNotation, ModuleFile},
    dependency::position,
    error::Source,
    file::{Reference, Unresolved},
    resolution::{ComponentRule, Locking, Replacement, Strategies},
    resolve::Declared,
    strategy,
};

type Failure = (ProjectId, Unresolved);

pub fn configurations(
    projects: &Projects,
    files: TiVec<ProjectId, DependencyFile>,
    declared: &Declared,
    catalog: Catalog,
    sources: &mut TiVec<ProjectId, Option<Source>>,
) -> Result<(Configurations, Strategies), LoadError> {
    let (configurations, links, repositories, declarations) = split(projects, files);
    let built = links
        .into_iter_enumerated()
        .map(|(id, (extends_from, artifacts, strategy))| {
            let project = configurations[id].project;
            let parents = extends_from
                .iter()
                .map(|reference| local(&configurations, project, reference))
                .collect::<Result<Vec<_>, _>>();
            let tasks = artifacts
                .iter()
                .map(|reference| declared.task(projects, project, reference))
                .collect::<Result<Vec<_>, _>>();
            parents
                .and_then(|parents| Ok((parents, tasks?, strategy::resolve(strategy, projects, project)?)))
                .map_err(|error| (project, error))
        })
        .collect::<Result<Vec<_>, Failure>>();
    let dependencies = built.and_then(|built| {
        let mut pairs = Vec::new();
        declarations
            .into_iter_enumerated()
            .try_for_each(|(project, (dependencies, constraints))| {
                let scope = Scope {
                    projects,
                    configurations: &configurations,
                    catalog: &catalog,
                    project,
                };
                let declared = dependencies.into_iter().map(|entry| (false, entry));
                declared
                    .chain(constraints.into_iter().map(|entry| (true, entry)))
                    .try_for_each(|(constraint, (key, notations))| {
                        let configuration = local(&configurations, project, &key)?;
                        notations.into_iter().try_for_each(|notation| {
                            if constraint {
                                scope
                                    .constrain(notation, &key)
                                    .map(|dependency| pairs.push((configuration, dependency)))
                            } else {
                                scope.resolve(notation, &mut |dependency| pairs.push((configuration, dependency)))
                            }
                        })
                    })
                    .map_err(|error| (project, error))
            })
            .map(|()| (built, pairs))
    });
    let dependencies = dependencies.and_then(|(built, pairs)| Ok((built, pairs, project_dependencies(repositories)?)));
    let (built, pairs, declared) = dependencies.map_err(|(project, Unresolved { reason, span })| {
        let src = sources[project].take().expect("dependencies come from a build file");
        LoadError::from(LoadErrorKind::Reference { reason, src, span })
    })?;
    let count = configurations.len();
    let (links, strategies): (Vec<_>, TiVec<ConfigurationId, _>) = built
        .into_iter()
        .map(|(parents, tasks, strategy)| ((parents, tasks), strategy))
        .unzip();
    let (repositories, modules): (Vec<_>, Vec<_>) = declared.into_iter().unzip();
    let mut replacements = TiVec::<ProjectId, _>::new();
    let mut components = TiVec::<ProjectId, _>::new();
    let mut locking = TiVec::<ProjectId, _>::new();
    modules.into_iter().for_each(|project| {
        replacements.push(project.replacements);
        components.push(project.components);
        locking.push(project.locking);
    });
    let configurations = Configurations::new(
        projects,
        configurations,
        links.iter().map(|(parents, _)| parents.iter().copied()).collect(),
        links.iter().map(|(_, tasks)| tasks.iter().copied()).collect(),
        Rows::grouped(count, pairs),
        repositories.into_iter().collect(),
        catalog,
    )?;
    let strategies = Strategies {
        configurations: strategies,
        replacements,
        locking,
        components,
        jvm_ecosystem: TiVec::new(),
    };
    Ok((configurations, strategies))
}

fn split(projects: &Projects, files: TiVec<ProjectId, DependencyFile>) -> Split {
    let mut configurations = TiVec::<ConfigurationId, Configuration>::new();
    let mut links = TiVec::<ConfigurationId, Link>::new();
    let mut repositories = Vec::with_capacity(files.len());
    let mut declarations = TiVec::<ProjectId, _>::with_capacity(files.len());
    files.into_iter_enumerated().for_each(|(project, file)| {
        let DependencyFile {
            repositories: declared,
            configurations: configuration_files,
            dependencies,
            constraints,
            modules,
            components,
            locking,
        } = file;
        let dir = projects.dir(project);
        repositories.push(ProjectFiles {
            repositories: {
                let mut taken = Vec::new();
                declared
                    .into_iter()
                    .map(|repository| repository.located(dir, &mut taken))
                    .collect()
            },
            modules,
            components,
            locking: strategy::locking(dir, locking),
        });
        configuration_files.into_iter().for_each(|(name, file)| {
            let (configuration, link) = configuration(project, name.into_string(), file);
            configurations.push(configuration);
            links.push(link);
        });
        declarations.push((dependencies, constraints));
    });
    (configurations, links, repositories, declarations)
}

struct ProjectFiles {
    repositories: Vec<Repository>,
    modules: IndexMap<Reference, ModuleFile>,
    components: IndexMap<Reference, ComponentFile>,
    locking: Locking,
}

struct ProjectModules {
    replacements: Vec<Replacement>,
    components: Vec<ComponentRule>,
    locking: Locking,
}

fn project_dependencies(declared: Vec<ProjectFiles>) -> Result<Vec<(Vec<Repository>, ProjectModules)>, Failure> {
    declared
        .into_iter()
        .enumerate()
        .map(|(project, files)| {
            let failed = |error| (ProjectId::from(project), error);
            let replacements = strategy::replacements(files.modules).map_err(failed)?;
            let components = strategy::components(files.components).map_err(failed)?;
            Ok((
                files.repositories,
                ProjectModules {
                    replacements,
                    components,
                    locking: files.locking,
                },
            ))
        })
        .collect()
}

type Notations = BTreeMap<Reference, Vec<DependencyNotation>>;

type Split = (
    TiVec<ConfigurationId, Configuration>,
    TiVec<ConfigurationId, Link>,
    Vec<ProjectFiles>,
    TiVec<ProjectId, (Notations, Notations)>,
);

type Link = (Vec<Reference>, Vec<Reference>, StrategyFile);

fn configuration(project: ProjectId, name: String, file: ConfigurationFile) -> (Configuration, Link) {
    let ConfigurationFile {
        description,
        extends_from,
        transitive,
        can_be_resolved,
        artifacts,
        resolution_strategy,
        attributes,
    } = file;
    let configuration = Configuration {
        project,
        name,
        description,
        transitive: transitive.unwrap_or(true),
        resolvable: can_be_resolved.unwrap_or(true),
        attributes: attributes.into_iter().collect(),
    };
    (
        configuration,
        (extends_from, artifacts, resolution_strategy.unwrap_or_default()),
    )
}

fn local(
    configurations: &TiSlice<ConfigurationId, Configuration>,
    project: ProjectId,
    reference: &Reference,
) -> Result<ConfigurationId, Unresolved> {
    let name = reference.get_ref();
    position(configurations, project, name).ok_or_else(|| Unresolved {
        reason: ReferenceError::Configuration(name.to_owned()),
        span: reference.span().into(),
    })
}

struct Scope<'a> {
    projects: &'a Projects,
    configurations: &'a TiSlice<ConfigurationId, Configuration>,
    catalog: &'a Catalog,
    project: ProjectId,
}

impl Scope<'_> {
    fn constrain(&self, notation: DependencyNotation, key: &Reference) -> Result<Dependency, Unresolved> {
        let unresolved = |reference: &Reference, reason| Unresolved {
            reason,
            span: reference.span().into(),
        };
        match notation {
            DependencyNotation::Module(module) => {
                let (module, version) = module.into_target();
                Ok(Dependency::Constraint(module, version))
            }
            DependencyNotation::Catalog {
                entry: CatalogEntry::Library,
                alias,
                ..
            } => self
                .catalog
                .find_library(alias.get_ref())
                .map(Dependency::LibraryConstraint)
                .ok_or_else(|| unresolved(&alias, ReferenceError::Library(alias.get_ref().to_owned()))),
            DependencyNotation::Catalog { .. } | DependencyNotation::Project { .. } | DependencyNotation::Files(_) => {
                Err(unresolved(key, ReferenceError::Constraint))
            }
        }
    }

    fn resolve(&self, notation: DependencyNotation, add: &mut impl FnMut(Dependency)) -> Result<(), Unresolved> {
        let unresolved = |reference: &Reference, reason| Unresolved {
            reason,
            span: reference.span().into(),
        };
        match notation {
            DependencyNotation::Module(module) => add(Dependency::Module(module)),
            DependencyNotation::Files(paths) => {
                add(Dependency::Files(paths.into_iter().map(FilePattern::path).collect()));
            }
            DependencyNotation::Catalog {
                entry,
                alias,
                transitive,
                excludes,
            } => {
                let name = alias.get_ref();
                let options = Options { transitive, excludes };
                let dependency = match entry {
                    CatalogEntry::Library => self
                        .catalog
                        .find_library(name)
                        .map(|library| Dependency::Library { library, options }),
                    CatalogEntry::Bundle => self
                        .catalog
                        .find_bundle(name)
                        .map(|bundle| Dependency::Bundle { bundle, options }),
                };
                let reason = || match entry {
                    CatalogEntry::Library => ReferenceError::Library(name.to_owned()),
                    CatalogEntry::Bundle => ReferenceError::Bundle(name.to_owned()),
                };
                add(dependency.ok_or_else(|| unresolved(&alias, reason()))?);
            }
            DependencyNotation::Project { project, configuration } => {
                let path = Path::parse(project.get_ref()).ok_or_else(|| unresolved(&project, ReferenceError::Empty))?;
                let path = self.projects.path(self.project).absolute(path);
                let owner = self
                    .projects
                    .find(&path)
                    .ok_or_else(|| unresolved(&project, ReferenceError::Project(path)))?;
                let reference = configuration.as_ref().unwrap_or(&project);
                let name = configuration
                    .as_ref()
                    .map_or(DEFAULT_CONFIGURATION, |configuration| configuration.get_ref());
                let target = position(self.configurations, owner, name)
                    .ok_or_else(|| unresolved(reference, ReferenceError::Configuration(name.to_owned())))?;
                add(Dependency::Project(target));
            }
        }
        Ok(())
    }
}
