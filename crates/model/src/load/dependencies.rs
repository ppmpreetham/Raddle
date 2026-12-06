use std::{collections::BTreeMap, fmt, path::Path as FsPath};

use indexmap::IndexMap;
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor, value::MapAccessDeserializer},
};
use thiserror::Error;
use toml::Spanned;

use super::{
    AttributeValue, Credentials, Exclude, ModuleDependency, NotationError, Repository, RichVersion,
    config::{
        DEFAULT_REPOSITORY_NAME, FLAT_DIR_NAME, GOOGLE_NAME, GOOGLE_URL, MAVEN_CENTRAL_NAME, MAVEN_CENTRAL_URL,
        MAVEN_LOCAL_NAME, REMOTE_SCHEMES,
    },
    name::{Configuration as ConfigurationNoun, Name},
    resolution::{FailOn, LockMode},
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
    pub resolution_strategy: Option<StrategyFile>,
    #[serde(default)]
    pub attributes: IndexMap<String, AttributeValue>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub enum RepositoryFile {
    Maven(MavenFile),
    MavenLocal,
    MavenCentral,
    Google,
    FlatDir(Vec<String>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum MavenFile {
    Url(String),
    Table(MavenTable),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MavenTable {
    url: String,
    name: Option<String>,
    credentials: Option<CredentialsFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CredentialsKind {
    Password,
    Header,
}

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum CredentialsFile {
    Properties(CredentialsKind),
    Password { username: String, password: String },
    Header { header: String, value: String },
}

fn uniquify(proposed: &str, taken: &[String]) -> String {
    if !taken.iter().any(|name| name == proposed) {
        return proposed.to_owned();
    }
    (2..)
        .map(|index| format!("{proposed}{index}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_default()
}

impl RepositoryFile {
    const fn default_name(&self) -> &'static str {
        match self {
            Self::Maven(_) => DEFAULT_REPOSITORY_NAME,
            Self::MavenLocal => MAVEN_LOCAL_NAME,
            Self::MavenCentral => MAVEN_CENTRAL_NAME,
            Self::Google => GOOGLE_NAME,
            Self::FlatDir(_) => FLAT_DIR_NAME,
        }
    }

    pub fn located(self, dir: &FsPath, taken: &mut Vec<String>) -> Repository {
        let explicit = match &self {
            Self::Maven(MavenFile::Table(MavenTable { name: Some(name), .. })) => Some(name.to_owned()),
            Self::Maven(_) | Self::MavenLocal | Self::MavenCentral | Self::Google | Self::FlatDir(_) => None,
        };
        let name = explicit.unwrap_or_else(|| uniquify(self.default_name(), taken));
        taken.push(name);
        let name = taken.last().map_or(DEFAULT_REPOSITORY_NAME, String::as_str);
        match self {
            Self::Maven(MavenFile::Url(url)) if REMOTE_SCHEMES.iter().any(|scheme| url.starts_with(scheme)) => {
                Repository::Remote(url, None)
            }
            Self::Maven(MavenFile::Url(url)) => Repository::Maven(dir.join(url)),
            Self::Maven(MavenFile::Table(MavenTable { url, credentials, .. }))
                if REMOTE_SCHEMES.iter().any(|scheme| url.starts_with(scheme)) =>
            {
                let credentials = credentials.map(|credentials| match credentials {
                    CredentialsFile::Properties(CredentialsKind::Password) => {
                        Credentials::PasswordProperties(name.to_owned())
                    }
                    CredentialsFile::Properties(CredentialsKind::Header) => {
                        Credentials::HeaderProperties(name.to_owned())
                    }
                    CredentialsFile::Password { username, password } => Credentials::Password { username, password },
                    CredentialsFile::Header { header, value } => Credentials::Header { name: header, value },
                });
                Repository::Remote(url, credentials)
            }
            Self::Maven(MavenFile::Table(MavenTable { url, .. })) => Repository::Maven(dir.join(url)),
            Self::MavenLocal => Repository::MavenLocal,
            Self::MavenCentral => Repository::Remote(MAVEN_CENTRAL_URL.to_owned(), None),
            Self::Google => Repository::Remote(GOOGLE_URL.to_owned(), None),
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
    pub modules: IndexMap<Spanned<String>, ModuleFile>,
    pub components: IndexMap<Spanned<String>, ComponentFile>,
    pub locking: LockingFile,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct LockingFile {
    #[serde(default)]
    pub lock_all_configurations: bool,
    #[serde(default)]
    pub lock_mode: LockMode,
    pub lock_file: Option<String>,
    #[serde(default)]
    pub ignored_dependencies: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ComponentFile {
    #[serde(default)]
    pub belongs_to: Vec<OwnerFile>,
}

const fn virtual_platform() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct OwnerFile {
    pub platform: Spanned<String>,
    #[serde(rename = "virtual", default = "virtual_platform")]
    pub is_virtual: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ModuleFile {
    pub replaced_by: Spanned<String>,
    #[serde(rename = "because")]
    pub _because: Option<String>,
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
    #[serde(default)]
    changing: bool,
    #[serde(default, rename = "endorse-strict-versions")]
    endorse_strict_versions: bool,
}

#[derive(Debug, Error)]
pub enum NotationProblem {
    #[error("A dependency declares exactly one of 'module', 'library', 'bundle', 'project' or 'files'.")]
    Kind,
    #[error("Only a 'project' dependency selects a 'configuration'.")]
    Configuration,
    #[error("'transitive' and 'exclude' apply to 'module', 'library' and 'bundle' dependencies.")]
    Options,
    #[error("Only a 'module' dependency declares a rich 'version', 'changing' or 'endorse-strict-versions'.")]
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
            changing,
            endorse_strict_versions,
        } = table;
        if (version.is_some() || changing || endorse_strict_versions) && module.is_none() {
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
            (Some(module), None, None, None) => {
                Self::Module(module.into_inner().parse::<ModuleDependency>()?.configured(
                    (transitive, changing, endorse_strict_versions),
                    exclude,
                    version,
                ))
            }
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

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct StrategyFile {
    #[serde(default)]
    pub force: Vec<Spanned<String>>,
    #[serde(default)]
    pub fail_on: Vec<FailOn>,
    #[serde(default)]
    pub substitute: Vec<SubstitutionFile>,
    #[serde(default)]
    pub capabilities: Vec<CapabilityRuleFile>,
    pub dependency_locking: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct CapabilityRuleTable {
    pub capability: Option<Spanned<String>>,
    #[serde(default)]
    pub select_highest_version: bool,
    pub select: Option<Spanned<String>>,
    pub variant: Option<String>,
    pub because: Option<String>,
}

#[derive(Debug)]
pub enum CapabilityChoice {
    Highest,
    Select {
        select: Spanned<String>,
        variant: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "CapabilityRuleTable")]
pub struct CapabilityRuleFile {
    pub capability: Option<Spanned<String>>,
    pub choice: CapabilityChoice,
    pub because: Option<String>,
}

#[derive(Debug, Error)]
pub enum CapabilityRuleProblem {
    #[error("A capability rule declares exactly one of 'select-highest-version' or 'select'.")]
    Choice,
    #[error("A capability rule declares 'variant' only together with 'select'.")]
    Variant,
}

impl TryFrom<CapabilityRuleTable> for CapabilityRuleFile {
    type Error = CapabilityRuleProblem;

    fn try_from(table: CapabilityRuleTable) -> Result<Self, CapabilityRuleProblem> {
        let choice = match (table.select_highest_version, table.select, table.variant) {
            (true, None, None) => CapabilityChoice::Highest,
            (true, None, Some(_)) => return Err(CapabilityRuleProblem::Variant),
            (false, Some(select), variant) => CapabilityChoice::Select { select, variant },
            (true, Some(_), _) | (false, None, _) => return Err(CapabilityRuleProblem::Choice),
        };
        Ok(Self {
            capability: table.capability,
            choice,
            because: table.because,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct SubstitutionTable {
    pub module: Option<Spanned<String>>,
    pub project: Option<Spanned<String>>,
    pub using: Option<Spanned<String>>,
    pub using_project: Option<Spanned<String>>,
    #[serde(rename = "because")]
    pub _because: Option<String>,
}

#[derive(Debug)]
pub enum SelectorFile {
    Module(Spanned<String>),
    Project(Spanned<String>),
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "SubstitutionTable")]
pub struct SubstitutionFile {
    pub substituted: SelectorFile,
    pub target: SelectorFile,
}

#[derive(Debug, Error)]
pub enum SubstitutionProblem {
    #[error("A substitution declares exactly one of 'module' or 'project'.")]
    Substituted,
    #[error("A substitution declares exactly one of 'using' or 'using-project'.")]
    Target,
}

impl TryFrom<SubstitutionTable> for SubstitutionFile {
    type Error = SubstitutionProblem;

    fn try_from(table: SubstitutionTable) -> Result<Self, SubstitutionProblem> {
        let selector = |module, project, problem| match (module, project) {
            (Some(module), None) => Ok(SelectorFile::Module(module)),
            (None, Some(project)) => Ok(SelectorFile::Project(project)),
            _ => Err(problem),
        };
        Ok(Self {
            substituted: selector(table.module, table.project, SubstitutionProblem::Substituted)?,
            target: selector(table.using, table.using_project, SubstitutionProblem::Target)?,
        })
    }
}
