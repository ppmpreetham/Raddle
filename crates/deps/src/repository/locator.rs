use std::borrow::Cow;

use super::{
    GROUP_SEPARATOR, Location, MODULE_EXTENSION, PATH_SEPARATOR, POM_EXTENSION, Root, Tokens, VariantFile,
    config::SNAPSHOT_SUFFIX, pattern,
};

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

pub(super) fn module_location(root: Root<'_>, group: &str, name: &str, file: &[&str]) -> Option<Location> {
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
    module_location(root, group, name, &[&directory(version), &file])
}

pub fn module(root: Root<'_>, group: &str, name: &str, version: &str) -> Vec<Location> {
    if let Root::Ivy(repository) = root {
        return pattern::artifacts(
            repository,
            &Tokens {
                organisation: group,
                module: name,
                revision: Some(version),
                artifact: name,
                kind: MODULE_EXTENSION,
                ext: MODULE_EXTENSION,
                classifier: None,
            },
        );
    }
    let file = file_name(name, Some(version), None, MODULE_EXTENSION);
    module_location(root, group, name, &[&directory(version), &file])
        .into_iter()
        .collect()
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
        _ => module_location(root, group, name, &[&directory(version), file.url])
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
            module_location(root, group, name, &[&directory(version), &file])
                .into_iter()
                .collect()
        }
    }
}

pub fn directory(version: &str) -> Cow<'_, str> {
    unique(version).map_or(Cow::Borrowed(version), |base| {
        Cow::Owned(format!("{base}{SNAPSHOT_SUFFIX}"))
    })
}

pub(super) fn unique(version: &str) -> Option<&str> {
    let digits = |text: &str, count: Option<usize>| {
        !text.is_empty()
            && count.is_none_or(|count| text.len() == count)
            && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let (rest, build) = version.rsplit_once('-')?;
    let (base, stamp) = rest.rsplit_once('-')?;
    let (date, time) = stamp.split_once('.')?;
    (!base.is_empty() && digits(date, Some(8)) && digits(time, Some(6)) && digits(build, None)).then_some(base)
}
