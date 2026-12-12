use std::{
    cmp::Ordering,
    fmt::{self, Write},
};

use raddle_model::Build;
use smallvec::SmallVec;

use super::{
    builder::{ComponentKey, EdgeId, Resolution},
    config::NOTATION_CAPACITY,
    descriptor::Target,
    version::{Selector, compare},
};

struct Text(SmallVec<[u8; NOTATION_CAPACITY]>);

impl fmt::Write for Text {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

fn contains(text: impl fmt::Display, notation: &str) -> bool {
    let mut buffer = Text(SmallVec::new());
    write!(buffer, "{text}").is_ok()
        && (notation.is_empty()
            || buffer
                .0
                .windows(notation.len())
                .any(|window| window == notation.as_bytes()))
}

pub fn matches(resolution: &Resolution<'_>, build: &Build, edge: EdgeId, notation: &str) -> bool {
    let requested = match resolution.requested(edge) {
        Target::Module { module, version } => contains(format_args!("{module}:{}", version.required()), notation),
        Target::Project(project) => contains(build.projects().path(project), notation),
    };
    requested
        || resolution
            .selected(edge)
            .is_some_and(|component| match resolution.component_key(component) {
                ComponentKey::Module { module, version } | ComponentKey::Project { module, version, .. } => {
                    contains(format_args!("{module}:{version}"), notation)
                }
            })
}

pub fn compare_edges(resolution: &Resolution<'_>, build: &Build, left: EdgeId, right: EdgeId) -> Ordering {
    match (resolution.requested(left), resolution.requested(right)) {
        (Target::Project(_), Target::Module { .. }) => Ordering::Less,
        (Target::Module { .. }, Target::Project(_)) => Ordering::Greater,
        (Target::Project(left), Target::Project(right)) => {
            let projects = build.projects();
            projects.path(left).to_string().cmp(&projects.path(right).to_string())
        }
        (
            Target::Module {
                module: left_module,
                version: left_version,
            },
            Target::Module {
                module: right_module,
                version: right_version,
            },
        ) => {
            let exact = |edge: EdgeId| strict_match(resolution, edge);
            left_module
                .group
                .cmp(right_module.group)
                .then_with(|| left_module.name.cmp(right_module.name))
                .then_with(|| exact(right).cmp(&exact(left)))
                .then_with(|| compare_versions(left_version.required(), right_version.required()))
                .then_with(|| compare_from(resolution, build, left, right))
        }
    }
}

fn strict_match(resolution: &Resolution<'_>, edge: EdgeId) -> bool {
    match (
        resolution.requested(edge),
        resolution
            .selected(edge)
            .map(|component| resolution.component_key(component)),
    ) {
        (
            Target::Module { module, version },
            Some(ComponentKey::Module {
                module: chosen,
                version: actual,
            }),
        ) => module == chosen && version.required() == actual,
        (Target::Project(project), Some(ComponentKey::Project { project: actual, .. })) => project == actual,
        (Target::Module { module, version }, None) => match resolution.attempted(edge) {
            Target::Module {
                module: attempted,
                version: tried,
            } => module == attempted && version.required() == tried.required(),
            Target::Project(_) => false,
        },
        _ => false,
    }
}

fn compare_versions(left: &str, right: &str) -> Ordering {
    let dynamic = |version: &str| Selector::parse(version).is_dynamic();
    match (dynamic(left), dynamic(right)) {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (true, true) => left.cmp(right),
        (false, false) => compare(left, right),
    }
}

fn compare_from(resolution: &Resolution<'_>, build: &Build, left: EdgeId, right: EdgeId) -> Ordering {
    let key = |edge: EdgeId| resolution.component_key(resolution.origin(edge));
    match (key(left), key(right)) {
        (ComponentKey::Project { project: left, .. }, ComponentKey::Project { project: right, .. }) => {
            let projects = build.projects();
            projects.path(left).to_string().cmp(&projects.path(right).to_string())
        }
        (
            ComponentKey::Module {
                module: left_module,
                version: left_version,
            },
            ComponentKey::Module {
                module: right_module,
                version: right_version,
            },
        ) => left_module
            .group
            .cmp(right_module.group)
            .then_with(|| left_module.name.cmp(right_module.name))
            .then_with(|| compare(left_version, right_version)),
        (ComponentKey::Project { .. }, ComponentKey::Module { .. }) => Ordering::Less,
        (ComponentKey::Module { .. }, ComponentKey::Project { .. }) => Ordering::Greater,
    }
}
