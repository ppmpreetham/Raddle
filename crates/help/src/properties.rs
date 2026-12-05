use std::fmt::{self, Write};

use raddle_model::{Build, ProjectId, project_properties, project_property};
use raddle_text::{capitalized, heading};

pub fn report(out: &mut impl Write, build: &Build, project: ProjectId, property: Option<&str>) -> fmt::Result {
    write!(out, "{}", heading(capitalized(build.projects().display(project))))?;
    match property {
        Some(name) => writeln!(out, "{name}: {}", project_property(build, project, name)),
        None => project_properties(build, project).try_for_each(|(name, value)| writeln!(out, "{name}: {value}")),
    }
}
