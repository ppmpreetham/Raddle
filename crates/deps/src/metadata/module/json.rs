use std::{borrow::Cow, fmt};

use indexmap::IndexMap;
use serde::{
    Deserialize, Deserializer,
    de::{Error, IgnoredAny, MapAccess, Visitor},
};

use super::config::{AVAILABLE_AT, BACKSLASH, FORMAT_VERSION, FORMAT_VERSION_KEY};

pub(super) type Text<'a> = Cow<'a, str>;

pub(super) struct ModuleFile<'a> {
    pub(super) format_version: Text<'a>,
    pub(super) component: ComponentJson<'a>,
    pub(super) variants: Vec<VariantJson<'a>>,
}

impl<'a> Deserialize<'a> for ModuleFile<'a> {
    fn deserialize<D: Deserializer<'a>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(FileVisitor)
    }
}

struct FileVisitor;

impl<'a> Visitor<'a> for FileVisitor {
    type Value = ModuleFile<'a>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("module metadata")
    }

    fn visit_map<M: MapAccess<'a>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let Some(first) = map.next_key::<Text<'a>>()? else {
            return Err(M::Error::custom(
                "Module metadata should contain a 'formatVersion' value.",
            ));
        };
        if first != FORMAT_VERSION_KEY {
            return Err(M::Error::custom(format_args!(
                "The 'formatVersion' value should be the first value in a module metadata. Found '{first}' instead."
            )));
        }
        let format_version = map
            .next_value::<Text<'a>>()
            .map_err(|_| M::Error::custom("The 'formatVersion' value should have a string value."))?;
        let mut file = ModuleFile {
            format_version,
            component: ComponentJson::default(),
            variants: Vec::new(),
        };
        let supported = file.format_version == FORMAT_VERSION;
        let unsupported = |error: M::Error| {
            if supported {
                return error;
            }
            M::Error::custom(format_args!(
                "unsupported format version '{}' specified in module metadata. This version of Gradle supports format version {FORMAT_VERSION}.",
                file.format_version
            ))
        };
        while let Some(key) = map.next_key::<Text<'a>>().map_err(unsupported)? {
            match key.as_ref() {
                "component" => file.component = map.next_value().map_err(unsupported)?,
                "variants" => file.variants = map.next_value().map_err(unsupported)?,
                _ => {
                    map.next_value::<IgnoredAny>().map_err(unsupported)?;
                }
            }
        }
        Ok(file)
    }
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

#[derive(Default)]
pub(super) struct VariantJson<'a> {
    pub(super) name: Option<Text<'a>>,
    pub(super) attributes: Attributes<'a>,
    pub(super) files: Vec<FileJson<'a>>,
    pub(super) dependencies: Vec<DependencyJson<'a>>,
    pub(super) dependency_constraints: Vec<DependencyJson<'a>>,
    pub(super) capabilities: Vec<CapabilityJson<'a>>,
    pub(super) available_at: Option<LocationJson<'a>>,
    pub(super) listed_last: bool,
}

impl<'a> Deserialize<'a> for VariantJson<'a> {
    fn deserialize<D: Deserializer<'a>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(VariantVisitor)
    }
}

struct VariantVisitor;

impl<'a> Visitor<'a> for VariantVisitor {
    type Value = VariantJson<'a>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a variant")
    }

    fn visit_map<M: MapAccess<'a>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut variant = VariantJson::default();
        while let Some(key) = map.next_key::<Text<'a>>()? {
            match key.as_ref() {
                "name" => variant.name = map.next_value()?,
                "attributes" => variant.attributes = map.next_value()?,
                "files" => variant.files = map.next_value()?,
                "dependencies" => {
                    variant.dependencies = map.next_value()?;
                    variant.listed_last = true;
                }
                "dependencyConstraints" => variant.dependency_constraints = map.next_value()?,
                "capabilities" => variant.capabilities = map.next_value()?,
                AVAILABLE_AT => {
                    variant.available_at = map.next_value()?;
                    variant.listed_last = false;
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(variant)
    }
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

pub(super) fn is_relative_file_url(url: &str) -> bool {
    let scheme = url.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    !url.starts_with('/') && !url.contains(BACKSLASH) && !scheme
}
