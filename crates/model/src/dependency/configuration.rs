use std::fmt;

use typed_index_collections::TiSlice;

use super::{AttributeValue, ConfigurationId, Exclude, ProjectId, Projects, TaskId};

#[derive(Debug, Clone, Copy)]
pub struct Usage {
    pub(crate) resolvable: bool,
    pub(crate) consumable: bool,
    pub(crate) declarable: bool,
}

#[derive(Debug)]
pub struct Configuration {
    pub(crate) project: ProjectId,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) transitive: bool,
    pub(crate) usage: Usage,
    pub(crate) attributes: Vec<(String, AttributeValue)>,
    pub(crate) consistent: Option<ConfigurationId>,
    pub(crate) excludes: Vec<Exclude>,
    pub(crate) target_jvm: Option<TaskId>,
}

impl Configuration {
    #[must_use]
    pub fn display<'a>(&'a self, projects: &'a Projects) -> impl fmt::Display {
        fmt::from_fn(move |f| write!(f, "configuration '{}'", projects.path(self.project).child(&self.name)))
    }

    #[must_use]
    pub fn excludes(&self) -> &[Exclude] {
        &self.excludes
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
        self.usage.resolvable
    }

    #[must_use]
    pub const fn is_consumable(&self) -> bool {
        self.usage.consumable
    }

    #[must_use]
    pub const fn is_declarable(&self) -> bool {
        self.usage.declarable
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
