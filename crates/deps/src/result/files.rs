use std::path::{Path, PathBuf};

use raddle_model::{Build, ConfigurationId, Declared, FilePattern, Projects};

use super::{
    builder::{Resolution, Visit},
    config::{
        JAR_EXTENSION, MODULE_SEPARATOR, POM_EXTENSION, VERIFICATION_LENIENT, VERIFICATION_OFF, VERIFICATION_PROPERTY,
    },
    descriptor::{Artifact, Coordinates, Metadata, VariantFile},
    error::{Failure, ResolveError},
    repository,
    verification::{Failed, Verification, render},
};

pub enum File<'b> {
    Pattern(&'b Path, &'b FilePattern),
    Path(PathBuf),
}

struct Origin<'r> {
    index: usize,
    name: String,
    module: Coordinates<'r>,
    version: &'r str,
    repository: usize,
}

#[derive(Default)]
struct Sink<'b, 'r> {
    files: Vec<File<'b>>,
    origins: Vec<Origin<'r>>,
}

impl<'r> Sink<'_, 'r> {
    fn push(
        &mut self,
        (path, name): (PathBuf, String),
        (module, version, repository): (Coordinates<'r>, &'r str, usize),
    ) {
        self.origins.push(Origin {
            index: self.files.len(),
            name,
            module,
            version,
            repository,
        });
        self.files.push(File::Path(path));
    }
}

fn verified(build: &Build, configuration: ConfigurationId, sink: &Sink<'_, '_>) -> Result<(), ResolveError> {
    let configurations = build.configurations();
    let title = configurations.get(configuration).display(build.projects()).to_string();
    let mode = build.properties().build_option(VERIFICATION_PROPERTY);
    if mode == Some(VERIFICATION_OFF) {
        return Ok(());
    }
    let Some(verification) =
        Verification::load(build.projects().dir(Projects::ROOT)).map_err(ResolveError::Verification)?
    else {
        return Ok(());
    };
    let names = configurations.repository_names(configurations.get(configuration).project());
    let failures = sink
        .origins
        .iter()
        .filter_map(|origin| {
            let File::Path(path) = &sink.files[origin.index] else {
                return None;
            };
            let (module, version) = (origin.module, origin.version);
            let problem = verification.verify((module.group, module.name, version), &origin.name, path)?;
            Some(Failed {
                artifact: format!("{} ({module}{MODULE_SEPARATOR}{version})", origin.name),
                repository: names.get(origin.repository).map_or_default(String::as_str),
                problem,
            })
        })
        .collect::<Vec<_>>();
    if failures.is_empty() || mode == Some(VERIFICATION_LENIENT) {
        return Ok(());
    }
    Err(ResolveError::Verification(render(&title, &failures)))
}

pub fn into_files<'b>(
    resolution: Resolution<'_>,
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
    let mut sink = Sink::default();
    resolution
        .nodes()
        .try_for_each(|(node, visit)| match visit {
            Visit::Configuration { configuration, root } => {
                declared_files(build, configuration, &mut sink.files);
                if !root {
                    project_files(build, configuration, &mut sink.files);
                }
                Ok(())
            }
            Visit::Module {
                module,
                version,
                metadata,
            } => {
                let mut artifacts = resolution.artifacts(node).map(Some).peekable();
                if artifacts.peek().is_none() {
                    if metadata.relocated {
                        return Ok(());
                    }
                    return match metadata.files {
                        Some(declared) => declared.iter().try_for_each(|file| {
                            variant_file(&resolution, metadata.repository, (module, version), file, &mut sink)
                        }),
                        None => module_file(&resolution, metadata, (module, version), None, &mut sink),
                    };
                }
                artifacts
                    .try_for_each(|artifact| module_file(&resolution, metadata, (module, version), artifact, &mut sink))
            }
            Visit::Variant {
                module,
                version,
                repository,
                variant,
            } => variant
                .files
                .iter()
                .try_for_each(|file| variant_file(&resolution, repository, (module, version), file, &mut sink)),
            Visit::Unresolved => Ok(()),
        })
        .map_err(failed)?;
    verified(build, configuration, &sink)?;
    Ok(sink.files)
}

fn variant_file<'r>(
    resolution: &Resolution<'_>,
    repository: usize,
    (module, version): (Coordinates<'r>, &'r str),
    file: &VariantFile<'_>,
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
            sink.push((path, name.to_owned()), (module, version, repository));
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
    resolution: &Resolution<'_>,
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
    let name = |extension: &str| {
        let classifier = classifier.map_or_default(|classifier| format!("-{classifier}"));
        format!("{}-{version}{classifier}.{extension}", module.name)
    };
    match found {
        Ok(path) => {
            sink.push(
                (path, name(extension.unwrap_or(JAR_EXTENSION))),
                (module, version, metadata.repository),
            );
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

fn declared_files<'b>(build: &'b Build, configuration: ConfigurationId, files: &mut Vec<File<'b>>) {
    let configurations = build.configurations();
    let dir = build.projects().dir(configurations.get(configuration).project());
    files.extend(
        configurations
            .dependencies(configuration)
            .filter_map(|dependency| match dependency {
                Declared::Files(patterns) => Some(patterns),
                Declared::Module { .. } | Declared::Project(_) | Declared::Constraint { .. } => None,
            })
            .flatten()
            .map(|pattern| File::Pattern(dir, pattern)),
    );
}

fn project_files<'b>(build: &'b Build, configuration: ConfigurationId, files: &mut Vec<File<'b>>) {
    let (configurations, tasks) = (build.configurations(), build.tasks());
    configurations.artifacts(configuration).for_each(|task| {
        let dir = build.projects().dir(tasks.project(task));
        files.extend(tasks.spec(task).outputs().map(|pattern| File::Pattern(dir, pattern)));
    });
}
