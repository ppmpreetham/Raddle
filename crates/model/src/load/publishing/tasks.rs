use std::borrow::Cow;

use enum_map::EnumMap;
use raddle_text::capitalized;

use super::{
    Action, Configurations, FilePattern, Implementation, ProjectId, PublicationId, Publications, Publish, Relation,
    Relations, RepositoryId, TaskId, TaskSpec,
    config::{MODULE_FILE, POM_FILE, PUBLICATIONS_DIRECTORY, PUBLISH_GROUP, PUBLISH_LOCAL_TASK, PUBLISH_TASK},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PublishingTask {
    Lifecycle(ProjectId),
    LocalLifecycle(ProjectId),
    Pom(PublicationId),
    Metadata(PublicationId),
    Local(PublicationId),
    Remote(PublicationId, RepositoryId),
    Repository(RepositoryId),
}

impl PublishingTask {
    pub fn of(
        publications: &Publications,
        project: ProjectId,
        (publishing, maven): (bool, bool),
    ) -> impl Iterator<Item = Self> {
        let lifecycle = [
            publishing.then_some(Self::Lifecycle(project)),
            maven.then_some(Self::LocalLifecycle(project)),
        ];
        let repositories = publications
            .repositories_of(project)
            .filter(move |_| maven)
            .map(Self::Repository);
        lifecycle
            .into_iter()
            .flatten()
            .chain(repositories)
            .chain(publications.of(project).flat_map(move |publication| {
                [Self::Pom(publication), Self::Metadata(publication), Self::Local(publication)]
                    .into_iter()
                    .chain(
                        publications
                            .repositories_of(project)
                            .map(move |repository| Self::Remote(publication, repository)),
                    )
            }))
    }

    pub fn name(self, publications: &Publications) -> Cow<'static, str> {
        let publication = |id| capitalized(publications.get(id).name());
        let repository = |id| capitalized(publications.repository(id).name());
        match self {
            Self::Lifecycle(_) => Cow::Borrowed(PUBLISH_TASK),
            Self::LocalLifecycle(_) => Cow::Borrowed(PUBLISH_LOCAL_TASK),
            Self::Pom(id) => Cow::Owned(format!("generatePomFileFor{}Publication", publication(id))),
            Self::Metadata(id) => Cow::Owned(format!("generateMetadataFileFor{}Publication", publication(id))),
            Self::Local(id) => Cow::Owned(format!("publish{}PublicationToMavenLocal", publication(id))),
            Self::Remote(id, target) => Cow::Owned(format!(
                "publish{}PublicationTo{}Repository",
                publication(id),
                repository(target)
            )),
            Self::Repository(target) => {
                Cow::Owned(format!("publishAllPublicationsTo{}Repository", repository(target)))
            }
        }
    }

    fn description(self, publications: &Publications) -> Cow<'static, str> {
        let publication = |id| publications.get(id).name();
        let repository = |id| publications.repository(id).name();
        match self {
            Self::Lifecycle(_) => Cow::Borrowed("Publishes all publications produced by this project."),
            Self::LocalLifecycle(_) => Cow::Borrowed(
                "Publishes all Maven publications produced by this project to the local Maven cache.",
            ),
            Self::Pom(id) => Cow::Owned(format!(
                "Generates the Maven POM file for publication '{}'.",
                publication(id)
            )),
            Self::Metadata(id) => Cow::Owned(format!(
                "Generates the Gradle metadata file for publication '{}'.",
                publication(id)
            )),
            Self::Local(id) => Cow::Owned(format!(
                "Publishes Maven publication '{}' to the local Maven repository.",
                publication(id)
            )),
            Self::Remote(id, target) => Cow::Owned(format!(
                "Publishes Maven publication '{}' to Maven repository '{}'.",
                publication(id),
                repository(target)
            )),
            Self::Repository(target) => Cow::Owned(format!(
                "Publishes all Maven publications produced by this project to the {} repository.",
                repository(target)
            )),
        }
    }

    pub fn spec(
        self,
        publications: &Publications,
        configurations: &Configurations,
        task: impl Fn(Self) -> Option<TaskId>,
    ) -> (TaskSpec, Relations) {
        let file = |id: PublicationId, name: &str| {
            FilePattern::path(format!("{PUBLICATIONS_DIRECTORY}/{}/{name}", publications.get(id).name()))
        };
        let artifacts = move |id: PublicationId| {
            let publication = publications.get(id);
            publication
                .component()
                .into_iter()
                .flat_map(move |component| component.variants(configurations, publication.project()))
                .flat_map(move |variant| configurations.artifacts(variant))
        };
        let declared = |kind: Self| task(kind).expect("publication tasks are declared together");
        let publish = |publication: PublicationId, repository: Option<RepositoryId>| {
            let publish = Publish {
                publication,
                repository,
                pom: declared(Self::Pom(publication)),
                metadata: publications
                    .get(publication)
                    .component()
                    .map(|_| declared(Self::Metadata(publication))),
            };
            let generators = [Some(publish.pom), publish.metadata].into_iter().flatten();
            (
                Some(Action::Publish(publish)),
                true,
                generators.chain(artifacts(publication)).collect::<Vec<_>>(),
            )
        };
        let (action, enabled, depends_on) = match self {
            Self::Lifecycle(project) => (
                None,
                true,
                publications
                    .of(project)
                    .flat_map(move |publication| {
                        publications
                            .repositories_of(project)
                            .map(move |repository| Self::Remote(publication, repository))
                    })
                    .filter_map(&task)
                    .collect(),
            ),
            Self::LocalLifecycle(project) => (
                None,
                true,
                publications.of(project).map(Self::Local).filter_map(&task).collect(),
            ),
            Self::Repository(target) => (
                None,
                true,
                publications
                    .of(publications.repository(target).project)
                    .map(|publication| Self::Remote(publication, target))
                    .filter_map(&task)
                    .collect(),
            ),
            Self::Pom(publication) => (
                Some(Action::GenerateMavenPom {
                    publication,
                    destination: file(publication, POM_FILE),
                }),
                true,
                Vec::new(),
            ),
            Self::Metadata(publication) => (
                Some(Action::GenerateModuleMetadata {
                    publication,
                    output: file(publication, MODULE_FILE),
                }),
                publications.get(publication).component().is_some(),
                artifacts(publication).collect(),
            ),
            Self::Local(publication) => publish(publication, None),
            Self::Remote(publication, target) => publish(publication, Some(target)),
        };
        let spec = TaskSpec {
            description: Some(self.description(publications)),
            group: Some(Cow::Borrowed(PUBLISH_GROUP)),
            implementation: action.map(Implementation::Action),
            inputs: Vec::new(),
            sources: Vec::new(),
            outputs: Vec::new(),
            destroys: Vec::new(),
            enabled,
            cacheable: false,
            timeout: None,
        };
        let mut relations = EnumMap::default();
        relations[Relation::DependsOn] = depends_on;
        (spec, relations)
    }
}
