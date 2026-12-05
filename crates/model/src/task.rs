use std::{
    borrow::Cow,
    fmt,
    hash::{Hash, Hasher},
    iter::{self, Peekable},
    process,
    time::Duration,
};

use derive_more::{From, Into};
use enum_map::{Enum, EnumMap};
use glob::{Pattern, PatternError};
use raddle_rows::Rows;
use serde::Deserialize;
use strum::{EnumCount, EnumIter};
use typed_index_collections::TiVec;

use super::{
    Path, ProjectId,
    builtin::Builtin,
    config::HELP_GROUP,
    option::{self, Argument, OptionError, TaskOption},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct TaskId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, EnumIter)]
pub enum Relation {
    DependsOn,
    MustRunAfter,
    ShouldRunAfter,
    FinalizedBy,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<String>")]
pub struct Command {
    program: String,
    args: Vec<String>,
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.program)
    }
}

impl Hash for Command {
    fn hash<H: Hasher>(&self, state: &mut H) {
        iter::once(&self.program).chain(&self.args).for_each(|word| {
            state.write(&u64::try_from(word.len()).unwrap_or(u64::MAX).to_le_bytes());
            state.write(word.as_bytes());
        });
    }
}

impl From<&Command> for process::Command {
    fn from(command: &Command) -> Self {
        let mut process = Self::new(&command.program);
        process.args(&command.args);
        process
    }
}

impl TryFrom<Vec<String>> for Command {
    type Error = &'static str;

    fn try_from(words: Vec<String>) -> Result<Self, Self::Error> {
        let mut words = words.into_iter();
        let program = words
            .next()
            .filter(|program| !program.is_empty())
            .ok_or("a command must name a program")?;
        Ok(Self {
            program,
            args: words.collect(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct FilePattern(String);

impl AsRef<str> for FilePattern {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for FilePattern {
    type Error = PatternError;

    fn try_from(pattern: String) -> Result<Self, PatternError> {
        Pattern::new(&pattern).map(|_| Self(pattern))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, EnumCount)]
pub enum Role {
    Destroyer,
    Producer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work<'a> {
    Disabled,
    Lifecycle,
    Command(&'a Command),
    Builtin(Builtin),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Command(Command),
    Builtin(Builtin),
}

#[derive(Debug)]
pub struct TaskSpec {
    pub(crate) description: Option<Cow<'static, str>>,
    pub(crate) group: Option<Cow<'static, str>>,
    pub(crate) action: Option<Action>,
    pub(crate) inputs: Vec<FilePattern>,
    pub(crate) sources: Vec<FilePattern>,
    pub(crate) outputs: Vec<FilePattern>,
    pub(crate) destroys: Vec<FilePattern>,
    pub(crate) enabled: bool,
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
    pub const fn role(&self) -> Option<Role> {
        match (self.destroys.is_empty(), self.outputs.is_empty()) {
            (false, _) => Some(Role::Destroyer),
            (true, false) => Some(Role::Producer),
            (true, true) => None,
        }
    }

    #[must_use]
    pub const fn work(&self) -> Work<'_> {
        match (&self.action, self.enabled) {
            (_, false) => Work::Disabled,
            (None, true) => Work::Lifecycle,
            (Some(Action::Command(command)), true) => Work::Command(command),
            (Some(Action::Builtin(builtin)), true) => Work::Builtin(*builtin),
        }
    }

    const fn builtin(&self) -> Option<Builtin> {
        match self.action {
            Some(Action::Builtin(builtin)) => Some(builtin),
            Some(Action::Command(_)) | None => None,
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
    pub const fn type_name(&self) -> (&'static str, &'static str) {
        match &self.action {
            Some(Action::Builtin(builtin)) => builtin.type_name(),
            Some(Action::Command(_)) => ("Exec", "raddle.Exec"),
            None => ("DefaultTask", "raddle.DefaultTask"),
        }
    }

    pub(crate) fn builtin_spec(builtin: Builtin, project: &str, has_children: bool) -> Self {
        Self {
            description: Some(builtin.description(project, has_children)),
            group: Some(Cow::Borrowed(HELP_GROUP)),
            action: Some(Action::Builtin(builtin)),
            inputs: Vec::new(),
            sources: Vec::new(),
            outputs: Vec::new(),
            destroys: Vec::new(),
            enabled: true,
            cacheable: false,
            timeout: None,
        }
    }

    #[must_use]
    pub fn sources(&self) -> &[FilePattern] {
        &self.sources
    }

    #[must_use]
    pub const fn cacheable(&self) -> bool {
        self.cacheable
    }

    #[must_use]
    pub const fn timeout(&self) -> Option<Duration> {
        self.timeout
    }

    #[must_use]
    pub fn inputs(&self) -> &[FilePattern] {
        &self.inputs
    }

    #[must_use]
    pub fn outputs(&self) -> &[FilePattern] {
        &self.outputs
    }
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
