use std::{borrow::Cow, fmt, io, iter::Peekable, path::Path as FsPath, time::Duration};

use enum_map::{Enum, EnumMap};
use raddle_option::{self as option, Argument, OptionError, TaskOption};
use raddle_rows::Rows;
use serde::Deserialize;
use strum::{EnumCount, EnumIter};
use typed_index_collections::TiVec;

use super::{
    Action, Builtin, FilePattern, FileSource, Path, ProjectId, Properties, Scope, TaskId, Toolchain,
    config::{ENABLED_SPEC, HELP_GROUP, ONLY_IF_SPEC},
    error::MissingValue,
    java,
    name::TaskType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, EnumIter)]
pub enum Relation {
    DependsOn,
    MustRunAfter,
    ShouldRunAfter,
    FinalizedBy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, EnumCount)]
pub enum Role {
    Destroyer,
    Producer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work<'a> {
    Lifecycle,
    Action(&'a Action),
    Builtin(Builtin),
    Invalid(MissingValue),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Implementation {
    Action(Action),
    Builtin(Builtin),
    Invalid(MissingValue),
}

#[derive(Debug)]
pub struct TaskSpec {
    pub(crate) description: Option<Cow<'static, str>>,
    pub(crate) group: Option<Cow<'static, str>>,
    pub(crate) implementation: Option<Implementation>,
    pub(crate) inputs: Vec<FileSource>,
    pub(crate) sources: Vec<FileSource>,
    pub(crate) outputs: Vec<FilePattern>,
    pub(crate) destroys: Vec<FilePattern>,
    pub(crate) enabled: bool,
    pub(crate) only_if: Vec<OnlyIf>,
    pub(crate) cacheable: bool,
    pub(crate) timeout: Option<Duration>,
}

impl TaskSpec {
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    #[must_use]
    pub fn group(&self) -> Option<&str> {
        self.group.as_deref()
    }

    #[must_use]
    pub const fn is_rule(&self) -> bool {
        matches!(self.action(), Some(Action::Clean(_)))
    }

    #[must_use]
    pub fn role(&self) -> Option<Role> {
        let destroys = self.is_rule() || self.destroys().next().is_some();
        match (destroys, self.outputs().next()) {
            (true, _) => Some(Role::Destroyer),
            (false, Some(_)) => Some(Role::Producer),
            (false, None) => None,
        }
    }

    #[must_use]
    pub const fn work(&self) -> Work<'_> {
        match &self.implementation {
            None => Work::Lifecycle,
            Some(Implementation::Action(action)) => Work::Action(action),
            Some(Implementation::Builtin(builtin)) => Work::Builtin(*builtin),
            Some(Implementation::Invalid(missing)) => Work::Invalid(*missing),
        }
    }

    pub fn unsatisfied(&self, properties: &Properties, project: ProjectId, dir: &FsPath) -> io::Result<Option<&str>> {
        (!self.enabled)
            .then_some(Ok(ENABLED_SPEC))
            .or_else(|| {
                self.only_if.iter().find_map(|spec| {
                    spec.is_satisfied(properties, project, dir)
                        .map(|satisfied| (!satisfied).then(|| spec.reason()))
                        .transpose()
                })
            })
            .transpose()
    }

    const fn action(&self) -> Option<&Action> {
        match &self.implementation {
            Some(Implementation::Action(action)) => Some(action),
            Some(Implementation::Builtin(_) | Implementation::Invalid(_)) | None => None,
        }
    }

    const fn builtin(&self) -> Option<Builtin> {
        match self.implementation {
            Some(Implementation::Builtin(builtin)) => Some(builtin),
            Some(Implementation::Action(_) | Implementation::Invalid(_)) | None => None,
        }
    }

    pub fn arguments<'t>(
        &self,
        tokens: &mut Peekable<impl Iterator<Item = &'t str>>,
    ) -> Result<Vec<Argument<'t>>, OptionError> {
        option::parse(|option| self.options().contains(&option), tokens)
    }

    #[must_use]
    pub const fn options(&self) -> &'static [TaskOption] {
        match self.builtin() {
            Some(builtin) => builtin.options(),
            None => &[TaskOption::Rerun],
        }
    }

    #[must_use]
    pub fn type_name(&self) -> (&'static str, &'static str) {
        let task_type = |task_type: TaskType| (task_type.into(), task_type.qualified());
        match &self.implementation {
            Some(Implementation::Builtin(builtin)) => builtin.type_name(),
            Some(Implementation::Action(action)) => task_type(action.task_type()),
            Some(Implementation::Invalid(missing)) => task_type(missing.task_type()),
            None => task_type(TaskType::DefaultTask),
        }
    }

    pub(crate) const fn clean_rule(target: TaskId) -> Self {
        Self {
            description: None,
            group: None,
            implementation: Some(Implementation::Action(Action::Clean(target))),
            inputs: Vec::new(),
            sources: Vec::new(),
            outputs: Vec::new(),
            destroys: Vec::new(),
            enabled: true,
            only_if: Vec::new(),
            cacheable: false,
            timeout: None,
        }
    }

    pub(crate) fn builtin_spec(builtin: Builtin, project: impl fmt::Display, has_children: bool) -> Self {
        Self {
            description: Some(builtin.description(project, has_children)),
            group: Some(Cow::Borrowed(HELP_GROUP)),
            implementation: Some(Implementation::Builtin(builtin)),
            inputs: Vec::new(),
            sources: Vec::new(),
            outputs: Vec::new(),
            destroys: Vec::new(),
            enabled: true,
            only_if: Vec::new(),
            cacheable: false,
            timeout: None,
        }
    }

    pub fn sources(&self) -> impl Iterator<Item = &FileSource> + Clone {
        self.sources.iter().chain(self.action().map_or_default(Action::sources))
    }

    #[must_use]
    pub const fn cacheable(&self) -> bool {
        self.cacheable
    }

    #[must_use]
    pub const fn timeout(&self) -> Option<Duration> {
        self.timeout
    }

    pub fn inputs(&self) -> impl Iterator<Item = &FileSource> + Clone {
        self.inputs
            .iter()
            .chain(self.action().into_iter().flat_map(Action::inputs))
    }

    pub fn outputs(&self) -> impl Iterator<Item = &FilePattern> + Clone {
        self.outputs.iter().chain(self.action().and_then(Action::outputs))
    }

    fn destroys(&self) -> impl Iterator<Item = &FilePattern> + Clone {
        self.destroys
            .iter()
            .chain(self.action().map_or_default(Action::destroys))
    }
}

pub(crate) fn toolchain(tasks: &Tasks) -> Option<Toolchain> {
    let jdk = tasks
        .ids()
        .any(|task| tasks.spec(task).action().is_some_and(Action::uses_jdk));
    jdk.then(java::toolchain).flatten()
}

#[derive(Debug)]
pub struct Tasks {
    path: TiVec<TaskId, Path>,
    project: TiVec<TaskId, ProjectId>,
    spec: TiVec<TaskId, TaskSpec>,
    relations: EnumMap<Relation, Rows<TaskId, TaskId>>,
}

impl Tasks {
    pub(crate) fn new(
        path: TiVec<TaskId, Path>,
        project: TiVec<TaskId, ProjectId>,
        spec: TiVec<TaskId, TaskSpec>,
        relations: EnumMap<Relation, Rows<TaskId, TaskId>>,
    ) -> Self {
        debug_assert!(path.len() == project.len() && path.len() == spec.len());
        debug_assert!(relations.values().all(|column| column.len() == path.len()));
        Self {
            path,
            project,
            spec,
            relations,
        }
    }

    pub fn ids(&self) -> impl ExactSizeIterator<Item = TaskId> {
        self.path.keys()
    }

    #[must_use]
    pub fn path(&self, id: TaskId) -> &Path {
        &self.path[id]
    }

    #[must_use]
    pub fn project(&self, id: TaskId) -> ProjectId {
        self.project[id]
    }

    #[must_use]
    pub fn spec(&self, id: TaskId) -> &TaskSpec {
        &self.spec[id]
    }

    #[must_use]
    pub fn related(&self, id: TaskId, relation: Relation) -> &[TaskId] {
        self.relations[relation].get(id)
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum OnlyIf {
    Property {
        property: String,
        equals: Option<String>,
        because: Option<String>,
    },
    File {
        exists: String,
        because: Option<String>,
    },
}

impl OnlyIf {
    fn reason(&self) -> &str {
        match self {
            Self::Property { because, .. } | Self::File { because, .. } => because.as_deref().unwrap_or(ONLY_IF_SPEC),
        }
    }

    fn is_satisfied(&self, properties: &Properties, project: ProjectId, dir: &FsPath) -> io::Result<bool> {
        match self {
            Self::Property { property, equals, .. } => Ok(properties
                .get(Scope::Project(project), property)
                .is_some_and(|value| equals.as_deref().is_none_or(|equals| equals == value))),
            Self::File { exists, .. } => dir.join(exists).try_exists(),
        }
    }
}
