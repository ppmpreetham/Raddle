use super::{AttributeValue, CapabilityRequest, Deserialize, Module, ProjectId, RichVersion, VersionConstraint};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformOwner {
    pub platform: Module,
    pub version: Option<String>,
    pub is_virtual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModulePattern {
    pub group: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleTarget {
    Version(VersionConstraint),
    Module(Module, VersionConstraint),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyRule {
    pub pattern: ModulePattern,
    pub target: Option<RuleTarget>,
    pub because: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleDependency {
    pub module: Module,
    pub version: VersionConstraint,
    pub attributes: Vec<(String, AttributeValue)>,
    pub endorse: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modification {
    pub pattern: ModulePattern,
    pub version: Option<RichVersion>,
    pub attributes: Vec<(String, AttributeValue)>,
    pub endorse: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DependencyRules {
    pub remove: Vec<ModulePattern>,
    pub modify: Vec<Modification>,
    pub add: Vec<RuleDependency>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilityRules {
    pub remove: Vec<Module>,
    pub add: Vec<(Module, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileRules {
    pub remove_all: bool,
    pub add: Vec<(String, Option<String>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addition {
    pub base: Option<String>,
    pub lenient: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantRule {
    pub name: Option<String>,
    pub addition: Option<Addition>,
    pub attributes: Vec<(String, AttributeValue)>,
    pub dependencies: DependencyRules,
    pub constraints: DependencyRules,
    pub capabilities: CapabilityRules,
    pub files: FileRules,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComponentDetails {
    pub changing: Option<bool>,
    pub status: Option<String>,
    pub status_scheme: Option<Vec<String>>,
    pub attributes: Vec<(String, AttributeValue)>,
    pub variants: Vec<VariantRule>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentRule {
    pub(crate) pattern: ModulePattern,
    pub(crate) owners: Vec<PlatformOwner>,
    pub(crate) details: ComponentDetails,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pick {
    First,
    Last,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttributeRule {
    pub name: String,
    pub compatible: Vec<(String, Vec<String>)>,
    pub order: Vec<String>,
    pub reverse: bool,
    pub pick: Option<Pick>,
    pub prefer: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttributeSchema {
    pub rules: Vec<AttributeRule>,
    pub precedence: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformAction {
    Unzip,
    Command(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transform {
    pub from: Vec<(String, AttributeValue)>,
    pub to: Vec<(String, AttributeValue)>,
    pub action: TransformAction,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ArtifactSelection {
    #[default]
    Kept,
    Jar(Option<String>),
    Without,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformCategory {
    Regular,
    Enforced,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Substitute {
    Module {
        module: Module,
        version: VersionConstraint,
        attributes: Vec<(String, AttributeValue)>,
        category: Option<PlatformCategory>,
        capabilities: Vec<CapabilityRequest>,
    },
    Project(ProjectId),
}
