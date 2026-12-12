use bumpalo::{Bump, collections::Vec as ArenaVec};

use super::{
    conf::{self, Conf},
    config::{IVY_ALL_CONFS, WILDCARD},
    descriptor::{
        Artifact, Coordinates, Dependency, Exclude, IvyArtifact, IvyConfiguration, IvyTarget, Options, Pin, Target,
        Variant, VariantFile,
    },
    read::{IvyDependency, Published, Scoped},
    version::Requested,
};

pub struct Module<'d> {
    pub confs: &'d [Conf<'d>],
    pub version: &'d str,
    pub published: &'d [Published<'d>],
    pub dependencies: &'d [IvyDependency<'d>],
    pub excludes: &'d [Scoped<'d, Exclude<'d>>],
}

fn applies(confs: &[&str], hierarchy: &[&str]) -> bool {
    confs.is_empty() || confs.iter().any(|conf| *conf == WILDCARD || hierarchy.contains(conf))
}

fn scoped<'r, T: Copy>(rules: &'r [Scoped<'r, T>], hierarchy: &'r [&'r str]) -> impl Iterator<Item = T> {
    rules
        .iter()
        .filter(|(_, confs)| applies(confs, hierarchy))
        .map(|&(rule, _)| rule)
}

fn targets<'a>(arena: &'a Bump, mapping: &[(&str, &str)], from: &str, hierarchy: &[&str]) -> &'a [IvyTarget<'a>] {
    let target = |pattern: &str, target: &str| IvyTarget {
        from: arena.alloc_str(from),
        pattern: arena.alloc_str(pattern),
        target: arena.alloc_str(target),
    };
    let sources = |source: &'static str| mapping.iter().filter(move |(from, _)| *from == source);
    let mut out = ArenaVec::new_in(arena);
    hierarchy.iter().for_each(|config| {
        mapping
            .iter()
            .filter(|(source, _)| source == config)
            .for_each(|(_, mapped)| out.push(target(config, mapped)));
    });
    if out.is_empty() {
        sources(IVY_ALL_CONFS).for_each(|(_, mapped)| out.push(target(from, mapped)));
    }
    let excluded = hierarchy
        .iter()
        .any(|conf| mapping.iter().any(|(source, _)| source.strip_prefix('!') == Some(conf)));
    if !excluded {
        sources(WILDCARD).for_each(|(_, mapped)| out.push(target(from, mapped)));
    }
    out.into_bump_slice()
}

fn included(mapping: &[(&str, &str)], name: &str, hierarchy: &[&str]) -> bool {
    mapping.iter().any(|&(source, _)| {
        source == IVY_ALL_CONFS
            || hierarchy.contains(&source)
            || (source == WILDCARD && !mapping.iter().any(|(other, _)| other.strip_prefix('!') == Some(name)))
    })
}

fn copy<'a>(arena: &'a Bump, exclude: Exclude<'_>) -> Exclude<'a> {
    Exclude {
        group: exclude.group.map(|group| &*arena.alloc_str(group)),
        module: exclude.module.map(|module| &*arena.alloc_str(module)),
    }
}

fn file<'a>(arena: &'a Bump, artifact: &Published<'_>, version: &str) -> VariantFile<'a> {
    let (separator, classifier) = artifact.classifier.map_or(("", ""), |classifier| ("-", classifier));
    VariantFile {
        name: bumpalo::format!(in arena, "{}-{version}{separator}{classifier}.{}", artifact.name, artifact.ext)
            .into_bump_str(),
        url: "",
        ivy: Some(IvyArtifact {
            name: arena.alloc_str(artifact.name),
            kind: arena.alloc_str(artifact.kind),
            ext: arena.alloc_str(artifact.ext),
            classifier: artifact.classifier.map(|classifier| &*arena.alloc_str(classifier)),
        }),
        optional: false,
        fallback: None,
    }
}

fn dependency<'a>(arena: &'a Bump, dependency: &IvyDependency<'_>, from: &str, hierarchy: &[&str]) -> Dependency<'a> {
    Dependency {
        target: Target::Module {
            module: Coordinates {
                group: arena.alloc_str(dependency.group),
                name: arena.alloc_str(dependency.name),
            },
            version: Requested::Required(arena.alloc_str(dependency.revision)),
        },
        configuration: None,
        artifacts: ArenaVec::from_iter_in(
            scoped(dependency.artifacts, hierarchy).map(|artifact| Artifact {
                name: Some(arena.alloc_str(artifact.name)),
                kind: Some(arena.alloc_str(artifact.kind)),
                classifier: artifact.classifier.map(|classifier| &*arena.alloc_str(classifier)),
                extension: Some(arena.alloc_str(artifact.ext)),
            }),
            arena,
        )
        .into_bump_slice(),
        transitive: dependency.transitive,
        constraint: false,
        options: Options {
            changing: dependency.changing,
            pin: if dependency.force { Pin::Forced } else { Pin::Free },
            ivy: targets(arena, dependency.mapping, from, hierarchy),
            ..Options::default()
        },
        excludes: ArenaVec::from_iter_in(
            scoped(dependency.excludes, hierarchy).map(|exclude| copy(arena, exclude)),
            arena,
        )
        .into_bump_slice(),
        attributes: &[],
        capabilities: &[],
    }
}

impl Module<'_> {
    pub fn variant<'a>(&self, arena: &'a Bump, conf: &Conf<'_>) -> Variant<'a> {
        let mut hierarchy = ArenaVec::new_in(arena);
        conf::hierarchy(arena, self.confs, conf.name, &mut hierarchy);
        let hierarchy = hierarchy.into_bump_slice();
        let files = self
            .published
            .iter()
            .filter(|artifact| artifact.confs.iter().any(|name| hierarchy.contains(name)))
            .map(|artifact| file(arena, artifact, self.version));
        let dependencies = self
            .dependencies
            .iter()
            .filter(|ivy| included(ivy.mapping, conf.name, hierarchy))
            .map(|ivy| dependency(arena, ivy, conf.name, hierarchy));
        let excludes = scoped(self.excludes, hierarchy).map(|exclude| copy(arena, exclude));
        let excludes = ArenaVec::from_iter_in(excludes, arena).into_bump_slice();
        Variant {
            name: arena.alloc_str(conf.name),
            attributes: &[],
            dependencies: ArenaVec::from_iter_in(dependencies, arena).into_bump_slice(),
            files: ArenaVec::from_iter_in(files, arena).into_bump_slice(),
            capabilities: &[],
            ivy: Some(arena.alloc(IvyConfiguration {
                hierarchy,
                visible: conf.visible,
                transitive: conf.transitive,
                excludes,
            })),
        }
    }
}
