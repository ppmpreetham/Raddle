use std::path::{Path, PathBuf};

use raddle_model::{Build, ConfigurationId, Declared, FilePattern};

use super::{
    builder::{Resolution, Visit},
    config::{JAR_EXTENSION, MODULE_SEPARATOR, POM_EXTENSION},
    descriptor::{Artifact, Coordinates, Metadata, VariantFile},
    error::{Failure, ResolveError},
    repository,
};

pub enum File<'b> {
    Pattern(&'b Path, &'b FilePattern),
    Path(PathBuf),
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
    let mut files = Vec::new();
    resolution
        .nodes()
        .try_for_each(|(node, visit)| match visit {
            Visit::Configuration { configuration, root } => {
                declared_files(build, configuration, &mut files);
                if !root {
                    project_files(build, configuration, &mut files);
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
                            variant_file(&resolution, metadata.repository, (module, version), file, &mut files)
                        }),
                        None => module_file(&resolution, metadata, (module, version), None, &mut files),
                    };
                }
                artifacts.try_for_each(|artifact| {
                    module_file(&resolution, metadata, (module, version), artifact, &mut files)
                })
            }
            Visit::Variant {
                module,
                version,
                repository,
                variant,
            } => variant
                .files
                .iter()
                .try_for_each(|file| variant_file(&resolution, repository, (module, version), file, &mut files)),
            Visit::Unresolved => Ok(()),
        })
        .map_err(failed)?;
    Ok(files)
}

fn variant_file(
    resolution: &Resolution<'_>,
    repository: usize,
    (module, version): (Coordinates<'_>, &str),
    file: &VariantFile<'_>,
    files: &mut Vec<File<'_>>,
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
        .map_err(|more| {
            locations.extend(more);
            locations
        }),
        (found, _) => found,
    };
    match found {
        Ok(path) => {
            files.push(File::Path(path));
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

fn module_file(
    resolution: &Resolution<'_>,
    metadata: &Metadata<'_>,
    (module, version): (Coordinates<'_>, &str),
    artifact: Option<Artifact<'_>>,
    files: &mut Vec<File<'_>>,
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
            files.push(File::Path(path));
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
