use std::fmt;

use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{Build, ConfigurationId, Declared, Exclude as DeclaredExclude, Module, ProjectId};

use super::{
    config::{MODULE_SEPARATOR, WILDCARD},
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

#[derive(Debug, Clone, Copy)]
pub struct Dependency<'a> {
    pub target: Target<'a>,
    pub configuration: Option<ConfigurationId>,
    pub artifact: Option<Artifact<'a>>,
    pub transitive: bool,
    pub constraint: bool,
    pub changing: bool,
    pub excludes: &'a [Exclude<'a>],
}

#[derive(Debug)]
pub struct Metadata<'a> {
    pub repository: usize,
    pub changing: bool,
    pub packaging: &'a str,
    pub dependencies: &'a [Dependency<'a>],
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
            Declared::Module(dependency) => Some(Dependency {
                target: module(dependency.module(), dependency.version()),
                configuration: None,
                artifact: (dependency.classifier().is_some() || dependency.extension().is_some()).then(|| Artifact {
                    classifier: dependency.classifier(),
                    extension: dependency.extension(),
                }),
                transitive: dependency.is_transitive(),
                constraint: false,
                changing: dependency.is_changing(),
                excludes: excludes(dependency.excludes()),
            }),
            Declared::Library {
                module: coordinates,
                version,
                transitive,
                excludes: declared,
            } => Some(Dependency {
                target: module(coordinates, version),
                configuration: None,
                artifact: None,
                transitive,
                constraint: false,
                changing: false,
                excludes: excludes(declared),
            }),
            Declared::Project(target) => Some(Dependency {
                target: Target::Project(configurations.get(target).project()),
                configuration: Some(target),
                artifact: None,
                transitive: true,
                constraint: false,
                changing: false,
                excludes: &[],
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
                changing: false,
                excludes: &[],
            }),
            Declared::Files(_) => None,
        });
    ArenaVec::from_iter_in(dependencies, arena).into_bump_slice()
}
