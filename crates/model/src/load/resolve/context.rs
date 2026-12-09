use typed_index_collections::TiSlice;

use super::{
    ConfigurationId, Configurations, Path, ProjectId, Projects, Properties, ReferenceError, TaskId,
    config::{DEFAULT_VERSION, VERSION},
    file::{Reference, Resolve, Unresolved},
    located_reference, task,
};

pub struct Context<'a> {
    pub projects: &'a Projects,
    pub properties: &'a Properties,
    pub project: &'a TiSlice<TaskId, ProjectId>,
    pub path: &'a TiSlice<TaskId, Path>,
    pub configurations: &'a Configurations,
    pub owner: ProjectId,
}

impl Resolve for Context<'_> {
    fn task(&self, reference: &Reference) -> Result<TaskId, Unresolved> {
        located_reference(
            reference,
            task(self.projects, self.project, self.path, self.owner, reference.get_ref()),
        )
    }

    fn archives_name(&self) -> &str {
        self.projects.name(self.owner)
    }

    fn archive_version(&self) -> Option<&str> {
        self.properties
            .get(self.owner, VERSION)
            .filter(|&version| version != DEFAULT_VERSION)
    }

    fn configuration(&self, reference: &Reference) -> Result<ConfigurationId, Unresolved> {
        let name = reference.get_ref();
        located_reference(
            reference,
            self.configurations
                .of(self.owner)
                .find(|&id| self.configurations.get(id).name() == name)
                .ok_or_else(|| ReferenceError::Configuration(name.to_owned())),
        )
    }
}
