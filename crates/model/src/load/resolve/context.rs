use typed_index_collections::TiSlice;

use super::{
    BaseFile, Compatibility, ConfigurationId, Configurations, Path, ProjectId, Projects, Properties, ReferenceError,
    Scope, TaskId,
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
    pub archives: Option<&'a (BaseFile, Option<Compatibility>)>,
}

impl Context<'_> {
    fn version(&self) -> Option<&str> {
        self.properties
            .get(Scope::Project(self.owner), VERSION)
            .filter(|&version| version != DEFAULT_VERSION)
    }
}

impl Resolve for Context<'_> {
    fn task(&self, reference: &Reference) -> Result<TaskId, Unresolved> {
        located_reference(
            reference,
            task(self.projects, self.project, self.path, self.owner, reference.get_ref()),
        )
    }

    fn archive(&self, extension: &str, classifier: Option<&str>) -> Option<String> {
        let (base, java) = self.archives?;
        let name = (self.projects.name(self.owner), self.version());
        Some(base.archive(name, (extension, classifier), java.is_some()))
    }

    fn compatibility(&self) -> Compatibility {
        self.archives.and_then(|(_, java)| *java).unwrap_or_default()
    }

    fn api_title(&self) -> String {
        let name = self.projects.name(self.owner);
        self.version()
            .map_or_else(|| format!("{name} API"), |version| format!("{name} {version} API"))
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
