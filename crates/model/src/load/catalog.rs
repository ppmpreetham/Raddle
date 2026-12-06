use std::collections::BTreeMap;

use itertools::Itertools;
use serde::Deserialize;

use super::{
    Catalog, CatalogError, CatalogVersion, Library, Module,
    config::{MODULE_SEPARATOR, STRICT_MARKER},
    dependency::normalized,
};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogFile {
    #[serde(default)]
    versions: BTreeMap<String, VersionValue>,
    #[serde(default)]
    libraries: BTreeMap<String, LibraryFile>,
    #[serde(default)]
    bundles: BTreeMap<String, Vec<String>>,
    #[serde(default, rename = "plugins")]
    _plugins: toml::Table,
    #[serde(default, rename = "metadata")]
    _metadata: toml::Table,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum VersionValue {
    Plain(String),
    Rich(RichVersion),
}

impl VersionValue {
    fn into_version(self) -> String {
        match self {
            Self::Plain(version) => required(version),
            Self::Rich(rich) => rich.into_version(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RichVersion {
    strictly: Option<String>,
    require: Option<String>,
    prefer: Option<String>,
    #[serde(rename = "reject")]
    _reject: Option<Vec<String>>,
    #[serde(rename = "rejectAll")]
    _reject_all: Option<bool>,
}

impl RichVersion {
    fn into_version(self) -> String {
        self.strictly.or(self.require).or(self.prefer).unwrap_or_default()
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum LibraryFile {
    Notation(String),
    Table {
        module: Option<String>,
        group: Option<String>,
        name: Option<String>,
        version: Option<VersionFile>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum VersionFile {
    Plain(String),
    Reference {
        #[serde(rename = "ref")]
        reference: String,
    },
    Rich(RichVersion),
}

impl TryFrom<CatalogFile> for Catalog {
    type Error = CatalogError;

    fn try_from(file: CatalogFile) -> Result<Self, CatalogError> {
        let CatalogFile {
            versions,
            libraries,
            bundles,
            _plugins,
            _metadata,
        } = file;
        let mut versions = versions
            .into_iter()
            .map(|(name, version)| (normalized(&name), version.into_version()))
            .collect::<Vec<_>>();
        versions.sort_by(|(left, _), (right, _)| left.cmp(right));
        let (names, versions): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
        let mut libraries = libraries
            .into_iter()
            .map(|(alias, file)| {
                let library = library(&alias, file, &names)?;
                Ok((normalized(&alias), library))
            })
            .collect::<Result<Vec<_>, CatalogError>>()?;
        libraries.sort_by(|(left, _), (right, _)| left.cmp(right));
        let mut catalog = Self {
            versions,
            libraries,
            bundles: Vec::new(),
        };
        catalog.bundles = bundles
            .into_iter()
            .map(|(bundle, members)| {
                let members = members
                    .into_iter()
                    .map(|library| {
                        catalog.find_library(&library).ok_or_else(|| CatalogError::Bundle {
                            bundle: normalized(&bundle),
                            library,
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok((normalized(&bundle), members))
            })
            .collect::<Result<Vec<_>, CatalogError>>()?;
        catalog.bundles.sort_by(|(left, _), (right, _)| left.cmp(right));
        Ok(catalog)
    }
}

fn library(alias: &str, file: LibraryFile, names: &[String]) -> Result<Library, CatalogError> {
    let (group, name, version) = match file {
        LibraryFile::Notation(notation) => {
            let Some([group, name, version]) = parts(&notation) else {
                return Err(CatalogError::Notation {
                    alias: alias.to_owned(),
                    notation,
                });
            };
            let version = CatalogVersion::Declared(required(version.to_owned()));
            return Ok(Library {
                module: Module::new(group.to_owned(), name.to_owned()),
                version,
            });
        }
        LibraryFile::Table {
            module,
            group,
            name,
            version,
        } => match module {
            Some(module) => match parts(&module) {
                Some([group, name]) => (Some(group.to_owned()), Some(name.to_owned()), version),
                _ => {
                    return Err(CatalogError::ModuleNotation {
                        alias: alias.to_owned(),
                        module,
                    });
                }
            },
            None => (group, name, version),
        },
    };
    let missing = |element| CatalogError::Alias {
        alias: alias.to_owned(),
        element,
    };
    let version = match version {
        None => CatalogVersion::Declared(String::new()),
        Some(VersionFile::Plain(version)) => CatalogVersion::Declared(required(version)),
        Some(VersionFile::Reference { reference }) => {
            let reference = normalized(&reference);
            names
                .binary_search(&reference)
                .map(CatalogVersion::Reference)
                .map_err(|_| CatalogError::Version(reference))?
        }
        Some(VersionFile::Rich(rich)) => CatalogVersion::Declared(rich.into_version()),
    };
    Ok(Library {
        module: Module::new(
            group.ok_or_else(|| missing("Group"))?,
            name.ok_or_else(|| missing("Name"))?,
        ),
        version,
    })
}

fn parts<const N: usize>(text: &str) -> Option<[&str; N]> {
    text.split(MODULE_SEPARATOR)
        .collect_array()
        .filter(|parts: &[&str; N]| parts.iter().all(|part| !part.is_empty()))
}

fn required(mut version: String) -> String {
    if let Some(end) = version.find(STRICT_MARKER) {
        version.truncate(end);
    }
    version
}
