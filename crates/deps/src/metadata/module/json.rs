use std::borrow::Cow;

use indexmap::IndexMap;
use serde::Deserialize;

pub(super) type Text<'a> = Cow<'a, str>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModuleFile<'a> {
    #[serde(borrow)]
    pub(super) format_version: Option<Text<'a>>,
    #[serde(default, borrow)]
    pub(super) component: ComponentJson<'a>,
    #[serde(default, borrow)]
    pub(super) variants: Vec<VariantJson<'a>>,
}

#[derive(Default, Deserialize)]
pub(super) struct ComponentJson<'a> {
    #[serde(default, borrow)]
    pub(super) attributes: Attributes<'a>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum AttributeJson<'a> {
    Flag(bool),
    Number(i64),
    Text(#[serde(borrow)] Text<'a>),
}

pub(super) type Attributes<'a> = IndexMap<Text<'a>, AttributeJson<'a>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct VariantJson<'a> {
    #[serde(borrow)]
    pub(super) name: Option<Text<'a>>,
    #[serde(default, borrow)]
    pub(super) attributes: Attributes<'a>,
    #[serde(default, borrow)]
    pub(super) files: Vec<FileJson<'a>>,
    #[serde(default, borrow)]
    pub(super) dependencies: Vec<DependencyJson<'a>>,
    #[serde(default, borrow)]
    pub(super) dependency_constraints: Vec<DependencyJson<'a>>,
    #[serde(default, borrow)]
    pub(super) capabilities: Vec<CapabilityJson<'a>>,
    #[serde(rename = "available-at", borrow)]
    pub(super) available_at: Option<LocationJson<'a>>,
}

#[derive(Deserialize)]
pub(super) struct FileJson<'a> {
    #[serde(borrow)]
    pub(super) name: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) url: Option<Text<'a>>,
}

#[derive(Deserialize)]
pub(super) struct CapabilityJson<'a> {
    #[serde(borrow)]
    pub(super) group: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) name: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) version: Option<Text<'a>>,
}

#[derive(Deserialize)]
pub(super) struct LocationJson<'a> {
    #[serde(borrow)]
    pub(super) url: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) group: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) module: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) version: Option<Text<'a>>,
}

#[derive(Deserialize, Default)]
pub(super) struct VersionJson<'a> {
    #[serde(default, borrow)]
    pub(super) requires: Text<'a>,
    #[serde(default, borrow)]
    pub(super) prefers: Text<'a>,
    #[serde(default, borrow)]
    pub(super) strictly: Text<'a>,
    #[serde(default, borrow)]
    pub(super) rejects: Vec<Text<'a>>,
}

#[derive(Deserialize)]
pub(super) struct ExcludeJson<'a> {
    #[serde(borrow)]
    pub(super) group: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) module: Option<Text<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DependencyJson<'a> {
    #[serde(borrow)]
    pub(super) group: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) module: Option<Text<'a>>,
    #[serde(default, borrow)]
    pub(super) version: VersionJson<'a>,
    #[serde(default, borrow)]
    pub(super) excludes: Vec<ExcludeJson<'a>>,
    #[serde(default, borrow)]
    pub(super) attributes: Attributes<'a>,
    #[serde(default, borrow)]
    pub(super) third_party_compatibility: Option<CompatibilityJson<'a>>,
    #[serde(default)]
    pub(super) endorse_strict_versions: bool,
    #[serde(default, borrow)]
    pub(super) reason: Option<Text<'a>>,
    #[serde(default, borrow)]
    pub(super) requested_capabilities: Vec<CapabilityJson<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CompatibilityJson<'a> {
    #[serde(borrow)]
    pub(super) artifact_selector: Option<SelectorJson<'a>>,
}

#[derive(Deserialize)]
pub(super) struct SelectorJson<'a> {
    #[serde(borrow)]
    pub(super) name: Option<Text<'a>>,
    #[serde(borrow, rename = "type")]
    pub(super) kind: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) extension: Option<Text<'a>>,
    #[serde(borrow)]
    pub(super) classifier: Option<Text<'a>>,
}
