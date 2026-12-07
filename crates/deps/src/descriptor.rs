use std::{fmt, path::PathBuf};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{Build, ConfigurationId, Declared, Exclude as DeclaredExclude, Module, ProjectId};

use super::{
    config::{MODULE_SEPARATOR, PATH_SEPARATOR, WILDCARD},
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dependency<'a> {
    pub target: Target<'a>,
    pub configuration: Option<ConfigurationId>,
    pub artifact: Option<Artifact<'a>>,
    pub transitive: bool,
    pub constraint: bool,
    pub options: Options<'a>,
    pub excludes: &'a [Exclude<'a>],
    pub attributes: &'a [Attribute<'a>],
}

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
    pub variants: &'a [Variant<'a>],
}

pub fn declared_with<'a>(
    arena: &'a Bump,
    build: &'a Build,
    configuration: ConfigurationId,
    extra: &'a [Dependency<'a>],
) -> &'a [Dependency<'a>] {
    let declared = declared(arena, build, configuration);
    if extra.is_empty() {
        return declared;
    }
    bumpalo::collections::Vec::from_iter_in(declared.iter().chain(extra).copied(), arena).into_bump_slice()
}

pub fn declared<'a>(arena: &'a Bump, build: &'a Build, configuration: ConfigurationId) -> &'a [Dependency<'a>] {
    let configurations = build.configurations();
    let module = |module: &'a Module, version| Target::Module {
        module: module.into(),
        version: Requested::Declared(version),
    };
    let excludes = |excludes: &'a [DeclaredExclude]| {
        arena.alloc_slice_fill_iter(excludes.iter().map(Exclude::from)) as &[Exclude<'a>]
    };
    let dependencies = configurations
        .dependencies(configuration)
        .filter_map(|dependency| match dependency {
            Declared::Module {
                module: coordinates,
                version,
                artifact,
                transitive,
                changing,
                endorse,
                excludes: declared,
            } => Some(Dependency {
                target: module(coordinates, version),
                configuration: None,
                artifact: artifact.map(|(classifier, extension)| Artifact { classifier, extension }),
                transitive,
                constraint: false,
                options: Options {
                    changing,
                    endorse,
                    ..Options::default()
                },
                excludes: excludes(declared),
                attributes: &[],
            }),
            Declared::Project(target) => Some(Dependency {
                target: Target::Project(configurations.get(target).project()),
                configuration: Some(target),
                artifact: None,
                transitive: true,
                constraint: false,
                options: Options::default(),
                excludes: &[],
                attributes: &[],
            }),
            Declared::Constraint {
                module: coordinates,
                version,
            } => Some(Dependency {
                target: module(coordinates, version),
                configuration: None,
                artifact: None,
                transitive: false,
                constraint: true,
                options: Options::default(),
                excludes: &[],
                attributes: &[],
            }),
            Declared::Files(_) => None,
        });
    ArenaVec::from_iter_in(dependencies, arena).into_bump_slice()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Path(PathBuf),
    Url(String),
}

impl Location {
    pub fn file_name(&self) -> &str {
        match self {
            Self::Path(path) => path.file_name().and_then(|name| name.to_str()).unwrap_or_default(),
            Self::Url(url) => url.rsplit(PATH_SEPARATOR).next().unwrap_or_default(),
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(path) => write!(f, "{}", path.display()),
            Self::Url(url) => f.write_str(url),
        }
    }
}
