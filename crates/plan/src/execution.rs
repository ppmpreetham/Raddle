use std::{
    collections::{HashMap, HashSet},
    iter,
};

use derive_more::{From, Into};
use fixedbitset::FixedBitSet;
use indexmap::IndexSet;
use raddle_model::{Relation, TaskId};
use typed_index_collections::{TiSlice, TiVec};

use super::{
    Invocation,
    finalizer::{self, MemberWait},
    graph::Graph,
    invocation::Requested,
    ordinal,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct NodeId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    Dependency(NodeId),
    Finalizes(NodeId),
    Order(NodeId),
    Group(NodeId),
    Active(NodeId),
}

impl Wait {
    #[must_use]
    pub const fn node(self) -> NodeId {
        match self {
            Self::Dependency(node)
            | Self::Finalizes(node)
            | Self::Order(node)
            | Self::Group(node)
            | Self::Active(node) => node,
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
        let node = |task: TaskId| tasks.get_index_of(&task).map(NodeId);
        let groups = finalizer::waits(graph, &tasks, &entries);
        let (barriers, waiters) = ordinal::barriers(graph, &tasks, &entries);
        let mut adjacency: TiVec<NodeId, Vec<Wait>> = tasks
            .iter()
            .map(|&task| {
                let related = |relation| graph.related(task, relation).filter_map(node);
                let finalizes = graph.finalizes(task).iter().filter_map(|&other| node(other));
                let member = groups.get(&task).into_iter().flatten().filter_map(|&wait| match wait {
                    MemberWait::Complete(other) => node(other).map(Wait::Group),
                    MemberWait::Active(other) => node(other).map(Wait::Active),
                });
                related(Relation::DependsOn)
                    .map(Wait::Dependency)
                    .chain(finalizes.map(Wait::Finalizes))
                    .chain(related(Relation::MustRunAfter).map(Wait::Order))
                    .chain(member)
                    .collect()
            })
            .collect();
        let barrier = |index: usize| NodeId(tasks.len() + index);
        let barriers = barriers
            .into_iter()
            .map(|(members, previous)| (members.into_iter().filter_map(node).collect::<Vec<_>>(), previous))
            .collect::<Vec<_>>();
        adjacency.extend(barriers.iter().map(|(members, previous)| {
            members
                .iter()
                .copied()
                .chain(previous.map(barrier))
                .map(Wait::Order)
                .collect()
        }));
        let chain = |index: usize| {
            iter::successors(Some(index), |&index| barriers[index].1)
                .flat_map(|index| barriers[index].0.iter().copied())
        };
        let mut visited = FixedBitSet::with_capacity(adjacency.len());
        waiters
            .into_iter()
            .filter_map(|(task, index)| Some((node(task)?, index)))
            .for_each(|(waiter, index)| {
                if !reaches(&adjacency, &mut visited, barrier(index), waiter) {
                    adjacency[waiter].push(Wait::Order(barrier(index)));
                    return;
                }
                chain(index).for_each(|member| {
                    if !reaches(&adjacency, &mut visited, member, waiter) {
                        adjacency[waiter].push(Wait::Order(member));
                    }
                });
            });
        let mut ends = TiVec::with_capacity(adjacency.len());
        let waits = adjacency
            .into_iter()
            .flat_map(|node_waits| {
                ends.push(ends.last().copied().unwrap_or(0) + node_waits.len());
                node_waits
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

    pub fn nodes(&self) -> impl Iterator<Item = NodeId> {
        self.ends.keys()
    }

    #[must_use]
    pub fn task(&self, node: NodeId) -> Option<TaskId> {
        self.tasks.get(node).copied()
    }

    #[must_use]
    pub fn waits(&self, node: NodeId) -> &[Wait] {
        let start = node.0.checked_sub(1).map_or(0, |previous| self.ends[NodeId(previous)]);
        &self.waits[start..self.ends[node]]
    }

    #[must_use]
    pub fn reruns(&self, node: NodeId) -> bool {
        self.task(node).is_some_and(|task| self.reruns.contains(&task))
    }

    #[must_use]
    pub fn invocation(&self, node: NodeId) -> Option<&Invocation<'a>> {
        self.task(node).and_then(|task| self.invocations.get(&task))
    }
}

fn reaches(adjacency: &TiSlice<NodeId, Vec<Wait>>, visited: &mut FixedBitSet, from: NodeId, to: NodeId) -> bool {
    visited.clear();
    let mut pending = vec![from];
    while let Some(node) = pending.pop() {
        if node == to {
            return true;
        }
        if !visited.put(node.into()) {
            pending.extend(adjacency[node].iter().map(|wait| wait.node()));
        }
    }
    false
}
