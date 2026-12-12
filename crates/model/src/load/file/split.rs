use std::{borrow::Cow, convert};

use derive_more::From;
use enum_map::EnumMap;
use miette::SourceSpan;
use serde::Deserialize;

use super::{
    Action, Command, Compile, FileNotation, FilePattern, FileSource, Implementation, Launching, MissingValue, Reference,
    ReferenceError, Relation, Relations, Resolve, TaskFile, TaskProperty, TaskSpec, TaskType,
    config::{JAR_EXTENSION, ZIP_EXTENSION},
    extended,
};

type Notations = Option<Vec<FileNotation<String>>>;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct OptionsFile {
    annotation_processor_path: Notations,
    header_output_directory: Option<String>,
    generated_source_output_directory: Option<String>,
    compiler_args: Option<Vec<String>>,
}

impl OptionsFile {
    pub(super) fn configure(self, configuration: Self) -> Self {
        Self {
            annotation_processor_path: configuration
                .annotation_processor_path
                .or(self.annotation_processor_path),
            header_output_directory: configuration.header_output_directory.or(self.header_output_directory),
            generated_source_output_directory: configuration
                .generated_source_output_directory
                .or(self.generated_source_output_directory),
            compiler_args: extended(self.compiler_args, configuration.compiler_args),
        }
    }
}

fn files(notations: Notations, resolver: &impl Resolve) -> Result<Vec<FileSource>, Unresolved> {
    notations
        .into_iter()
        .flatten()
        .map(|notation| notation.source(FilePattern::path, resolver))
        .collect()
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
    source: Option<Vec<FileNotation<FilePattern>>>,
    classpath: Notations,
    destination_directory: Option<String>,
    options: Option<OptionsFile>,
    launching: Launching,
}

impl TypedProperties {
    fn given(&self) -> impl Iterator<Item = TaskProperty> {
        [
            (TaskProperty::Command, self.command.is_some()),
            (TaskProperty::Delete, self.delete.is_some()),
            (TaskProperty::From, self.from.is_some()),
            (TaskProperty::Into, self.into.is_some()),
            (TaskProperty::Archive, self.archive.is_some()),
            (TaskProperty::Source, self.source.is_some()),
            (TaskProperty::Classpath, self.classpath.is_some()),
            (TaskProperty::DestinationDirectory, self.destination_directory.is_some()),
            (TaskProperty::Options, self.options.is_some()),
        ]
        .into_iter()
        .filter_map(|(property, given)| given.then_some(property))
        .chain(self.launching.given())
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
            source,
            classpath,
            destination_directory,
            options,
            launching,
        } = self;
        let missing = |property| Implementation::Invalid(MissingValue::new(task_type, property));
        let from = files(from, resolver)?;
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
            TaskType::Zip => Some(match archive.or_else(|| resolver.archive(ZIP_EXTENSION)) {
                None => missing(TaskProperty::Archive),
                Some(archive) => action(Action::Zip {
                    from,
                    archive: FilePattern::path(archive),
                }),
            }),
            TaskType::Jar => Some(match archive.or_else(|| resolver.archive(JAR_EXTENSION)) {
                None => missing(TaskProperty::Archive),
                Some(archive) => action(Action::Jar {
                    from,
                    archive: FilePattern::path(archive),
                }),
            }),
            TaskType::JavaCompile => Some(match (classpath, destination_directory) {
                (None, _) => missing(TaskProperty::Classpath),
                (_, None) => missing(TaskProperty::DestinationDirectory),
                (classpath, Some(destination)) => {
                    let OptionsFile {
                        annotation_processor_path,
                        header_output_directory,
                        generated_source_output_directory,
                        compiler_args,
                    } = options.unwrap_or_default();
                    action(Action::JavaCompile(Compile {
                        source: source
                            .into_iter()
                            .flatten()
                            .map(|notation| notation.source(convert::identity, resolver))
                            .collect::<Result<_, _>>()?,
                        classpath: files(classpath, resolver)?,
                        processors: files(annotation_processor_path, resolver)?,
                        destination: FilePattern::path(destination),
                        headers: header_output_directory.map(FilePattern::path),
                        generated: generated_source_output_directory.map(FilePattern::path),
                        arguments: compiler_args.unwrap_or_default(),
                    }))
                }
            }),
            TaskType::JavaExec => Some(launching.java_exec(files(classpath, resolver)?)),
            TaskType::CreateStartScripts => Some(launching.start_scripts(files(classpath, resolver)?)),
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
        source,
        classpath,
        destination_directory,
        options,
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
    } = task;
    let typed = TypedProperties {
        command,
        delete,
        from,
        into,
        archive,
        source,
        classpath,
        destination_directory,
        options,
        launching: Launching {
            main_class,
            jvm_args,
            args,
            application_name,
            executable_dir,
            default_jvm_opts,
            output_directory,
        },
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
        only_if,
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
