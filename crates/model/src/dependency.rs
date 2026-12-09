mod catalog;
mod module;
mod repository;
mod rules;
mod version;

use std::{fmt, iter, path::PathBuf, slice};

use itertools::Either;
use serde::Deserialize;

use fixedbitset::FixedBitSet;
use raddle_rows::Rows;
use typed_index_collections::{TiSlice, TiVec};

pub(crate) use catalog::normalized;
pub(crate) use catalog::{Catalog, CatalogVersion, Library};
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

use super::{
    ConfigurationId, FilePattern, LoadError, LoadErrorKind, NotationError, ProjectId, Projects, TaskId, config,
};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) transitive: Option<bool>,
    pub(crate) excludes: Vec<Exclude>,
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
    Project(ConfigurationId),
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
    Project(ConfigurationId),
    Files(Vec<FilePattern>),
    Constraint(Module, VersionConstraint, Option<String>),
    LibraryConstraint(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum AttributeValue {
    Flag(bool),
    Number(i64),
    Text(String),
}

#[derive(Debug)]
pub struct Configuration {
    pub(crate) project: ProjectId,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) transitive: bool,
    pub(crate) resolvable: bool,
    pub(crate) attributes: Vec<(String, AttributeValue)>,
    pub(crate) consistent: Option<ConfigurationId>,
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
        projects: &Projects,
        declared: TiVec<ConfigurationId, Configuration>,
        extends_from: Rows<ConfigurationId, ConfigurationId>,
        artifacts: Rows<ConfigurationId, TaskId>,
        dependencies: Rows<ConfigurationId, Dependency>,
        (repositories, repository_names): (Rows<ProjectId, Repository>, Rows<ProjectId, String>),
        catalog: Catalog,
    ) -> Result<Self, LoadError> {
        let configurations = Self {
            declared,
            extends_from,
            artifacts,
            dependencies,
            repositories,
            repository_names,
            catalog,
        };
        match configurations.cycle() {
            None => Ok(configurations),
            Some((child, parent)) => Err(LoadErrorKind::CyclicConfiguration {
                child: configurations.get(child).display(projects).to_string(),
                parent: configurations.get(parent).display(projects).to_string(),
            }
            .into()),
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
    fn cycle(&self) -> Option<(ConfigurationId, ConfigurationId)> {
        self.declared.keys().find_map(|child| {
            self.extends_from
                .get(child)
                .iter()
                .find(|&&parent| self.hierarchy(parent).contains(&child))
                .map(|&parent| (child, parent))
        })
    }

    #[must_use]
    pub fn get(&self, id: ConfigurationId) -> &Configuration {
        &self.declared[id]
    }

    fn hierarchy(&self, id: ConfigurationId) -> Vec<ConfigurationId> {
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
        self.hierarchy(id)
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
            Dependency::Project(target) => return Either::Left(iter::once(Declared::Project(*target))),
            Dependency::Files(patterns) => return Either::Left(iter::once(Declared::Files(patterns))),
            Dependency::Constraint(module, version, reason) => {
                return Either::Left(iter::once(Declared::Constraint {
                    module,
                    version,
                    reason: reason.as_deref(),
                }));
            }
            Dependency::LibraryConstraint(library) => {
                let (module, version) = self.catalog.library(*library);
                return Either::Left(iter::once(Declared::Constraint {
                    module,
                    version,
                    reason: None,
                }));
            }
            Dependency::Library { library, options } => (slice::from_ref(library), options),
            Dependency::Bundle { bundle, options } => (self.catalog.bundle(*bundle), options),
        };
        Either::Right(members.iter().map(move |&library| {
            let (module, version) = self.catalog.library(library);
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
                reason: None,
            }
        }))
    }

    pub fn artifacts(&self, id: ConfigurationId) -> impl Iterator<Item = TaskId> {
        self.hierarchy(id)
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

impl Configuration {
    #[must_use]
    pub fn display<'a>(&'a self, projects: &'a Projects) -> impl fmt::Display {
        fmt::from_fn(move |f| write!(f, "configuration '{}'", projects.path(self.project).child(&self.name)))
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    #[must_use]
    pub const fn project(&self) -> ProjectId {
        self.project
    }

    #[must_use]
    pub const fn is_transitive(&self) -> bool {
        self.transitive
    }

    #[must_use]
    pub const fn is_resolvable(&self) -> bool {
        self.resolvable
    }

    #[must_use]
    pub const fn consistent_with(&self) -> Option<ConfigurationId> {
        self.consistent
    }

    #[must_use]
    pub fn attributes(&self) -> &[(String, AttributeValue)] {
        &self.attributes
    }
}

pub(crate) fn position(
    configurations: &TiSlice<ConfigurationId, Configuration>,
    project: ProjectId,
    name: &str,
) -> Option<ConfigurationId> {
    configurations
        .raw
        .binary_search_by(|configuration| (configuration.project, configuration.name.as_str()).cmp(&(project, name)))
        .ok()
        .map(ConfigurationId::from)
}
