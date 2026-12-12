use std::{
    fmt,
    hash::{Hash, Hasher},
    process,
};

use glob::{Pattern, PatternError};
use serde::Deserialize;

use super::{ConfigurationId, TaskId, name::TaskType};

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
pub struct Compile {
    pub source: Vec<FileSource>,
    pub classpath: Vec<FileSource>,
    pub processors: Vec<FileSource>,
    pub destination: FilePattern,
    pub headers: Option<FilePattern>,
    pub generated: Option<FilePattern>,
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub classpath: Vec<FileSource>,
    pub main_class: Option<String>,
    pub jvm_args: Vec<String>,
}

impl Hash for Launch {
    fn hash<H: Hasher>(&self, state: &mut H) {
        sources(state, &self.classpath);
        words(state, self.main_class.iter());
        words(state, &self.jvm_args);
    }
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
    Jar {
        from: Vec<FileSource>,
        archive: FilePattern,
    },
    JavaCompile(Compile),
    JavaExec {
        launch: Launch,
        args: Vec<String>,
    },
    CreateStartScripts {
        launch: Launch,
        application_name: String,
        executable_dir: String,
        output: FilePattern,
    },
}

impl Action {
    pub(crate) fn sources(&self) -> &[FileSource] {
        match self {
            Self::Copy { from, .. } | Self::Zip { from, .. } | Self::Jar { from, .. } => from,
            Self::JavaCompile(compile) => &compile.source,
            _ => &[],
        }
    }

    pub(crate) fn inputs(&self) -> impl Iterator<Item = &FileSource> + Clone {
        let (classpath, processors): (&[FileSource], &[FileSource]) = match self {
            Self::JavaCompile(compile) => (&compile.classpath, &compile.processors),
            Self::JavaExec { launch, .. } | Self::CreateStartScripts { launch, .. } => (&launch.classpath, &[]),
            _ => (&[], &[]),
        };
        classpath.iter().chain(processors)
    }

    pub(crate) const fn outputs(&self) -> Option<&FilePattern> {
        match self {
            Self::Copy { into: output, .. }
            | Self::Zip { archive: output, .. }
            | Self::Jar { archive: output, .. }
            | Self::CreateStartScripts { output, .. }
            | Self::JavaCompile(Compile {
                destination: output, ..
            }) => Some(output),
            Self::Exec(_) | Self::Clean(_) | Self::Delete(_) | Self::JavaExec { .. } => None,
        }
    }

    pub(crate) fn destroys(&self) -> &[FilePattern] {
        match self {
            Self::Delete(paths) => paths,
            _ => &[],
        }
    }

    pub(crate) const fn task_type(&self) -> TaskType {
        match self {
            Self::Exec(_) => TaskType::Exec,
            Self::Clean(_) | Self::Delete(_) => TaskType::Delete,
            Self::Copy { .. } => TaskType::Copy,
            Self::Zip { .. } => TaskType::Zip,
            Self::Jar { .. } => TaskType::Jar,
            Self::JavaCompile(_) => TaskType::JavaCompile,
            Self::JavaExec { .. } => TaskType::JavaExec,
            Self::CreateStartScripts { .. } => TaskType::CreateStartScripts,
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
            Self::Copy { from, into: output }
            | Self::Zip { from, archive: output }
            | Self::Jar { from, archive: output } => {
                sources(state, from);
                words(state, [output]);
            }
            Self::JavaCompile(compile) => {
                sources(state, &compile.source);
                sources(state, &compile.classpath);
                sources(state, &compile.processors);
                words(
                    state,
                    [
                        Some(&compile.destination),
                        compile.headers.as_ref(),
                        compile.generated.as_ref(),
                    ]
                    .map(|directory| directory.map_or("", AsRef::as_ref)),
                );
                words(state, &compile.arguments);
            }
            Self::JavaExec { launch, args } => {
                launch.hash(state);
                words(state, args);
            }
            Self::CreateStartScripts {
                launch,
                application_name,
                executable_dir,
                output,
            } => {
                launch.hash(state);
                words(state, [application_name.as_str(), executable_dir, output.as_ref()]);
            }
        }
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
