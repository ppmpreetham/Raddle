use std::{borrow::Cow, convert};

use derive_more::From;
use enum_map::EnumMap;
use miette::SourceSpan;

use super::{
    Action, Command, FileNotation, FilePattern, Implementation, MissingValue, Reference, ReferenceError, Relation,
    Relations, Resolve, TaskFile, TaskProperty, TaskSpec, TaskType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownProperty {
    pub property: TaskProperty,
    pub task_type: TaskType,
}

#[derive(Debug)]
pub struct Unresolved {
    pub reason: ReferenceError,
    pub span: SourceSpan,
}

#[derive(Debug, From)]
pub enum Invalid {
    Property(UnknownProperty),
    Reference(Unresolved),
}

struct TypedProperties {
    command: Option<Command>,
    delete: Option<Vec<String>>,
    from: Option<Vec<FileNotation<String>>>,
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

    fn into_implementation(
        self,
        task_type: Option<TaskType>,
        resolver: &impl Resolve,
    ) -> Result<Option<Implementation>, Invalid> {
        let task_type = task_type.unwrap_or_else(|| {
            if self.command.is_some() {
                TaskType::Exec
            } else {
                TaskType::DefaultTask
            }
        });
        if let Some(property) = self.given().find(|property| !task_type.properties().contains(property)) {
            return Err(UnknownProperty { property, task_type }.into());
        }
        let Self {
            command,
            delete,
            from,
            into,
            archive,
        } = self;
        let missing = |property| Implementation::Invalid(MissingValue::new(task_type, property));
        let from = from
            .into_iter()
            .flatten()
            .map(|notation| notation.source(FilePattern::path, resolver))
            .collect::<Result<Vec<_>, _>>()?;
        let action = |action| Implementation::Action(action);
        Ok(match task_type {
            TaskType::DefaultTask => None,
            TaskType::Exec => Some(command.map_or_else(
                || missing(TaskProperty::Command),
                |command| action(Action::Exec(command)),
            )),
            TaskType::Delete => Some(action(Action::Delete(
                delete.into_iter().flatten().map(FilePattern::path).collect(),
            ))),
            TaskType::Copy => Some(match into {
                None => missing(TaskProperty::Into),
                Some(into) => action(Action::Copy {
                    from,
                    into: FilePattern::path(into),
                }),
            }),
            TaskType::Zip => Some(match archive {
                None => missing(TaskProperty::Archive),
                Some(archive) => action(Action::Zip {
                    from,
                    archive: FilePattern::path(archive),
                }),
            }),
        })
    }
}

pub fn split(task: TaskFile, resolver: &impl Resolve) -> Result<(TaskSpec, Relations), Invalid> {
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
    let files = |notations: Vec<FileNotation<FilePattern>>| {
        notations
            .into_iter()
            .map(|notation| notation.source(convert::identity, resolver))
            .collect::<Result<_, _>>()
    };
    let spec = TaskSpec {
        description: description.map(Cow::Owned),
        group: group.map(Cow::Owned),
        implementation: typed.into_implementation(task_type, resolver)?,
        inputs: files(inputs)?,
        sources: files(sources)?,
        outputs,
        destroys,
        enabled: enabled.unwrap_or(true),
        cacheable,
        timeout,
    };
    let references: EnumMap<Relation, Vec<Reference>> =
        EnumMap::from_array([depends_on, must_run_after, should_run_after, finalized_by]);
    let relations = EnumMap::try_from_fn(|relation| {
        references[relation]
            .iter()
            .map(|reference| resolver.task(reference))
            .collect()
    })?;
    Ok((spec, relations))
}
