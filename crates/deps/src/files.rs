use std::path::{Path, PathBuf};

use raddle_model::{ConfigurationId, Declared, FilePattern};

use super::{
    config::{JAR_EXTENSION, MODULE_SEPARATOR, POM_EXTENSION},
    error::{Failure, ResolveError},
    graph::{Component, NodeId, Request, Resolution, Version},
    repository,
};

pub enum File<'b> {
    Pattern(&'b Path, &'b FilePattern),
    Path(PathBuf),
}

impl<'b> Resolution<'b> {
    pub fn into_files(mut self, configuration: ConfigurationId) -> Result<Vec<File<'b>>, ResolveError> {
        let build = self.store.build;
        let failed = |failure| ResolveError::Failed {
            configuration: build
                .configurations()
                .display(build.projects(), configuration)
                .to_string(),
            failure,
        };
        if let Some(failure) = self.graph.edges.iter().flatten().find_map(|edge| edge.outcome.err()) {
            return Err(failed(self.store.failures.swap_remove(failure)));
        }
        let mut files = Vec::new();
        self.graph
            .components
            .iter()
            .enumerate()
            .try_for_each(|(node, &component)| match component {
                Component::Root(configuration) => {
                    self.declared_files(configuration, &mut files);
                    Ok(())
                }
                Component::Project(configuration) => {
                    self.declared_files(configuration, &mut files);
                    self.project_files(configuration, &mut files);
                    Ok(())
                }
                Component::Module { request, version } => self.module_files(node, request, version, &mut files),
            })
            .map_err(failed)?;
        Ok(files)
    }

    fn declared_files(&self, configuration: ConfigurationId, files: &mut Vec<File<'b>>) {
        let build = self.store.build;
        let configurations = build.configurations();
        let dir = build.projects().dir(configurations.get(configuration).project());
        files.extend(
            configurations
                .dependencies(configuration)
                .filter_map(|dependency| match dependency {
                    Declared::Files(patterns) => Some(patterns),
                    Declared::Module(_) | Declared::Library { .. } | Declared::Project(_) => None,
                })
                .flatten()
                .map(|pattern| File::Pattern(dir, pattern)),
        );
    }

    fn project_files(&self, configuration: ConfigurationId, files: &mut Vec<File<'b>>) {
        let build = self.store.build;
        let (configurations, tasks) = (build.configurations(), build.tasks());
        configurations.artifacts(configuration).for_each(|task| {
            let dir = build.projects().dir(tasks.project(task));
            files.extend(tasks.spec(task).outputs().map(|pattern| File::Pattern(dir, pattern)));
        });
    }

    fn module_files(
        &self,
        node: NodeId,
        request: Request<'b>,
        version: Version<'b>,
        files: &mut Vec<File<'b>>,
    ) -> Result<(), Failure> {
        let version = self.store.version(version);
        let module = self.store.view(request);
        let Some(metadata) = self.graph.loaded[node].map(|index| &self.store.metadata[index]) else {
            return Ok(());
        };
        let repository = &self.store.repositories[metadata.repository];
        let requested = &self.graph.artifacts[node];
        let artifacts = requested
            .iter()
            .map(|&artifact| {
                let view = self.store.view(artifact);
                (view.classifier, view.extension)
            })
            .chain(requested.is_empty().then_some((None, None)));
        artifacts.into_iter().try_for_each(|(classifier, extension)| {
            let optional = classifier.is_none() && extension.is_none() && metadata.packaging == POM_EXTENSION;
            let candidates = repository::artifacts(
                repository,
                module.group,
                module.name,
                version,
                classifier,
                extension.unwrap_or(JAR_EXTENSION),
            );
            match candidates.iter().position(|candidate| candidate.is_file()) {
                Some(found) => {
                    files.extend(candidates.into_iter().nth(found).map(File::Path));
                    Ok(())
                }
                None if optional => Ok(()),
                None => Err(Failure::Artifact {
                    file: candidates
                        .first()
                        .and_then(|candidate| candidate.file_name())
                        .map_or_default(|name| name.to_string_lossy().into_owned()),
                    notation: format!(
                        "{}{MODULE_SEPARATOR}{}{MODULE_SEPARATOR}{version}",
                        module.group, module.name
                    ),
                    locations: candidates,
                }),
            }
        })
    }
}
