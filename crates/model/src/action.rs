use std::{
    fmt,
    hash::{Hash, Hasher},
    process,
};

use serde::Deserialize;

use super::{
    Compile, FilePattern, FileSource, Javadoc, Launch, PublicationId, RepositoryId, StartScripts, TaskId,
    name::TaskType,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Publish {
    pub publication: PublicationId,
    pub repository: Option<RepositoryId>,
    pub pom: TaskId,
    pub metadata: Option<TaskId>,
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
        classifier: Option<String>,
    },
    JavaCompile(Compile),
    Javadoc(Javadoc),
    JavaExec(Launch, Vec<String>),
    CreateStartScripts(StartScripts),
    GenerateMavenPom {
        publication: PublicationId,
        destination: FilePattern,
    },
    GenerateModuleMetadata {
        publication: PublicationId,
        output: FilePattern,
    },
    Publish(Publish),
}

impl Action {
    pub(crate) fn sources(&self) -> &[FileSource] {
        match self {
            Self::Copy { from, .. } | Self::Zip { from, .. } => from,
            Self::JavaCompile(compile) => &compile.source,
            Self::Javadoc(javadoc) => &javadoc.source,
            Self::Exec(_)
            | Self::Clean(_)
            | Self::Delete(_)
            | Self::Jar { .. }
            | Self::JavaExec(..)
            | Self::CreateStartScripts(_)
            | Self::GenerateMavenPom { .. }
            | Self::GenerateModuleMetadata { .. }
            | Self::Publish(_) => &[],
        }
    }

    pub(crate) fn inputs(&self) -> impl Iterator<Item = &FileSource> + Clone {
        let (classpath, processors): (&[FileSource], &[FileSource]) = match self {
            Self::JavaCompile(compile) => (&compile.classpath, &compile.processors),
            Self::Javadoc(javadoc) => (&javadoc.classpath, &[]),
            Self::Jar { from, .. } => (from, &[]),
            Self::JavaExec(launch, _) | Self::CreateStartScripts(StartScripts { launch, .. }) => {
                (&launch.classpath, &[])
            }
            Self::Exec(_)
            | Self::Clean(_)
            | Self::Delete(_)
            | Self::Copy { .. }
            | Self::Zip { .. }
            | Self::GenerateMavenPom { .. }
            | Self::GenerateModuleMetadata { .. }
            | Self::Publish(_) => (&[], &[]),
        };
        classpath.iter().chain(processors)
    }

    pub(crate) const fn outputs(&self) -> Option<&FilePattern> {
        match self {
            Self::Copy { into: output, .. }
            | Self::Zip { archive: output, .. }
            | Self::Jar { archive: output, .. }
            | Self::JavaCompile(Compile {
                destination: output, ..
            })
            | Self::Javadoc(Javadoc {
                destination: output, ..
            })
            | Self::CreateStartScripts(StartScripts { output, .. })
            | Self::GenerateMavenPom {
                destination: output, ..
            }
            | Self::GenerateModuleMetadata { output, .. } => Some(output),
            Self::Exec(_) | Self::Clean(_) | Self::Delete(_) | Self::JavaExec(..) | Self::Publish(_) => None,
        }
    }

    pub(crate) fn destroys(&self) -> &[FilePattern] {
        match self {
            Self::Delete(paths) => paths,
            Self::Exec(_)
            | Self::Clean(_)
            | Self::Copy { .. }
            | Self::Zip { .. }
            | Self::Jar { .. }
            | Self::JavaCompile(_)
            | Self::Javadoc(_)
            | Self::JavaExec(..)
            | Self::CreateStartScripts(_)
            | Self::GenerateMavenPom { .. }
            | Self::GenerateModuleMetadata { .. }
            | Self::Publish(_) => &[],
        }
    }

    #[must_use]
    pub fn classifier(&self) -> Option<&str> {
        if let Self::Jar { classifier, .. } = self {
            classifier.as_deref()
        } else {
            None
        }
    }

    #[must_use]
    pub const fn can_be_up_to_date(&self) -> bool {
        !matches!(self, Self::GenerateModuleMetadata { .. })
    }

    pub(crate) const fn uses_jdk(&self) -> bool {
        matches!(self, Self::JavaCompile(_) | Self::Javadoc(_) | Self::JavaExec(..))
    }

    pub(crate) const fn task_type(&self) -> TaskType {
        match self {
            Self::Exec(_) => TaskType::Exec,
            Self::Clean(_) | Self::Delete(_) => TaskType::Delete,
            Self::Copy { .. } => TaskType::Copy,
            Self::Zip { .. } => TaskType::Zip,
            Self::Jar { .. } => TaskType::Jar,
            Self::JavaCompile(_) => TaskType::JavaCompile,
            Self::Javadoc(_) => TaskType::Javadoc,
            Self::JavaExec(..) => TaskType::JavaExec,
            Self::CreateStartScripts(_) => TaskType::CreateStartScripts,
            Self::GenerateMavenPom { .. } => TaskType::GenerateMavenPom,
            Self::GenerateModuleMetadata { .. } => TaskType::GenerateModuleMetadata,
            Self::Publish(Publish { repository: None, .. }) => TaskType::PublishToMavenLocal,
            Self::Publish(Publish {
                repository: Some(_), ..
            }) => TaskType::PublishToMavenRepository,
        }
    }
}

impl Hash for Action {
    fn hash<H: Hasher>(&self, state: &mut H) {
        words(state, [<&str>::from(self.task_type())]);
        match self {
            Self::Exec(command) => command.hash(state),
            Self::Clean(_) | Self::Publish(_) => {}
            Self::GenerateMavenPom {
                destination: output, ..
            }
            | Self::GenerateModuleMetadata { output, .. } => words(state, [output]),
            Self::Delete(paths) => words(state, paths),
            Self::Copy { from, into: output }
            | Self::Zip { from, archive: output }
            | Self::Jar {
                from, archive: output, ..
            } => {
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
                        Some(compile.destination.as_ref()),
                        compile.headers.as_deref(),
                        compile.generated.as_deref(),
                    ]
                    .map(Option::unwrap_or_default),
                );
                words(state, &compile.arguments);
                compile.release.hash(state);
                compile.compatibility.hash(state);
            }
            Self::Javadoc(javadoc) => {
                sources(state, &javadoc.source);
                sources(state, &javadoc.classpath);
                words(state, [&javadoc.destination]);
                javadoc.title.hash(state);
            }
            Self::JavaExec(launch, args) => {
                launched(state, launch);
                words(state, args);
            }
            Self::CreateStartScripts(start) => {
                launched(state, &start.launch);
                words(state, [&start.application_name, &start.executable_dir]);
                words(state, [&start.output]);
            }
        }
    }
}

fn launched(state: &mut impl Hasher, launch: &Launch) {
    sources(state, &launch.classpath);
    words(state, launch.main_class.iter());
    words(state, &launch.jvm_args);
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
