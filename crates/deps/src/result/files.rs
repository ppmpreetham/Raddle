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
    descriptor::{Artifact, Coordinates, Metadata, Variant, VariantFile},
    error::{Failure, Required, ResolveError, VerificationError},
    repository, required, transform, verification, xml,
};

mod located;
mod verified;
mod written;

use located::{descriptors, file_type, legacy_type, module_files, variant_file, variant_kind};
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
    let paths = required::paths(&resolution, build, configuration);
    let failed = |failure, paths| ResolveError::Failed {
        configuration: build
            .configurations()
            .get(configuration)
            .display(build.projects())
            .to_string()
            .into_boxed_str(),
        failure: Required { failure, paths },
    };
    let resolution = resolution.into_failure().map_err(|failure| failed(failure, paths))?;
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
                let explicit = resolution.artifacts(node).next().is_some();
                let types = match (explicit, metadata.files) {
                    (true, _) => Either::Left(Either::Left(
                        resolution
                            .artifacts(node)
                            .map(|artifact| artifact.extension.unwrap_or(JAR_EXTENSION)),
                    )),
                    (false, Some(declared)) => Either::Left(Either::Right(declared.iter().map(file_type))),
                    (false, None) => Either::Right(iter::once(legacy_type(metadata.packaging))),
                };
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
                let types = variant.files.iter().map(file_type);
                let attributes = transform::typed(resolution.arena(), variant.attributes, types);
                let names = (
                    format_args!("{module}{MODULE_SEPARATOR}{version}"),
                    format_args!("{module}{MODULE_SEPARATOR}{version} {kind} {}", variant.name),
                );
                let selected = transform::select(&resolution, registrations, names, attributes)?;
                let start = sink.next_index();
                variant.files.iter().try_for_each(|file| {
                    variant_file(
                        (&resolution, signing),
                        metadata.repository,
                        (module, version),
                        file,
                        &mut sink,
                    )
                })?;
                sink.transformed(start, selected);
                Ok(())
            }
            Visit::Unresolved => Ok(()),
        })
        .map_err(|failure| failed(failure, Box::default()))?;
    let pending = sink.pending();
    let files = sink.verified(
        (build, configuration, session),
        document.as_ref(),
        |coordinates, file, repository| {
            resolution.signature(repository, coordinates, |root| descriptors(root, coordinates, file))
        },
        |url, id| resolution.key(url, id),
    )?;
    applied(files, &pending, registrations, (build, project)).map_err(|failure| failed(failure, Box::default()))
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
            Declared::Module { .. } | Declared::Project(_) | Declared::Constraint { .. } => None,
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
