mod auth;
mod content;
mod listing;
mod local;
mod pattern;
mod remote;

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

pub use raddle_model::MetadataSource;
use raddle_model::{Build, ConfigurationId, IvyRepository, ProjectId, Repository};

use super::{
    config::{
        self, GROUP_SEPARATOR, KEY_STORE, METADATA_FILE, MODULE_EXTENSION, MODULE_SEPARATOR, PATH_SEPARATOR,
        POM_EXTENSION, SIGNATURE_EXTENSION,
    },
    descriptor::{self, Attribute, VariantFile},
    error::{self, Failure, Location},
    version,
};
use content::Filters;
use pattern::Tokens;
use remote::Remote;

#[derive(Debug, Clone, Copy)]
pub enum Root<'a> {
    Maven(&'a Path),
    Flat(&'a [PathBuf]),
    Remote(&'a str),
    Ivy(&'a IvyRepository),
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
        Root::Flat(_) | Root::Ivy(_) => None,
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

pub fn variant_file(root: Root<'_>, group: &str, name: &str, version: &str, file: &VariantFile<'_>) -> Vec<Location> {
    match (root, file.ivy) {
        (Root::Ivy(repository), Some(artifact)) => pattern::artifacts(
            repository,
            &Tokens {
                organisation: group,
                module: name,
                revision: Some(version),
                artifact: artifact.name,
                kind: artifact.kind,
                ext: artifact.ext,
                classifier: artifact.classifier,
            },
        ),
        (Root::Ivy(repository), None) => pattern::module_files(
            repository,
            &Tokens {
                organisation: group,
                module: name,
                revision: Some(version),
                artifact: name,
                ..Tokens::default()
            },
            file.url,
        ),
        _ => module_location(root, group, name, &[version, file.url])
            .into_iter()
            .collect(),
    }
}

pub fn ivy_descriptors(root: Root<'_>, group: &str, name: &str, version: &str) -> Option<Vec<Location>> {
    match root {
        Root::Ivy(repository) => Some(pattern::descriptors(repository, group, name, version)),
        Root::Maven(_) | Root::Flat(_) | Root::Remote(_) => None,
    }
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
        Root::Ivy(repository) => pattern::artifacts(
            repository,
            &Tokens {
                organisation: group,
                module: name,
                revision: Some(version),
                artifact: name,
                kind: extension,
                ext: extension,
                classifier,
            },
        ),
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
    filters: Filters<'b>,
    local: Option<Result<PathBuf, String>>,
    auth: Vec<Option<Result<auth::Header, String>>>,
    remote: Remote,
}

impl<'b> Repositories<'b> {
    pub fn new(
        build: &'b Build,
        project: ProjectId,
        declared: &'b [Repository],
        (configuration, consumer): (ConfigurationId, &[Attribute<'_>]),
    ) -> Self {
        let properties = build.properties();
        let strategies = build.strategies();
        let strategy = strategies.strategy(configuration);
        let name = build.configurations().get(configuration).name();
        Self {
            declared,
            filters: Filters::new(strategies.repository_content(project), (name, consumer)),
            local: declared
                .contains(&Repository::MavenLocal)
                .then(|| local::location(build)),
            auth: declared
                .iter()
                .map(|repository| match repository {
                    Repository::Remote(_, credentials) | Repository::Ivy(IvyRepository { credentials, .. }) => {
                        credentials
                            .as_ref()
                            .map(|credentials| auth::header(build, project, credentials))
                    }
                    Repository::Maven(_) | Repository::MavenLocal | Repository::FlatDir(_) => None,
                })
                .collect(),
            remote: Remote::new(
                properties.gradle_user_home(),
                properties.network(),
                (strategy.cache_dynamic_versions_for, strategy.cache_changing_modules_for),
            ),
        }
    }

    fn header(&self, repository: usize) -> Option<(&str, &str)> {
        match &self.auth[repository] {
            Some(Ok((name, value))) => Some((name.as_str(), value.as_str())),
            Some(Err(_)) | None => None,
        }
    }

    pub fn root(&self, index: usize) -> Result<Root<'_>, Failure> {
        match &self.declared[index] {
            Repository::Maven(root) => Ok(Root::Maven(root)),
            Repository::Remote(url, _) => match &self.auth[index] {
                Some(Err(message)) => Err(Failure::Local(message.to_owned())),
                Some(Ok(_)) | None => Ok(Root::Remote(url)),
            },
            Repository::FlatDir(dirs) => Ok(Root::Flat(dirs)),
            Repository::Ivy(ivy) => match &self.auth[index] {
                Some(Err(message)) => Err(Failure::Local(message.to_owned())),
                Some(Ok(_)) | None => Ok(Root::Ivy(ivy)),
            },
            Repository::MavenLocal => match &self.local {
                Some(Ok(root)) => Ok(Root::Maven(root)),
                Some(Err(message)) => Err(Failure::Local(message.to_owned())),
                None => Ok(Root::Flat(&[])),
            },
        }
    }

    pub fn roots_for(
        &self,
        module: (&str, &str),
        version: Option<&str>,
    ) -> impl Iterator<Item = (usize, Result<Root<'_>, Failure>)> {
        (0..self.declared.len())
            .filter(move |&index| self.filters.allows(index, module, version))
            .map(|index| (index, self.root(index)))
    }

    pub fn signature(
        &self,
        repository: usize,
        key: (&str, &str, &str),
        locate: impl FnOnce(Root<'_>) -> Vec<Location>,
    ) -> Option<PathBuf> {
        let root = self.root(repository).ok()?;
        locate(root).into_iter().find_map(|location| {
            let signed = match location {
                Location::Path(path) => {
                    let mut path = path.into_os_string();
                    path.push(SIGNATURE_EXTENSION);
                    Location::Path(path.into())
                }
                Location::Url(mut url) => {
                    url.push_str(SIGNATURE_EXTENSION);
                    Location::Url(url)
                }
            };
            self.fetch(repository, &signed, key).ok().flatten().map(Cow::into_owned)
        })
    }

    pub fn key(&self, url: &str, id: &str) -> Result<Option<PathBuf>, Failure> {
        self.remote.fetch(url, &[KEY_STORE, id], None)
    }

    pub fn sources(&self, index: usize) -> &[MetadataSource] {
        self.filters.sources(index)
    }

    pub fn fetch<'l>(
        &self,
        repository: usize,
        location: &'l Location,
        (group, name, version): (&str, &str, &str),
    ) -> Result<Option<Cow<'l, Path>>, Failure> {
        match location {
            Location::Path(path) => Ok(path.is_file().then_some(Cow::Borrowed(path.as_path()))),
            Location::Url(url) => Ok(self
                .remote
                .fetch(url, &[group, name, version], self.header(repository))?
                .map(Cow::Owned)),
        }
    }

    pub fn find(
        &self,
        repository: usize,
        key: (&str, &str, &str),
        locate: impl FnOnce(Root<'_>) -> Vec<Location>,
    ) -> Result<Result<(PathBuf, Location), Vec<Location>>, Failure> {
        let mut candidates = locate(self.root(repository)?);
        for index in 0..candidates.len() {
            let fetched = match self.fetch(repository, &candidates[index], key) {
                Ok(fetched) => fetched.map(Cow::into_owned),
                Err(Failure::Offline) => {
                    return Err(Failure::OfflineArtifact {
                        file: candidates[index].file_name().to_owned(),
                        notation: format!("{}{MODULE_SEPARATOR}{}{MODULE_SEPARATOR}{}", key.0, key.1, key.2),
                    });
                }
                Err(failure) => return Err(failure),
            };
            if let Some(path) = fetched {
                return Ok(Ok((path, candidates.swap_remove(index))));
            }
        }
        Ok(Err(candidates))
    }
}
