use std::fs;

use roxmltree::Document;

use super::{Failure, Location, METADATA_FILE, Repositories, Root, module_location, pattern};

impl Repositories<'_> {
    pub fn versions(
        &self,
        repository: usize,
        root: Root<'_>,
        (group, name): (&str, &str),
        versions: &mut Vec<String>,
    ) -> Result<Option<Location>, Failure> {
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
