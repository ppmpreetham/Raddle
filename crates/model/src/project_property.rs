use std::path::Path as FsPath;

use itertools::{EitherOrBoth, Itertools};
use strum::{EnumIter, EnumString, IntoEnumIterator, IntoStaticStr};

use super::{
    Build, ProjectId, Projects,
    config::{DEFAULT_STATUS, DEFAULT_VERSION},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, EnumString, IntoStaticStr)]
#[strum(serialize_all = "camelCase")]
pub enum ProjectProperty {
    #[strum(serialize = "allprojects")]
    AllProjects,
    BuildFile,
    ChildProjects,
    DefaultTasks,
    Depth,
    Description,
    DisplayName,
    Group,
    Name,
    Parent,
    Path,
    Project,
    ProjectDir,
    Properties,
    RootDir,
    RootProject,
    Status,
    Subprojects,
    Version,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyValue<'a> {
    Null,
    Text(&'a str),
    Number(usize),
    Directory(&'a FsPath),
    BuildFile(ProjectId),
    DefaultGroup(ProjectId),
    Project(ProjectId),
    Projects { of: ProjectId, inclusive: bool },
    Children(ProjectId),
    Names(&'a [String]),
    Elided,
}

pub fn project_properties(build: &Build, project: ProjectId) -> impl Iterator<Item = (&str, PropertyValue<'_>)> {
    ProjectProperty::iter()
        .merge_join_by(build.properties().entries(project), |builtin, (name, _)| {
            <&str>::from(*builtin).cmp(name)
        })
        .map(move |entry| match entry {
            EitherOrBoth::Left(builtin) | EitherOrBoth::Both(builtin, _) => {
                (builtin.into(), value(build, project, builtin))
            }
            EitherOrBoth::Right((name, extra)) => (name, PropertyValue::Text(extra)),
        })
}

#[must_use]
pub fn project_property<'a>(build: &'a Build, project: ProjectId, name: &str) -> PropertyValue<'a> {
    name.parse().map_or_else(
        |_| {
            build
                .properties()
                .get(project, name)
                .map_or(PropertyValue::Null, PropertyValue::Text)
        },
        |builtin| value(build, project, builtin),
    )
}

fn value(build: &Build, project: ProjectId, property: ProjectProperty) -> PropertyValue<'_> {
    let projects = build.projects();
    let assigned = |default| {
        build
            .properties()
            .get(project, property.into())
            .map_or(default, PropertyValue::Text)
    };
    match property {
        ProjectProperty::AllProjects => PropertyValue::Projects {
            of: project,
            inclusive: true,
        },
        ProjectProperty::BuildFile => PropertyValue::BuildFile(project),
        ProjectProperty::ChildProjects => PropertyValue::Children(project),
        ProjectProperty::DefaultTasks => PropertyValue::Names(projects.default_tasks(project)),
        ProjectProperty::Depth => PropertyValue::Number(projects.path(project).depth()),
        ProjectProperty::Description => assigned(PropertyValue::Null),
        ProjectProperty::DisplayName | ProjectProperty::Project => PropertyValue::Project(project),
        ProjectProperty::Group => assigned(PropertyValue::DefaultGroup(project)),
        ProjectProperty::Name => PropertyValue::Text(projects.name(project)),
        ProjectProperty::Parent => projects
            .parent(project)
            .map_or(PropertyValue::Null, PropertyValue::Project),
        ProjectProperty::Path => PropertyValue::Text(projects.path(project).as_ref()),
        ProjectProperty::ProjectDir => PropertyValue::Directory(projects.dir(project)),
        ProjectProperty::Properties => PropertyValue::Elided,
        ProjectProperty::RootDir => PropertyValue::Directory(projects.dir(Projects::ROOT)),
        ProjectProperty::RootProject => PropertyValue::Project(Projects::ROOT),
        ProjectProperty::Status => assigned(PropertyValue::Text(DEFAULT_STATUS)),
        ProjectProperty::Subprojects => PropertyValue::Projects {
            of: project,
            inclusive: false,
        },
        ProjectProperty::Version => assigned(PropertyValue::Text(DEFAULT_VERSION)),
    }
}

#[cfg(test)]
mod tests {
    use itertools::Itertools;
    use strum::IntoEnumIterator;

    use super::ProjectProperty;

    #[test]
    fn builtins_are_declared_in_report_order() {
        assert!(ProjectProperty::iter().map(<&str>::from).is_sorted());
        assert_eq!(
            ProjectProperty::iter().map(<&str>::from).dedup().count(),
            ProjectProperty::iter().count()
        );
    }
}
