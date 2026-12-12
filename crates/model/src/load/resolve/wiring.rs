use std::iter;

use itertools::Either;

use super::{Configurations, ConfigurationId, FileSource, TaskId, TaskSpec, dependency::Declared};

pub fn wired(spec: &TaskSpec, configurations: &Configurations) -> impl Iterator<Item = TaskId> {
    spec.inputs().chain(spec.sources()).flat_map(|source| match source {
        FileSource::Pattern(_) => Either::Left(None.into_iter()),
        FileSource::Outputs(task) => Either::Left(Some(*task).into_iter()),
        FileSource::Configuration(configuration) => {
            Either::Right(build_dependencies(configurations, *configuration).into_iter())
        }
    })
}

fn build_dependencies(configurations: &Configurations, id: ConfigurationId) -> Vec<TaskId> {
    let mut seen = Vec::new();
    let mut pending = vec![id];
    let mut tasks = Vec::new();
    while let Some(next) = pending.pop() {
        if seen.contains(&next) {
            continue;
        }
        seen.push(next);
        configurations.dependencies(next).for_each(|dependency| {
            if let Declared::Project(project, target, _) = dependency {
                let targets = target.map_or_else(
                    || Either::Right(configurations.variants(project)),
                    |target| Either::Left(iter::once(target)),
                );
                targets.for_each(|target| {
                    tasks.extend(configurations.artifacts(target));
                    if configurations.get(target).is_transitive() {
                        pending.push(target);
                    }
                });
            }
        });
    }
    tasks
}
