use std::{
    panic::{self, AssertUnwindSafe},
    path::Path,
    thread,
};

use crossbeam_channel::Sender;
use fixedbitset::FixedBitSet;
use parking_lot::Mutex;
use raddle_deps::Session;
use raddle_model::{Action, Build, TaskId, Work};
use raddle_plan::{ExecutionPlan, NodeId, Progress};
use raddle_text::terse;
use smallvec::SmallVec;
use typed_index_collections::TiVec;

use super::{
    Options, Outcome, Summary, action,
    config::RECYCLED,
    console::Console,
    error::{ActionError, Invalid, Predicate, Stalled, TaskFailure},
    history::{Entry, Files, Tasks},
    job::{Chunk, Done, Job, Message, Shared},
    readiness::Readiness,
};

pub type Records = TiVec<NodeId, Entry>;

pub fn run<'a>(
    build: &'a Build,
    plan: &ExecutionPlan,
    options: Options<'_>,
    history: &Tasks,
    (files, session): (&Mutex<Files>, &Session),
    state: &Path,
) -> (Summary<'a>, Records) {
    let (jobs, queue) = crossbeam_channel::unbounded::<Job>();
    let (messages, inbox) = crossbeam_channel::unbounded::<Message<'a>>();
    let (recycle, recycled) = crossbeam_channel::bounded::<Vec<u8>>(RECYCLED);
    let mut scheduler = Scheduler::new(build, plan, options, history, recycle);
    thread::scope(|scope| {
        let shared = Shared {
            messages: &messages,
            recycled: &recycled,
            files,
            session,
            cache: options.build_cache,
            state,
        };
        let queue = &queue;
        (0..options.workers.get()).for_each(|_| {
            scope.spawn(move || {
                queue.iter().try_for_each(|job| {
                    let done = panic::catch_unwind(AssertUnwindSafe(|| action::run(build, job, shared)));
                    shared
                        .messages
                        .send(Message::Done(done.unwrap_or_else(|_| action::panicked(build, job))))
                        .map_err(drop)
                })
            });
        });
        while scheduler.dispatch(&jobs)
            && let Ok(message) = inbox.recv()
        {
            match message {
                Message::Output(chunk) => scheduler.output(chunk),
                Message::Timeout(node) => scheduler.timeout(node),
                Message::Done(done) => scheduler.finish(done),
            }
        }
        drop(jobs);
    });
    scheduler.into_results()
}

struct Scheduler<'a, 'p> {
    build: &'a Build,
    plan: &'p ExecutionPlan<'p>,
    options: Options<'p>,
    history: &'p Tasks<'p>,
    readiness: Readiness,
    records: Records,
    busy: FixedBitSet,
    running: usize,
    aborted: bool,
    summary: Summary<'a>,
    console: Console,
}

impl<'a: 'p, 'p> Scheduler<'a, 'p> {
    fn new(
        build: &'a Build,
        plan: &'p ExecutionPlan<'p>,
        options: Options<'p>,
        history: &'p Tasks<'p>,
        recycle: Sender<Vec<u8>>,
    ) -> Self {
        let nodes = plan.nodes().count();
        Self {
            build,
            plan,
            options,
            history,
            readiness: Readiness::new(plan),
            records: plan.nodes().map(|_| Entry::Kept).collect(),
            busy: FixedBitSet::with_capacity(build.projects().ids().len()),
            running: 0,
            aborted: false,
            summary: Summary::default(),
            console: Console::new(options.verbosity, nodes, recycle),
        }
    }

    fn dispatch(&mut self, jobs: &Sender<Job<'p>>) -> bool {
        let mut deferred = SmallVec::<[NodeId; 8]>::new();
        while self.running < self.options.workers.get()
            && let Some(node) = self.readiness.pop()
        {
            let Some(task) = self.plan.task(node) else {
                self.readiness.settle(self.plan, node, Progress::Skipped);
                continue;
            };
            if self.busy.contains(self.build.tasks().project(task).into()) {
                deferred.push(node);
            } else if self
                .plan
                .is_blocked(node, |other| self.readiness.progress(other), self.aborted)
            {
                self.readiness.settle(self.plan, node, Progress::Blocked);
            } else {
                self.start(node, jobs);
            }
        }
        self.readiness.defer(deferred);
        self.running > 0
    }

    fn start(&mut self, node: NodeId, jobs: &Sender<Job<'p>>) {
        self.readiness.start(self.plan, node);
        let task = self.plan.tasks()[node];
        let tasks = self.build.tasks();
        let project = tasks.project(task);
        let unsatisfied = tasks
            .spec(task)
            .unsatisfied(self.build.properties(), project, self.build.projects().dir(project));
        let outcome = match unsatisfied {
            Ok(None) => return self.execute(node, task, jobs),
            Ok(Some(reason)) => {
                self.console.finish(node, tasks.path(task), Outcome::Skipped, None);
                self.console.info(format_args!(
                    "Skipping task '{}' as task onlyIf '{reason}' is false.",
                    tasks.path(task)
                ));
                Outcome::Skipped
            }
            Err(source) => {
                self.summary.fail(Predicate {
                    task: tasks.path(task),
                    source,
                });
                self.aborted = !self.options.keep_going;
                self.console.finish(node, tasks.path(task), Outcome::Failed, None);
                Outcome::Failed
            }
        };
        self.readiness.settle(self.plan, node, outcome.into());
    }

    fn execute(&mut self, node: NodeId, task: TaskId, jobs: &Sender<Job<'p>>) {
        let tasks = self.build.tasks();
        let work = tasks.spec(task).work();
        let outcome = match work {
            Work::Action(action) => return self.submit(node, action, jobs),
            Work::Invalid(problem) => {
                self.summary.fail(Invalid {
                    task: tasks.path(task),
                    problem,
                });
                self.aborted = !self.options.keep_going;
                Outcome::Failed
            }
            Work::Lifecycle
                if self
                    .plan
                    .dependencies_skipped(node, |other| self.readiness.progress(other)) =>
            {
                Outcome::UpToDate
            }
            Work::Lifecycle | Work::Builtin(_) => Outcome::Executed,
        };
        let report = match self
            .plan
            .invocation(node)
            .map(|invocation| raddle_help::run(self.build, tasks.project(task), invocation))
        {
            Some(Err(message)) => {
                self.summary.fail(TaskFailure {
                    task: tasks.path(task),
                    cause: ActionError::Report(message),
                });
                self.aborted = !self.options.keep_going;
                self.summary.count(Outcome::Failed);
                self.console.finish(node, tasks.path(task), Outcome::Failed, None);
                self.readiness.settle(self.plan, node, Outcome::Failed.into());
                return;
            }
            Some(Ok(report)) => Some(report),
            None => None,
        };
        if matches!(work, Work::Builtin(_)) {
            self.summary.count(outcome);
        }
        self.console.finish(node, tasks.path(task), outcome, report.as_deref());
        self.readiness.settle(self.plan, node, outcome.into());
    }

    fn submit(&mut self, node: NodeId, action: &'p Action, jobs: &Sender<Job<'p>>) {
        let task = self.plan.tasks()[node];
        let tasks = self.build.tasks();
        let job = Job {
            node,
            task,
            action,
            previous: self.history.get(tasks.path(task).as_ref()),
            rerun: self.options.rerun || self.plan.reruns(node),
        };
        if jobs.send(job).is_ok() {
            self.running += 1;
            self.busy.insert(tasks.project(task).into());
        } else {
            self.readiness.settle(self.plan, node, Progress::Blocked);
        }
    }

    fn output(&mut self, chunk: Chunk) {
        let task = self.build.tasks().path(self.plan.tasks()[chunk.node]);
        self.console.output(chunk, task, self.running == 1);
    }

    fn timeout(&mut self, node: NodeId) {
        let tasks = self.build.tasks();
        let task = self.plan.tasks()[node];
        if let Some(timeout) = tasks.spec(task).timeout() {
            self.console.warn(format_args!(
                "Requesting stop of task '{}' as it has exceeded its configured timeout of {}.",
                tasks.path(task),
                terse(timeout)
            ));
        }
    }

    fn finish(&mut self, done: Done<'a>) {
        let task = self.plan.tasks()[done.node];
        self.running -= 1;
        self.busy.remove(self.build.tasks().project(task).into());
        let outcome = match done.result {
            Ok(execution) => {
                self.records[done.node] = execution.entry;
                self.summary.count(execution.outcome);
                execution.outcome
            }
            Err(failure) => {
                self.summary.fail(failure);
                self.aborted = !self.options.keep_going;
                Outcome::Failed
            }
        };
        self.console
            .finish(done.node, self.build.tasks().path(task), outcome, None);
        self.readiness.settle(self.plan, done.node, outcome.into());
    }

    fn into_results(mut self) -> (Summary<'a>, Records) {
        if self.readiness.is_stalled() {
            self.summary.fail(Stalled);
        }
        (self.summary, self.records)
    }
}
