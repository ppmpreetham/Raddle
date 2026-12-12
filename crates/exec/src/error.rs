use std::{error::Error, fmt, io, path::PathBuf};

use derive_more::From;
use miette::Diagnostic;
use raddle_deps::ResolveError;
use raddle_model::{MissingValue, Path};
use raddle_publish::PublishError;
use thiserror::Error;

#[derive(Debug, Error, Diagnostic)]
#[error("Execution failed for task '{task}'.")]
#[diagnostic(code(raddle::task_failed))]
pub struct TaskFailure<'a> {
    pub task: &'a Path,
    #[source]
    pub cause: ActionError,
}

#[derive(Debug, Error, Diagnostic)]
#[error("Could not evaluate onlyIf predicate for task '{task}'.")]
#[diagnostic(code(raddle::only_if))]
pub struct Predicate<'a> {
    pub task: &'a Path,
    #[source]
    pub source: io::Error,
}

#[derive(Debug, Error)]
#[error("Process 'command '{program}'' finished with non-zero exit value {code}")]
pub struct Exited {
    pub program: String,
    pub code: i32,
}

#[derive(Debug, Error)]
pub enum ActionError {
    #[error("A problem occurred starting process 'command '{program}''")]
    Start {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Exit(Exited),
    #[error("Could not read the output of process 'command '{program}''")]
    Output {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error("The task action panicked.")]
    Panic,
    #[error(transparent)]
    Resolve(#[from] ResolveError),
    #[error(transparent)]
    Publish(#[from] PublishError),
    #[error("Timeout has been exceeded")]
    Timeout,
    #[error("Unable to delete {} '{}'", if *.directory { "directory" } else { "file" }, .path.display())]
    Remove {
        path: PathBuf,
        directory: bool,
        #[source]
        source: io::Error,
    },
    #[error("Could not copy file '{}' to '{}'.", .from.display(), .to.display())]
    Copy {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not add file '{}' to ZIP '{}'.", .file.display(), .archive.display())]
    Zip {
        file: PathBuf,
        archive: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Entry {entry} is a duplicate but no duplicate handling strategy has been set.")]
    Duplicate { entry: String },
    #[error("Could not create ZIP '{}'.", .archive.display())]
    ZipCreate {
        archive: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Failed to load cache entry {key} for task '{task}': {source}")]
    CacheLoad {
        key: String,
        task: String,
        #[source]
        source: io::Error,
    },
    #[error("Failed to store cache entry {key} for task '{task}': {source}")]
    CacheStore {
        key: String,
        task: String,
        #[source]
        source: io::Error,
    },
    #[error("Couldn't delete {}", .path.display())]
    Delete {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{0}")]
    CompilerArguments(&'static str),
    #[error("{0}")]
    Report(String),
    #[error("Could not find a Java installation: set JAVA_HOME or put javac on the PATH.")]
    NoToolchain,
    #[error("Could not determine the Java version of '{}'.", .home.display())]
    ToolchainVersion { home: PathBuf },
    #[error("Could not create directory '{}'.", .path.display())]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not write options file '{}'.", .path.display())]
    ArgumentsFile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Compilation failed with exit code {code}; see the compiler error output for details.")]
    Compilation { code: i32 },
    #[error("No main class specified and classpath is not an executable jar.")]
    NoMainClass,
    #[error("Could not write to file '{}'.", .path.display())]
    Script {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Failed to store javadoc options.")]
    JavadocOptions {
        #[source]
        source: io::Error,
    },
    #[error(
        "Javadoc generation failed. Generated Javadoc options file (useful for troubleshooting): '{}'",
        .options.display()
    )]
    Javadoc {
        options: PathBuf,
        #[source]
        exit: Exited,
    },
    #[error("Could not read '{}'.", .path.display())]
    Fingerprint {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[derive(Debug, Error, Diagnostic)]
#[diagnostic(code(raddle::history))]
pub enum HistoryError {
    #[error("could not access the task history at {}", .path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not encode the task history")]
    Encode(#[from] postcard::Error),
}

#[derive(Debug, Error)]
pub enum Warning {
    #[error("The task history could not be read and was reset.")]
    HistoryReset,
    #[error("Could not clean up the build cache at {}: {source}", .path.display())]
    CacheCleanup {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[derive(Debug, Error, Diagnostic)]
#[error("Unable to make progress running work. There are items queued for execution but none of them can be started")]
#[diagnostic(code(raddle::stalled))]
pub struct Stalled;

#[derive(Debug)]
pub struct Invalid<'a> {
    pub task: &'a Path,
    pub problem: MissingValue,
}

impl fmt::Display for Invalid<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.problem.describe(self.task))
    }
}

#[derive(Debug, From)]
pub enum BuildFailure<'a> {
    Task(TaskFailure<'a>),
    Predicate(Predicate<'a>),
    Invalid(Invalid<'a>),
    Stalled(Stalled),
}

impl fmt::Display for BuildFailure<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Task(failure) => failure.fmt(f),
            Self::Predicate(failure) => failure.fmt(f),
            Self::Invalid(invalid) => invalid.fmt(f),
            Self::Stalled(stalled) => stalled.fmt(f),
        }
    }
}

impl Error for BuildFailure<'_> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Task(failure) => failure.source(),
            Self::Predicate(failure) => failure.source(),
            Self::Invalid(_) | Self::Stalled(_) => None,
        }
    }
}
