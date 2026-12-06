use std::{collections::BTreeMap, fmt, path::Path as FsPath};

use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor, value::MapAccessDeserializer},
};
use thiserror::Error;
use toml::Spanned;

use super::{
    Exclude, ModuleDependency, NotationError, Repository, RichVersion,
    name::{Configuration as ConfigurationNoun, Name},
};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ConfigurationFile {
    pub description: Option<String>,
    #[serde(default)]
    pub extends_from: Vec<Spanned<String>>,
    pub transitive: Option<bool>,
    pub can_be_resolved: Option<bool>,
    #[serde(default)]
    pub artifacts: Vec<Spanned<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub enum RepositoryFile {
    Maven(String),
    MavenLocal,
    FlatDir(Vec<String>),
}

impl RepositoryFile {
    pub fn located(self, dir: &FsPath) -> Repository {
        match self {
            Self::Maven(url) => Repository::Maven(dir.join(url)),
            Self::MavenLocal => Repository::MavenLocal,
            Self::FlatDir(dirs) => Repository::FlatDir(dirs.into_iter().map(|path| dir.join(path)).collect()),
        }
    }
}

#[derive(Debug, Default)]
pub struct DependencyFile {
    pub repositories: Vec<RepositoryFile>,
    pub configurations: BTreeMap<Name<ConfigurationNoun>, ConfigurationFile>,
    pub dependencies: BTreeMap<Spanned<String>, Vec<DependencyNotation>>,
    pub constraints: BTreeMap<Spanned<String>, Vec<DependencyNotation>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogEntry {
    Library,
    Bundle,
}

#[derive(Debug)]
pub enum DependencyNotation {
    Module(ModuleDependency),
    Catalog {
        entry: CatalogEntry,
        alias: Spanned<String>,
        transitive: Option<bool>,
        excludes: Vec<Exclude>,
    },
    Project {
        project: Spanned<String>,
        configuration: Option<Spanned<String>>,
    },
    Files(Vec<String>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DependencyTable {
    module: Option<Spanned<String>>,
    library: Option<Spanned<String>>,
    bundle: Option<Spanned<String>>,
    project: Option<Spanned<String>>,
    configuration: Option<Spanned<String>>,
    files: Option<Vec<String>>,
    transitive: Option<bool>,
    #[serde(default)]
    exclude: Vec<Exclude>,
    version: Option<RichVersion>,
}

#[derive(Debug, Error)]
pub enum NotationProblem {
    #[error("A dependency declares exactly one of 'module', 'library', 'bundle', 'project' or 'files'.")]
    Kind,
    #[error("Only a 'project' dependency selects a 'configuration'.")]
    Configuration,
    #[error("'transitive' and 'exclude' apply to 'module', 'library' and 'bundle' dependencies.")]
    Options,
    #[error("Only a 'module' dependency declares a rich 'version'.")]
    Version,
    #[error(transparent)]
    Module(#[from] NotationError),
}

impl TryFrom<DependencyTable> for DependencyNotation {
    type Error = NotationProblem;

    fn try_from(table: DependencyTable) -> Result<Self, NotationProblem> {
        let DependencyTable {
            module,
            library,
            bundle,
            project,
            configuration,
            files,
            transitive,
            exclude,
            version,
        } = table;
        if version.is_some() && module.is_none() {
            return Err(NotationProblem::Version);
        }
        let configurable = transitive.is_none() && exclude.is_empty();
        let catalog = match (library, bundle) {
            (None, None) => None,
            (Some(alias), None) => Some((CatalogEntry::Library, alias)),
            (None, Some(alias)) => Some((CatalogEntry::Bundle, alias)),
            (Some(_), Some(_)) => return Err(NotationProblem::Kind),
        };
        let notation = match (module, catalog, project, files) {
            (Some(module), None, None, None) => Self::Module(
                module
                    .into_inner()
                    .parse::<ModuleDependency>()?
                    .configured(transitive, exclude, version),
            ),
            (None, Some((entry, alias)), None, None) => Self::Catalog {
                entry,
                alias,
                transitive,
                excludes: exclude,
            },
            (None, None, Some(project), None) if configurable => {
                return Ok(Self::Project { project, configuration });
            }
            (None, None, None, Some(files)) if configurable => Self::Files(files),
            (None, None, Some(_), None) | (None, None, None, Some(_)) => {
                return Err(NotationProblem::Options);
            }
            _ => return Err(NotationProblem::Kind),
        };
        configuration.map_or(Ok(notation), |_| Err(NotationProblem::Configuration))
    }
}

struct NotationVisitor;

impl<'de> Visitor<'de> for NotationVisitor {
    type Value = DependencyNotation;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a module notation or a dependency table")
    }

    fn visit_str<E: de::Error>(self, notation: &str) -> Result<Self::Value, E> {
        notation.parse().map(DependencyNotation::Module).map_err(E::custom)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        DependencyTable::deserialize(MapAccessDeserializer::new(map))?
            .try_into()
            .map_err(de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for DependencyNotation {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NotationVisitor)
    }
}
