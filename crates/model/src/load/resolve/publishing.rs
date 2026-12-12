use std::{
    borrow::Cow,
    collections::{BTreeMap, btree_map::Entry},
};

use enum_map::EnumMap;
use raddle_text::capitalized;
use typed_index_collections::TiSlice;

use super::{
    Action, Configurations, Convention, Draft, FilePattern, Implementation, LoadError, LoadErrorKind, Plugin,
    ProjectId, PublicationId, Publications, Publish, Relation, Relations, RepositoryId, Slot, TaskId, TaskSpec,
    config::{MODULE_FILE, POM_FILE, PUBLICATIONS_DIRECTORY, PUBLISH_GROUP, PUBLISH_LOCAL_TASK, PUBLISH_TASK},
};

pub fn declare(
    declared: &mut BTreeMap<Cow<'static, str>, Slot>,
    (publications, project): (&Publications, ProjectId),
    plugins: &[Plugin],
) -> Result<(), LoadError> {
    let applies = |convention| plugins.iter().any(|plugin| plugin.applies(convention));
    let flags = (applies(Convention::Publishing), applies(Convention::MavenPublications));
    PublishingTask::of(publications, project, flags).try_for_each(|kind| {
        match declared.entry(kind.name(publications)) {
            Entry::Occupied(slot) => Err(LoadError::from(LoadErrorKind::DuplicateTask(slot.remove_entry().0))),
            Entry::Vacant(slot) => {
                slot.insert((Draft::Publishing(kind), None));
                Ok(())
            }
        }
    })
}

pub fn declared(drafts: &TiSlice<TaskId, Draft>) -> Vec<(PublishingTask, TaskId)> {
    let mut declared = drafts
        .iter_enumerated()
        .filter_map(|(task, draft)| match draft {
            Draft::Publishing(kind) => Some((*kind, task)),
            Draft::File | Draft::Builtin(_) | Draft::Rule(_) => None,
        })
        .collect::<Vec<_>>();
    declared.sort_unstable();
    declared
}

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
                [
                    Self::Pom(publication),
                    Self::Metadata(publication),
                    Self::Local(publication),
                ]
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
            Self::Repository(target) => Cow::Owned(format!("publishAllPublicationsTo{}Repository", repository(target))),
        }
    }

    fn description(self, publications: &Publications) -> Cow<'static, str> {
        let publication = |id| publications.get(id).name();
        let repository = |id| publications.repository(id).name();
        match self {
            Self::Lifecycle(_) => Cow::Borrowed("Publishes all publications produced by this project."),
            Self::LocalLifecycle(_) => {
                Cow::Borrowed("Publishes all Maven publications produced by this project to the local Maven cache.")
            }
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
        declared: &[(Self, TaskId)],
    ) -> (TaskSpec, Relations) {
        let task = |kind: Self| {
            declared
                .binary_search_by_key(&kind, |&(known, _)| known)
                .ok()
                .map(|index| declared[index].1)
        };
        let file = |id: PublicationId, name: &str| {
            FilePattern::path(format!(
                "{PUBLICATIONS_DIRECTORY}/{}/{name}",
                publications.get(id).name()
            ))
        };
        let artifacts = move |id: PublicationId| {
            let publication = publications.get(id);
            publication
                .component()
                .into_iter()
                .flat_map(move |component| component.variants(configurations, publication.project()))
                .flat_map(move |variant| configurations.artifacts(variant))
        };
        let generator = |kind: Self| task(kind).expect("publication tasks are declared together");
        let publish = |publication: PublicationId, repository: Option<RepositoryId>| {
            let publish = Publish {
                publication,
                repository,
                pom: generator(Self::Pom(publication)),
                metadata: publications
                    .get(publication)
                    .component()
                    .map(|_| generator(Self::Metadata(publication))),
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
                    .of(publications.repository(target).project())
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
        let spec = TaskSpec::generated(
            (Some(self.description(publications)), Some(Cow::Borrowed(PUBLISH_GROUP))),
            action.map(Implementation::Action),
            enabled,
        );
        let mut relations = EnumMap::default();
        relations[Relation::DependsOn] = depends_on;
        (spec, relations)
    }
}
