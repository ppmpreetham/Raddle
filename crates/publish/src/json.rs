use std::{borrow::Cow, fmt::Display, ops::Not};

use raddle_deps::{Attribute, Digest, VariantValue};
use raddle_model::VersionConstraint;
use serde::{Serialize, Serializer};

use super::component::{Excludes, FileName};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Module<'a> {
    pub format_version: &'static str,
    pub component: Identity<'a>,
    pub created_by: CreatedBy,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<LocalVariant<'a>>,
}

#[derive(Serialize)]
pub struct Identity<'a> {
    pub group: Cow<'a, str>,
    pub module: &'a str,
    pub version: &'a str,
    pub attributes: Status,
}

#[derive(Serialize)]
pub struct Status {
    #[serde(rename = "org.gradle.status")]
    pub status: &'static str,
}

#[derive(Serialize)]
pub struct CreatedBy {
    pub gradle: Creator,
}

#[derive(Serialize)]
pub struct Creator {
    pub version: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalVariant<'a> {
    pub name: &'a str,
    pub attributes: Attributes<'a>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<Dependency<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dependency_constraints: Vec<Constraint<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<File<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency<'a> {
    pub group: Cow<'a, str>,
    pub module: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<Version<'a>>,
    #[serde(skip_serializing_if = "Excludes::is_empty", serialize_with = "excludes")]
    pub excludes: Excludes<'a>,
    #[serde(skip_serializing_if = "Attributes::is_empty")]
    pub attributes: Attributes<'a>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub requested_capabilities: Vec<Capability<'a>>,
    #[serde(skip_serializing_if = "Not::not")]
    pub endorse_strict_versions: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub third_party_compatibility: Option<ThirdParty<'a>>,
}

#[derive(Serialize)]
pub struct Constraint<'a> {
    pub group: Cow<'a, str>,
    pub module: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<Version<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'a str>,
}

#[derive(Serialize)]
pub struct Version<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strictly: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefers: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejects: Option<Rejects<'a>>,
}

pub struct Rejects<'a>(pub &'a VersionConstraint);

impl<'a> Version<'a> {
    pub const fn required(version: &'a str) -> Self {
        Self {
            strictly: None,
            requires: Some(version),
            prefers: None,
            rejects: None,
        }
    }
}

impl Serialize for Rejects<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.parts().3)
    }
}

#[derive(Serialize)]
pub struct Capability<'a> {
    pub group: &'a str,
    pub name: Cow<'a, str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThirdParty<'a> {
    pub artifact_selector: ArtifactSelector<'a>,
}

#[derive(Serialize)]
pub struct ArtifactSelector<'a> {
    pub name: &'a str,
    #[serde(rename = "type")]
    pub kind: &'a str,
    pub extension: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub classifier: Option<&'a str>,
}

#[derive(Serialize)]
pub struct File<'a> {
    #[serde(serialize_with = "display")]
    pub name: FileName<'a>,
    #[serde(serialize_with = "display")]
    pub url: FileName<'a>,
    pub size: u64,
    #[serde(serialize_with = "display")]
    pub sha512: Digest,
    #[serde(serialize_with = "display")]
    pub sha256: Digest,
    #[serde(serialize_with = "display")]
    pub sha1: Digest,
    #[serde(serialize_with = "display")]
    pub md5: Digest,
}

#[derive(Default)]
pub struct Attributes<'a>(Vec<Attribute<'a>>);

impl<'a> FromIterator<Attribute<'a>> for Attributes<'a> {
    fn from_iter<I: IntoIterator<Item = Attribute<'a>>>(attributes: I) -> Self {
        let mut sorted = Vec::from_iter(attributes);
        sorted.sort_unstable_by_key(|&(name, _)| name);
        Self(sorted)
    }
}

impl Attributes<'_> {
    const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for Attributes<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(name, value)| (name, Value(value))))
    }
}

struct Value<'a>(&'a VariantValue<'a>);

impl Serialize for Value<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            VariantValue::Flag(flag) => serializer.serialize_bool(*flag),
            VariantValue::Number(number) => serializer.serialize_i64(*number),
            VariantValue::Text(text) => serializer.serialize_str(text),
        }
    }
}

#[derive(Serialize)]
pub struct Exclusion<'a> {
    pub group: &'a str,
    pub module: &'a str,
}

fn excludes<S: Serializer>(excludes: &Excludes<'_>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(excludes.rules().map(|(group, module)| Exclusion { group, module }))
}

fn display<S: Serializer>(value: &impl Display, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}
