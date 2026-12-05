use std::{borrow::Cow, collections::BTreeMap, time::Duration};

use enum_map::EnumMap;
use serde::Deserialize;
use toml::Spanned;

use super::{
    Command, FilePattern, Relation, TaskSpec,
    name::{Include, Name, Project, Task},
    task::Action,
};

pub const SETTINGS_FILE: &str = "settings.toml";
pub const BUILD_FILE: &str = "build.toml";

const _: () = assert!(
    Relation::DependsOn as usize == 0
        && Relation::MustRunAfter as usize == 1
        && Relation::ShouldRunAfter as usize == 2
        && Relation::FinalizedBy as usize == 3
);

pub type Reference = Spanned<String>;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsFile {
    pub name: Option<Name<Project>>,
    #[serde(default)]
    pub include: Vec<Include>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct BuildFile {
    #[serde(default)]
    pub default_tasks: Vec<String>,
    #[serde(default)]
    pub tasks: BTreeMap<Name<Task>, TaskFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct TaskFile {
    description: Option<String>,
    group: Option<String>,
    command: Option<Command>,
    #[serde(default)]
    inputs: Vec<FilePattern>,
    #[serde(default)]
    sources: Vec<FilePattern>,
    #[serde(default)]
    outputs: Vec<FilePattern>,
    #[serde(default)]
    destroys: Vec<FilePattern>,
    enabled: Option<bool>,
    #[serde(default, with = "humantime_serde")]
    timeout: Option<Duration>,
    #[serde(default)]
    depends_on: Vec<Reference>,
    #[serde(default)]
    must_run_after: Vec<Reference>,
    #[serde(default)]
    should_run_after: Vec<Reference>,
    #[serde(default)]
    finalized_by: Vec<Reference>,
}

pub fn split(task: TaskFile) -> (TaskSpec, EnumMap<Relation, Vec<Reference>>) {
    let TaskFile {
        description,
        group,
        command,
        inputs,
        sources,
        outputs,
        destroys,
        enabled,
        timeout,
        depends_on,
        must_run_after,
        should_run_after,
        finalized_by,
    } = task;
    let spec = TaskSpec {
        description: description.map(Cow::Owned),
        group: group.map(Cow::Owned),
        action: command.map(Action::Command),
        inputs,
        sources,
        outputs,
        destroys,
        enabled: enabled.unwrap_or(true),
        timeout,
    };
    (
        spec,
        EnumMap::from_array([depends_on, must_run_after, should_run_after, finalized_by]),
    )
}
