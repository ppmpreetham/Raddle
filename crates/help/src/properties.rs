use std::{
    fmt::{self, Display, Write},
    iter,
};

use itertools::Itertools;
use raddle_model::{Build, ProjectId, Projects, PropertyValue, project_properties, project_property};
use raddle_text::{capitalized, heading};

use super::config::{ELIDED, HASH_MULTIPLIER, INITIAL_CAPACITY, NULL};

pub fn report(out: &mut impl Write, build: &Build, project: ProjectId, property: Option<&str>) -> fmt::Result {
    let projects = build.projects();
    write!(out, "{}", heading(capitalized(projects.display(project))))?;
    match property {
        Some(name) => writeln!(
            out,
            "{name}: {}",
            value(projects, project_property(build, project, name))
        ),
        None => project_properties(build, project)
            .try_for_each(|(name, property)| writeln!(out, "{name}: {}", value(projects, property))),
    }
}

fn value<'a>(projects: &'a Projects, property: PropertyValue<'a>) -> impl Display {
    fmt::from_fn(move |f| match property {
        PropertyValue::Null => f.write_str(NULL),
        PropertyValue::Text(text) => f.write_str(text),
        PropertyValue::Number(number) => write!(f, "{number}"),
        PropertyValue::Directory(dir) => write!(f, "{}", dir.display()),
        PropertyValue::BuildFile(project) => write!(f, "{}", projects.build_file(project)),
        PropertyValue::DefaultGroup(project) => write!(f, "{}", projects.default_group(project)),
        PropertyValue::Project(project) => write!(f, "{}", projects.display(project)),
        PropertyValue::Projects { of, inclusive } => {
            let listed = projects.within(of).filter(|&project| inclusive || project != of);
            write!(f, "[{}]", listed.map(|project| projects.display(project)).format(", "))
        }
        PropertyValue::Children(project) => children(f, projects, projects.children(project)),
        PropertyValue::Names(names) => write!(f, "[{}]", names.iter().format(", ")),
        PropertyValue::Elided => f.write_str(ELIDED),
    })
}

fn children(f: &mut fmt::Formatter<'_>, projects: &Projects, children: &[ProjectId]) -> fmt::Result {
    let capacity = capacity(children.len());
    let bucket = |child: &&ProjectId| {
        let hash = java_hash(projects.name(**child));
        (hash ^ (hash >> 16)) & (capacity - 1)
    };
    let ordered = (0..capacity).flat_map(|index| children.iter().filter(move |child| bucket(child) == index));
    write!(
        f,
        "{{{}}}",
        ordered.format_with(", ", |&child, g| g(&format_args!(
            "{}={}",
            projects.name(child),
            projects.display(child)
        )))
    )
}

fn capacity(len: usize) -> u32 {
    iter::successors(Some(INITIAL_CAPACITY), |capacity| capacity.checked_mul(2))
        .find(|&capacity| usize::try_from(capacity / 4 * 3).is_ok_and(|threshold| len <= threshold))
        .unwrap_or(INITIAL_CAPACITY)
}

fn java_hash(text: &str) -> u32 {
    text.encode_utf16().fold(0_u32, |hash, unit| {
        hash.wrapping_mul(HASH_MULTIPLIER).wrapping_add(u32::from(unit))
    })
}
