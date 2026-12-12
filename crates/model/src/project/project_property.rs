use std::{
    fmt::{self, Display},
    iter,
    path::{MAIN_SEPARATOR, Path as FsPath},
};

use itertools::{EitherOrBoth, Itertools};
use strum::{EnumIter, EnumString, IntoEnumIterator, IntoStaticStr};

use super::{
    Build, ProjectId, Projects,
    config::{BUILD_FILE, DEFAULT_VERSION, ELIDED, GROUP_SEPARATOR, HASH_MULTIPLIER, INITIAL_CAPACITY, NULL},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, EnumString, IntoStaticStr)]
#[strum(serialize_all = "camelCase")]
enum ProjectProperty {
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
enum Value<'a> {
    Null,
    Text(&'a str),
    Number(usize),
    Directory(&'a FsPath),
    BuildFile(&'a FsPath),
    Group(ProjectId),
    Project(ProjectId),
    Projects { of: ProjectId, inclusive: bool },
    Children(ProjectId),
    Names(&'a [String]),
    Elided,
}

pub fn project_properties(build: &Build, project: ProjectId) -> impl Iterator<Item = (&str, impl Display)> {
    ProjectProperty::iter()
        .merge_join_by(build.properties().entries(project), |builtin, (name, _)| {
            <&str>::from(*builtin).cmp(name)
        })
        .map(move |entry| match entry {
            EitherOrBoth::Left(builtin) | EitherOrBoth::Both(builtin, _) => {
                (builtin.into(), shown(build.projects(), value(build, project, builtin)))
            }
            EitherOrBoth::Right((name, extra)) => (name, shown(build.projects(), Value::Text(extra))),
        })
}

#[must_use]
pub fn project_property<'a>(build: &'a Build, project: ProjectId, name: &str) -> impl Display + use<'a> {
    let value = name.parse().map_or_else(
        |_| build.properties().get(project, name).map_or(Value::Null, Value::Text),
        |builtin| value(build, project, builtin),
    );
    shown(build.projects(), value)
}

#[must_use]
pub fn api_title(build: &Build, project: ProjectId) -> impl Display + use<'_> {
    let name = build.projects().name(project);
    let version = build
        .properties()
        .get(project, ProjectProperty::Version.into())
        .filter(|&version| version != DEFAULT_VERSION);
    fmt::from_fn(move |f| match version {
        Some(version) => write!(f, "{name} {version} API"),
        None => write!(f, "{name} API"),
    })
}

fn value(build: &Build, project: ProjectId, property: ProjectProperty) -> Value<'_> {
    let projects = build.projects();
    let assigned = |default| {
        build
            .properties()
            .get(project, property.into())
            .map_or(default, Value::Text)
    };
    match property {
        ProjectProperty::AllProjects => Value::Projects {
            of: project,
            inclusive: true,
        },
        ProjectProperty::BuildFile => Value::BuildFile(projects.dir(project)),
        ProjectProperty::ChildProjects => Value::Children(project),
        ProjectProperty::DefaultTasks => Value::Names(projects.default_tasks(project)),
        ProjectProperty::Depth => Value::Number(projects.path(project).depth()),
        ProjectProperty::Description => assigned(Value::Null),
        ProjectProperty::DisplayName | ProjectProperty::Project => Value::Project(project),
        ProjectProperty::Group => assigned(Value::Group(project)),
        ProjectProperty::Name => Value::Text(projects.name(project)),
        ProjectProperty::Parent => projects.parent(project).map_or(Value::Null, Value::Project),
        ProjectProperty::Path => Value::Text(projects.path(project).as_ref()),
        ProjectProperty::ProjectDir => Value::Directory(projects.dir(project)),
        ProjectProperty::Properties => Value::Elided,
        ProjectProperty::RootDir => Value::Directory(projects.dir(Projects::ROOT)),
        ProjectProperty::RootProject => Value::Project(Projects::ROOT),
        ProjectProperty::Status => assigned(Value::Text(projects.status(project))),
        ProjectProperty::Subprojects => Value::Projects {
            of: project,
            inclusive: false,
        },
        ProjectProperty::Version => assigned(Value::Text(DEFAULT_VERSION)),
    }
}

fn shown<'a>(projects: &'a Projects, value: Value<'a>) -> impl Display {
    fmt::from_fn(move |f| match value {
        Value::Null => f.write_str(NULL),
        Value::Text(text) => f.write_str(text),
        Value::Number(number) => write!(f, "{number}"),
        Value::Directory(dir) => write!(f, "{}", dir.display()),
        Value::BuildFile(dir) => write!(f, "{}{MAIN_SEPARATOR}{BUILD_FILE}", dir.display()),
        Value::Group(project) => group(f, projects, project),
        Value::Project(project) => write!(f, "{}", projects.display(project)),
        Value::Projects { of, inclusive } => {
            let listed = projects
                .ids()
                .filter(|&project| projects.is_within(project, of) && (inclusive || project != of));
            write!(f, "[{}]", listed.map(|project| projects.display(project)).format(", "))
        }
        Value::Children(project) => children(f, projects, projects.children(project)),
        Value::Names(names) => write!(f, "[{}]", names.iter().format(", ")),
        Value::Elided => f.write_str(ELIDED),
    })
}

fn group(f: &mut fmt::Formatter<'_>, projects: &Projects, project: ProjectId) -> fmt::Result {
    let Some(parent) = projects.parent(project) else {
        return Ok(());
    };
    f.write_str(projects.name(Projects::ROOT))?;
    projects
        .path(parent)
        .segments()
        .try_for_each(|segment| write!(f, "{GROUP_SEPARATOR}{segment}"))
}

fn children(f: &mut fmt::Formatter<'_>, projects: &Projects, children: &[ProjectId]) -> fmt::Result {
    let capacity = capacity(children.len());
    let bucket = |child: &&ProjectId| {
        let hash = java_hash(projects.name(**child));
        (hash ^ (hash >> 16)) & (capacity - 1)
    };
    let ordered = (0..capacity).flat_map(|index| children.iter().filter(move |child| bucket(child) == index));
    write!(
        f,
        "{{{}}}",
        ordered.format_with(", ", |&child, g| g(&format_args!(
            "{}={}",
            projects.name(child),
            projects.display(child)
        )))
    )
}

fn capacity(len: usize) -> u32 {
    iter::successors(Some(INITIAL_CAPACITY), |capacity| capacity.checked_mul(2))
        .find(|&capacity| usize::try_from(capacity / 4 * 3).is_ok_and(|threshold| len <= threshold))
        .unwrap_or(INITIAL_CAPACITY)
}

fn java_hash(text: &str) -> u32 {
    text.encode_utf16().fold(0_u32, |hash, unit| {
        hash.wrapping_mul(HASH_MULTIPLIER).wrapping_add(u32::from(unit))
    })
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
