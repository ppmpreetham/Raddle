use std::{
    fs,
    path::{Path, PathBuf},
};

use raddle_model::Repository;
use roxmltree::Document;

use super::config::{GROUP_SEPARATOR, METADATA_FILE, PATH_SEPARATOR, POM_EXTENSION};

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

pub fn pom(repository: &Repository, group: &str, name: &str, version: &str) -> Option<PathBuf> {
    match repository {
        Repository::Maven(root) => Some(module_dir(root, group, name).join(version).join(file_name(
            name,
            Some(version),
            None,
            POM_EXTENSION,
        ))),
        Repository::FlatDir(_) => None,
    }
}

pub fn artifacts(
    repository: &Repository,
    group: &str,
    name: &str,
    version: &str,
    classifier: Option<&str>,
    extension: &str,
) -> Vec<PathBuf> {
    match repository {
        Repository::Maven(root) => {
            vec![module_dir(root, group, name).join(version).join(file_name(
                name,
                Some(version),
                classifier,
                extension,
            ))]
        }
        Repository::FlatDir(dirs) => dirs
            .iter()
            .flat_map(|dir| {
                [Some(version), None].map(|version| dir.join(file_name(name, version, classifier, extension)))
            })
            .collect(),
    }
}

pub fn versions(repository: &Repository, group: &str, name: &str, versions: &mut Vec<String>) -> Option<PathBuf> {
    let Repository::Maven(root) = repository else {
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
