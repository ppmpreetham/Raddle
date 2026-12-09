use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

use bumpalo::Bump;
use roxmltree::{Document, Node};

use super::{
    Failure, Repositories,
    config::{IVY_EXTEND_ALL, IVY_LIST_SEPARATOR, IVY_PARENT_LOCATION},
    read::element,
    read_in, repository,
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

    fn is_parent(&self, document: &Document<'_>) -> bool {
        let root = document.root_element();
        let info = element(root, "info");
        let attribute = |name: &str| info.and_then(|info| info.attribute(name));
        let inherited = extends(root)
            .filter(|extends| extends.merge.info)
            .map(|extends| extends.organisation);
        let organisation = attribute("organisation").or(inherited);
        organisation == Some(self.organisation) && attribute("module") == Some(self.module)
    }

    fn parsed<'a>(&self, arena: &'a Bump, path: &Path) -> Result<Option<Document<'a>>, Failure> {
        let text = match read_in(arena, path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Failure::Local(self.describe())),
        };
        Document::parse(text)
            .map(Some)
            .map_err(|_| Failure::Local(self.describe()))
    }

    pub fn load<'a>(
        &self,
        arena: &'a Bump,
        repositories: &Repositories<'_>,
        base: &Path,
    ) -> Result<(Document<'a>, PathBuf, bool), Failure> {
        let local = base.parent().map(|parent| parent.join(self.location));
        if let Some(path) = local
            && let Some(document) = self.parsed(arena, &path)?
            && self.is_parent(&document)
        {
            return Ok((document, path, false));
        }
        let key = (self.organisation, self.module, self.revision);
        for (index, root) in repositories.roots_for((self.organisation, self.module), Some(self.revision)) {
            let Some(candidates) = repository::ivy_descriptors(
                root.map_err(|_| Failure::Local(self.describe()))?,
                self.organisation,
                self.module,
                self.revision,
            ) else {
                continue;
            };
            for candidate in candidates {
                let Some(path) = repositories
                    .fetch(index, &candidate, key)
                    .map_err(|_| Failure::Local(self.describe()))?
                else {
                    continue;
                };
                let document = self
                    .parsed(arena, &path)?
                    .ok_or_else(|| Failure::Local(self.describe()))?;
                return Ok((document, path.into_owned(), true));
            }
        }
        Err(Failure::Local(self.describe()))
    }
}
