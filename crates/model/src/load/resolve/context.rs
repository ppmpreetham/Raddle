use typed_index_collections::TiSlice;

use super::{
    BaseFile, ConfigurationId, Configurations, Path, ProjectId, Projects, Properties, ReferenceError, Scope, TaskId,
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
    pub archives: Option<&'a (BaseFile, bool)>,
}

impl Resolve for Context<'_> {
    fn task(&self, reference: &Reference) -> Result<TaskId, Unresolved> {
        located_reference(
            reference,
            task(self.projects, self.project, self.path, self.owner, reference.get_ref()),
        )
    }

    fn archive(&self, extension: &str) -> Option<String> {
        let (base, java) = self.archives?;
        let version = self
            .properties
            .get(Scope::Project(self.owner), VERSION)
            .filter(|&version| version != DEFAULT_VERSION);
        Some(base.archive((self.projects.name(self.owner), version), extension, *java))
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
