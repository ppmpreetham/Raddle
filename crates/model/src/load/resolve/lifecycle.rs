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
    let edges = projects
        .ids()
        .flat_map(|project| needs(project).map(move |target| (project, target)))
        .collect::<Vec<_>>();
    projects.ids().for_each(|project| {
        if let Some(task) = named(project, BUILD_NEEDED) {
            let needed = edges
                .iter()
                .filter(|&&(from, _)| from == project)
                .filter_map(|&(_, target)| named(target, BUILD_NEEDED));
            relations[task][Relation::DependsOn].extend(needed);
        }
        if let Some(task) = named(project, BUILD_DEPENDENTS) {
            let dependents = edges
                .iter()
                .filter(|&&(_, target)| target == project)
                .filter_map(|&(from, _)| named(from, BUILD_DEPENDENTS));
            relations[task][Relation::DependsOn].extend(dependents);
        }
    });
}
