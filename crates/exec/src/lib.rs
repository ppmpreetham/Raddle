mod action;
mod cache;
mod config;
mod console;
mod error;
mod fingerprint;
mod history;
mod javac;
mod job;
mod operations;
mod outcome;
mod readiness;
mod schedule;

use std::{borrow::Cow, num::NonZeroUsize, path::Path};

use parking_lot::Mutex;
use raddle_model::{Build, Projects};
use raddle_plan::ExecutionPlan;

use config::STATE_DIR;
use console::Console;
pub use console::Verbosity;
use error::Warning;
pub use error::{ActionError, BuildFailure, HistoryError, Stalled, TaskFailure};
use history::{Entry, Files, History};
pub use outcome::{Outcome, Summary};

#[derive(Debug, Clone, Copy)]
pub struct Options<'c> {
    pub workers: NonZeroUsize,
    pub keep_going: bool,
    pub rerun: bool,
    pub verbosity: Verbosity,
    pub build_cache: Option<&'c Path>,
}

pub fn execute<'a>(
    build: &'a Build,
    plan: &ExecutionPlan<'_>,
    options: Options<'_>,
) -> Result<Summary<'a>, HistoryError> {
    let root = build.projects().dir(Projects::ROOT);
    let (History { mut tasks, files }, reset) = history::load(root)?;
    let files = Mutex::new(files);
    let session = raddle_deps::Session::default();
    let state = root.join(STATE_DIR);
    let (summary, records) = schedule::run(build, plan, options, &tasks, (&files, &session), &state);
    let path = |task| AsRef::<str>::as_ref(build.tasks().path(task));
    let mut saved = build
        .tasks()
        .ids()
        .filter_map(|task| tasks.remove_entry(path(task)))
        .collect::<history::Tasks>();
    plan.tasks().iter().zip(records).for_each(|(&task, entry)| match entry {
        Entry::Kept => {}
        Entry::Forgotten => {
            saved.remove(path(task));
        }
        Entry::Stored(record) => {
            saved.insert(Cow::Borrowed(path(task)), record);
        }
    });
    let history = History {
        tasks: saved,
        files: retained(files.into_inner(), root),
    };
    history::save(root, &history)?;
    let cleanup = options.build_cache.and_then(|cache| {
        cache::prune(cache).err().map(|source| Warning::CacheCleanup {
            path: cache.to_path_buf(),
            source,
        })
    });
    Ok(summary.with_warnings(reset.then_some(Warning::HistoryReset).into_iter().chain(cleanup)))
}

pub fn dry_run(build: &Build, plan: &ExecutionPlan<'_>, verbosity: Verbosity) {
    let mut console = Console::new(verbosity, 0, crossbeam_channel::bounded(0).0);
    plan.tasks()
        .iter()
        .for_each(|&task| console.skipped(build.tasks().path(task)));
}

fn retained(mut files: Files, root: &Path) -> Files {
    files.retain(|path, _| path.starts_with(root) && path.is_file());
    files
}
