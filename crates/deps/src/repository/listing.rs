use std::fs;

use bumpalo::{Bump, collections::Vec as ArenaVec};
use roxmltree::Document;

use super::{
    Broken, Failure, Location, METADATA_FILE, Repositories, Root,
    config::{
        BUILD_NUMBER_TAG, JAR_SUFFIX, NULL_TEXT, REVISION_TOKEN, SNAPSHOT_SUFFIX, SNAPSHOT_TAG, TIMESTAMP_TAG,
        VERSIONING_TAG,
    },
    locator::unique,
    module_location, pattern,
};

impl Repositories<'_> {
    pub fn snapshot<'a>(
        &self,
        (repository, root): (usize, Root<'_>),
        (group, name, version): (&str, &str, &str),
        (arena, attempted): (&'a Bump, &mut Vec<Location>),
    ) -> Result<Option<&'a str>, Failure> {
        if unique(version).is_some() && !matches!(root, Root::Flat(_) | Root::Ivy(_)) {
            return Ok(Some(arena.alloc_str(version)));
        }
        let Some(base) = version.strip_suffix(SNAPSHOT_SUFFIX) else {
            return Ok(None);
        };
        let Some(location) = module_location(root, group, name, &[version, METADATA_FILE]) else {
            return Ok(None);
        };
        let text = match &location {
            Location::Path(path) => fs::read_to_string(path).ok(),
            Location::Url(url) => self.remote.text(url, self.header(repository), true)?,
        };
        let Some(text) = text else {
            attempted.push(location);
            return Ok(None);
        };
        let Ok(document) = Document::parse(&text) else {
            return Err(Failure::Broken(Broken::MavenMetadata { location }));
        };
        attempted.push(location);
        let field = |tag: &str| {
            document
                .root_element()
                .children()
                .filter(|node| node.has_tag_name(VERSIONING_TAG))
                .flat_map(|node| node.children().filter(|node| node.has_tag_name(SNAPSHOT_TAG)))
                .flat_map(|node| node.children().filter(move |node| node.has_tag_name(tag)))
                .filter_map(|node| node.text())
                .next_back()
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
                self.remote.text(url, self.header(repository), false)
            });
        }
        let Some(location) = module_location(root, group, name, &[METADATA_FILE]) else {
            return Ok(None);
        };
        let text = match &location {
            Location::Path(path) => fs::read_to_string(path).ok(),
            Location::Url(url) => self.remote.text(url, self.header(repository), false)?,
        };
        if let Some(text) = text {
            let Ok(document) = Document::parse(&text) else {
                return Err(Failure::Broken(Broken::MavenMetadata { location }));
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
