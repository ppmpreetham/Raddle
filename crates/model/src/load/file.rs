mod split;

pub use split::{Invalid, UnknownProperty, Unresolved, split};

use split::OptionsFile;

use std::{collections::BTreeMap, fmt, marker::PhantomData, time::Duration};

use enum_map::EnumMap;
use indexmap::IndexMap;
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor, value::MapAccessDeserializer},
};
use toml::Spanned;

use super::{
    Action, Command, Compatibility, Compile, ConfigurationId, FilePattern, FileSource, Javadoc, ReferenceError,
    Relation, TaskId, TaskSpec, config,
    dependencies::{
        AttributesSchemaFile, ComponentFile, ConfigurationFile, DependencyNotation, ExclusiveFile, JavaFile,
        LockingFile, ModuleFile, RepositoryFile, TransformFile,
    },
    error::MissingValue,
    name::{Configuration as ConfigurationNoun, Include, Name, Project, Task, TaskProperty, TaskType},
    plugin::{BaseFile, PluginRequest},
    task::{Implementation, OnlyIf},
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
    pub plugins: Vec<Spanned<PluginRequest>>,
    pub group: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub default_tasks: Vec<String>,
    #[serde(default)]
    pub tasks: BTreeMap<Name<Task>, TaskFile>,
    #[serde(default)]
    pub repositories: Vec<RepositoryFile>,
    #[serde(default)]
    pub configurations: BTreeMap<Name<ConfigurationNoun>, ConfigurationFile>,
    #[serde(default)]
    pub dependencies: BTreeMap<Spanned<String>, Vec<DependencyNotation>>,
    #[serde(default)]
    pub constraints: BTreeMap<Spanned<String>, Vec<DependencyNotation>>,
    #[serde(default)]
    pub modules: IndexMap<Spanned<String>, ModuleFile>,
    #[serde(default)]
    pub components: IndexMap<Spanned<String>, ComponentFile>,
    #[serde(default)]
    pub dependency_locking: LockingFile,
    #[serde(default)]
    pub attributes_schema: AttributesSchemaFile,
    #[serde(default)]
    pub transforms: Vec<TransformFile>,
    #[serde(default)]
    pub exclusive_content: Vec<ExclusiveFile>,
    pub java: Option<Spanned<JavaFile>>,
    pub base: Option<Spanned<BaseFile>>,
}

pub trait Resolve {
    fn task(&self, reference: &Reference) -> Result<TaskId, Unresolved>;

    fn configuration(&self, reference: &Reference) -> Result<ConfigurationId, Unresolved>;

    fn archive(&self, extension: &str, classifier: Option<&str>) -> Option<String>;

    fn compatibility(&self) -> Compatibility;

    fn api_title(&self) -> String;
}

#[derive(Debug)]
pub enum FileNotation<T> {
    Pattern(T),
    Wired(Wiring),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wiring {
    Outputs(Reference),
    Configuration(Reference),
}

struct NotationVisitor<T>(PhantomData<T>);

impl<'de, T: TryFrom<String, Error: fmt::Display>> Visitor<'de> for NotationVisitor<T> {
    type Value = FileNotation<T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a file pattern, or a table with `outputs` or `configuration`")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
        self.visit_string(text.to_owned())
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<Self::Value, E> {
        T::try_from(text).map(FileNotation::Pattern).map_err(E::custom)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        Wiring::deserialize(MapAccessDeserializer::new(map)).map(FileNotation::Wired)
    }
}

impl<'de, T: TryFrom<String, Error: fmt::Display>> Deserialize<'de> for FileNotation<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NotationVisitor(PhantomData))
    }
}

impl<T> FileNotation<T> {
    fn source(self, pattern: impl FnOnce(T) -> FilePattern, resolver: &impl Resolve) -> Result<FileSource, Unresolved> {
        match self {
            Self::Pattern(text) => Ok(FileSource::Pattern(pattern(text))),
            Self::Wired(Wiring::Outputs(task)) => resolver.task(&task).map(FileSource::Outputs),
            Self::Wired(Wiring::Configuration(configuration)) => {
                resolver.configuration(&configuration).map(FileSource::Configuration)
            }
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
    archive_classifier: Option<String>,
    source: Option<Vec<FileNotation<FilePattern>>>,
    classpath: Option<Vec<FileNotation<String>>>,
    destination_directory: Option<String>,
    options: Option<OptionsFile>,
    title: Option<String>,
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
    only_if: Vec<OnlyIf>,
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
            archive_classifier,
            source,
            classpath,
            destination_directory,
            options,
            title,
            inputs,
            sources,
            outputs,
            destroys,
            enabled,
            only_if,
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
        self.archive_classifier = archive_classifier.or(self.archive_classifier);
        self.source = extended(self.source, source);
        self.classpath = classpath.or(self.classpath);
        self.destination_directory = destination_directory.or(self.destination_directory);
        self.options = match (self.options, options) {
            (Some(base), Some(more)) => Some(base.configure(more)),
            (base, more) => more.or(base),
        };
        self.title = title.or(self.title);
        self.inputs.extend(inputs);
        self.sources.extend(sources);
        self.outputs.extend(outputs);
        self.destroys.extend(destroys);
        self.enabled = enabled.or(self.enabled);
        self.only_if.extend(only_if);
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
