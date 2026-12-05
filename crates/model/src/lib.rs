mod builtin;
mod config;
mod error;
mod file;
mod load;
mod name;
mod option;
mod path;
mod project;
mod resolve;
mod task;

pub use builtin::Builtin;
pub use config::SEPARATOR;
pub use error::{LoadError, LoadErrorKind, ReferenceError};
pub use load::load;
pub use option::{Argument, OptionError, TaskOption, Token};
pub use path::{Path, compare_ignoring_case, compare_names, compare_paths};
pub use project::{ProjectId, Projects};
pub use task::{Command, FilePattern, Relation, Role, TaskId, TaskSpec, Tasks, Work};

#[derive(Debug)]
pub struct Build {
    projects: Projects,
    tasks: Tasks,
}

impl Build {
    #[must_use]
    pub const fn projects(&self) -> &Projects {
        &self.projects
    }

    #[must_use]
    pub const fn tasks(&self) -> &Tasks {
        &self.tasks
    }
}
