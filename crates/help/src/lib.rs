mod config;
mod dependencies;
mod general;
mod insight;
mod projects;
mod properties;
mod task;
mod tasks;

use std::fmt;

use raddle_model::{Build, ProjectId};
use raddle_plan::Invocation;

pub use general::missing_build;

pub enum Problem {
    Format,
    Invalid(String),
}

impl From<fmt::Error> for Problem {
    fn from(_: fmt::Error) -> Self {
        Self::Format
    }
}

#[must_use]
pub fn render(build: &Build, project: ProjectId, invocation: &Invocation) -> String {
    run(build, project, invocation).unwrap_or_else(|message| format!("{message}\n"))
}

pub fn run(build: &Build, project: ProjectId, invocation: &Invocation) -> Result<String, String> {
    let mut out = String::new();
    let written = match invocation {
        Invocation::Dependencies { configuration } => dependencies::report(&mut out, build, project, *configuration),
        Invocation::DependencyInsight {
            configuration,
            dependency,
            single_path,
            all_variants,
        } => insight::report(
            &mut out,
            build,
            project,
            (*configuration, *dependency, *single_path, *all_variants),
        ),
        Invocation::Help(None) => general::help(&mut out).map_err(Problem::from),
        Invocation::Help(Some(help)) => task::help(&mut out, build, help).map_err(Problem::from),
        Invocation::Projects => projects::report(&mut out, build, project).map_err(Problem::from),
        Invocation::Properties { property } => {
            properties::report(&mut out, build, project, *property).map_err(Problem::from)
        }
        Invocation::Tasks { all } => tasks::report(&mut out, build, project, *all).map_err(Problem::from),
    };
    match written {
        Ok(()) => Ok(out),
        Err(Problem::Format) => Ok(String::new()),
        Err(Problem::Invalid(message)) => Err(message),
    }
}
