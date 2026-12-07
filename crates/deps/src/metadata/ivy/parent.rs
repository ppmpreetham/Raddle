use std::fs;

use roxmltree::{Document, Node};

use super::{
    Failure, Location, Repositories,
    config::{IVY_EXTEND_ALL, IVY_LIST_SEPARATOR, IVY_PARENT_LOCATION},
    read::element,
    repository,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct Merge {
    pub info: bool,
    pub configurations: bool,
    pub dependencies: bool,
}

pub struct Extends<'d> {
    pub organisation: &'d str,
    pub module: &'d str,
    pub revision: &'d str,
    pub location: &'d str,
    pub merge: Merge,
}

pub fn extends<'d>(root: Node<'d, '_>) -> Option<Extends<'d>> {
    let extends = element(element(root, "info")?, "extends")?;
    let attribute = |name: &str| extends.attribute(name).unwrap_or_default();
    let types = extends.attribute("extendType").unwrap_or(IVY_EXTEND_ALL);
    let has = |kind: &str| {
        types
            .split(IVY_LIST_SEPARATOR)
            .map(str::trim)
            .any(|known| known.eq_ignore_ascii_case(kind) || known.eq_ignore_ascii_case(IVY_EXTEND_ALL))
    };
    Some(Extends {
        organisation: attribute("organisation"),
        module: attribute("module"),
        revision: attribute("revision"),
        location: extends.attribute("location").unwrap_or(IVY_PARENT_LOCATION),
        merge: Merge {
            info: has("info"),
            configurations: has("configurations"),
            dependencies: has("dependencies"),
        },
    })
}

impl Extends<'_> {
    fn describe(&self) -> String {
        format!(
            "Unable to parse included ivy file for {}#{};{}",
            self.organisation, self.module, self.revision
        )
    }

    fn is_parent(&self, text: &str) -> bool {
        let Ok(document) = Document::parse(text) else {
            return false;
        };
        let info = element(document.root_element(), "info");
        let attribute = |name: &str| info.and_then(|info| info.attribute(name));
        attribute("organisation").unwrap_or(self.organisation) == self.organisation
            && attribute("module") == Some(self.module)
    }

    fn relative(&self, base: &Location) -> Option<Location> {
        match base {
            Location::Path(path) => Some(Location::Path(path.parent()?.join(self.location))),
            Location::Url(url) => url::Url::parse(url)
                .and_then(|url| url.join(self.location))
                .ok()
                .map(|url| Location::Url(url.into())),
        }
    }

    fn read(
        &self,
        repositories: &Repositories<'_>,
        index: usize,
        location: &Location,
    ) -> Result<Option<String>, Failure> {
        let key = (self.organisation, self.module, self.revision);
        let Some(path) = repositories.fetch(index, location, key)? else {
            return Ok(None);
        };
        Ok(fs::read_to_string(path).ok())
    }

    pub fn load(
        &self,
        repositories: &Repositories<'_>,
        (index, base): (usize, &Location),
    ) -> Result<(String, usize, Location), Failure> {
        if let Some(location) = self.relative(base)
            && let Some(text) = self.read(repositories, index, &location)?
            && self.is_parent(&text)
        {
            return Ok((text, index, location));
        }
        for (index, root) in repositories.roots() {
            let Some(candidates) = repository::ivy_descriptors(root?, self.organisation, self.module, self.revision)
            else {
                continue;
            };
            for candidate in candidates {
                if let Some(text) = self.read(repositories, index, &candidate)? {
                    return Ok((text, index, candidate));
                }
            }
        }
        Err(Failure::Local(self.describe()))
    }
}
