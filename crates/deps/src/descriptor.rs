use std::{fmt, slice};

use bumpalo::Bump;
use raddle_model::{
    AttributeValue as DeclaredValue, Build, CapabilityRequest, ConfigurationId, Exclude as DeclaredExclude, Module,
    ProjectId,
};

use super::{
    config::{JVM_VERSION_ATTRIBUTE, MODULE_SEPARATOR, WILDCARD},
    version::Requested,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Coordinates<'a> {
    pub group: &'a str,
    pub name: &'a str,
}

impl<'a> From<&'a Module> for Coordinates<'a> {
    fn from(module: &'a Module) -> Self {
        Self {
            group: module.group(),
            name: module.name(),
        }
    }
}

impl fmt::Display for Coordinates<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{MODULE_SEPARATOR}{}", self.group, self.name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    Module {
        module: Coordinates<'a>,
        version: Requested<'a>,
    },
    Project(ProjectId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Artifact<'a> {
    pub name: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub classifier: Option<&'a str>,
    pub extension: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exclude<'a> {
    pub group: Option<&'a str>,
    pub module: Option<&'a str>,
}

impl<'a> From<&'a DeclaredExclude> for Exclude<'a> {
    fn from(exclude: &'a DeclaredExclude) -> Self {
        let named = |value: Option<&'a str>| value.filter(|value| *value != WILDCARD);
        Self {
            group: named(exclude.group()),
            module: named(exclude.module()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttributeValue<'a> {
    Text(&'a str),
    Flag(bool),
    Number(i64),
}

impl fmt::Display for AttributeValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Flag(flag) => write!(f, "{flag}"),
            Self::Number(number) => write!(f, "{number}"),
        }
    }
}

pub type Attribute<'a> = (&'a str, AttributeValue<'a>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability<'a> {
    pub group: &'a str,
    pub name: &'a str,
    pub version: Option<&'a str>,
    pub appendix: &'a str,
}

impl Capability<'_> {
    pub fn is(&self, group: &str, name: &str, appendix: &str) -> bool {
        self.group == group && self.name == name && self.appendix == appendix
    }

    pub const fn is_shadowed(&self) -> bool {
        !self.appendix.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilitySelector<'a> {
    Specific { group: &'a str, name: &'a str },
    Feature(&'a str),
}

impl fmt::Display for CapabilitySelector<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Specific { group, name } => write!(f, "'{group}{MODULE_SEPARATOR}{name}'"),
            Self::Feature(feature) => write!(f, "feature '{feature}'"),
        }
    }
}

pub fn selectors<'a>(arena: &'a Bump, requests: &'a [CapabilityRequest]) -> &'a [CapabilitySelector<'a>] {
    arena.alloc_slice_fill_iter(requests.iter().map(|request| match request {
        CapabilityRequest::Specific(module) => CapabilitySelector::Specific {
            group: module.group(),
            name: module.name(),
        },
        CapabilityRequest::Feature(feature) => CapabilitySelector::Feature(feature),
    }))
}

pub fn configuration_attributes(build: &Build, id: ConfigurationId) -> impl Iterator<Item = Attribute<'_>> {
    let declared = build.configurations().get(id).attributes();
    let inferred = build
        .target_jvm(id)
        .filter(|_| declared.iter().all(|(name, _)| name != JVM_VERSION_ATTRIBUTE))
        .map(|version| (JVM_VERSION_ATTRIBUTE, AttributeValue::Number(version.into())));
    declared.iter().map(declared_attribute).chain(inferred)
}

#[must_use]
pub fn declared_attribute((name, value): &(String, DeclaredValue)) -> Attribute<'_> {
    let value = match value {
        DeclaredValue::Flag(flag) => AttributeValue::Flag(*flag),
        DeclaredValue::Number(number) => AttributeValue::Number(*number),
        DeclaredValue::Text(text) => AttributeValue::Text(text),
    };
    (name, value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IvyArtifact<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub ext: &'a str,
    pub classifier: Option<&'a str>,
}

#[derive(Debug, Clone, Copy)]
pub struct VariantFile<'a> {
    pub name: &'a str,
    pub url: &'a str,
    pub ivy: Option<IvyArtifact<'a>>,
    pub optional: bool,
    pub fallback: Option<&'a str>,
}

#[derive(Debug, Clone, Copy)]
pub struct Variant<'a> {
    pub name: &'a str,
    pub attributes: &'a [Attribute<'a>],
    pub dependencies: &'a [Dependency<'a>],
    pub files: &'a [VariantFile<'a>],
    pub capabilities: &'a [Capability<'a>],
    pub ivy: Option<&'a IvyConfiguration<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformId<'a> {
    pub module: Coordinates<'a>,
    pub version: &'a str,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Pin<'a> {
    #[default]
    Free,
    Forced,
    Locked,
    Aligned {
        platform: PlatformId<'a>,
        forced: bool,
    },
}

impl Pin<'_> {
    pub const fn is_forced(self) -> bool {
        matches!(self, Self::Forced | Self::Aligned { forced: true, .. })
    }

    pub const fn is_aligned(self) -> bool {
        matches!(self, Self::Aligned { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IvyTarget<'a> {
    pub from: &'a str,
    pub pattern: &'a str,
    pub target: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IvyConfiguration<'a> {
    pub hierarchy: &'a [&'a str],
    pub visible: bool,
    pub transitive: bool,
    pub excludes: &'a [Exclude<'a>],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options<'a> {
    pub changing: bool,
    pub endorse: bool,
    pub pin: Pin<'a>,
    pub ivy: &'a [IvyTarget<'a>],
    pub reason: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dependency<'a> {
    pub target: Target<'a>,
    pub configuration: Option<ConfigurationId>,
    pub artifacts: &'a [Artifact<'a>],
    pub transitive: bool,
    pub constraint: bool,
    pub options: Options<'a>,
    pub excludes: &'a [Exclude<'a>],
    pub attributes: &'a [Attribute<'a>],
    pub capabilities: &'a [CapabilitySelector<'a>],
}

pub type Scoped<'a> = (Dependency<'a>, &'a str);

pub type Descriptor<'a> = ((&'a str, &'a str, &'a str), &'a str, &'a str);

#[derive(Debug)]
pub struct Metadata<'a> {
    pub repository: usize,
    pub changing: bool,
    pub status: &'a str,
    pub status_scheme: &'a [&'a str],
    pub packaging: &'a str,
    pub dependencies: &'a [Dependency<'a>],
    pub capabilities: &'a [Capability<'a>],
    pub files: Option<&'a [VariantFile<'a>]>,
    pub maven: Option<&'a [Scoped<'a>]>,
    pub relocated: bool,
    pub descriptors: &'a [Descriptor<'a>],
    pub attributes: &'a [Attribute<'a>],
    pub snapshot: Option<&'a str>,
    pub variants: &'a [Variant<'a>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionCause {
    Root,
    Requested,
    SelectedByRule,
    Forced,
    ConflictResolution,
    Constraint,
    ByAncestor,
    Rejection,
}

impl SelectionCause {
    #[must_use]
    pub const fn is_expected(self) -> bool {
        matches!(self, Self::Root | Self::Requested)
    }

    #[must_use]
    pub const fn pretty(self) -> &'static str {
        match self {
            Self::Root => "Root component",
            Self::Requested => "Was requested",
            Self::SelectedByRule => "Selected by rule",
            Self::Forced => "Forced",
            Self::ConflictResolution => "By conflict resolution",
            Self::Constraint => "By constraint",
            Self::ByAncestor => "By ancestor",
            Self::Rejection => "Rejection",
        }
    }
}

pub fn single<'a>(arena: &'a Bump, artifact: Option<Artifact<'a>>) -> &'a [Artifact<'a>] {
    artifact.map_or(&[], |artifact| slice::from_ref(arena.alloc(artifact)))
}
