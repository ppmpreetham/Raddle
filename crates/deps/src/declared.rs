use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{Build, CapabilityRequest, ConfigurationId, Declared, Exclude as DeclaredExclude, Module};

use super::{
    descriptor::{Artifact, CapabilitySelector, Dependency, Exclude, Options, Target, declared_attribute},
    version::Requested,
};

pub fn selectors<'a>(arena: &'a Bump, requests: &'a [CapabilityRequest]) -> &'a [CapabilitySelector<'a>] {
    arena.alloc_slice_fill_iter(requests.iter().map(|request| match request {
        CapabilityRequest::Specific(module) => CapabilitySelector::Specific {
            group: module.group(),
            name: module.name(),
        },
        CapabilityRequest::Feature(feature) => CapabilitySelector::Feature(feature),
    }))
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
                attributes,
                capabilities,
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
                attributes: arena.alloc_slice_fill_iter(attributes.iter().map(declared_attribute)),
                capabilities: selectors(arena, capabilities),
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
                capabilities: &[],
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
                capabilities: &[],
            }),
            Declared::Files(_) => None,
        });
    ArenaVec::from_iter_in(dependencies, arena).into_bump_slice()
}
