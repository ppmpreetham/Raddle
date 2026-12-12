use derive_more::{From, Into};

mod action;
mod config;
mod dependency;
mod error;
mod java;
mod load;
mod name;
mod path;
mod project;
mod resolution;
mod task;

pub use action::{Action, Command, Publish};
pub use config::{IDENTIFIER_PATTERN, RELEASE_FLAG, SEPARATOR};
pub use dependency::{
    Addition, ArtifactSelection, AttributeRule, AttributeSchema, AttributeValue, CapabilityRequest, CapabilityRules,
    ComponentDetails, ComponentRule, Configuration, Configurations, Content, ContentMatch, ContentSpec, Credentials,
    Declared, DependencyRule, DependencyRules, Exclude, Exclusive, FileRules, IvyRepository, IvyRoot, MavenContent,
    MetadataSource, Modification, Module, ModuleDependency, ModulePattern, Pick, PlatformCategory, PlatformOwner,
    Repository, RichVersion, RuleDependency, RuleTarget, Substitute, Transform, TransformAction, VariantRule,
    VersionConstraint,
};
pub use error::{CatalogError, LoadError, LoadErrorKind, MissingValue, NotationError, ReferenceError};
pub(crate) use java::{Compatibility, JavaVersion};
pub use java::{Compile, JavaTool, Javadoc, Language, Launch, StartScripts, Toolchain};
pub use load::load;
pub use path::{FilePattern, FileSource};
pub use path::{Path, compare_ignoring_case, compare_names, compare_paths};
pub use project::{
    Component, Coordinates, Network, Projects, Properties, Property, Publication, Publications, PublishingRepository,
    RepositoryRoot, Scope, StartParameter, Writes, project_properties, project_property,
};
pub use raddle_option::{Argument, Builtin, OptionError, TaskOption, Token};
pub use resolution::{
    CapabilityRule, CapabilitySelect, ComponentRequest, FailOn, LockMode, Locking, ResolutionStrategy, SelectionRule,
    Strategies,
};
pub use task::{Relation, Role, TaskSpec, Tasks, Work};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct ProjectId(pub(crate) usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct TaskId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct ConfigurationId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct PublicationId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct RepositoryId(usize);

#[derive(Debug)]
pub struct Build {
    projects: Projects,
    tasks: Tasks,
    configurations: Configurations,
    strategies: Strategies,
    properties: Properties,
    toolchain: Option<Toolchain>,
    publications: Publications,
}

impl Build {
    #[must_use]
    pub const fn projects(&self) -> &Projects {
        &self.projects
    }

    #[must_use]
    pub const fn tasks(&self) -> &Tasks {
        &self.tasks
    }

    #[must_use]
    pub const fn configurations(&self) -> &Configurations {
        &self.configurations
    }

    #[must_use]
    pub const fn strategies(&self) -> &Strategies {
        &self.strategies
    }

    #[must_use]
    pub const fn properties(&self) -> &Properties {
        &self.properties
    }

    #[must_use]
    pub const fn toolchain(&self) -> Option<&Toolchain> {
        self.toolchain.as_ref()
    }

    #[must_use]
    pub fn target_jvm(&self, configuration: ConfigurationId) -> Option<u32> {
        let task = self.configurations.get(configuration).target_jvm?;
        let Work::Action(Action::JavaCompile(compile)) = self.tasks.spec(task).work() else {
            return None;
        };
        compile.language(self.toolchain.as_ref()?).map(Language::target_jvm)
    }

    #[must_use]
    pub const fn publications(&self) -> &Publications {
        &self.publications
    }
}
