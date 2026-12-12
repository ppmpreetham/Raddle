use std::collections::BTreeMap;

use itertools::Itertools;
use serde::Deserialize;

use super::{
    Catalog, CatalogError, CatalogPlugin, CatalogVersion, Library, Module, RichVersion, VersionConstraint,
    config::MODULE_SEPARATOR, dependency::normalized,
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
    #[serde(default)]
    plugins: BTreeMap<String, PluginFile>,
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
    fn into_version(self, alias: &str) -> Result<VersionConstraint, CatalogError> {
        match self {
            Self::Plain(version) => plain(alias, version),
            Self::Rich(rich) => Ok(VersionConstraint::default().configured(&rich)),
        }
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
enum PluginFile {
    Notation(String),
    Table {
        id: Option<String>,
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
            plugins,
            _metadata,
        } = file;
        let mut versions = versions
            .into_iter()
            .map(|(name, version)| Ok((normalized(&name), version.into_version(&name)?)))
            .collect::<Result<Vec<_>, CatalogError>>()?;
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
        let mut plugins = plugins
            .into_iter()
            .map(|(alias, file)| Ok((normalized(&alias), plugin(&alias, file, (&names, &versions))?)))
            .collect::<Result<Vec<_>, CatalogError>>()?;
        plugins.sort_by(|(left, _), (right, _)| left.cmp(right));
        let mut catalog = Self {
            versions,
            libraries,
            bundles: Vec::new(),
            plugins,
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
            let version = CatalogVersion::Declared(plain(alias, version.to_owned())?);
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
        None => CatalogVersion::Declared(VersionConstraint::default()),
        Some(VersionFile::Plain(version)) => CatalogVersion::Declared(plain(alias, version)?),
        Some(VersionFile::Reference { reference }) => {
            let reference = normalized(&reference);
            names
                .binary_search(&reference)
                .map(CatalogVersion::Reference)
                .map_err(|_| CatalogError::Version(reference))?
        }
        Some(VersionFile::Rich(rich)) => CatalogVersion::Declared(VersionConstraint::default().configured(&rich)),
    };
    Ok(Library {
        module: Module::new(
            group.ok_or_else(|| missing("Group"))?,
            name.ok_or_else(|| missing("Name"))?,
        ),
        version,
    })
}

fn plugin(
    alias: &str,
    file: PluginFile,
    (names, versions): (&[String], &[VersionConstraint]),
) -> Result<CatalogPlugin, CatalogError> {
    let (id, version) = match file {
        PluginFile::Notation(notation) => {
            let Some([id, version]) = parts(&notation) else {
                return Err(CatalogError::PluginNotation {
                    alias: alias.to_owned(),
                    notation,
                });
            };
            let versioned = required(&plain(alias, version.to_owned())?);
            return Ok(CatalogPlugin {
                id: id.to_owned(),
                versioned,
            });
        }
        PluginFile::Table { id, version } => (id, version),
    };
    let versioned = match version {
        None => false,
        Some(VersionFile::Plain(version)) if version.is_empty() => false,
        Some(VersionFile::Plain(version)) => required(&plain(alias, version)?),
        Some(VersionFile::Reference { reference }) => {
            let reference = normalized(&reference);
            let index = names
                .binary_search(&reference)
                .map_err(|_| CatalogError::Version(reference))?;
            required(&versions[index])
        }
        Some(VersionFile::Rich(rich)) => required(&VersionConstraint::default().configured(&rich)),
    };
    let id = id.ok_or_else(|| CatalogError::PluginId {
        alias: alias.to_owned(),
    })?;
    Ok(CatalogPlugin { id, versioned })
}

fn required(constraint: &VersionConstraint) -> bool {
    let (required, _, strict, _) = constraint.parts();
    !required.is_empty() || !strict.is_empty()
}

fn parts<const N: usize>(text: &str) -> Option<[&str; N]> {
    text.split(MODULE_SEPARATOR)
        .collect_array()
        .filter(|parts: &[&str; N]| parts.iter().all(|part| !part.is_empty()))
}

fn plain(alias: &str, version: String) -> Result<VersionConstraint, CatalogError> {
    VersionConstraint::parse(&version).ok_or_else(|| CatalogError::Notation {
        alias: alias.to_owned(),
        notation: version,
    })
}
