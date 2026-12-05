use std::collections::{HashMap, HashSet};

use derive_more::{From, Into};
use indexmap::IndexSet;
use raddle_model::{Relation, TaskId};
use typed_index_collections::{TiSlice, TiVec};

use super::{Invocation, finalizer, graph::Graph, invocation::Requested};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct NodeId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    Dependency(NodeId),
    Finalizes(NodeId),
    Order(NodeId),
    Group(NodeId),
}

impl Wait {
    #[must_use]
    pub const fn node(self) -> NodeId {
        match self {
            Self::Dependency(node) | Self::Finalizes(node) | Self::Order(node) | Self::Group(node) => node,
        }
    }
}

#[derive(Debug)]
pub struct ExecutionPlan<'a> {
    tasks: TiVec<NodeId, TaskId>,
    waits: Vec<Wait>,
    ends: TiVec<NodeId, usize>,
    invocations: HashMap<TaskId, Invocation<'a>>,
    reruns: HashSet<TaskId>,
}

impl<'a> ExecutionPlan<'a> {
    pub(crate) fn new(graph: &Graph, tasks: IndexSet<TaskId>, requested: Requested<'a>) -> Self {
        let (entries, mut invocations, reruns) = requested;
        let entries = &entries;
        let node = |task: TaskId| tasks.get_index_of(&task).map(NodeId);
        let groups = finalizer::waits(graph, &tasks, entries);
        let mut waits = Vec::new();
        let ends = tasks
            .iter()
            .map(|&task| {
                waits.extend(
                    graph
                        .related(task, Relation::DependsOn)
                        .filter_map(node)
                        .map(Wait::Dependency),
                );
                waits.extend(
                    graph
                        .finalizes(task)
                        .iter()
                        .filter_map(|&task| node(task))
                        .map(Wait::Finalizes),
                );
                waits.extend(
                    graph
                        .related(task, Relation::MustRunAfter)
                        .filter_map(node)
                        .map(Wait::Order),
                );
                waits.extend(
                    groups
                        .get(&task)
                        .into_iter()
                        .flatten()
                        .filter_map(|&task| node(task))
                        .map(Wait::Group),
                );
                waits.len()
            })
            .collect();
        tasks.iter().for_each(|&task| {
            if let Some(builtin) = graph.builtin(task) {
                invocations
                    .entry(task)
                    .or_insert_with(|| Invocation::default_for(builtin));
            }
        });
        Self {
            tasks: tasks.into_iter().collect(),
            waits,
            ends,
            invocations,
            reruns,
        }
    }

    #[must_use]
    pub fn tasks(&self) -> &TiSlice<NodeId, TaskId> {
        &self.tasks
    }

    #[must_use]
    pub fn waits(&self, node: NodeId) -> &[Wait] {
        let start = node.0.checked_sub(1).map_or(0, |previous| self.ends[NodeId(previous)]);
        &self.waits[start..self.ends[node]]
    }

    #[must_use]
    pub fn reruns(&self, node: NodeId) -> bool {
        self.reruns.contains(&self.tasks[node])
    }

    #[must_use]
    pub fn invocation(&self, node: NodeId) -> Option<&Invocation<'a>> {
        self.invocations.get(&self.tasks[node])
    }
}
