mod general;
mod projects;
mod task;
mod tasks;

use raddle_model::{Build, ProjectId};
use raddle_plan::Invocation;

pub use general::missing_build;

const COMMAND: &str = "raddle";

#[must_use]
pub fn render(build: &Build, project: ProjectId, invocation: &Invocation) -> String {
    let mut out = String::new();
    let written = match invocation {
        Invocation::Help(None) => general::help(&mut out),
        Invocation::Help(Some(help)) => task::help(&mut out, build, help),
        Invocation::Projects => projects::report(&mut out, build, project),
        Invocation::Tasks { all } => tasks::report(&mut out, build, project, *all),
    };
    written.map_or_default(|()| out)
}
