use std::{borrow::Cow, collections::BTreeMap, time::Duration};

use enum_map::EnumMap;
use serde::Deserialize;
use toml::Spanned;

use super::{
    Relation, TaskSpec,
    action::{Action, Command, FilePattern, MissingValue, TaskProperty, TaskType},
    name::{Include, Name, Project, Task},
    task::Implementation,
};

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
    pub plugins: Vec<Spanned<String>>,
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
    #[serde(rename = "type")]
    task_type: Option<TaskType>,
    command: Option<Command>,
    delete: Option<Vec<String>>,
    from: Option<Vec<String>>,
    into: Option<String>,
    archive: Option<String>,
    #[serde(default)]
    inputs: Vec<FilePattern>,
    #[serde(default)]
    sources: Vec<FilePattern>,
    #[serde(default)]
    outputs: Vec<FilePattern>,
    #[serde(default)]
    destroys: Vec<FilePattern>,
    enabled: Option<bool>,
    #[serde(default)]
    cacheable: bool,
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

impl TaskFile {
    pub(crate) const fn declares_type(&self) -> bool {
        self.task_type.is_some()
    }

    pub(crate) fn configure(mut self, configuration: Self) -> Self {
        let Self {
            description,
            group,
            task_type: _,
            command,
            delete,
            from,
            into,
            archive,
            inputs,
            sources,
            outputs,
            destroys,
            enabled,
            cacheable,
            timeout,
            depends_on,
            must_run_after,
            should_run_after,
            finalized_by,
        } = configuration;
        self.description = description.or(self.description);
        self.group = group.or(self.group);
        self.command = command.or(self.command);
        self.delete = extended(self.delete, delete);
        self.from = extended(self.from, from);
        self.into = into.or(self.into);
        self.archive = archive.or(self.archive);
        self.inputs.extend(inputs);
        self.sources.extend(sources);
        self.outputs.extend(outputs);
        self.destroys.extend(destroys);
        self.enabled = enabled.or(self.enabled);
        self.cacheable |= cacheable;
        self.timeout = timeout.or(self.timeout);
        self.depends_on.extend(depends_on);
        self.must_run_after.extend(must_run_after);
        self.should_run_after.extend(should_run_after);
        self.finalized_by.extend(finalized_by);
        self
    }
}

fn extended<T>(base: Option<Vec<T>>, more: Option<Vec<T>>) -> Option<Vec<T>> {
    match (base, more) {
        (Some(mut base), Some(more)) => {
            base.extend(more);
            Some(base)
        }
        (base, more) => base.or(more),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownProperty {
    pub property: TaskProperty,
    pub task_type: TaskType,
}

struct TypedProperties {
    command: Option<Command>,
    delete: Option<Vec<String>>,
    from: Option<Vec<String>>,
    into: Option<String>,
    archive: Option<String>,
}

impl TypedProperties {
    fn given(&self) -> impl Iterator<Item = TaskProperty> {
        [
            (TaskProperty::Command, self.command.is_some()),
            (TaskProperty::Delete, self.delete.is_some()),
            (TaskProperty::From, self.from.is_some()),
            (TaskProperty::Into, self.into.is_some()),
            (TaskProperty::Archive, self.archive.is_some()),
        ]
        .into_iter()
        .filter_map(|(property, given)| given.then_some(property))
    }

    fn into_implementation(self, task_type: Option<TaskType>) -> Result<Option<Implementation>, UnknownProperty> {
        let task_type = task_type.unwrap_or_else(|| {
            if self.command.is_some() {
                TaskType::Exec
            } else {
                TaskType::DefaultTask
            }
        });
        if let Some(property) = self.given().find(|property| !task_type.properties().contains(property)) {
            return Err(UnknownProperty { property, task_type });
        }
        let Self {
            command,
            delete,
            from,
            into,
            archive,
        } = self;
        let missing = |property| Implementation::Invalid(MissingValue::new(task_type, property));
        let paths = |values: Option<Vec<String>>| values.into_iter().flatten().map(FilePattern::path).collect();
        let action = |action| Implementation::Action(action);
        Ok(match task_type {
            TaskType::DefaultTask => None,
            TaskType::Exec => Some(command.map_or_else(
                || missing(TaskProperty::Command),
                |command| action(Action::Exec(command)),
            )),
            TaskType::Delete => Some(action(Action::Delete(paths(delete)))),
            TaskType::Copy => Some(into.map_or_else(
                || missing(TaskProperty::Into),
                |into| {
                    action(Action::Copy {
                        from: paths(from),
                        into: FilePattern::path(into),
                    })
                },
            )),
            TaskType::Zip => Some(archive.map_or_else(
                || missing(TaskProperty::Archive),
                |archive| {
                    action(Action::Zip {
                        from: paths(from),
                        archive: FilePattern::path(archive),
                    })
                },
            )),
        })
    }
}

pub fn split(task: TaskFile) -> Result<(TaskSpec, EnumMap<Relation, Vec<Reference>>), UnknownProperty> {
    let TaskFile {
        description,
        group,
        task_type,
        command,
        delete,
        from,
        into,
        archive,
        inputs,
        sources,
        outputs,
        destroys,
        enabled,
        cacheable,
        timeout,
        depends_on,
        must_run_after,
        should_run_after,
        finalized_by,
    } = task;
    let typed = TypedProperties {
        command,
        delete,
        from,
        into,
        archive,
    };
    let spec = TaskSpec {
        description: description.map(Cow::Owned),
        group: group.map(Cow::Owned),
        implementation: typed.into_implementation(task_type)?,
        inputs,
        sources,
        outputs,
        destroys,
        enabled: enabled.unwrap_or(true),
        cacheable,
        timeout,
    };
    Ok((
        spec,
        EnumMap::from_array([depends_on, must_run_after, should_run_after, finalized_by]),
    ))
}
