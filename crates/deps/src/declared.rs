use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{Build, Configuration, ConfigurationId, Declared, Exclude as DeclaredExclude, Module};

use super::{
    descriptor::{
        Artifact, Dependency, Exclude, Options, Target, Variant, configuration_attributes, declared_attribute, selectors,
        single,
    },
    version::Requested,
};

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
                reason,
            } => Some(Dependency {
                target: module(coordinates, version),
                configuration: None,
                artifacts: single(
                    arena,
                    artifact.map(|(classifier, extension)| Artifact {
                        name: None,
                        kind: None,
                        classifier,
                        extension,
                    }),
                ),
                transitive,
                constraint: false,
                options: Options {
                    changing,
                    endorse,
                    reason,
                    ..Options::default()
                },
                excludes: excludes(declared),
                attributes: arena.alloc_slice_fill_iter(attributes.iter().map(declared_attribute)),
                capabilities: selectors(arena, capabilities),
            }),
            Declared::Project(project, configuration, reason) => Some(Dependency {
                target: Target::Project(project),
                configuration,
                artifacts: &[],
                transitive: true,
                constraint: false,
                options: Options {
                    reason,
                    ..Options::default()
                },
                excludes: &[],
                attributes: &[],
                capabilities: &[],
            }),
            Declared::ProjectConstraint(project, reason) => Some(Dependency {
                target: Target::Project(project),
                configuration: None,
                artifacts: &[],
                transitive: false,
                constraint: true,
                options: Options {
                    reason,
                    ..Options::default()
                },
                excludes: &[],
                attributes: &[],
                capabilities: &[],
            }),
            Declared::Constraint {
                module: coordinates,
                version,
                reason,
            } => Some(Dependency {
                target: module(coordinates, version),
                configuration: None,
                artifacts: &[],
                transitive: false,
                constraint: true,
                options: Options {
                    reason,
                    ..Options::default()
                },
                excludes: &[],
                attributes: &[],
                capabilities: &[],
            }),
            Declared::Files(_) => None,
        });
    ArenaVec::from_iter_in(dependencies, arena).into_bump_slice()
}

pub type ProjectVariants<'a> = (&'a [ConfigurationId], &'a [Variant<'a>]);

pub fn project_variants<'a>(arena: &'a Bump, build: &'a Build) -> &'a [ProjectVariants<'a>] {
    let configurations = build.configurations();
    arena.alloc_slice_fill_iter(build.projects().ids().map(|project| {
        let ids = ArenaVec::from_iter_in(configurations.variants(project), arena).into_bump_slice();
        let variants = arena.alloc_slice_fill_iter(ids.iter().map(|&id| {
            let configuration = configurations.get(id);
            Variant {
                name: configuration.name(),
                attributes: ArenaVec::from_iter_in(configuration_attributes(build, id), arena).into_bump_slice(),
                dependencies: &[],
                files: &[],
                capabilities: &[],
                ivy: None,
            }
        }));
        (ids, &*variants)
    }))
}

pub fn configuration_excludes<'a>(arena: &'a Bump, build: &'a Build) -> &'a [&'a [Exclude<'a>]] {
    let configurations = build.configurations();
    let excludes = build
        .projects()
        .ids()
        .flat_map(|project| configurations.of(project))
        .map(|id| {
            ArenaVec::from_iter_in(
                configurations
                    .hierarchy(id)
                    .flat_map(Configuration::excludes)
                    .map(Exclude::from),
                arena,
            )
            .into_bump_slice()
        });
    ArenaVec::from_iter_in(excludes, arena).into_bump_slice()
}
