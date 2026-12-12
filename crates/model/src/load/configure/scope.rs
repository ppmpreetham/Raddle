use super::{
    Catalog, CatalogEntry, Configuration, ConfigurationId, Dependency, DependencyNotation, FilePattern, Options, Path,
    ProjectId, Projects, Reference, ReferenceError, TiSlice, Unresolved, position,
};

pub struct Scope<'a> {
    pub projects: &'a Projects,
    pub configurations: &'a TiSlice<ConfigurationId, Configuration>,
    pub catalog: &'a Catalog,
    pub project: ProjectId,
}

impl Scope<'_> {
    pub fn constrain(&self, notation: DependencyNotation, key: &Reference) -> Result<Dependency, Unresolved> {
        let unresolved = |reference: &Reference, reason| Unresolved {
            reason,
            span: reference.span().into(),
        };
        match notation {
            DependencyNotation::Module(module) => {
                let (module, version, reason) = module.into_constraint();
                Ok(Dependency::Constraint(module, version, reason))
            }
            DependencyNotation::Catalog {
                entry: CatalogEntry::Library,
                alias,
                reason,
                version,
                ..
            } => self
                .catalog
                .find_library(alias.get_ref())
                .map(|library| {
                    let rich = version.map(|rich| self.catalog.library(library).1.overridden(&rich));
                    Dependency::LibraryConstraint(library, rich, reason)
                })
                .ok_or_else(|| unresolved(&alias, ReferenceError::Library(alias.get_ref().to_owned()))),
            DependencyNotation::Project {
                project,
                configuration: None,
                reason,
            } => Ok(Dependency::ProjectConstraint(self.owner(&project)?, reason)),
            DependencyNotation::Catalog { .. } | DependencyNotation::Project { .. } | DependencyNotation::Files(_) => {
                Err(unresolved(key, ReferenceError::Constraint))
            }
        }
    }

    fn owner(&self, project: &Reference) -> Result<ProjectId, Unresolved> {
        let unresolved = |reason| Unresolved {
            reason,
            span: project.span().into(),
        };
        let path = Path::parse(project.get_ref()).ok_or_else(|| unresolved(ReferenceError::Empty))?;
        let path = self.projects.path(self.project).absolute(path);
        self.projects
            .find(&path)
            .ok_or_else(|| unresolved(ReferenceError::Project(path)))
    }

    pub fn resolve(&self, notation: DependencyNotation, add: &mut impl FnMut(Dependency)) -> Result<(), Unresolved> {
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
                reason,
                version,
            } => {
                let name = alias.get_ref();
                let catalog = self.catalog;
                let options = |members: &[usize]| Options {
                    transitive,
                    excludes,
                    reason,
                    versions: version.as_ref().map_or_default(|rich| {
                        members
                            .iter()
                            .map(|&member| catalog.library(member).1.overridden(rich))
                            .collect()
                    }),
                };
                let dependency = match entry {
                    CatalogEntry::Library => catalog.find_library(name).map(|library| Dependency::Library {
                        library,
                        options: options(&[library]),
                    }),
                    CatalogEntry::Bundle => catalog.find_bundle(name).map(|bundle| Dependency::Bundle {
                        bundle,
                        options: options(catalog.bundle(bundle)),
                    }),
                };
                let reason = || match entry {
                    CatalogEntry::Library => ReferenceError::Library(name.to_owned()),
                    CatalogEntry::Bundle => ReferenceError::Bundle(name.to_owned()),
                };
                add(dependency.ok_or_else(|| unresolved(&alias, reason()))?);
            }
            DependencyNotation::Project {
                project,
                configuration,
                reason,
            } => {
                let owner = self.owner(&project)?;
                let target = configuration
                    .map(|reference| {
                        let name = reference.get_ref();
                        let target = position(self.configurations, owner, name)
                            .ok_or_else(|| unresolved(&reference, ReferenceError::Configuration(name.to_owned())))?;
                        if self.configurations[target].is_consumable() {
                            Ok(target)
                        } else {
                            Err(unresolved(
                                &reference,
                                ReferenceError::Unconsumable {
                                    name: name.to_owned(),
                                    project: self.projects.display(owner).to_string(),
                                },
                            ))
                        }
                    })
                    .transpose()?;
                add(Dependency::Project(owner, target, reason));
            }
        }
        Ok(())
    }
}
