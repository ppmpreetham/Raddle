use std::{borrow::Cow, fmt, path::PathBuf};

use serde::Deserialize;
use typed_index_collections::TiVec;

use super::{
    Build, ConfigurationId, Configurations, ProjectId, PublicationId, RepositoryId,
    config::{DEFAULT_VERSION, GROUP_PROPERTY, IDENTIFIER_CHARACTERS, JAVA_VARIANTS, MODULE_SEPARATOR, VERSION_PROPERTY},
    project_property,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Component {
    Java,
}

impl Component {
    pub fn variants(self, configurations: &Configurations, project: ProjectId) -> impl Iterator<Item = ConfigurationId> {
        let names = match self {
            Self::Java => JAVA_VARIANTS,
        };
        names.into_iter().filter_map(move |name| {
            configurations
                .of(project)
                .find(|&id| configurations.get(id).name() == name)
        })
    }
}

#[derive(Debug)]
pub struct Publication {
    pub(crate) project: ProjectId,
    pub(crate) name: String,
    pub(crate) component: Option<Component>,
    pub(crate) group: Option<String>,
    pub(crate) artifact: Option<String>,
    pub(crate) version: Option<String>,
}

impl Publication {
    #[must_use]
    pub const fn project(&self) -> ProjectId {
        self.project
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn component(&self) -> Option<Component> {
        self.component
    }

    #[must_use]
    pub fn coordinates<'a>(&'a self, build: &'a Build) -> Coordinates<'a> {
        Coordinates {
            group: self
                .group
                .as_deref()
                .map_or_else(|| Coordinates::group(build, self.project), Cow::Borrowed),
            artifact: self
                .artifact
                .as_deref()
                .unwrap_or_else(|| build.projects().name(self.project)),
            version: self
                .version
                .as_deref()
                .unwrap_or_else(|| Coordinates::version(build, self.project)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coordinates<'a> {
    pub group: Cow<'a, str>,
    pub artifact: &'a str,
    pub version: &'a str,
}

impl<'a> Coordinates<'a> {
    #[must_use]
    pub fn implicit(build: &'a Build, project: ProjectId) -> Self {
        Self {
            group: Self::group(build, project),
            artifact: build.projects().name(project),
            version: Self::version(build, project),
        }
    }

    fn group(build: &'a Build, project: ProjectId) -> Cow<'a, str> {
        build.properties().get(project, GROUP_PROPERTY).map_or_else(
            || Cow::Owned(project_property(build, project, GROUP_PROPERTY).to_string()),
            Cow::Borrowed,
        )
    }

    fn version(build: &'a Build, project: ProjectId) -> &'a str {
        build
            .properties()
            .get(project, VERSION_PROPERTY)
            .unwrap_or(DEFAULT_VERSION)
    }
}

impl fmt::Display for Coordinates<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{MODULE_SEPARATOR}{}{MODULE_SEPARATOR}{}",
            self.group, self.artifact, self.version
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryRoot {
    Directory(PathBuf),
    MavenLocal,
}

#[derive(Debug)]
pub struct PublishingRepository {
    pub(crate) project: ProjectId,
    pub(crate) name: String,
    pub(crate) root: RepositoryRoot,
}

impl PublishingRepository {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn root(&self) -> &RepositoryRoot {
        &self.root
    }
}

#[derive(Debug, Default)]
pub struct Publications {
    publications: TiVec<PublicationId, Publication>,
    repositories: TiVec<RepositoryId, PublishingRepository>,
}

impl Publications {
    pub(crate) fn new(
        publications: TiVec<PublicationId, Publication>,
        repositories: TiVec<RepositoryId, PublishingRepository>,
    ) -> Self {
        debug_assert!(publications.iter().is_sorted_by_key(|publication| publication.project));
        debug_assert!(repositories.iter().is_sorted_by_key(|repository| repository.project));
        Self {
            publications,
            repositories,
        }
    }

    #[must_use]
    pub fn get(&self, id: PublicationId) -> &Publication {
        &self.publications[id]
    }

    #[must_use]
    pub fn repository(&self, id: RepositoryId) -> &PublishingRepository {
        &self.repositories[id]
    }

    pub fn of(&self, project: ProjectId) -> impl Iterator<Item = PublicationId> {
        let start: usize = self
            .publications
            .partition_point(|publication| publication.project < project)
            .into();
        let end: usize = self
            .publications
            .partition_point(|publication| publication.project <= project)
            .into();
        (start..end).map(PublicationId::from)
    }

    pub(crate) fn repositories_of(&self, project: ProjectId) -> impl Iterator<Item = RepositoryId> + Clone {
        let start: usize = self
            .repositories
            .partition_point(|repository| repository.project < project)
            .into();
        let end: usize = self
            .repositories
            .partition_point(|repository| repository.project <= project)
            .into();
        (start..end).map(RepositoryId::from)
    }
}

#[must_use]
pub fn is_identifier(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || IDENTIFIER_CHARACTERS.contains(character))
}
