mod action;
mod builtin;
mod config;
mod error;
mod id;
mod load;
mod name;
mod option;
mod path;
mod plugin;
mod project;
mod task;

pub use action::{Action, Command, FilePattern, FileSource, MissingValue};
pub use builtin::Builtin;
pub use config::SEPARATOR;
pub use error::{LoadError, LoadErrorKind, ReferenceError};
pub use id::{ProjectId, TaskId};
pub use load::load;
pub use option::{Argument, OptionError, TaskOption, Token};
pub use path::{Path, compare_ignoring_case, compare_names, compare_paths};
pub use plugin::Plugin;
pub use project::{Projects, Properties, Property, StartParameter, project_properties, project_property};
pub use task::{Relation, Role, TaskSpec, Tasks, Work};

#[derive(Debug)]
pub struct Build {
    projects: Projects,
    tasks: Tasks,
    properties: Properties,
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

    #[must_use]
    pub const fn properties(&self) -> &Properties {
        &self.properties
    }
}
