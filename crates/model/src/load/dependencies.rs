mod attributes;
mod component;
mod content;
mod repository;
mod rules;
mod transform;

use std::{collections::BTreeMap, fmt, path::Path as FsPath};

use indexmap::IndexMap;
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor, value::MapAccessDeserializer},
};
use thiserror::Error;
use toml::Spanned;

use super::{
    AttributeValue, CapabilityRequest, Credentials, Exclude, IvyRepository, IvyRoot, Module, ModuleDependency,
    NotationError, Repository, RichVersion,
    config::{
        DEFAULT_REPOSITORY_NAME, FLAT_DIR_NAME, GOOGLE_NAME, GOOGLE_URL, GRADLE_ARTIFACT_PATTERN, GRADLE_IVY_PATTERN,
        IVY_ARTIFACT_PATTERN, IVY_REPOSITORY_NAME, JVM_PRECEDENCE, MAVEN_CENTRAL_NAME, MAVEN_CENTRAL_URL,
        MAVEN_LOCAL_NAME, MODULE_SEPARATOR, REMOTE_SCHEMES,
    },
    dependency::{
        ArtifactSelection, AttributeRule, AttributeSchema, Content, ContentMatch, ContentSpec, Exclusive, MavenContent,
        MetadataSource, Patterns, Pick, PlatformCategory, Transform, TransformAction,
    },
    name::{Configuration as ConfigurationNoun, Name},
    resolution::{FailOn, LockMode},
};

pub use attributes::AttributesSchemaFile;
pub use component::{
    CapabilityRulesFile, ComponentFile, DependencyRulesFile, FileRuleFile, FilesRulesFile, ModificationFile,
    RuleDependencyFile, RuleDependencyTable, VariantRuleFile,
};
pub use content::{ContentFile, ExclusiveFile};
pub use repository::RepositoryFile;
pub use rules::{
    CapabilityChoice, CapabilityRuleFile, EachDependencyFile, SelectorFile, StrategyFile, SubstitutionFile,
};
pub use transform::TransformFile;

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
    pub resolve_consistently_with: Option<Spanned<String>>,
    pub target_jvm_from: Option<Spanned<String>>,
}

impl ConfigurationFile {
    pub(crate) fn configure(mut self, configuration: Self) -> Self {
        let Self {
            description,
            extends_from,
            transitive,
            can_be_resolved,
            artifacts,
            resolution_strategy,
            attributes,
            resolve_consistently_with,
            target_jvm_from,
        } = configuration;
        self.description = description.or(self.description);
        self.extends_from.extend(extends_from);
        self.transitive = transitive.or(self.transitive);
        self.can_be_resolved = can_be_resolved.or(self.can_be_resolved);
        self.artifacts.extend(artifacts);
        self.resolution_strategy = resolution_strategy.or(self.resolution_strategy);
        self.attributes.extend(attributes);
        self.resolve_consistently_with = resolve_consistently_with.or(self.resolve_consistently_with);
        self.target_jvm_from = target_jvm_from.or(self.target_jvm_from);
        self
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
    pub attributes_schema: AttributesSchemaFile,
    pub transforms: Vec<TransformFile>,
    pub exclusive_content: Vec<ExclusiveFile>,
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
    #[serde(default)]
    attributes: IndexMap<String, AttributeValue>,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    features: Vec<String>,
    because: Option<String>,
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
    #[error("Only a 'module' dependency declares 'attributes', 'capabilities', 'features' or 'because'.")]
    Requested,
    #[error(transparent)]
    Module(#[from] NotationError),
}

fn capability(notation: &str) -> Result<Module, NotationError> {
    let mut parts = notation.split(MODULE_SEPARATOR);
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(group), Some(name), _, None) if !group.is_empty() && !name.is_empty() => {
            Ok(Module::new(group.to_owned(), name.to_owned()))
        }
        _ => Err(NotationError(notation.to_owned())),
    }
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
            attributes,
            capabilities,
            features,
            because,
        } = table;
        let requesting =
            !attributes.is_empty() || !capabilities.is_empty() || !features.is_empty() || because.is_some();
        if requesting && module.is_none() {
            return Err(NotationProblem::Requested);
        }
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
                let requested = capabilities
                    .iter()
                    .map(|notation| capability(notation).map(CapabilityRequest::Specific))
                    .chain(
                        features
                            .into_iter()
                            .map(|feature| Ok(CapabilityRequest::Feature(feature))),
                    )
                    .try_fold(Vec::new(), |mut unique, request| {
                        let request = request?;
                        if !unique.contains(&request) {
                            unique.push(request);
                        }
                        Ok::<_, NotationError>(unique)
                    })?;
                Self::Module(
                    module
                        .into_inner()
                        .parse::<ModuleDependency>()?
                        .configured((transitive, changing, endorse_strict_versions), exclude, version)
                        .requesting(attributes.into_iter().collect(), requested, because),
                )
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
