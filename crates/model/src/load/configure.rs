mod link;
mod scope;

use std::collections::BTreeMap;

use indexmap::IndexMap;
use raddle_rows::Rows;
use typed_index_collections::{TiSlice, TiVec};

use link::{Link, configuration, local};
use scope::Scope;

use super::{
    Catalog, Configuration, ConfigurationId, Configurations, Dependency, FilePattern, LoadError, LoadErrorKind,
    Options, Path, ProjectId, Projects, ReferenceError, Repository,
    config::DEFAULT_CONFIGURATION,
    dependencies::StrategyFile,
    dependencies::{
        AttributesSchemaFile, CatalogEntry, ComponentFile, ConfigurationFile, DependencyFile, DependencyNotation,
        ExclusiveFile, ModuleFile, TransformFile,
    },
    dependency::position,
    dependency::{AttributeSchema, ComponentRule, Content, Exclusive, Transform},
    error::Source,
    file::{Reference, Unresolved},
    resolution::{Locking, Replacement, ResolutionStrategy, Strategies},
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
    jvm: &[bool],
) -> Result<(Configurations, Strategies), LoadError> {
    let (mut configurations, links, repositories, declarations) = split(projects, files)?;
    let consistent = link::consistent(&configurations, &links);
    let built = links
        .into_iter_enumerated()
        .map(|(id, (extends_from, artifacts, strategy, _))| {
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
                        if !configurations[configuration].is_declarable() {
                            let name = key.get_ref().to_owned();
                            return Err(Unresolved {
                                span: key.span().into(),
                                reason: if constraint {
                                    ReferenceError::UnconstrainedConfiguration(name)
                                } else {
                                    ReferenceError::Undeclarable(name)
                                },
                            });
                        }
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
    let dependencies = dependencies
        .and_then(|(built, pairs)| Ok((built, pairs, project_dependencies(repositories, jvm)?, consistent?)));
    let (built, pairs, declared, consistent) = dependencies.map_err(|(project, Unresolved { reason, span })| {
        let src = sources[project].take().expect("dependencies come from a build file");
        LoadError::from(LoadErrorKind::Reference { reason, src, span })
    })?;
    configurations
        .iter_mut()
        .zip(consistent)
        .for_each(|(configuration, source)| configuration.consistent = source);
    let count = configurations.len();
    let (links, strategies): (Vec<_>, TiVec<ConfigurationId, _>) = built
        .into_iter()
        .map(|(parents, tasks, strategy)| ((parents, tasks), strategy))
        .unzip();
    let (repositories, modules): (Vec<_>, Vec<_>) = declared.into_iter().unzip();
    let (repositories, names): (Vec<_>, Vec<_>) = repositories.into_iter().unzip();
    link::acyclic(
        projects,
        &configurations,
        links.iter().map(|(parents, _)| parents.as_slice()),
    )?;
    let configurations = Configurations::new(
        configurations,
        links.iter().map(|(parents, _)| parents.iter().copied()).collect(),
        links.iter().map(|(_, tasks)| tasks.iter().copied()).collect(),
        Rows::grouped(count, pairs),
        (repositories.into_iter().collect(), names.into_iter().collect()),
        catalog,
    );
    let strategies = strategies_of(strategies, modules, jvm);
    Ok((configurations, strategies))
}

fn strategies_of(
    configurations: TiVec<ConfigurationId, ResolutionStrategy>,
    modules: Vec<ProjectModules>,
    jvm: &[bool],
) -> Strategies {
    let mut replacements = TiVec::<ProjectId, _>::new();
    let mut components = TiVec::<ProjectId, _>::new();
    let mut locking = TiVec::<ProjectId, _>::new();
    let mut schemas = TiVec::<ProjectId, _>::new();
    let mut transforms = TiVec::<ProjectId, _>::new();
    let mut contents = TiVec::<ProjectId, _>::new();
    modules.into_iter().for_each(|project| {
        schemas.push(project.schema);
        transforms.push(project.transforms);
        contents.push(project.content);
        replacements.push(project.replacements);
        components.push(project.components);
        locking.push(project.locking);
    });
    Strategies {
        configurations,
        replacements,
        locking,
        components,
        jvm_ecosystem: jvm.iter().copied().collect(),
        schemas,
        transforms,
        contents,
    }
}

fn split(projects: &Projects, files: TiVec<ProjectId, DependencyFile>) -> Result<Split, LoadError> {
    let mut configurations = TiVec::<ConfigurationId, Configuration>::new();
    let mut links = TiVec::<ConfigurationId, Link>::new();
    let mut repositories = Vec::with_capacity(files.len());
    let mut declarations = TiVec::<ProjectId, _>::with_capacity(files.len());
    files.into_iter_enumerated().try_for_each(|(project, file)| {
        let DependencyFile {
            repositories: declared,
            configurations: configuration_files,
            dependencies,
            constraints,
            modules,
            components,
            locking,
            attributes_schema,
            transforms,
            exclusive_content,
        } = file;
        let dir = projects.dir(project);
        let mut names = Vec::new();
        let (located, contents) = declared
            .into_iter()
            .map(|repository| repository.located(dir, &mut names))
            .unzip();
        repositories.push(ProjectFiles {
            repositories: located,
            names,
            contents,
            exclusive: exclusive_content,
            modules,
            components,
            locking: strategy::locking(dir, locking),
            schema: attributes_schema,
            transforms,
        });
        configuration_files.into_iter().try_for_each(|(name, file)| {
            let (configuration, link) =
                configuration(project, name.into_string(), file).map_err(|(method, value, name)| {
                    LoadErrorKind::LockedUsage {
                        method,
                        value,
                        configuration: format!("configuration '{}'", projects.path(project).child(&name)),
                    }
                })?;
            configurations.push(configuration);
            links.push(link);
            Ok::<(), LoadError>(())
        })?;
        declarations.push((dependencies, constraints));
        Ok::<(), LoadError>(())
    })?;
    Ok((configurations, links, repositories, declarations))
}

struct ProjectFiles {
    repositories: Vec<Repository>,
    names: Vec<String>,
    modules: IndexMap<Reference, ModuleFile>,
    components: IndexMap<Reference, ComponentFile>,
    locking: Locking,
    schema: AttributesSchemaFile,
    transforms: Vec<TransformFile>,
    contents: Vec<Content>,
    exclusive: Vec<ExclusiveFile>,
}

type Located = ((Vec<Repository>, Vec<String>), ProjectModules);

struct ProjectModules {
    replacements: Vec<Replacement>,
    components: Vec<ComponentRule>,
    locking: Locking,
    schema: AttributeSchema,
    transforms: Vec<Transform>,
    content: (Vec<Content>, Vec<Exclusive>),
}

fn project_dependencies(declared: Vec<ProjectFiles>, jvm: &[bool]) -> Result<Vec<Located>, Failure> {
    declared
        .into_iter()
        .enumerate()
        .map(|(project, files)| {
            let failed = |error| (ProjectId::from(project), error);
            let replacements = strategy::replacements(files.modules).map_err(failed)?;
            let components = strategy::components(files.components).map_err(failed)?;
            let schema = files
                .schema
                .into_schema(jvm.get(project).copied().unwrap_or(false))
                .map_err(|attribute| {
                    failed(Unresolved {
                        span: attribute.span().into(),
                        reason: ReferenceError::Precedence(attribute.into_inner()),
                    })
                })?;
            let exclusive = files
                .exclusive
                .into_iter()
                .map(|file| file.resolved(&files.names))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|name| {
                    failed(Unresolved {
                        span: name.span().into(),
                        reason: ReferenceError::Repository(name.into_inner()),
                    })
                })?;
            Ok((
                (files.repositories, files.names),
                ProjectModules {
                    replacements,
                    components,
                    locking: files.locking,
                    schema,
                    transforms: files
                        .transforms
                        .into_iter()
                        .map(TransformFile::into_transform)
                        .collect(),
                    content: (files.contents, exclusive),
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
