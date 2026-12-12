mod catalog;
mod configuration;
mod module;
mod repository;
mod rules;
mod version;

use std::{iter, path::PathBuf, slice};

use itertools::Either;
use serde::Deserialize;

use fixedbitset::FixedBitSet;
use raddle_rows::Rows;
use typed_index_collections::TiVec;

pub(crate) use catalog::normalized;
pub(crate) use catalog::{Catalog, CatalogPlugin, CatalogVersion, Library};
pub(crate) use configuration::position;
pub use configuration::{Configuration, Usage};
pub use module::{CapabilityRequest, Exclude, Module, ModuleDependency};
pub use repository::{
    Content, ContentMatch, ContentSpec, Credentials, Exclusive, IvyRepository, IvyRoot, MavenContent, MetadataSource,
    Patterns, Repository,
};
pub use rules::{
    Addition, ArtifactSelection, AttributeRule, AttributeSchema, CapabilityRules, ComponentDetails, ComponentRule,
    DependencyRule, DependencyRules, FileRules, Modification, ModulePattern, Pick, PlatformCategory, PlatformOwner,
    RuleDependency, RuleTarget, Substitute, Transform, TransformAction, VariantRule,
};
pub use version::{RichVersion, VersionConstraint};

use super::{ConfigurationId, FilePattern, NotationError, ProjectId, Projects, TaskId, config};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) transitive: Option<bool>,
    pub(crate) excludes: Vec<Exclude>,
    pub(crate) reason: Option<String>,
    pub(crate) versions: Vec<VersionConstraint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Declared<'a> {
    Module {
        module: &'a Module,
        version: &'a VersionConstraint,
        artifact: Option<(Option<&'a str>, Option<&'a str>)>,
        transitive: bool,
        changing: bool,
        endorse: bool,
        excludes: &'a [Exclude],
        attributes: &'a [(String, AttributeValue)],
        capabilities: &'a [CapabilityRequest],
        reason: Option<&'a str>,
    },
    Project(ProjectId, Option<ConfigurationId>, Option<&'a str>),
    ProjectConstraint(ProjectId, Option<&'a str>),
    Files(&'a [FilePattern]),
    Constraint {
        module: &'a Module,
        version: &'a VersionConstraint,
        reason: Option<&'a str>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Dependency {
    Module(ModuleDependency),
    Library { library: usize, options: Options },
    Bundle { bundle: usize, options: Options },
    Project(ProjectId, Option<ConfigurationId>, Option<String>),
    Files(Vec<FilePattern>),
    Constraint(Module, VersionConstraint, Option<String>),
    LibraryConstraint(usize, Option<VersionConstraint>, Option<String>),
    ProjectConstraint(ProjectId, Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum AttributeValue {
    Flag(bool),
    Number(i64),
    Text(String),
}

#[derive(Debug)]
pub struct Configurations {
    declared: TiVec<ConfigurationId, Configuration>,
    extends_from: Rows<ConfigurationId, ConfigurationId>,
    artifacts: Rows<ConfigurationId, TaskId>,
    dependencies: Rows<ConfigurationId, Dependency>,
    repositories: Rows<ProjectId, Repository>,
    repository_names: Rows<ProjectId, String>,
    catalog: Catalog,
}

impl Configurations {
    pub(crate) fn new(
        declared: TiVec<ConfigurationId, Configuration>,
        extends_from: Rows<ConfigurationId, ConfigurationId>,
        artifacts: Rows<ConfigurationId, TaskId>,
        dependencies: Rows<ConfigurationId, Dependency>,
        (repositories, repository_names): (Rows<ProjectId, Repository>, Rows<ProjectId, String>),
        catalog: Catalog,
    ) -> Self {
        Self {
            declared,
            extends_from,
            artifacts,
            dependencies,
            repositories,
            repository_names,
            catalog,
        }
    }

    pub fn of(&self, project: ProjectId) -> impl Iterator<Item = ConfigurationId> {
        let start: usize = self
            .declared
            .partition_point(|configuration| configuration.project < project)
            .into();
        let end: usize = self
            .declared
            .partition_point(|configuration| configuration.project <= project)
            .into();
        (start..end).map(ConfigurationId::from)
    }

    #[must_use]
    pub fn get(&self, id: ConfigurationId) -> &Configuration {
        &self.declared[id]
    }

    pub fn variants(&self, project: ProjectId) -> impl Iterator<Item = ConfigurationId> {
        let mut attributed = self
            .of(project)
            .filter(|&id| self.declared[id].usage.consumable && !self.declared[id].attributes.is_empty())
            .peekable();
        let legacy = attributed
            .peek()
            .is_none()
            .then(|| {
                self.of(project).find(|&id| {
                    self.declared[id].name == config::DEFAULT_CONFIGURATION && self.declared[id].usage.consumable
                })
            })
            .flatten();
        attributed.chain(legacy)
    }

    pub fn hierarchy(&self, id: ConfigurationId) -> impl Iterator<Item = &Configuration> {
        self.hierarchy_ids(id).into_iter().map(|id| &self.declared[id])
    }

    fn hierarchy_ids(&self, id: ConfigurationId) -> Vec<ConfigurationId> {
        let mut seen = FixedBitSet::with_capacity(self.declared.len());
        let mut pending = vec![id];
        let mut hierarchy = Vec::new();
        while let Some(next) = pending.pop() {
            if !seen.put(next.into()) {
                hierarchy.push(next);
                pending.extend(self.extends_from.get(next).iter().rev());
            }
        }
        hierarchy
    }

    pub fn dependencies(&self, id: ConfigurationId) -> impl Iterator<Item = Declared<'_>> {
        let mut seen: Vec<&Dependency> = Vec::new();
        self.hierarchy_ids(id)
            .into_iter()
            .flat_map(|configuration| self.dependencies.get(configuration))
            .filter(move |dependency| {
                let first = !seen.contains(dependency);
                seen.push(dependency);
                first
            })
            .flat_map(|dependency| self.declared(dependency))
    }

    fn declared<'a>(&'a self, dependency: &'a Dependency) -> impl Iterator<Item = Declared<'a>> {
        let (members, options): (&[usize], _) = match dependency {
            Dependency::Module(module) => return Either::Left(iter::once(module.declared())),
            Dependency::Project(project, target, reason) => {
                return Either::Left(iter::once(Declared::Project(*project, *target, reason.as_deref())));
            }
            Dependency::Files(patterns) => return Either::Left(iter::once(Declared::Files(patterns))),
            Dependency::ProjectConstraint(project, reason) => {
                return Either::Left(iter::once(Declared::ProjectConstraint(*project, reason.as_deref())));
            }
            Dependency::Constraint(module, version, reason) => {
                return Either::Left(iter::once(Declared::Constraint {
                    module,
                    version,
                    reason: reason.as_deref(),
                }));
            }
            Dependency::LibraryConstraint(library, rich, reason) => {
                let (module, version) = self.catalog.library(*library);
                let version = rich.as_ref().unwrap_or(version);
                return Either::Left(iter::once(Declared::Constraint {
                    module,
                    version,
                    reason: reason.as_deref(),
                }));
            }
            Dependency::Library { library, options } => (slice::from_ref(library), options),
            Dependency::Bundle { bundle, options } => (self.catalog.bundle(*bundle), options),
        };
        Either::Right(members.iter().enumerate().map(move |(index, &library)| {
            let (module, version) = self.catalog.library(library);
            let version = options.versions.get(index).unwrap_or(version);
            Declared::Module {
                module,
                version,
                artifact: None,
                transitive: options.transitive.unwrap_or(true),
                changing: false,
                endorse: false,
                excludes: &options.excludes,
                attributes: &[],
                capabilities: &[],
                reason: options.reason.as_deref(),
            }
        }))
    }

    pub(crate) fn build_dependencies(&self, id: ConfigurationId) -> Vec<TaskId> {
        let mut seen = Vec::new();
        let mut pending = vec![id];
        let mut tasks = Vec::new();
        while let Some(next) = pending.pop() {
            if seen.contains(&next) {
                continue;
            }
            seen.push(next);
            self.dependencies(next).for_each(|dependency| {
                if let Declared::Project(project, target, _) = dependency {
                    let targets = target.map_or_else(
                        || Either::Right(self.variants(project)),
                        |target| Either::Left(iter::once(target)),
                    );
                    targets.for_each(|target| {
                        tasks.extend(self.artifacts(target));
                        if self.get(target).is_transitive() {
                            pending.push(target);
                        }
                    });
                }
            });
        }
        tasks
    }

    pub fn artifacts(&self, id: ConfigurationId) -> impl Iterator<Item = TaskId> {
        self.hierarchy_ids(id)
            .into_iter()
            .flat_map(|part| self.artifacts.get(part).iter().copied())
    }

    #[must_use]
    pub fn repositories(&self, project: ProjectId) -> &[Repository] {
        self.repositories.get(project)
    }

    #[must_use]
    pub fn repository_names(&self, project: ProjectId) -> &[String] {
        self.repository_names.get(project)
    }
}
