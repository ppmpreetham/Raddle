mod auth;
mod local;
mod remote;

use std::{
    borrow::Cow,
    fs,
    path::{Path, PathBuf},
};

use raddle_model::{Build, ProjectId, Repository};
use roxmltree::Document;

use super::{
    config::{self, GROUP_SEPARATOR, METADATA_FILE, MODULE_EXTENSION, MODULE_SEPARATOR, PATH_SEPARATOR, POM_EXTENSION},
    descriptor::Location,
    error::{self, Failure},
};
use remote::Remote;

#[derive(Debug, Clone, Copy)]
pub enum Root<'a> {
    Maven(&'a Path),
    Flat(&'a [PathBuf]),
    Remote(&'a str),
}

fn file_name(artifact: &str, version: Option<&str>, classifier: Option<&str>, extension: &str) -> String {
    let mut name = artifact.to_owned();
    [version, classifier].into_iter().flatten().for_each(|part| {
        name.push('-');
        name.push_str(part);
    });
    name.push('.');
    name.push_str(extension);
    name
}

fn module_location(root: Root<'_>, group: &str, name: &str, file: &[&str]) -> Option<Location> {
    let group = group.replace(GROUP_SEPARATOR, PATH_SEPARATOR);
    match root {
        Root::Maven(root) => Some(Location::Path(
            file.iter()
                .fold(root.join(group).join(name), |path, part| path.join(part)),
        )),
        Root::Remote(url) => {
            let base = url.trim_end_matches(PATH_SEPARATOR);
            Some(Location::Url(file.iter().fold(
                format!("{base}{PATH_SEPARATOR}{group}{PATH_SEPARATOR}{name}"),
                |url, part| format!("{url}{PATH_SEPARATOR}{part}"),
            )))
        }
        Root::Flat(_) => None,
    }
}

pub fn pom(root: Root<'_>, group: &str, name: &str, version: &str) -> Option<Location> {
    let file = file_name(name, Some(version), None, POM_EXTENSION);
    module_location(root, group, name, &[version, &file])
}

pub fn module(root: Root<'_>, group: &str, name: &str, version: &str) -> Option<Location> {
    let file = file_name(name, Some(version), None, MODULE_EXTENSION);
    module_location(root, group, name, &[version, &file])
}

pub fn variant_file(root: Root<'_>, group: &str, name: &str, version: &str, url: &str) -> Option<Location> {
    module_location(root, group, name, &[version, url])
}

pub fn artifacts(
    root: Root<'_>,
    group: &str,
    name: &str,
    version: &str,
    classifier: Option<&str>,
    extension: &str,
) -> Vec<Location> {
    match root {
        Root::Flat(dirs) => dirs
            .iter()
            .flat_map(|dir| {
                [Some(version), None]
                    .map(|version| Location::Path(dir.join(file_name(name, version, classifier, extension))))
            })
            .collect(),
        Root::Maven(_) | Root::Remote(_) => {
            let file = file_name(name, Some(version), classifier, extension);
            module_location(root, group, name, &[version, &file])
                .into_iter()
                .collect()
        }
    }
}

pub struct Repositories<'b> {
    declared: &'b [Repository],
    local: Option<Result<PathBuf, String>>,
    auth: Vec<Option<Result<auth::Header, String>>>,
    remote: Remote,
}

impl<'b> Repositories<'b> {
    pub fn new(build: &'b Build, project: ProjectId, declared: &'b [Repository]) -> Self {
        let properties = build.properties();
        Self {
            declared,
            local: declared
                .contains(&Repository::MavenLocal)
                .then(|| local::location(build)),
            auth: declared
                .iter()
                .map(|repository| match repository {
                    Repository::Remote(_, Some(credentials)) => Some(auth::header(build, project, credentials)),
                    Repository::Remote(_, None)
                    | Repository::Maven(_)
                    | Repository::MavenLocal
                    | Repository::FlatDir(_) => None,
                })
                .collect(),
            remote: Remote::new(properties.gradle_user_home(), properties.is_offline()),
        }
    }

    fn header(&self, url: &str) -> Option<(&str, &str)> {
        self.declared
            .iter()
            .zip(&self.auth)
            .find_map(|(repository, auth)| match (repository, auth) {
                (Repository::Remote(base, _), Some(Ok((name, value))))
                    if url.starts_with(base.trim_end_matches(PATH_SEPARATOR)) =>
                {
                    Some((name.as_str(), value.as_str()))
                }
                _ => None,
            })
    }

    pub fn root(&self, index: usize) -> Result<Root<'_>, Failure> {
        match &self.declared[index] {
            Repository::Maven(root) => Ok(Root::Maven(root)),
            Repository::Remote(url, _) => match &self.auth[index] {
                Some(Err(message)) => Err(Failure::Local(message.to_owned())),
                Some(Ok(_)) | None => Ok(Root::Remote(url)),
            },
            Repository::FlatDir(dirs) => Ok(Root::Flat(dirs)),
            Repository::MavenLocal => match &self.local {
                Some(Ok(root)) => Ok(Root::Maven(root)),
                Some(Err(message)) => Err(Failure::Local(message.to_owned())),
                None => Ok(Root::Flat(&[])),
            },
        }
    }

    pub fn roots(&self) -> impl Iterator<Item = (usize, Result<Root<'_>, Failure>)> {
        (0..self.declared.len()).map(|index| (index, self.root(index)))
    }

    pub fn fetch<'l>(
        &self,
        location: &'l Location,
        (group, name, version): (&str, &str, &str),
    ) -> Result<Option<Cow<'l, Path>>, Failure> {
        match location {
            Location::Path(path) => Ok(path.is_file().then_some(Cow::Borrowed(path.as_path()))),
            Location::Url(url) => Ok(self
                .remote
                .fetch(url, &[group, name, version], self.header(url))?
                .map(Cow::Owned)),
        }
    }

    pub fn find(
        &self,
        repository: usize,
        key: (&str, &str, &str),
        locate: impl FnOnce(Root<'_>) -> Vec<Location>,
    ) -> Result<Result<PathBuf, Vec<Location>>, Failure> {
        let candidates = locate(self.root(repository)?);
        let found = candidates.iter().try_fold(None, |found, candidate| match found {
            Some(path) => Ok::<_, Failure>(Some(path)),
            None => match self.fetch(candidate, key) {
                Ok(path) => Ok(path.map(Cow::into_owned)),
                Err(Failure::Offline) => Err(Failure::OfflineArtifact {
                    file: candidate.file_name().to_owned(),
                    notation: format!("{}{MODULE_SEPARATOR}{}{MODULE_SEPARATOR}{}", key.0, key.1, key.2),
                }),
                Err(failure) => Err(failure),
            },
        })?;
        Ok(found.ok_or(candidates))
    }

    pub fn versions(
        &self,
        root: Root<'_>,
        (group, name): (&str, &str),
        versions: &mut Vec<String>,
    ) -> Result<Option<Location>, Failure> {
        let Some(location) = module_location(root, group, name, &[METADATA_FILE]) else {
            return Ok(None);
        };
        let text = match &location {
            Location::Path(path) => fs::read_to_string(path).ok(),
            Location::Url(url) => self.remote.text(url, self.header(url))?,
        };
        if let Some(text) = text {
            let Ok(document) = Document::parse(&text) else {
                return Err(Failure::MavenMetadata { location });
            };
            versions.extend(
                document
                    .descendants()
                    .filter(|node| {
                        node.has_tag_name("version")
                            && node.parent().is_some_and(|parent| parent.has_tag_name("versions"))
                    })
                    .filter_map(|node| node.text())
                    .map(|text| text.trim().to_owned()),
            );
        }
        Ok(Some(location))
    }
}
