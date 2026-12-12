use std::collections::BTreeMap;

use serde::Deserialize;
use typed_index_collections::{TiSlice, TiVec};

use super::{
    Component, Convention, Identity, LoadError, LoadErrorKind, Plugin, ProjectId, Projects, Properties, Publication,
    Publications, PublishingRepository, Repository, RepositoryFile, RepositoryRoot, Scope,
    config::{DEFAULT_VERSION, GROUP, JAVA_COMPONENT, VERSION},
    implicit_group,
};

pub type Publishing<'a> = (
    &'a TiSlice<ProjectId, Vec<Plugin>>,
    TiVec<ProjectId, Option<PublishingFile>>,
    &'a Properties,
);

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishingFile {
    #[serde(default)]
    publications: BTreeMap<String, PublicationFile>,
    #[serde(default)]
    repositories: Vec<RepositoryFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct PublicationFile {
    from: Option<Component>,
    group_id: Option<String>,
    artifact_id: Option<String>,
    version: Option<String>,
}

fn identity(
    (projects, properties): (&Projects, &Properties),
    project: ProjectId,
    (group, artifact, version): (Option<String>, Option<String>, Option<String>),
) -> Identity {
    let property = |name| properties.get(Scope::Project(project), name);
    let group = group.unwrap_or_else(|| {
        property(GROUP).map_or_else(
            || implicit_group(projects.path(project), projects.name(Projects::ROOT)).to_string(),
            str::to_owned,
        )
    });
    Identity::new(
        group,
        artifact.unwrap_or_else(|| projects.name(project).to_owned()),
        version.unwrap_or_else(|| property(VERSION).unwrap_or(DEFAULT_VERSION).to_owned()),
    )
}

pub fn publications(
    projects: &Projects,
    (plugins, files, properties): Publishing<'_>,
) -> Result<Publications, LoadError> {
    let (mut publications, mut repositories) = (TiVec::new(), TiVec::new());
    files.into_iter_enumerated().try_for_each(|(project, file)| {
        let Some(PublishingFile {
            publications: declared,
            repositories: targets,
        }) = file
        else {
            return Ok(());
        };
        let applies = |convention| plugins[project].iter().any(|plugin| plugin.applies(convention));
        if !declared.is_empty() && !applies(Convention::MavenPublications) {
            return Err(LoadError::from(LoadErrorKind::PublicationType));
        }
        if declared.values().any(|publication| publication.from.is_some()) && !applies(Convention::JavaComponent) {
            return Err(LoadErrorKind::UnknownComponent(JAVA_COMPONENT).into());
        }
        let mut names = Vec::new();
        let located: Vec<Repository> = targets
            .iter()
            .map(|target| target.located(projects.dir(project), &mut names).0)
            .collect();
        names.into_iter().zip(located).try_for_each(|(name, repository)| {
            if !Publications::is_identifier(&name) {
                return Err(LoadError::from(LoadErrorKind::RepositoryName(name)));
            }
            let root = match repository {
                Repository::Maven(dir) => RepositoryRoot::Directory(dir),
                Repository::MavenLocal => RepositoryRoot::MavenLocal,
                Repository::Remote(..) => return Err(LoadErrorKind::RemoteRepository(name).into()),
                Repository::Ivy(_) | Repository::FlatDir(_) => return Ok(()),
            };
            repositories.push(PublishingRepository::new(project, name, root));
            Ok(())
        })?;
        declared.into_iter().try_for_each(|(name, file)| {
            if !Publications::is_identifier(&name) {
                return Err(LoadError::from(LoadErrorKind::PublicationName(name)));
            }
            let PublicationFile {
                from,
                group_id,
                artifact_id,
                version,
            } = file;
            let identity = identity((projects, properties), project, (group_id, artifact_id, version));
            publications.push(Publication::new((project, name), from, identity));
            Ok(())
        })
    })?;
    let implicit = projects
        .ids()
        .map(|project| identity((projects, properties), project, (None, None, None)))
        .collect();
    Ok(Publications::new(publications, repositories, implicit))
}
