use std::{
    fmt::{self, Display},
    hash::{Hash, Hasher},
    process,
};

use glob::{Pattern, PatternError};
use serde::Deserialize;
use strum::{Display, IntoStaticStr};

use super::{ConfigurationId, TaskId};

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
        words(state, [&self.program]);
        words(state, &self.args);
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
pub struct FilePattern {
    text: String,
    literal: bool,
}

impl FilePattern {
    pub(crate) const fn path(text: String) -> Self {
        Self { text, literal: true }
    }

    #[must_use]
    pub const fn is_literal(&self) -> bool {
        self.literal
    }

    #[must_use]
    pub fn is_path(&self) -> bool {
        self.literal || Pattern::escape(&self.text) == self.text
    }
}

impl AsRef<str> for FilePattern {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl TryFrom<String> for FilePattern {
    type Error = PatternError;

    fn try_from(text: String) -> Result<Self, PatternError> {
        Pattern::new(&text).map(|_| Self { text, literal: false })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSource {
    Pattern(FilePattern),
    Outputs(TaskId),
    Configuration(ConfigurationId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Exec(Command),
    Clean(TaskId),
    Delete(Vec<FilePattern>),
    Copy {
        from: Vec<FileSource>,
        into: FilePattern,
    },
    Zip {
        from: Vec<FileSource>,
        archive: FilePattern,
    },
}

impl Action {
    pub(crate) fn sources(&self) -> &[FileSource] {
        match self {
            Self::Copy { from, .. } | Self::Zip { from, .. } => from,
            Self::Exec(_) | Self::Clean(_) | Self::Delete(_) => &[],
        }
    }

    pub(crate) const fn outputs(&self) -> Option<&FilePattern> {
        match self {
            Self::Copy { into: output, .. } | Self::Zip { archive: output, .. } => Some(output),
            Self::Exec(_) | Self::Clean(_) | Self::Delete(_) => None,
        }
    }

    pub(crate) fn destroys(&self) -> &[FilePattern] {
        match self {
            Self::Delete(paths) => paths,
            Self::Exec(_) | Self::Clean(_) | Self::Copy { .. } | Self::Zip { .. } => &[],
        }
    }

    pub(crate) const fn task_type(&self) -> TaskType {
        match self {
            Self::Exec(_) => TaskType::Exec,
            Self::Clean(_) | Self::Delete(_) => TaskType::Delete,
            Self::Copy { .. } => TaskType::Copy,
            Self::Zip { .. } => TaskType::Zip,
        }
    }
}

impl Hash for Action {
    fn hash<H: Hasher>(&self, state: &mut H) {
        words(state, [<&str>::from(self.task_type())]);
        match self {
            Self::Exec(command) => command.hash(state),
            Self::Clean(_) => {}
            Self::Delete(paths) => words(state, paths),
            Self::Copy { from, into: output } | Self::Zip { from, archive: output } => {
                sources(state, from);
                words(state, [output]);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, Display)]
#[strum(serialize_all = "kebab-case")]
pub enum TaskProperty {
    Command,
    Delete,
    From,
    Into,
    Archive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, IntoStaticStr, Display)]
pub enum TaskType {
    DefaultTask,
    Exec,
    Delete,
    Copy,
    Zip,
}

impl TaskType {
    pub(crate) const fn qualified(self) -> &'static str {
        match self {
            Self::DefaultTask => "raddle.DefaultTask",
            Self::Exec => "raddle.Exec",
            Self::Delete => "raddle.Delete",
            Self::Copy => "raddle.Copy",
            Self::Zip => "raddle.Zip",
        }
    }

    pub(crate) const fn properties(self) -> &'static [TaskProperty] {
        match self {
            Self::DefaultTask => &[],
            Self::Exec => &[TaskProperty::Command],
            Self::Delete => &[TaskProperty::Delete],
            Self::Copy => &[TaskProperty::From, TaskProperty::Into],
            Self::Zip => &[TaskProperty::From, TaskProperty::Archive],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingValue {
    task_type: TaskType,
    property: TaskProperty,
}

impl MissingValue {
    pub(crate) const fn new(task_type: TaskType, property: TaskProperty) -> Self {
        Self { task_type, property }
    }

    pub(crate) const fn task_type(self) -> TaskType {
        self.task_type
    }

    pub fn describe(self, task: impl Display) -> impl Display {
        let Self { task_type, property } = self;
        fmt::from_fn(move |f| {
            writeln!(
                f,
                "A problem was found with the configuration of task '{task}' (type '{task_type}')."
            )?;
            writeln!(
                f,
                "  - Type '{}' property '{property}' doesn't have a configured value.",
                task_type.qualified()
            )?;
            writeln!(f, "    ")?;
            writeln!(
                f,
                "    Reason: This property isn't marked as optional and no value has been configured."
            )?;
            writeln!(f, "    ")?;
            writeln!(f, "    Possible solutions:")?;
            writeln!(f, "      1. Assign a value to '{property}'.")?;
            write!(f, "      2. Mark property '{property}' as optional.")
        })
    }
}

fn sources(state: &mut impl Hasher, sources: &[FileSource]) {
    state.write(&u64::try_from(sources.len()).unwrap_or(u64::MAX).to_le_bytes());
    sources.iter().for_each(|source| match source {
        FileSource::Pattern(pattern) => {
            state.write_u8(0);
            words(state, [pattern]);
        }
        FileSource::Outputs(_) => state.write_u8(1),
        FileSource::Configuration(_) => state.write_u8(2),
    });
}

fn words<W: AsRef<str>>(state: &mut impl Hasher, words: impl IntoIterator<Item = W, IntoIter: ExactSizeIterator>) {
    let words = words.into_iter();
    state.write(&u64::try_from(words.len()).unwrap_or(u64::MAX).to_le_bytes());
    words.for_each(|word| {
        let word = word.as_ref();
        state.write(&u64::try_from(word.len()).unwrap_or(u64::MAX).to_le_bytes());
        state.write(word.as_bytes());
    });
}

#[cfg(test)]
mod tests {
    use std::hash::{Hash, Hasher};

    use super::{Action, FilePattern, FileSource};

    #[derive(Default)]
    struct Recorder(Vec<u8>);

    impl Hasher for Recorder {
        fn write(&mut self, bytes: &[u8]) {
            self.0.extend_from_slice(bytes);
        }

        fn finish(&self) -> u64 {
            0
        }
    }

    fn encoded(action: &Action) -> Vec<u8> {
        let mut recorder = Recorder::default();
        action.hash(&mut recorder);
        recorder.0
    }

    fn copy(from: &[&str], into: &str) -> Action {
        Action::Copy {
            from: from
                .iter()
                .map(|path| FileSource::Pattern(FilePattern::path((*path).to_owned())))
                .collect(),
            into: FilePattern::path(into.to_owned()),
        }
    }

    #[test]
    fn action_encoding_is_prefix_free() {
        let longer = encoded(&copy(&["a", "b"], "b"));
        let shorter = encoded(&copy(&["a"], "b"));
        assert_ne!(longer, shorter);
        assert!(!longer.starts_with(&shorter));
    }
}
