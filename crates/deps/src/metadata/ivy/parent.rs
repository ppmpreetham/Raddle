use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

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

    fn is_parent(&self, text: &str) -> Result<bool, Failure> {
        let document = Document::parse(text).map_err(|_| Failure::Local(self.describe()))?;
        let root = document.root_element();
        let info = element(root, "info");
        let attribute = |name: &str| info.and_then(|info| info.attribute(name));
        let inherited = extends(root)
            .filter(|extends| extends.merge.info)
            .map(|extends| extends.organisation);
        let organisation = attribute("organisation").or(inherited);
        Ok(organisation == Some(self.organisation) && attribute("module") == Some(self.module))
    }

    fn local(&self, base: &Path) -> Result<Option<String>, Failure> {
        let Some(path) = base.parent().map(|parent| parent.join(self.location)) else {
            return Ok(None);
        };
        match fs::read_to_string(path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Failure::Local(self.describe())),
        }
    }

    fn fetched(
        &self,
        repositories: &Repositories<'_>,
        index: usize,
        location: &Location,
    ) -> Result<Option<(String, PathBuf)>, Failure> {
        let key = (self.organisation, self.module, self.revision);
        let Some(path) = repositories.fetch(index, location, key)? else {
            return Ok(None);
        };
        let text = fs::read_to_string(&path).map_err(|_| Failure::Local(self.describe()))?;
        Ok(Some((text, path.into_owned())))
    }

    pub fn load(&self, repositories: &Repositories<'_>, base: &Path) -> Result<(String, PathBuf, bool), Failure> {
        if let Some(text) = self.local(base)?
            && self.is_parent(&text)?
        {
            let path = base
                .parent()
                .map_or_else(PathBuf::new, |parent| parent.join(self.location));
            return Ok((text, path, false));
        }
        for (index, root) in repositories.roots() {
            let Some(candidates) = repository::ivy_descriptors(root?, self.organisation, self.module, self.revision)
            else {
                continue;
            };
            for candidate in candidates {
                if let Some((text, path)) = self.fetched(repositories, index, &candidate)? {
                    return Ok((text, path, true));
                }
            }
        }
        Err(Failure::Local(self.describe()))
    }
}
