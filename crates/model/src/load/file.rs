use std::{borrow::Cow, collections::BTreeMap, convert, fmt, marker::PhantomData, time::Duration};

use derive_more::From;
use enum_map::EnumMap;
use miette::SourceSpan;
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor, value::MapAccessDeserializer},
};
use toml::Spanned;

use super::{
    ReferenceError, Relation, TaskId, TaskSpec,
    action::{Action, Command, FilePattern, FileSource, MissingValue, TaskProperty, TaskType},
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

pub type Relations = EnumMap<Relation, Vec<TaskId>>;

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

#[derive(Debug)]
pub enum FileNotation<T> {
    Pattern(T),
    Outputs(Reference),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outputs {
    outputs: Reference,
}

struct NotationVisitor<T>(PhantomData<T>);

impl<'de, T: TryFrom<String, Error: fmt::Display>> Visitor<'de> for NotationVisitor<T> {
    type Value = FileNotation<T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a file pattern or a table with `outputs`")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
        self.visit_string(text.to_owned())
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<Self::Value, E> {
        T::try_from(text).map(FileNotation::Pattern).map_err(E::custom)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        Outputs::deserialize(MapAccessDeserializer::new(map)).map(|Outputs { outputs }| FileNotation::Outputs(outputs))
    }
}

impl<'de, T: TryFrom<String, Error: fmt::Display>> Deserialize<'de> for FileNotation<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NotationVisitor(PhantomData))
    }
}

impl<T> FileNotation<T> {
    fn source(
        self,
        pattern: impl FnOnce(T) -> FilePattern,
        resolve: impl Fn(&Reference) -> Result<TaskId, Unresolved>,
    ) -> Result<FileSource, Unresolved> {
        match self {
            Self::Pattern(text) => Ok(FileSource::Pattern(pattern(text))),
            Self::Outputs(outputs) => resolve(&outputs).map(FileSource::Outputs),
        }
    }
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
    from: Option<Vec<FileNotation<String>>>,
    into: Option<String>,
    archive: Option<String>,
    #[serde(default)]
    inputs: Vec<FileNotation<FilePattern>>,
    #[serde(default)]
    sources: Vec<FileNotation<FilePattern>>,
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
        resolve: impl Fn(&Reference) -> Result<TaskId, Unresolved>,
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
            .map(|notation| notation.source(FilePattern::path, &resolve))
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

pub fn split(
    task: TaskFile,
    resolve: impl Fn(&Reference) -> Result<TaskId, Unresolved>,
) -> Result<(TaskSpec, Relations), Invalid> {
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
            .map(|notation| notation.source(convert::identity, &resolve))
            .collect::<Result<_, _>>()
    };
    let spec = TaskSpec {
        description: description.map(Cow::Owned),
        group: group.map(Cow::Owned),
        implementation: typed.into_implementation(task_type, &resolve)?,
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
    let mut relations: Relations =
        EnumMap::try_from_fn(|relation| references[relation].iter().map(&resolve).collect())?;
    relations[Relation::DependsOn].extend(spec.wired());
    relations.values_mut().for_each(|related| {
        related.sort_unstable();
        related.dedup();
    });
    Ok((spec, relations))
}
