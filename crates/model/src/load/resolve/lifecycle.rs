use typed_index_collections::TiSlice;

use super::{
    Configurations, ProjectId, Projects, Relation, TaskId,
    config::{BUILD_DEPENDENTS, BUILD_NEEDED, TEST_RUNTIME_CLASSPATH},
    dependency::Declared,
    file::Relations,
};

pub fn link(
    (projects, configurations): (&Projects, &Configurations),
    named: impl Fn(ProjectId, &str) -> Option<TaskId>,
    relations: &mut TiSlice<TaskId, Relations>,
) {
    let needs = |project: ProjectId| {
        configurations
            .of(project)
            .filter(|&id| configurations.get(id).name() == TEST_RUNTIME_CLASSPATH)
            .flat_map(|id| configurations.dependencies(id))
            .filter_map(move |dependency| match dependency {
                Declared::Project(target, ..) if target != project => Some(target),
                Declared::Project(..)
                | Declared::ProjectConstraint(..)
                | Declared::Module { .. }
                | Declared::Files(_)
                | Declared::Constraint { .. } => None,
            })
    };
    let mut needed = projects
        .ids()
        .flat_map(|project| needs(project).map(move |target| (project, target)))
        .collect::<Vec<_>>();
    needed.sort_unstable();
    needed.dedup();
    let mut dependents = needed.iter().map(|&(from, target)| (target, from)).collect::<Vec<_>>();
    dependents.sort_unstable();
    projects.ids().for_each(|project| {
        [(BUILD_NEEDED, &needed), (BUILD_DEPENDENTS, &dependents)]
            .into_iter()
            .for_each(|(name, edges)| {
                if let Some(task) = named(project, name) {
                    let tasks = related(edges, project).filter_map(|other| named(other, name));
                    relations[task][Relation::DependsOn].extend(tasks);
                }
            });
    });
}

fn related(edges: &[(ProjectId, ProjectId)], project: ProjectId) -> impl Iterator<Item = ProjectId> {
    let start = edges.partition_point(|&(from, _)| from < project);
    let end = edges.partition_point(|&(from, _)| from <= project);
    edges[start..end].iter().map(|&(_, other)| other)
}
