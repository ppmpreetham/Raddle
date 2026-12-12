use std::{borrow::Cow, fmt};

use enum_map::EnumMap;

use super::{
    Action, Configurations, FilePattern, Implementation, ProjectId, PublicationId, Publications, Publish, Relation,
    Relations, RepositoryId, TaskId, TaskSpec,
    config::{MODULE_FILE, POM_FILE, PUBLICATIONS_DIRECTORY, PUBLISH_GROUP, PUBLISH_LOCAL_TASK, PUBLISH_TASK},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishingTask {
    Pom(PublicationId),
    Metadata(PublicationId),
    Local(PublicationId),
    Remote(PublicationId, RepositoryId),
    Repository(RepositoryId),
}

impl PublishingTask {
    pub fn of(publications: &Publications, project: ProjectId) -> impl Iterator<Item = Self> {
        let repositories = publications.repositories_of(project);
        let lifecycle = repositories.clone().map(Self::Repository);
        publications
            .of(project)
            .flat_map(move |publication| {
                [Self::Pom(publication), Self::Metadata(publication), Self::Local(publication)]
                    .into_iter()
                    .chain(
                        repositories
                            .clone()
                            .map(move |repository| Self::Remote(publication, repository)),
                    )
            })
            .chain(lifecycle)
    }

    pub fn name(self, publications: &Publications) -> String {
        let publication = |id| capitalized(publications.get(id).name());
        let repository = |id| capitalized(publications.repository(id).name());
        match self {
            Self::Pom(id) => format!("generatePomFileFor{}Publication", publication(id)),
            Self::Metadata(id) => format!("generateMetadataFileFor{}Publication", publication(id)),
            Self::Local(id) => format!("publish{}PublicationToMavenLocal", publication(id)),
            Self::Remote(id, target) => format!(
                "publish{}PublicationTo{}Repository",
                publication(id),
                repository(target)
            ),
            Self::Repository(target) => format!("publishAllPublicationsTo{}Repository", repository(target)),
        }
    }

    fn description(self, publications: &Publications) -> String {
        let publication = |id| publications.get(id).name();
        let repository = |id| publications.repository(id).name();
        match self {
            Self::Pom(id) => format!("Generates the Maven POM file for publication '{}'.", publication(id)),
            Self::Metadata(id) => format!("Generates the Gradle metadata file for publication '{}'.", publication(id)),
            Self::Local(id) => format!(
                "Publishes Maven publication '{}' to the local Maven repository.",
                publication(id)
            ),
            Self::Remote(id, target) => format!(
                "Publishes Maven publication '{}' to Maven repository '{}'.",
                publication(id),
                repository(target)
            ),
            Self::Repository(target) => format!(
                "Publishes all Maven publications produced by this project to the {} repository.",
                repository(target)
            ),
        }
    }

    pub fn dependents(self, publications: &Publications) -> impl Iterator<Item = Cow<'static, str>> {
        let names = match self {
            Self::Local(_) => [Some(Cow::Borrowed(PUBLISH_LOCAL_TASK)), None],
            Self::Remote(_, target) => [
                Some(Cow::Borrowed(PUBLISH_TASK)),
                Some(Cow::Owned(Self::Repository(target).name(publications))),
            ],
            Self::Pom(_) | Self::Metadata(_) | Self::Repository(_) => [None, None],
        };
        names.into_iter().flatten()
    }

    pub fn spec(
        self,
        publications: &Publications,
        configurations: &Configurations,
        named: impl Fn(&str) -> Option<TaskId>,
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
        let declared = |kind: Self| named(&kind.name(publications)).expect("publication tasks are declared together");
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
                artifacts(publication).collect::<Vec<_>>(),
            ),
            Self::Local(publication) => publish(publication, None),
            Self::Remote(publication, target) => publish(publication, Some(target)),
            Self::Repository(_) => (None, true, Vec::new()),
        };
        let spec = TaskSpec {
            description: Some(Cow::Owned(self.description(publications))),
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

fn capitalized(name: &str) -> impl fmt::Display + '_ {
    fmt::from_fn(move |f| {
        let mut characters = name.chars();
        characters.next().map_or(Ok(()), |first| {
            write!(f, "{}{}", first.to_uppercase(), characters.as_str())
        })
    })
}
