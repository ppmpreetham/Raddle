use std::collections::BTreeMap;

use serde::Deserialize;

use super::{
    Action, FilePattern, FileSource, Implementation, Launch, MissingValue, Name, StartScripts, Task, TaskFile,
    TaskProperty, TaskType,
    config::{EXECUTABLE_DIR, RUN_TASK, START_SCRIPTS_TASK},
};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ApplicationFile {
    main_class: Option<String>,
    application_name: Option<String>,
    #[serde(default)]
    application_default_jvm_args: Vec<String>,
    executable_dir: Option<String>,
}

impl ApplicationFile {
    pub(crate) fn configure(self, tasks: &mut BTreeMap<Name<Task>, TaskFile>, project: &str) {
        let Self {
            main_class,
            application_name,
            application_default_jvm_args,
            executable_dir,
        } = self;
        if let Some(run) = tasks.get_mut(RUN_TASK) {
            run.main_class = run.main_class.take().or_else(|| main_class.as_deref().map(str::to_owned));
            run.jvm_args = run.jvm_args.take().or_else(|| Some(application_default_jvm_args.to_vec()));
        }
        if let Some(scripts) = tasks.get_mut(START_SCRIPTS_TASK) {
            scripts.main_class = scripts.main_class.take().or(main_class);
            scripts.application_name = scripts
                .application_name
                .take()
                .or_else(|| Some(application_name.unwrap_or_else(|| project.to_owned())));
            scripts.executable_dir = scripts.executable_dir.take().or(executable_dir);
            scripts.default_jvm_opts = scripts.default_jvm_opts.take().or(Some(application_default_jvm_args));
        }
    }
}

impl TaskFile {
    pub(super) fn launching(&mut self) -> Launching {
        Launching {
            main_class: self.main_class.take(),
            jvm_args: self.jvm_args.take(),
            args: self.args.take(),
            application_name: self.application_name.take(),
            executable_dir: self.executable_dir.take(),
            default_jvm_opts: self.default_jvm_opts.take(),
            output_directory: self.output_directory.take(),
        }
    }
}

pub struct Launching {
    pub main_class: Option<String>,
    pub jvm_args: Option<Vec<String>>,
    pub args: Option<Vec<String>>,
    pub application_name: Option<String>,
    pub executable_dir: Option<String>,
    pub default_jvm_opts: Option<Vec<String>>,
    pub output_directory: Option<String>,
}

impl Launching {
    pub fn given(&self) -> impl Iterator<Item = TaskProperty> {
        [
            (TaskProperty::MainClass, self.main_class.is_some()),
            (TaskProperty::JvmArgs, self.jvm_args.is_some()),
            (TaskProperty::Args, self.args.is_some()),
            (TaskProperty::ApplicationName, self.application_name.is_some()),
            (TaskProperty::ExecutableDir, self.executable_dir.is_some()),
            (TaskProperty::DefaultJvmOpts, self.default_jvm_opts.is_some()),
            (TaskProperty::OutputDirectory, self.output_directory.is_some()),
        ]
        .into_iter()
        .filter_map(|(property, given)| given.then_some(property))
    }

    pub fn java_exec(self, classpath: Vec<FileSource>) -> Implementation {
        let Self {
            main_class,
            jvm_args,
            args,
            ..
        } = self;
        let launch = Launch {
            classpath,
            main_class,
            jvm_args: jvm_args.unwrap_or_default(),
        };
        Implementation::Action(Action::JavaExec(launch, args.unwrap_or_default()))
    }

    pub fn start_scripts(self, classpath: Vec<FileSource>) -> Implementation {
        let Self {
            main_class,
            application_name,
            executable_dir,
            default_jvm_opts,
            output_directory,
            ..
        } = self;
        let missing = |property| Implementation::Invalid(MissingValue::new(TaskType::CreateStartScripts, property));
        match (application_name, output_directory) {
            (None, _) => missing(TaskProperty::ApplicationName),
            (_, None) => missing(TaskProperty::OutputDirectory),
            (Some(application_name), Some(output)) => Implementation::Action(Action::CreateStartScripts(StartScripts {
                launch: Launch {
                    classpath,
                    main_class,
                    jvm_args: default_jvm_opts.unwrap_or_default(),
                },
                application_name,
                executable_dir: executable_dir.unwrap_or_else(|| EXECUTABLE_DIR.to_owned()),
                output: FilePattern::path(output),
            })),
        }
    }
}
