use std::{borrow::Cow, io, path::PathBuf};

use miette::{Diagnostic, NamedSource, SourceSpan};
use thiserror::Error;

use super::{
    Path,
    action::{TaskProperty, TaskType},
    name::NameError,
};

pub type Source = NamedSource<String>;

#[derive(Debug, Error, Diagnostic)]
#[error(transparent)]
#[diagnostic(transparent)]
pub struct LoadError(Box<LoadErrorKind>);

impl<E: Into<LoadErrorKind>> From<E> for LoadError {
    fn from(kind: E) -> Self {
        Self(Box::new(kind.into()))
    }
}

impl LoadError {
    #[must_use]
    pub fn kind(&self) -> &LoadErrorKind {
        &self.0
    }
}

#[derive(Debug, Error, Diagnostic)]
pub enum LoadErrorKind {
    #[error("could not read {}", .path.display())]
    #[diagnostic(code(raddle::read))]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not load properties from '{}'.", .path.display())]
    #[diagnostic(code(raddle::properties))]
    Properties {
        path: PathBuf,
        #[source]
        source: java_properties::PropertiesError,
    },
    #[error("Directory '{}' does not contain a Raddle build.", .dir.display())]
    #[diagnostic(code(raddle::no_build))]
    NoBuild { dir: PathBuf },
    #[error(
        "Project directory '{}' is not part of the build defined by settings '{root_name}'. If this is an unrelated build, it must have its own settings file.",
        .dir.display()
    )]
    #[diagnostic(code(raddle::outside_build))]
    OutsideBuild { dir: PathBuf, root_name: String },
    #[error(transparent)]
    #[diagnostic(code(raddle::root_name))]
    RootName(#[from] NameError),
    #[error("Could not set unknown property '{property}' for task '{task}' of type {}.", .task_type.qualified())]
    #[diagnostic(code(raddle::unknown_property))]
    UnknownProperty {
        task: Path,
        property: TaskProperty,
        task_type: TaskType,
    },
    #[error("Plugin with id '{id}' not found.")]
    #[diagnostic(code(raddle::unknown_plugin))]
    UnknownPlugin {
        id: String,
        #[source_code]
        src: Source,
        #[label("applied here")]
        span: SourceSpan,
    },
    #[error("Cannot add task '{0}' as a task with that name already exists.")]
    #[diagnostic(code(raddle::duplicate_task))]
    DuplicateTask(Cow<'static, str>),
    #[error("'buildSrc' cannot be used as a project name as it is a reserved name")]
    #[diagnostic(code(raddle::reserved_name))]
    ReservedName,
    #[error(
        "Configuring project '{path}' without an existing directory is not allowed. The configured projectDirectory '{}' does not exist, can't be written to or is not a directory.",
        .dir.display()
    )]
    #[diagnostic(
        code(raddle::missing_project_dir),
        help("Make sure the project directory exists and is writable.")
    )]
    MissingProjectDir { path: Path, dir: PathBuf },
    #[error("{message}")]
    #[diagnostic(code(raddle::syntax))]
    Syntax {
        message: String,
        #[source_code]
        src: Source,
        #[label("here")]
        span: Option<SourceSpan>,
    },
    #[error("{reason}")]
    #[diagnostic(code(raddle::reference))]
    Reference {
        reason: ReferenceError,
        #[source_code]
        src: Source,
        #[label("referenced here")]
        span: SourceSpan,
    },
}

#[derive(Debug, Error)]
pub enum ReferenceError {
    #[error("A path must be specified!")]
    Empty,
    #[error("The root path is not a valid task path")]
    Root,
    #[error("Project with path '{0}' not found in build ':'.")]
    Project(Path),
    #[error("Task with name '{name}' not found in {project}.")]
    Task { name: String, project: String },
}
