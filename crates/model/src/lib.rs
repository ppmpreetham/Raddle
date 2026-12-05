mod action;
mod builtin;
mod config;
mod error;
mod file;
mod load;
mod name;
mod option;
mod path;
mod project;
mod project_property;
mod properties;
mod resolve;
mod task;

pub use action::{Action, Command, FilePattern, MissingValue};
pub use builtin::Builtin;
pub use config::SEPARATOR;
pub use error::{LoadError, LoadErrorKind, ReferenceError};
pub use load::load;
pub use option::{Argument, OptionError, TaskOption, Token};
pub use path::{Path, compare_ignoring_case, compare_names, compare_paths};
pub use project::{ProjectId, Projects};
pub use project_property::{ProjectProperty, PropertyValue, project_properties, project_property};
pub use properties::{Properties, Property, StartParameter};
pub use task::{Relation, Role, TaskId, TaskSpec, Tasks, Work};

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
