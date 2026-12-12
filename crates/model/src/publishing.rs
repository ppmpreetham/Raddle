use std::{fmt, path::PathBuf};

use serde::Deserialize;
use typed_index_collections::TiVec;

use super::{
    ConfigurationId, Configurations, ProjectId, PublicationId, RepositoryId,
    config::{IDENTIFIER_CHARACTERS, JAVA_VARIANTS, MODULE_SEPARATOR},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Component {
    Java,
}

impl Component {
    pub fn variants(
        self,
        configurations: &Configurations,
        project: ProjectId,
    ) -> impl Iterator<Item = ConfigurationId> {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Coordinates<'a> {
    pub group: &'a str,
    pub artifact: &'a str,
    pub version: &'a str,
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

#[derive(Debug)]
pub(crate) struct Identity {
    group: String,
    artifact: String,
    version: String,
}

impl Identity {
    pub(crate) const fn new(group: String, artifact: String, version: String) -> Self {
        Self {
            group,
            artifact,
            version,
        }
    }

    #[must_use]
    pub fn coordinates(&self) -> Coordinates<'_> {
        Coordinates {
            group: &self.group,
            artifact: &self.artifact,
            version: &self.version,
        }
    }
}

#[derive(Debug)]
pub struct Publication {
    project: ProjectId,
    name: String,
    component: Option<Component>,
    identity: Identity,
}

impl Publication {
    pub(crate) fn new((project, name): (ProjectId, String), component: Option<Component>, identity: Identity) -> Self {
        Self {
            project,
            name,
            component,
            identity,
        }
    }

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
    pub fn coordinates(&self) -> Coordinates<'_> {
        self.identity.coordinates()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryRoot {
    Directory(PathBuf),
    MavenLocal,
}

#[derive(Debug)]
pub struct PublishingRepository {
    project: ProjectId,
    name: String,
    root: RepositoryRoot,
}

impl PublishingRepository {
    pub(crate) const fn new(project: ProjectId, name: String, root: RepositoryRoot) -> Self {
        Self { project, name, root }
    }

    #[must_use]
    pub const fn project(&self) -> ProjectId {
        self.project
    }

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
    declared: TiVec<PublicationId, Publication>,
    repositories: TiVec<RepositoryId, PublishingRepository>,
    implicit: TiVec<ProjectId, Identity>,
}

impl Publications {
    pub(crate) fn new(
        declared: TiVec<PublicationId, Publication>,
        repositories: TiVec<RepositoryId, PublishingRepository>,
        implicit: TiVec<ProjectId, Identity>,
    ) -> Self {
        debug_assert!(declared.iter().is_sorted_by_key(Publication::project));
        debug_assert!(repositories.iter().is_sorted_by_key(PublishingRepository::project));
        Self {
            declared,
            repositories,
            implicit,
        }
    }

    #[must_use]
    pub fn is_identifier(text: &str) -> bool {
        !text.is_empty()
            && text
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || IDENTIFIER_CHARACTERS.contains(character))
    }

    #[must_use]
    pub fn get(&self, id: PublicationId) -> &Publication {
        &self.declared[id]
    }

    #[must_use]
    pub fn repository(&self, id: RepositoryId) -> &PublishingRepository {
        &self.repositories[id]
    }

    #[must_use]
    pub fn implicit(&self, project: ProjectId) -> Coordinates<'_> {
        self.implicit[project].coordinates()
    }

    pub fn of(&self, project: ProjectId) -> impl Iterator<Item = PublicationId> {
        let (start, end): (usize, usize) = (
            self.declared
                .partition_point(|publication| publication.project < project)
                .into(),
            self.declared
                .partition_point(|publication| publication.project <= project)
                .into(),
        );
        (start..end).map(PublicationId::from)
    }

    pub(crate) fn repositories_of(&self, project: ProjectId) -> impl Iterator<Item = RepositoryId> {
        let (start, end): (usize, usize) = (
            self.repositories
                .partition_point(|repository| repository.project < project)
                .into(),
            self.repositories
                .partition_point(|repository| repository.project <= project)
                .into(),
        );
        (start..end).map(RepositoryId::from)
    }
}
