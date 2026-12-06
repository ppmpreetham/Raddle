use std::{
    fs,
    path::{Path, PathBuf},
};

use raddle_model::{Build, Repository};
use roxmltree::Document;

use super::{
    config::{GROUP_SEPARATOR, METADATA_FILE, MODULE_EXTENSION, PATH_SEPARATOR, POM_EXTENSION},
    error::Failure,
    local,
};

fn module_dir(root: &Path, group: &str, name: &str) -> PathBuf {
    root.join(group.replace(GROUP_SEPARATOR, PATH_SEPARATOR)).join(name)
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

pub fn pom(root: Root<'_>, group: &str, name: &str, version: &str) -> Option<PathBuf> {
    match root {
        Root::Maven(root) => Some(module_dir(root, group, name).join(version).join(file_name(
            name,
            Some(version),
            None,
            POM_EXTENSION,
        ))),
        Root::Flat(_) => None,
    }
}

pub fn module(root: Root<'_>, group: &str, name: &str, version: &str) -> Option<PathBuf> {
    match root {
        Root::Maven(root) => Some(module_dir(root, group, name).join(version).join(file_name(
            name,
            Some(version),
            None,
            MODULE_EXTENSION,
        ))),
        Root::Flat(_) => None,
    }
}

pub fn variant_file(root: Root<'_>, group: &str, name: &str, version: &str, url: &str) -> Option<PathBuf> {
    match root {
        Root::Maven(root) => Some(module_dir(root, group, name).join(version).join(url)),
        Root::Flat(_) => None,
    }
}

pub fn artifacts(
    root: Root<'_>,
    group: &str,
    name: &str,
    version: &str,
    classifier: Option<&str>,
    extension: &str,
) -> Vec<PathBuf> {
    match root {
        Root::Maven(root) => {
            vec![module_dir(root, group, name).join(version).join(file_name(
                name,
                Some(version),
                classifier,
                extension,
            ))]
        }
        Root::Flat(dirs) => dirs
            .iter()
            .flat_map(|dir| {
                [Some(version), None].map(|version| dir.join(file_name(name, version, classifier, extension)))
            })
            .collect(),
    }
}

pub fn versions(root: Root<'_>, group: &str, name: &str, versions: &mut Vec<String>) -> Option<PathBuf> {
    let Root::Maven(root) = root else {
        return None;
    };
    let dir = module_dir(root, group, name);
    let metadata = dir.join(METADATA_FILE);
    let Ok(text) = fs::read_to_string(&metadata) else {
        return Some(metadata);
    };
    if let Ok(document) = Document::parse(&text) {
        versions.extend(
            document
                .descendants()
                .filter(|node| {
                    node.has_tag_name("version") && node.parent().is_some_and(|parent| parent.has_tag_name("versions"))
                })
                .filter_map(|node| node.text())
                .map(|text| text.trim().to_owned()),
        );
    }
    Some(metadata)
}

#[derive(Debug, Clone, Copy)]
pub enum Root<'a> {
    Maven(&'a Path),
    Flat(&'a [PathBuf]),
}

pub struct Repositories<'b> {
    declared: &'b [Repository],
    local: Option<Result<PathBuf, String>>,
}

impl<'b> Repositories<'b> {
    pub fn new(build: &'b Build, declared: &'b [Repository]) -> Self {
        Self {
            declared,
            local: declared
                .contains(&Repository::MavenLocal)
                .then(|| local::location(build)),
        }
    }

    pub fn root(&self, index: usize) -> Result<Root<'_>, Failure> {
        match &self.declared[index] {
            Repository::Maven(root) => Ok(Root::Maven(root)),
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
}
