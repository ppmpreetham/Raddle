use indexmap::IndexSet;
use raddle_model::TaskId;
use typed_index_collections::{TiSlice, TiVec};

use super::{
    Invocation, PlanError, cycle,
    graph::Graph,
    request::Requested,
    waits::{NodeId, Wait, Waits},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    Running,
    Executed,
    Skipped,
    Failed,
    Blocked,
}

impl Progress {
    #[must_use]
    pub const fn is_settled(self) -> bool {
        matches!(self, Self::Executed | Self::Skipped | Self::Failed | Self::Blocked)
    }

    #[must_use]
    pub const fn ran(self) -> bool {
        matches!(self, Self::Executed | Self::Skipped | Self::Failed)
    }

    const fn started(self) -> bool {
        matches!(self, Self::Running) || self.ran()
    }

    const fn failed(self) -> bool {
        matches!(self, Self::Failed | Self::Blocked)
    }
}

#[derive(Debug)]
pub struct ExecutionPlan<'a> {
    tasks: TiVec<NodeId, TaskId>,
    waits: Waits,
    requested: Requested<'a>,
}

impl<'a> ExecutionPlan<'a> {
    pub(crate) fn new(graph: &Graph, tasks: IndexSet<TaskId>, mut requested: Requested<'a>) -> Result<Self, PlanError> {
        let waits = Waits::build(graph, &tasks);
        if let Some(node) = waits.hard_cycle(tasks.len()) {
            return Err(cycle::error(graph, tasks[usize::from(node)]));
        }
        requested.complete(graph, tasks.iter().copied());
        Ok(Self {
            tasks: tasks.into_iter().collect(),
            waits,
            requested,
        })
    }

    #[must_use]
    pub fn tasks(&self) -> &TiSlice<NodeId, TaskId> {
        &self.tasks
    }

    pub fn nodes(&self) -> impl Iterator<Item = NodeId> {
        self.waits.nodes()
    }

    #[must_use]
    pub fn task(&self, node: NodeId) -> Option<TaskId> {
        self.tasks.get(node).copied()
    }

    #[must_use]
    pub fn waits(&self, node: NodeId) -> &[Wait] {
        self.waits.of(node)
    }

    #[must_use]
    pub fn waiters(&self, node: NodeId) -> &[Wait] {
        self.waits.waiters(node)
    }

    #[must_use]
    pub fn reruns(&self, node: NodeId) -> bool {
        self.task(node).is_some_and(|task| self.requested.reruns(task))
    }

    #[must_use]
    pub fn invocation(&self, node: NodeId) -> Option<&Invocation<'a>> {
        self.task(node).and_then(|task| self.requested.invocation(task))
    }

    pub fn is_blocked(&self, node: NodeId, progress: impl Fn(NodeId) -> Progress, aborted: bool) -> bool {
        let waits = self.waits(node);
        let any = |kind: fn(&Wait) -> bool, check: fn(Progress) -> bool| {
            waits.iter().any(|wait| kind(wait) && check(progress(wait.node())))
        };
        let has = |kind: fn(&Wait) -> bool| waits.iter().any(kind);
        let finalizer = |wait: &Wait| matches!(wait, Wait::Finalizes(_));
        let member = |wait: &Wait| matches!(wait, Wait::Group { .. });
        let activator = |wait: &Wait| matches!(wait, Wait::Active(_));
        let dependency = |wait: &Wait| matches!(wait, Wait::Dependency(_));
        let (finalized, grouped, started) = (
            any(finalizer, Progress::ran),
            any(member, Progress::ran),
            any(activator, Progress::started),
        );
        any(dependency, Progress::failed)
            || (has(finalizer) && !finalized)
            || (has(member) && !grouped)
            || (has(activator) && !started)
            || (aborted && !(finalized || grouped || started))
    }

    pub fn dependencies_skipped(&self, node: NodeId, progress: impl Fn(NodeId) -> Progress) -> bool {
        !self.waits.is_partial(node)
            && self
                .waits(node)
                .iter()
                .filter(|wait| matches!(wait, Wait::Dependency(_)))
                .all(|wait| progress(wait.node()) == Progress::Skipped)
    }
}
