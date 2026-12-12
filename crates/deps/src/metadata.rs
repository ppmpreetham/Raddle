use std::{
    fmt,
    fs::{self, File},
    io,
    path::Path,
};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::MetadataSource;

mod derive;
mod ivy;
mod maven;
mod module;
mod pom;
mod rules;

pub use derive::derived;
pub use rules::apply as ruled;

use super::{
    config::{
        self, DEFAULT_STATUS_SCHEME, GRADLE_METADATA_MARKERS, INTEGRATION_STATUS, JAR_EXTENSION, MODULE_EXTENSION,
        MODULE_SEPARATOR, PARENT_DEPTH, POM_EXTENSION, RELEASE_STATUS, RUNTIME_SCOPES, SNAPSHOT_MARKER,
        SNAPSHOT_SUFFIX,
    },
    descriptor::{self, Coordinates, Dependency, Descriptor, Metadata, Options, Target},
    error::{self, Broken, Failure},
    repository::{self, Repositories, Root},
    version::{self, Requested},
};

pub fn located<'a>(
    repositories: &Repositories<'_>,
    arena: &'a Bump,
    module: Coordinates<'_>,
    (version, rejected): (&str, bool),
) -> Result<&'a Metadata<'a>, Failure> {
    locate(repositories, arena, module, (version, rejected)).map_err(|failure| {
        let notation = || format!("{module}{MODULE_SEPARATOR}{version}");
        failure.offline_version(notation).resolving(notation)
    })
}

fn sourced(declared: &[MetadataSource], root: Root<'_>, source: MetadataSource) -> bool {
    if declared.is_empty() {
        matches!(
            (source, root),
            (
                MetadataSource::Descriptor,
                Root::Maven(_) | Root::Remote(_) | Root::Ivy(_)
            ) | (MetadataSource::Artifact, Root::Flat(_))
        )
    } else {
        declared.contains(&source)
    }
}

fn snapshot<'a>(arena: &'a Bump, metadata: &'a Metadata<'a>, unique: Option<&'a str>) -> &'a Metadata<'a> {
    match unique {
        Some(_) => arena.alloc(Metadata {
            snapshot: unique,
            ..*metadata
        }),
        None => metadata,
    }
}

fn locate<'a>(
    repositories: &Repositories<'_>,
    arena: &'a Bump,
    module: Coordinates<'_>,
    (version, rejected): (&str, bool),
) -> Result<&'a Metadata<'a>, Failure> {
    let Coordinates { group, name } = module;

    let mut locations = Vec::new();
    for (index, root) in repositories.roots_for((group, name), Some(version)) {
        let root = root?;
        let unique = repositories.snapshot((index, root), (group, name, version), (arena, &mut locations))?;
        let file = unique.unwrap_or(version);
        let declared = repositories.sources(index);
        let has = |source| sourced(declared, root, source);
        if has(MetadataSource::GradleMetadata) {
            let candidates = repository::module(root, group, name, file);
            for candidate in &candidates {
                if let Some(path) = repositories
                    .fetch(index, candidate, (group, name, version))?
                    .filter(|_| !rejected)
                {
                    return module_metadata(arena, (index, module, version), &path)
                        .map(|metadata| snapshot(arena, metadata, unique));
                }
            }
            locations.extend(candidates);
        }
        let redirect = !has(MetadataSource::IgnoreRedirection);
        let descriptors = if has(MetadataSource::Descriptor) {
            repository::ivy_descriptors(root, group, name, version)
        } else {
            Some(Vec::new())
        };
        if let Some(candidates) = descriptors {
            for candidate in &candidates {
                if let Some(path) = repositories
                    .fetch(index, candidate, (group, name, version))?
                    .filter(|_| !rejected)
                {
                    return redirect
                        .then(|| redirected(repositories, root, arena, (index, module, (version, file)), &path))
                        .flatten()
                        .unwrap_or_else(|| ivy::read(repositories, arena, (index, &path), (group, name, version)));
                }
            }
            locations.extend(candidates);
        } else if let Some(location) = repository::pom(root, group, name, file) {
            if let Some(path) = repositories
                .fetch(index, &location, (group, name, version))?
                .filter(|_| !rejected)
            {
                return redirect
                    .then(|| redirected(repositories, root, arena, (index, module, (version, file)), &path))
                    .flatten()
                    .unwrap_or_else(|| maven::pom(repositories, arena, index, path.into_owned(), 0))
                    .map(|metadata| snapshot(arena, metadata, unique));
            }
            locations.push(location);
        }
        if !has(MetadataSource::Artifact) {
            continue;
        }
        let candidates = repository::artifacts(root, group, name, file, None, JAR_EXTENSION);
        let found = candidates.iter().try_fold(false, |found, candidate| {
            Ok::<_, Failure>(
                found || repositories.fetch(index, candidate, (group, name, version))?.is_some() && !rejected,
            )
        })?;
        if found {
            return Ok(arena.alloc(Metadata {
                repository: index,
                changing: version.ends_with(SNAPSHOT_SUFFIX),
                status: maven::maven_status(if unique.is_some() { SNAPSHOT_SUFFIX } else { version }),
                status_scheme: &DEFAULT_STATUS_SCHEME,
                packaging: JAR_EXTENSION,
                dependencies: &[],
                capabilities: &[],
                files: None,
                maven: None,
                relocated: false,
                descriptors: &[],
                attributes: &[],
                snapshot: unique,
                variants: &[],
            }));
        }
        locations.extend(candidates);
    }
    Err(Failure::NotFound {
        notation: format!("{group}{MODULE_SEPARATOR}{name}{MODULE_SEPARATOR}{version}"),
        locations,
    })
}

fn redirected<'a>(
    repositories: &Repositories<'_>,
    root: Root<'_>,
    arena: &'a Bump,
    (repository, module, (version, file)): (usize, Coordinates<'_>, (&str, &str)),
    pom: &Path,
) -> Option<Result<&'a Metadata<'a>, Failure>> {
    let text = fs::read_to_string(pom).ok()?;
    let marked = text
        .split("<!--")
        .skip(1)
        .filter_map(|rest| rest.split_once("-->"))
        .any(|(comment, _)| GRADLE_METADATA_MARKERS.iter().any(|marker| comment.contains(marker)));
    if !marked {
        return None;
    }
    repository::module(root, module.group, module.name, file)
        .iter()
        .find_map(|location| {
            repositories
                .fetch(repository, location, (module.group, module.name, version))
                .transpose()
        })
        .map(|path| path.and_then(|path| module_metadata(arena, (repository, module, version), &path)))
}

fn module_metadata<'a>(
    arena: &'a Bump,
    (repository, module, version): (usize, Coordinates<'_>, &str),
    path: &Path,
) -> Result<&'a Metadata<'a>, Failure> {
    let module = Coordinates {
        group: arena.alloc_str(module.group),
        name: arena.alloc_str(module.name),
    };
    let version = &*arena.alloc_str(version);
    let coordinates = (module.group, module.name, version);
    let file = format_args!("{}-{version}.{MODULE_EXTENSION}", module.name);
    let descriptors = ArenaVec::from_iter_in(described(arena, coordinates, file, path), arena).into_bump_slice();
    module::parse(arena, path, module, version)
        .map(|(variants, status, attributes)| {
            &*arena.alloc(Metadata {
                repository,
                changing: version.ends_with(SNAPSHOT_SUFFIX),
                status: status.unwrap_or(INTEGRATION_STATUS),
                status_scheme: &DEFAULT_STATUS_SCHEME,
                packaging: JAR_EXTENSION,
                dependencies: &[],
                capabilities: &[],
                files: None,
                maven: None,
                relocated: false,
                descriptors,
                attributes,
                snapshot: None,
                variants,
            })
        })
        .map_err(|message| {
            Failure::Broken(Broken::ModuleMetadata {
                path: path.to_path_buf(),
                message,
            })
        })
}

fn described<'a>(
    arena: &'a Bump,
    (group, name, version): (&str, &str, &str),
    file: fmt::Arguments<'_>,
    path: &Path,
) -> Option<Descriptor<'a>> {
    let path = path.to_str()?;
    Some((
        (arena.alloc_str(group), arena.alloc_str(name), arena.alloc_str(version)),
        bumpalo::format!(in arena, "{}", file).into_bump_str(),
        arena.alloc_str(path),
    ))
}

fn read_in<'a>(arena: &'a Bump, path: &Path) -> io::Result<&'a str> {
    let mut file = File::open(path)?;
    let size = file
        .metadata()
        .map_or(0, |metadata| usize::try_from(metadata.len()).unwrap_or(0));
    let mut bytes = ArenaVec::with_capacity_in(size, arena);
    io::copy(&mut file, &mut bytes)?;
    bumpalo::collections::String::from_utf8(bytes)
        .map(bumpalo::collections::String::into_bump_str)
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
}
