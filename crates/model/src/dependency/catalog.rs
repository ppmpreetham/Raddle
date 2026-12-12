use super::{
    Module, VersionConstraint,
    config::{CATALOG_SEPARATOR, CATALOG_SEPARATORS},
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CatalogVersion {
    Declared(VersionConstraint),
    Reference(usize),
}

#[derive(Debug)]
pub(crate) struct Library {
    pub(crate) module: Module,
    pub(crate) version: CatalogVersion,
}

#[derive(Debug)]
pub(crate) struct CatalogPlugin {
    pub(crate) id: String,
    pub(crate) versioned: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Catalog {
    pub(crate) versions: Vec<VersionConstraint>,
    pub(crate) libraries: Vec<(String, Library)>,
    pub(crate) bundles: Vec<(String, Vec<usize>)>,
    pub(crate) plugins: Vec<(String, CatalogPlugin)>,
}

impl Catalog {
    pub(crate) fn library(&self, id: usize) -> (&Module, &VersionConstraint) {
        let (_, Library { module, version }) = &self.libraries[id];
        let version = match version {
            CatalogVersion::Declared(version) => version,
            CatalogVersion::Reference(index) => &self.versions[*index],
        };
        (module, version)
    }

    pub(crate) fn bundle(&self, id: usize) -> &[usize] {
        &self.bundles[id].1
    }

    pub(crate) fn find_library(&self, alias: &str) -> Option<usize> {
        position(&self.libraries, alias)
    }

    pub(crate) fn find_bundle(&self, alias: &str) -> Option<usize> {
        position(&self.bundles, alias)
    }

    pub(crate) fn plugin(&self, alias: &str) -> Option<&CatalogPlugin> {
        position(&self.plugins, alias).map(|id| &self.plugins[id].1)
    }
}

fn position<T>(entries: &[(String, T)], alias: &str) -> Option<usize> {
    let alias = normalized(alias);
    entries.binary_search_by(|(known, _)| known.cmp(&alias)).ok()
}

pub(crate) fn normalized(alias: &str) -> String {
    alias.replace(CATALOG_SEPARATORS, CATALOG_SEPARATOR.encode_utf8(&mut [0; 4]))
}
