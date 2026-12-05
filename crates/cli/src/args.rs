use std::{
    borrow::Cow,
    env,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};

use clap::{Args, CommandFactory, Parser, error::ErrorKind};
use miette::{IntoDiagnostic, Result};
use raddle_exec::Summary;
use raddle_model::{Build, Builtin, LoadErrorKind, ProjectId, StartParameter};

use super::{
    config::{BUILD_CACHE, END_OF_OPTIONS},
    options::{Execution, options},
    report,
    split::split,
    start::Start,
};

#[derive(Debug, Parser)]
#[command(name = "raddle", version, about = "A Rust port of the Gradle build tool.")]
pub struct Cli {
    #[command(flatten)]
    launch: Launch,
    #[command(flatten)]
    start: Start,
}

#[derive(Debug, Args)]
struct Launch {
    #[arg(value_name = "TASK", help = "Tasks to run.")]
    tasks: Vec<String>,
    #[arg(
        short = 'x',
        long = "exclude-task",
        value_name = "TASK",
        help = "Specify a task to be excluded from execution."
    )]
    excluded: Vec<String>,
    #[arg(short = 'm', long, help = "Run the builds with all task actions disabled.")]
    dry_run: bool,
    #[arg(
        short = 'p',
        long,
        value_name = "DIR",
        help = "Specifies the start directory for Raddle. Defaults to current directory."
    )]
    project_dir: Option<PathBuf>,
    #[arg(short, long, help = "Log errors only.")]
    quiet: bool,
    #[command(flatten)]
    execution: Execution,
}

impl Cli {
    pub fn from_env() -> Self {
        let mut command = Self::command();
        command.build();
        let (globals, tasks) = split(
            &command,
            env::args_os().map(|argument| argument.to_string_lossy().into_owned()),
        )
        .unwrap_or_else(|error| command.error(ErrorKind::UnknownArgument, error).exit());
        Self::parse_from(globals.into_iter().chain([END_OF_OPTIONS.to_owned()]).chain(tasks))
    }

    pub fn execute(self, started: Instant) -> ExitCode {
        let Self { launch, start } = self;
        let elapsed = || started.elapsed();
        let user_home = start.user_home();
        match launch.load(start.into_parameter(user_home.as_deref())) {
            Ok(Some((build, current))) => report::finish(
                launch.run(&build, current, user_home.as_deref()).map(Some),
                launch.quiet,
                elapsed(),
            ),
            other => report::finish(other.map(|_| None), launch.quiet, elapsed()),
        }
    }
}

impl Launch {
    fn load(&self, parameter: StartParameter) -> Result<Option<(Build, ProjectId)>> {
        let start = match &self.project_dir {
            Some(dir) => Cow::Borrowed(dir.as_path()),
            None => Cow::Owned(env::current_dir().into_diagnostic()?),
        };
        match raddle_model::load(&start, parameter) {
            Err(error) if matches!(error.kind(), LoadErrorKind::NoBuild { .. }) && self.asks_for_help() => {
                report::missing_build(&start, self.quiet)
                    .map(|()| None)
                    .into_diagnostic()
            }
            loaded => Ok(Some(loaded?)),
        }
    }

    fn run<'a>(&'a self, build: &'a Build, current: ProjectId, user_home: Option<&Path>) -> Result<Summary<'a>> {
        let build_cache = user_home.map(|home| home.join(BUILD_CACHE));
        let options = options(&self.execution, build.properties(), build_cache.as_deref(), self.quiet)?;
        let plan = raddle_plan::plan(build, current, &self.tasks, &self.excluded)?;
        if self.dry_run {
            raddle_exec::dry_run(build, &plan, self.quiet);
            return Ok(Summary::default());
        }
        Ok(raddle_exec::execute(build, &plan, options)?)
    }

    fn asks_for_help(&self) -> bool {
        self.tasks.is_empty() || self.tasks == [Builtin::Help.name()]
    }
}
