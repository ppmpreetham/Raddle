mod config;
mod dependencies;
mod general;
mod insight;
mod projects;
mod properties;
mod task;
mod tasks;

use raddle_model::{Build, ProjectId};
use raddle_plan::Invocation;

pub use general::missing_build;

#[must_use]
pub fn render(build: &Build, project: ProjectId, invocation: &Invocation) -> String {
    let mut out = String::new();
    let written = match invocation {
        Invocation::Dependencies { configuration } => dependencies::report(&mut out, build, project, *configuration),
        Invocation::DependencyInsight {
            configuration,
            dependency,
            single_path,
        } => insight::report(&mut out, build, project, (*configuration, *dependency, *single_path)),
        Invocation::Help(None) => general::help(&mut out),
        Invocation::Help(Some(help)) => task::help(&mut out, build, help),
        Invocation::Projects => projects::report(&mut out, build, project),
        Invocation::Properties { property } => properties::report(&mut out, build, project, *property),
        Invocation::Tasks { all } => tasks::report(&mut out, build, project, *all),
    };
    written.map_or_default(|()| out)
}
