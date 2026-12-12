mod application;
mod notation;
mod publishing;
mod split;

pub use application::ApplicationFile;
pub use notation::Unresolved;
pub use publishing::{Publishing, PublishingFile, publications};
pub use split::{Invalid, UnknownProperty, split};

use application::Launching;
use notation::FileNotation;
use split::OptionsFile;

use std::{collections::BTreeMap, time::Duration};

use enum_map::EnumMap;
use indexmap::IndexMap;
use serde::Deserialize;
use toml::Spanned;

use super::{
    Action, Command, Compatibility, Compile, ConfigurationId, Convention, FilePattern, FileSource, Javadoc, Launch,
    LoadError, LoadErrorKind, Plugin, ProjectId, Projects, Properties, ReferenceError, Relation, Repository, Scope,
    StartScripts, TaskId, TaskSpec, config,
    dependency::{Component, Identity, Publication, Publications, PublishingRepository, RepositoryRoot},
    implicit_group,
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
    pub application: Option<Spanned<ApplicationFile>>,
    pub publishing: Option<Spanned<PublishingFile>>,
}

pub trait Resolve {
    fn task(&self, reference: &Reference) -> Result<TaskId, Unresolved>;

    fn configuration(&self, reference: &Reference) -> Result<ConfigurationId, Unresolved>;

    fn archive(&self, extension: &str, classifier: Option<&str>) -> Option<String>;

    fn compatibility(&self) -> Compatibility;

    fn api_title(&self) -> String;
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
    main_class: Option<String>,
    jvm_args: Option<Vec<String>>,
    args: Option<Vec<String>>,
    application_name: Option<String>,
    executable_dir: Option<String>,
    default_jvm_opts: Option<Vec<String>>,
    output_directory: Option<String>,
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
            main_class,
            jvm_args,
            args,
            application_name,
            executable_dir,
            default_jvm_opts,
            output_directory,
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
        self.main_class = main_class.or(self.main_class);
        self.jvm_args = jvm_args.or(self.jvm_args);
        self.args = args.or(self.args);
        self.application_name = application_name.or(self.application_name);
        self.executable_dir = executable_dir.or(self.executable_dir);
        self.default_jvm_opts = default_jvm_opts.or(self.default_jvm_opts);
        self.output_directory = output_directory.or(self.output_directory);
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
