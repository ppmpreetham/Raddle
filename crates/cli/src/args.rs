use std::{borrow::Cow, env, num::NonZeroUsize, path::PathBuf, process::ExitCode, thread, time::Instant};

use clap::{Args as Group, CommandFactory, Parser, error::ErrorKind};
use miette::{IntoDiagnostic, Result};
use raddle_exec::{Options, Summary};
use raddle_model::{Build, Builtin, LoadErrorKind, ProjectId};

use super::{report, split::split};

const TASKS_MARKER: &str = "--";
const WORKERS_HINT: &str = "must be a positive, non-zero, integer";

#[derive(Debug, Parser)]
#[command(name = "raddle", version, about = "A Rust port of the Gradle build tool.")]
pub struct Args {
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

#[derive(Debug, Group)]
struct Execution {
    #[arg(long = "continue", help = "Continue task execution after a task failure.")]
    keep_going: bool,
    #[arg(
        long,
        help = "Builds projects in parallel. Raddle will attempt to determine the optimal number of executor threads to use."
    )]
    parallel: bool,
    #[arg(
        long,
        value_name = "N",
        value_parser = workers,
        help = "Configure the number of concurrent workers Raddle is allowed to use."
    )]
    max_workers: Option<NonZeroUsize>,
    #[arg(long, help = "Ignore previously cached task results.")]
    rerun_tasks: bool,
}

impl Args {
    pub fn from_env() -> Self {
        let mut command = Self::command();
        command.build();
        let (globals, tasks) = split(
            &command,
            env::args_os().map(|argument| argument.to_string_lossy().into_owned()),
        )
        .unwrap_or_else(|error| command.error(ErrorKind::UnknownArgument, error).exit());
        Self::parse_from(globals.into_iter().chain([TASKS_MARKER.to_owned()]).chain(tasks))
    }

    pub fn execute(&self, started: Instant) -> ExitCode {
        let elapsed = || started.elapsed();
        match self.load() {
            Ok(Some((build, current))) => report::finish(self.run(&build, current).map(Some), self.quiet, elapsed()),
            other => report::finish(other.map(|_| None), self.quiet, elapsed()),
        }
    }

    fn load(&self) -> Result<Option<(Build, ProjectId)>> {
        let start = match &self.project_dir {
            Some(dir) => Cow::Borrowed(dir.as_path()),
            None => Cow::Owned(env::current_dir().into_diagnostic()?),
        };
        match raddle_model::load(&start) {
            Err(error) if matches!(error.kind(), LoadErrorKind::NoBuild { .. }) && self.asks_for_help() => {
                report::missing_build(&start, self.quiet)
                    .map(|()| None)
                    .into_diagnostic()
            }
            loaded => Ok(Some(loaded?)),
        }
    }

    fn run<'a>(&'a self, build: &'a Build, current: ProjectId) -> Result<Summary<'a>> {
        let plan = raddle_plan::plan(build, current, &self.tasks, &self.excluded)?;
        if self.dry_run {
            raddle_exec::dry_run(build, &plan, self.quiet);
            return Ok(Summary::default());
        }
        Ok(raddle_exec::execute(build, &plan, self.options())?)
    }

    fn asks_for_help(&self) -> bool {
        self.tasks.is_empty() || self.tasks == [Builtin::Help.name()]
    }

    fn options(&self) -> Options {
        let Execution {
            keep_going,
            parallel,
            max_workers,
            rerun_tasks,
        } = self.execution;
        let available = max_workers
            .or_else(|| thread::available_parallelism().ok())
            .unwrap_or(NonZeroUsize::MIN);
        Options {
            workers: if parallel { available } else { NonZeroUsize::MIN },
            keep_going,
            rerun: rerun_tasks,
            quiet: self.quiet,
        }
    }
}

fn workers(value: &str) -> Result<NonZeroUsize, String> {
    value
        .parse()
        .map_err(|_| format!("Argument value '{value}' given for --max-workers option is invalid ({WORKERS_HINT})"))
}
