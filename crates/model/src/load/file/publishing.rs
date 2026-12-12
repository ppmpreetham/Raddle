use std::collections::BTreeMap;

use serde::Deserialize;
use typed_index_collections::{TiSlice, TiVec};

use super::{
    Component, Convention, LoadError, LoadErrorKind, Plugin, ProjectId, Projects, Publication, Publications,
    PublishingRepository, Repository, RepositoryRoot, config::JAVA_COMPONENT, dependencies::RepositoryFile,
};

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

pub fn publications(
    projects: &Projects,
    files: TiVec<ProjectId, Option<PublishingFile>>,
    plugins: &TiSlice<ProjectId, Vec<Plugin>>,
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
        names
            .into_iter()
            .zip(located)
            .try_for_each(|(name, repository)| {
                if !Publications::is_identifier(&name) {
                    return Err(LoadErrorKind::RepositoryName(name));
                }
                let root = match repository {
                    Repository::Maven(dir) => RepositoryRoot::Directory(dir),
                    Repository::MavenLocal => RepositoryRoot::MavenLocal,
                    Repository::Remote(..) => return Err(LoadErrorKind::RemoteRepository(name)),
                    Repository::Ivy(_) | Repository::FlatDir(_) => return Ok(()),
                };
                repositories.push(PublishingRepository::new(project, name, root));
                Ok(())
            })?;
        declared.into_iter().try_for_each(|(name, file)| {
            if !Publications::is_identifier(&name) {
                return Err(LoadErrorKind::PublicationName(name));
            }
            let PublicationFile {
                from,
                group_id,
                artifact_id,
                version,
            } = file;
            publications.push(Publication::new((project, name), from, (group_id, artifact_id, version)));
            Ok(())
        })?;
        Ok(())
    })?;
    Ok(Publications::new(publications, repositories))
}
