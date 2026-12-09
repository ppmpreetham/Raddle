use std::{
    iter,
    path::{Path, PathBuf},
};

use itertools::Either;

use raddle_model::{Build, ConfigurationId, Declared, FilePattern, Projects};

use super::{
    builder::{NodeId, Resolution, Visit},
    config::{
        JAR_EXTENSION, JAR_PACKAGINGS, LEGACY_CONFIGURATIONS, MODULE_SEPARATOR, PLACEHOLDER_END, PLACEHOLDER_START,
        POM_EXTENSION, VERIFICATION_DECLARATION, VERIFICATION_DOCS, VERIFICATION_LENIENT, VERIFICATION_OFF,
        VERIFICATION_ORIGIN, VERIFICATION_PROPERTY, VERIFICATION_ROOT, VERIFICATION_UNSUPPORTED,
    },
    descriptor::{Artifact, Coordinates, Metadata, VariantFile},
    error::{Failure, ResolveError, VerificationError},
    repository, transform, verification, xml,
};

mod verified;
mod written;

use verified::Sink;

pub enum File<'b> {
    Pattern(&'b Path, &'b FilePattern),
    Path(PathBuf),
}

pub fn into_files<'b: 'r, 'r>(
    resolution: Resolution<'r>,
    build: &'b Build,
    configuration: ConfigurationId,
) -> Result<Vec<File<'b>>, ResolveError> {
    let failed = |failure| ResolveError::Failed {
        configuration: build
            .configurations()
            .get(configuration)
            .display(build.projects())
            .to_string(),
        failure,
    };
    let resolution = resolution.into_failure().map_err(failed)?;
    let project = build.configurations().get(configuration).project();
    let registrations = transform::registrations(resolution.arena(), build.strategies().transforms(project));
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
                module_files(&resolution, node, (module, version, metadata), &mut sink)?;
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
                let kind = if metadata.maven.is_some() || variant.ivy.is_some() {
                    "configuration"
                } else {
                    "variant"
                };
                let types = variant.files.iter().map(file_type);
                let attributes = transform::typed(resolution.arena(), variant.attributes, types);
                let names = (
                    format_args!("{module}{MODULE_SEPARATOR}{version}"),
                    format_args!("{module}{MODULE_SEPARATOR}{version} {kind} {}", variant.name),
                );
                let selected = transform::select(&resolution, registrations, names, attributes)?;
                let start = sink.next_index();
                variant.files.iter().try_for_each(|file| {
                    variant_file(&resolution, metadata.repository, (module, version), file, &mut sink)
                })?;
                sink.transformed(start, selected);
                Ok(())
            }
            Visit::Unresolved => Ok(()),
        })
        .map_err(failed)?;
    let pending = sink.pending();
    let files = sink.verified(build, configuration)?;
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
                let outputs = transform::run(registrations, transformed, path, context).map_err(failed)?;
                applied.extend(outputs.into_iter().map(File::Path));
            }
            (_, file) => applied.push(file),
        }
    }
    Ok(applied)
}

fn legacy_type(packaging: &str) -> &str {
    let placeholder = packaging.starts_with(PLACEHOLDER_START) && packaging.ends_with(PLACEHOLDER_END);
    if packaging == POM_EXTENSION || JAR_PACKAGINGS.contains(&packaging) || placeholder {
        JAR_EXTENSION
    } else {
        packaging
    }
}

fn file_type<'r>(file: &VariantFile<'r>) -> &'r str {
    file.ivy.map_or_else(|| transform::extension(file.name), |ivy| ivy.kind)
}

fn module_files<'r>(
    resolution: &Resolution<'r>,
    node: NodeId,
    (module, version, metadata): (Coordinates<'r>, &'r str, &'r Metadata<'r>),
    sink: &mut Sink<'_, 'r>,
) -> Result<(), Failure> {
    let mut artifacts = resolution.artifacts(node).map(Some).peekable();
    if artifacts.peek().is_some() {
        return artifacts.try_for_each(|artifact| module_file(resolution, metadata, (module, version), artifact, sink));
    }
    if metadata.relocated {
        return Ok(());
    }
    match metadata.files {
        Some(declared) => declared
            .iter()
            .try_for_each(|file| variant_file(resolution, metadata.repository, (module, version), file, sink)),
        None => module_file(resolution, metadata, (module, version), None, sink),
    }
}

fn variant_file<'r>(
    resolution: &Resolution<'_>,
    repository: usize,
    (module, version): (Coordinates<'r>, &'r str),
    file: &VariantFile<'r>,
    sink: &mut Sink<'_, 'r>,
) -> Result<(), Failure> {
    let lookup = |file: &VariantFile<'_>| {
        resolution.find(repository, (module.group, module.name, version), |root| {
            repository::variant_file(root, module.group, module.name, version, file)
        })
    };
    let found = match (lookup(file)?, file.fallback) {
        (Err(mut locations), Some(fallback)) => lookup(&VariantFile {
            name: fallback,
            url: fallback,
            fallback: None,
            ..*file
        })?
        .map(|path| (path, fallback))
        .map_err(|more| {
            locations.extend(more);
            locations
        }),
        (found, _) => found.map(|path| (path, file.name)),
    };
    match found {
        Ok((path, name)) => {
            sink.push((path, name), (module, version, repository));
            Ok(())
        }
        Err(_) if file.optional => Ok(()),
        Err(locations) => Err(Failure::Artifact {
            file: file.name.to_owned(),
            notation: format!("{module}{MODULE_SEPARATOR}{version}"),
            locations,
        }),
    }
}

fn module_file<'r>(
    resolution: &Resolution<'r>,
    metadata: &Metadata<'_>,
    (module, version): (Coordinates<'r>, &'r str),
    artifact: Option<Artifact<'_>>,
    sink: &mut Sink<'_, 'r>,
) -> Result<(), Failure> {
    let classifier = artifact.and_then(|artifact| artifact.classifier);
    let extension = artifact.and_then(|artifact| artifact.extension);
    let optional = artifact.is_none() && metadata.packaging == POM_EXTENSION;
    let found = resolution.find(metadata.repository, (module.group, module.name, version), |root| {
        repository::artifacts(
            root,
            module.group,
            module.name,
            version,
            classifier,
            extension.unwrap_or(JAR_EXTENSION),
        )
    })?;
    match found {
        Ok(path) => {
            let (separator, classifier) = classifier.map_or(("", ""), |classifier| ("-", classifier));
            let extension = extension.unwrap_or(JAR_EXTENSION);
            let name = bumpalo::format!(in resolution.arena(), "{}-{}{}{}.{}", module.name, version, separator, classifier, extension);
            sink.push((path, name.into_bump_str()), (module, version, metadata.repository));
            Ok(())
        }
        Err(_) if optional => Ok(()),
        Err(candidates) => Err(Failure::Artifact {
            file: candidates
                .first()
                .map_or_default(|candidate| candidate.file_name().to_owned()),
            notation: format!("{module}{MODULE_SEPARATOR}{version}"),
            locations: candidates,
        }),
    }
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
