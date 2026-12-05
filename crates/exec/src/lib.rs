mod action;
mod console;
mod error;
mod fingerprint;
mod history;
mod outcome;
mod schedule;

use std::num::NonZeroUsize;

use raddle_model::{Build, Projects};
use raddle_plan::ExecutionPlan;

use console::Console;
pub use error::{ActionError, BuildFailure, HistoryError, Stalled, TaskFailure};
pub use outcome::{Outcome, Summary};

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub workers: NonZeroUsize,
    pub keep_going: bool,
    pub rerun: bool,
    pub quiet: bool,
}

pub fn execute<'a>(build: &'a Build, plan: &ExecutionPlan<'_>, options: Options) -> Result<Summary<'a>, HistoryError> {
    let root = build.projects().dir(Projects::ROOT);
    let (history, reset) = history::load(root)?;
    let (summary, mut history) = schedule::run(build, plan, options, history);
    let history = build
        .tasks()
        .ids()
        .filter_map(|task| history.remove_entry(build.tasks().path(task).as_ref()))
        .collect();
    history::save(root, &history)?;
    Ok(summary.with_history_reset(reset))
}

pub fn dry_run(build: &Build, plan: &ExecutionPlan<'_>, quiet: bool) {
    let mut console = Console::new(quiet, 0, crossbeam_channel::bounded(0).0);
    plan.tasks()
        .iter()
        .for_each(|&task| console.skipped(build.tasks().path(task)));
}
