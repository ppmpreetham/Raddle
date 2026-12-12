use std::{borrow::Cow, fs};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use roxmltree::Document;

use super::{
    Failure, Location, METADATA_FILE, Repositories, Root,
    config::{BUILD_NUMBER_TAG, JAR_SUFFIX, NULL_TEXT, REVISION_TOKEN, SNAPSHOT_SUFFIX, SNAPSHOT_TAG, TIMESTAMP_TAG},
    module_location, pattern,
};

pub fn directory(version: &str) -> Cow<'_, str> {
    unique(version).map_or(Cow::Borrowed(version), |base| {
        Cow::Owned(format!("{base}{SNAPSHOT_SUFFIX}"))
    })
}

fn unique(version: &str) -> Option<&str> {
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

impl Repositories<'_> {
    pub fn snapshot<'a>(
        &self,
        (repository, root): (usize, Root<'_>),
        (group, name, version): (&str, &str, &str),
        arena: &'a Bump,
    ) -> Result<Option<&'a str>, Failure> {
        let Some(base) = version.strip_suffix(SNAPSHOT_SUFFIX) else {
            return Ok(None);
        };
        let Some(location) = module_location(root, group, name, &[version, METADATA_FILE]) else {
            return Ok(None);
        };
        let text = match &location {
            Location::Path(path) => fs::read_to_string(path).ok(),
            Location::Url(url) => self.remote.text(url, self.header(repository))?,
        };
        let Some(text) = text else {
            return Ok(None);
        };
        let Ok(document) = Document::parse(&text) else {
            return Err(Failure::MavenMetadata { location });
        };
        let field = |tag: &str| {
            document
                .descendants()
                .find(|node| {
                    node.has_tag_name(tag) && node.parent().is_some_and(|parent| parent.has_tag_name(SNAPSHOT_TAG))
                })
                .and_then(|node| node.text())
                .map(str::trim)
        };
        Ok(field(TIMESTAMP_TAG).map(|stamp| {
            let build = field(BUILD_NUMBER_TAG).unwrap_or(NULL_TEXT);
            bumpalo::format!(in arena, "{}-{}-{}", base, stamp, build).into_bump_str()
        }))
    }

    pub fn versions<'a>(
        &self,
        repository: usize,
        root: Root<'_>,
        (group, name): (&str, &str),
        versions: &mut ArenaVec<'a, &'a str>,
    ) -> Result<Option<Location>, Failure> {
        if let Root::Flat(dirs) = root {
            let arena = versions.bump();
            dirs.iter()
                .flat_map(fs::read_dir)
                .flatten()
                .flatten()
                .for_each(|entry| {
                    let file = entry.file_name();
                    let listed = file
                        .to_str()
                        .and_then(|file| file.strip_prefix(name)?.strip_prefix('-')?.strip_suffix(JAR_SUFFIX))
                        .filter(|version| !version.is_empty());
                    if let Some(version) = listed {
                        versions.push(arena.alloc_str(version));
                    }
                });
            return Ok(dirs
                .first()
                .map(|dir| Location::Path(dir.join(format!("{name}-{REVISION_TOKEN}{JAR_SUFFIX}")))));
        }
        if let Root::Ivy(ivy) = root {
            return pattern::versions(ivy, (group, name), versions, |url| {
                self.remote.text(url, self.header(repository))
            });
        }
        let Some(location) = module_location(root, group, name, &[METADATA_FILE]) else {
            return Ok(None);
        };
        let text = match &location {
            Location::Path(path) => fs::read_to_string(path).ok(),
            Location::Url(url) => self.remote.text(url, self.header(repository))?,
        };
        if let Some(text) = text {
            let Ok(document) = Document::parse(&text) else {
                return Err(Failure::MavenMetadata { location });
            };
            let arena = versions.bump();
            let listed = document
                .descendants()
                .filter(|node| {
                    node.has_tag_name("version") && node.parent().is_some_and(|parent| parent.has_tag_name("versions"))
                })
                .filter_map(|node| node.text())
                .map(|text| &*arena.alloc_str(text.trim()));
            versions.extend(listed);
        }
        Ok(Some(location))
    }
}
