use std::{
    iter,
    path::{Path, PathBuf},
};

use itertools::Either;

use raddle_model::{Build, ConfigurationId, Declared, FilePattern, ProjectId, Projects};

use super::{
    builder::{NodeId, Resolution, Visit},
    config::{
        JAR_EXTENSION, JAR_PACKAGINGS, LEGACY_CONFIGURATIONS, MODULE_EXTENSION, MODULE_SEPARATOR, PLACEHOLDER_END,
        PLACEHOLDER_START, POM_EXTENSION, VERIFICATION_DECLARATION, VERIFICATION_DOCS, VERIFICATION_LENIENT,
        VERIFICATION_OFF, VERIFICATION_ORIGIN, VERIFICATION_PROPERTY, VERIFICATION_ROOT, VERIFICATION_UNSUPPORTED,
    },
    descriptor::{Artifact, Coordinates, IvyArtifact, Metadata, Variant, VariantFile},
    error::Failure,
    repository,
    required::{self, ResolveError, VerificationError},
    transform, verification, xml,
};

mod located;
mod verified;
mod written;

use located::{descriptors, file_type, legacy_type, module_files, variant_files, variant_kind};
use verified::Sink;

pub enum File<'b> {
    Pattern(&'b Path, &'b FilePattern),
    Path(PathBuf),
}

pub fn into_files<'b: 'r, 'r>(
    resolution: Resolution<'r>,
    build: &'b Build,
    (configuration, session): (ConfigurationId, &verification::Session),
) -> Result<Vec<File<'b>>, ResolveError> {
    let failed = |failures| required::failed(build, configuration, failures);
    let resolution = required::failures(resolution, build, configuration).map_err(failed)?;
    let project = build.configurations().get(configuration).project();
    let registrations = transform::registrations(resolution.arena(), build.strategies().transforms(project));
    let text = verified::text(build)?;
    let document = text.as_deref().map(verification::parse).transpose()?;
    let signing =
        document.as_ref().is_some_and(verification::signs) && build.properties().writes().verification.is_empty();
    let mut sink = Sink::default();
    resolution
        .nodes()
        .try_for_each(|(node, visit)| match visit {
            Visit::Configuration { configuration, root } => {
                sink.extend(declared_files(build, configuration));
                if !root {
                    sink.extend(project_files(build, configuration));
                }
                Ok(())
            }
            Visit::Module {
                module,
                version,
                metadata,
            } => {
                sink.read(metadata);
                let requested = resolution
                    .artifacts(node)
                    .map(|artifact| artifact.kind.or(artifact.extension).unwrap_or(JAR_EXTENSION));
                let plain = resolution.plain(node);
                let types = match (plain, metadata.files) {
                    (false, _) => Either::Left(iter::empty()),
                    (true, Some(declared)) => Either::Right(Either::Left(declared.iter().map(file_type))),
                    (true, None) => Either::Right(Either::Right(iter::once(legacy_type(metadata.packaging)))),
                };
                let types = requested.chain(types);
                let attributes = transform::typed(resolution.arena(), &[], types);
                let names = (
                    format_args!("{module}{MODULE_SEPARATOR}{version}"),
                    format_args!(
                        "{module}{MODULE_SEPARATOR}{version} configuration {}",
                        LEGACY_CONFIGURATIONS[0]
                    ),
                );
                let selected = transform::select(&resolution, registrations, names, attributes)?;
                let start = sink.next_index();
                module_files((&resolution, signing), node, (module, version, metadata), &mut sink)?;
                sink.transformed(start, selected);
                Ok(())
            }
            Visit::Variant {
                module,
                version,
                metadata,
                variant,
            } => {
                sink.read(metadata);
                let kind = variant_kind(metadata, variant);
                let own = (variant.ivy.is_none() || resolution.plain(node)).then_some(variant.files);
                let requested = variant.ivy.and(Some(resolution.artifacts(node))).into_iter().flatten();
                let types = own
                    .into_iter()
                    .flatten()
                    .map(file_type)
                    .chain(requested.map(|artifact| artifact.kind.or(artifact.extension).unwrap_or(JAR_EXTENSION)));
                let attributes = transform::typed(resolution.arena(), variant.attributes, types);
                let names = (
                    format_args!("{module}{MODULE_SEPARATOR}{version}"),
                    format_args!("{module}{MODULE_SEPARATOR}{version} {kind} {}", variant.name),
                );
                let selected = transform::select(&resolution, registrations, names, attributes)?;
                let start = sink.next_index();
                variant_files(
                    (&resolution, signing),
                    node,
                    (module, version, metadata, variant),
                    &mut sink,
                )?;
                sink.transformed(start, selected);
                Ok(())
            }
            Visit::Unresolved => Ok(()),
        })
        .map_err(|failure| failed(required::single(failure)))?;
    let pending = sink.pending();
    let files = sink.verified(
        (build, configuration, session),
        document.as_ref(),
        |coordinates, file, repository| {
            resolution.signature(repository, coordinates, |root| descriptors(root, coordinates, file))
        },
        |url, id| resolution.key(url, id),
    )?;
    applied(files, &pending, registrations, (build, project)).map_err(|failure| failed(required::single(failure)))
}

fn applied<'b>(
    files: Vec<File<'b>>,
    pending: &[transform::Pending<'_>],
    registrations: &[transform::Registration<'_>],
    (build, project): (&Build, ProjectId),
) -> Result<Vec<File<'b>>, Failure> {
    if pending.is_empty() {
        return Ok(files);
    }
    let root = transform::root(build.properties().gradle_user_home());
    let context = (root.as_path(), build.projects().dir(project));
    let mut pending = pending.iter().peekable();
    let mut applied = Vec::with_capacity(files.len());
    for (index, file) in files.into_iter().enumerate() {
        match (pending.next_if(|&&(at, ..)| at == index), file) {
            (Some(transformed), File::Path(path)) => {
                applied.extend(
                    transform::run(registrations, transformed, path, context)?
                        .into_iter()
                        .map(File::Path),
                );
            }
            (_, file) => applied.push(file),
        }
    }
    Ok(applied)
}

fn declared_files(build: &Build, configuration: ConfigurationId) -> impl Iterator<Item = File<'_>> {
    let configurations = build.configurations();
    let dir = build.projects().dir(configurations.get(configuration).project());
    configurations
        .dependencies(configuration)
        .filter_map(|dependency| match dependency {
            Declared::Files(patterns) => Some(patterns),
            Declared::Module { .. }
            | Declared::Project(..)
            | Declared::ProjectConstraint(..)
            | Declared::Constraint { .. } => None,
        })
        .flatten()
        .map(move |pattern| File::Pattern(dir, pattern))
}

fn project_files(build: &Build, configuration: ConfigurationId) -> impl Iterator<Item = File<'_>> {
    let tasks = build.tasks();
    build.configurations().artifacts(configuration).flat_map(move |task| {
        let dir = build.projects().dir(tasks.project(task));
        tasks
            .spec(task)
            .outputs()
            .map(move |pattern| File::Pattern(dir, pattern))
    })
}
