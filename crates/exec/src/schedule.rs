use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    panic::{self, AssertUnwindSafe},
    thread,
};

use crossbeam_channel::Sender;
use fixedbitset::FixedBitSet;
use raddle_model::{Build, Command, Relation, Work};
use raddle_plan::{ExecutionPlan, NodeId, Wait};
use smallvec::SmallVec;
use typed_index_collections::TiVec;

use super::{
    Options, Outcome, Summary,
    action::{self, Chunk, Done, Job, Message, Pipes},
    console::Console,
    error::Stalled,
    history::History,
};

const RECYCLED: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Running,
    Finished(Outcome),
    Blocked,
}

impl State {
    const fn ran(self) -> bool {
        matches!(self, Self::Finished(_))
    }

    const fn started(self) -> bool {
        matches!(self, Self::Running | Self::Finished(_))
    }

    const fn failed(self) -> bool {
        matches!(self, Self::Finished(Outcome::Failed) | Self::Blocked)
    }

    const fn skipped(self) -> bool {
        matches!(self, Self::Finished(Outcome::UpToDate | Outcome::Skipped))
    }

    const fn is_settled(self) -> bool {
        matches!(self, Self::Finished(_) | Self::Blocked)
    }
}

pub fn run<'a, 'p>(
    build: &'a Build,
    plan: &'p ExecutionPlan<'p>,
    options: Options,
    history: History,
) -> (Summary<'a>, History) {
    let (jobs, queue) = crossbeam_channel::unbounded::<Job>();
    let (messages, inbox) = crossbeam_channel::unbounded::<Message<'a>>();
    let (recycle, recycled) = crossbeam_channel::bounded::<Vec<u8>>(RECYCLED);
    let mut scheduler = Scheduler::new(build, plan, options, history, recycle);
    thread::scope(|scope| {
        let (queue, messages, recycled) = (&queue, &messages, &recycled);
        (0..options.workers.get()).for_each(|_| {
            scope.spawn(move || {
                queue.iter().try_for_each(|job| {
                    let done = panic::catch_unwind(AssertUnwindSafe(|| {
                        action::run(build, job, Pipes { messages, recycled })
                    }));
                    messages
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
    options: Options,
    history: History,
    states: TiVec<NodeId, State>,
    pending: TiVec<NodeId, usize>,
    active: TiVec<NodeId, usize>,
    waiters: TiVec<NodeId, Vec<(NodeId, bool)>>,
    ready: BinaryHeap<Reverse<NodeId>>,
    busy: FixedBitSet,
    running: usize,
    aborted: bool,
    summary: Summary<'a>,
    console: Console,
    keys: TiVec<NodeId, Option<String>>,
}

impl<'a, 'p> Scheduler<'a, 'p> {
    fn new(
        build: &'a Build,
        plan: &'p ExecutionPlan<'p>,
        options: Options,
        history: History,
        recycle: Sender<Vec<u8>>,
    ) -> Self {
        let nodes = || plan.nodes();
        let is_active = |wait: &&Wait| matches!(wait, Wait::Active(_));
        let active: TiVec<NodeId, usize> = nodes()
            .map(|node| plan.waits(node).iter().filter(is_active).count())
            .collect();
        let pending: TiVec<NodeId, usize> = nodes()
            .map(|node| plan.waits(node).len() - active[node] + usize::from(active[node] > 0))
            .collect();
        let mut waiters = TiVec::from(vec![Vec::new(); pending.len()]);
        nodes().for_each(|node| {
            plan.waits(node)
                .iter()
                .for_each(|wait| waiters[wait.node()].push((node, is_active(&wait))));
        });
        Self {
            build,
            plan,
            options,
            history,
            states: nodes().map(|_| State::Waiting).collect(),
            ready: nodes().filter(|&node| pending[node] == 0).map(Reverse).collect(),
            pending,
            active,
            waiters,
            busy: FixedBitSet::new(),
            running: 0,
            aborted: false,
            summary: Summary::default(),
            console: Console::new(options.quiet, plan.nodes().count(), recycle),
            keys: plan.nodes().map(|_| None).collect(),
        }
    }

    fn dispatch(&mut self, jobs: &Sender<Job<'a>>) -> bool {
        let mut deferred = SmallVec::<[NodeId; 8]>::new();
        while self.running < self.options.workers.get()
            && let Some(Reverse(node)) = self.ready.pop()
        {
            let Some(task) = self.plan.task(node) else {
                self.settle(node, State::Finished(Outcome::Skipped));
                continue;
            };
            if self.busy.contains(self.build.tasks().project(task).into()) {
                deferred.push(node);
            } else if self.is_blocked(node) {
                self.settle(node, State::Blocked);
            } else {
                self.start(node, jobs);
            }
        }
        self.ready.extend(deferred.into_iter().map(Reverse));
        self.running > 0
    }

    fn is_blocked(&self, node: NodeId) -> bool {
        let waits = self.plan.waits(node);
        let ran = |kind: fn(&Wait) -> bool| waits.iter().any(|wait| kind(wait) && self.states[wait.node()].ran());
        let has = |kind: fn(&Wait) -> bool| waits.iter().any(kind);
        let finalizer = |wait: &Wait| matches!(wait, Wait::Finalizes(_));
        let member = |wait: &Wait| matches!(wait, Wait::Group(_));
        let activator = |wait: &Wait| matches!(wait, Wait::Active(_));
        let started = waits
            .iter()
            .any(|wait| activator(wait) && self.states[wait.node()].started());
        let dependency_failed = waits
            .iter()
            .any(|wait| matches!(wait, Wait::Dependency(_)) && self.states[wait.node()].failed());
        let finalizing = ran(finalizer) || ran(member) || started;
        dependency_failed
            || (has(finalizer) && !ran(finalizer))
            || (has(member) && !ran(member))
            || (has(activator) && !started)
            || (self.aborted && !finalizing)
    }

    fn start(&mut self, node: NodeId, jobs: &Sender<Job<'a>>) {
        self.activate(node);
        let task = self.plan.tasks()[node];
        let spec = self.build.tasks().spec(task);
        match spec.work() {
            Work::Disabled | Work::Lifecycle => {
                let outcome = self.lifecycle_outcome(node);
                self.console.finish(node, self.build.tasks().path(task), outcome, None);
                self.settle(node, State::Finished(outcome));
            }
            Work::Builtin(_) => {
                let project = self.build.tasks().project(task);
                let report = self
                    .plan
                    .invocation(node)
                    .map(|invocation| raddle_help::render(self.build, project, invocation));
                self.console.finish(
                    node,
                    self.build.tasks().path(task),
                    Outcome::Executed,
                    report.as_deref(),
                );
                self.summary.count(Outcome::Executed);
                self.settle(node, State::Finished(Outcome::Executed));
            }
            Work::Command(command) => self.submit(node, command, jobs),
        }
    }

    fn submit(&mut self, node: NodeId, command: &'a Command, jobs: &Sender<Job<'a>>) {
        let task = self.plan.tasks()[node];
        let (key, previous) = self
            .history
            .remove_entry(self.build.tasks().path(task).as_ref())
            .unzip();
        self.keys[node] = key;
        let job = Job {
            node,
            task,
            command,
            previous,
            rerun: self.options.rerun || self.plan.reruns(node),
        };
        if jobs.send(job).is_ok() {
            self.states[node] = State::Running;
            self.running += 1;
            let project = self.build.tasks().project(task).into();
            self.busy.grow(project + 1);
            self.busy.insert(project);
        } else {
            self.settle(node, State::Blocked);
        }
    }

    fn lifecycle_outcome(&self, node: NodeId) -> Outcome {
        let task = self.plan.tasks()[node];
        let tasks = self.build.tasks();
        let (count, skipped) = self
            .plan
            .waits(node)
            .iter()
            .filter(|wait| matches!(wait, Wait::Dependency(_)))
            .fold((0, true), |(count, skipped), wait| {
                (count + 1, skipped && self.states[wait.node()].skipped())
            });
        let all_skipped = skipped && count == tasks.related(task, Relation::DependsOn).len();
        match (tasks.spec(task).work() == Work::Disabled, all_skipped) {
            (true, _) => Outcome::Skipped,
            (false, true) => Outcome::UpToDate,
            (false, false) => Outcome::Executed,
        }
    }

    fn output(&mut self, chunk: Chunk) {
        let task = self.build.tasks().path(self.plan.tasks()[chunk.node]);
        self.console.output(chunk, task, self.running == 1);
    }

    fn finish(&mut self, done: Done<'a>) {
        let task = self.plan.tasks()[done.node];
        let path = self.build.tasks().path(task);
        self.running -= 1;
        self.busy.set(self.build.tasks().project(task).into(), false);
        let outcome = match done.result {
            Ok(execution) => {
                let key = self.keys[done.node]
                    .take()
                    .unwrap_or_else(|| AsRef::<str>::as_ref(path).to_owned());
                self.history.insert(key, execution.record);
                self.summary.count(execution.outcome);
                execution.outcome
            }
            Err(failure) => {
                self.summary.fail(failure);
                self.aborted = !self.options.keep_going;
                Outcome::Failed
            }
        };
        self.console.finish(done.node, path, outcome, None);
        self.settle(done.node, State::Finished(outcome));
    }

    fn into_results(mut self) -> (Summary<'a>, History) {
        if !self.states.iter().all(|state| state.is_settled()) {
            self.summary.fail(Stalled);
        }
        (self.summary, self.history)
    }

    fn activate(&mut self, node: NodeId) {
        let Self {
            waiters,
            active,
            pending,
            ready,
            ..
        } = self;
        waiters[node]
            .iter()
            .filter(|(_, is_active)| *is_active)
            .for_each(|&(waiter, _)| {
                if active[waiter] > 0 {
                    active[waiter] = 0;
                    release(pending, ready, waiter);
                }
            });
    }

    fn settle(&mut self, node: NodeId, state: State) {
        self.states[node] = state;
        let Self {
            waiters,
            active,
            pending,
            ready,
            ..
        } = self;
        waiters[node]
            .iter()
            .for_each(|&(waiter, is_active)| match (is_active, active[waiter]) {
                (false, _) => release(pending, ready, waiter),
                (true, 0) => {}
                (true, left) => {
                    active[waiter] = left - 1;
                    if left == 1 {
                        release(pending, ready, waiter);
                    }
                }
            });
    }
}

fn release(pending: &mut TiVec<NodeId, usize>, ready: &mut BinaryHeap<Reverse<NodeId>>, node: NodeId) {
    pending[node] -= 1;
    if pending[node] == 0 {
        ready.push(Reverse(node));
    }
}
