use std::fs;

use bumpalo::collections::Vec as ArenaVec;
use roxmltree::Document;

use super::{
    Failure, Location, METADATA_FILE, Repositories, Root,
    config::{JAR_SUFFIX, REVISION_TOKEN},
    module_location, pattern,
};

impl Repositories<'_> {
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
