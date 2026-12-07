use super::{AttributeValue, Deserialize, Error, IndexMap, RichVersion, Spanned};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ComponentFile {
    #[serde(default)]
    pub belongs_to: Vec<OwnerFile>,
    pub changing: Option<bool>,
    pub status: Option<String>,
    pub status_scheme: Option<Vec<String>>,
    #[serde(default)]
    pub attributes: IndexMap<String, AttributeValue>,
    #[serde(default)]
    pub variants: Vec<VariantRuleFile>,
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
pub struct VariantRuleTable {
    name: Option<String>,
    #[serde(default)]
    add: bool,
    base: Option<String>,
    #[serde(default)]
    lenient: bool,
    #[serde(default)]
    attributes: IndexMap<String, AttributeValue>,
    #[serde(default)]
    dependencies: DependencyRulesFile,
    #[serde(default)]
    constraints: DependencyRulesFile,
    #[serde(default)]
    capabilities: CapabilityRulesFile,
    #[serde(default)]
    files: FilesRulesFile,
}

#[derive(Debug)]
pub struct AdditionFile {
    pub base: Option<String>,
    pub lenient: bool,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "VariantRuleTable")]
pub struct VariantRuleFile {
    pub name: Option<String>,
    pub addition: Option<AdditionFile>,
    pub attributes: IndexMap<String, AttributeValue>,
    pub dependencies: DependencyRulesFile,
    pub constraints: DependencyRulesFile,
    pub capabilities: CapabilityRulesFile,
    pub files: FilesRulesFile,
}

#[derive(Debug, Error)]
pub enum VariantRuleProblem {
    #[error("A variant rule that adds a variant declares its 'name'.")]
    Unnamed,
    #[error("A variant rule declares 'base' only together with 'add'.")]
    Base,
    #[error("A variant rule declares 'lenient' only together with 'base'.")]
    Lenient,
}

impl TryFrom<VariantRuleTable> for VariantRuleFile {
    type Error = VariantRuleProblem;

    fn try_from(table: VariantRuleTable) -> Result<Self, VariantRuleProblem> {
        let addition = match (table.add, &table.name, table.base, table.lenient) {
            (true, None, _, _) => return Err(VariantRuleProblem::Unnamed),
            (false, _, Some(_), _) => return Err(VariantRuleProblem::Base),
            (_, _, None, true) => return Err(VariantRuleProblem::Lenient),
            (true, Some(_), base, lenient) => Some(AdditionFile { base, lenient }),
            (false, _, None, false) => None,
        };
        Ok(Self {
            name: table.name,
            addition,
            attributes: table.attributes,
            dependencies: table.dependencies,
            constraints: table.constraints,
            capabilities: table.capabilities,
            files: table.files,
        })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct DependencyRulesFile {
    #[serde(default)]
    pub remove: Vec<String>,
    #[serde(default)]
    pub modify: Vec<ModificationFile>,
    #[serde(default)]
    pub add: Vec<RuleDependencyFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ModificationFile {
    pub module: String,
    pub version: Option<RichVersion>,
    #[serde(default)]
    pub attributes: IndexMap<String, AttributeValue>,
    pub endorse_strict_versions: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum RuleDependencyFile {
    Notation(String),
    Table(RuleDependencyTable),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct RuleDependencyTable {
    pub module: String,
    pub version: Option<RichVersion>,
    #[serde(default)]
    pub attributes: IndexMap<String, AttributeValue>,
    #[serde(default)]
    pub endorse_strict_versions: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct CapabilityRulesFile {
    #[serde(default)]
    pub remove: Vec<String>,
    #[serde(default)]
    pub add: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct FilesRulesFile {
    #[serde(default)]
    pub remove_all: bool,
    #[serde(default)]
    pub add: Vec<FileRuleFile>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum FileRuleFile {
    Name(String),
    Table { name: String, url: String },
}
