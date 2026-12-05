use derive_more::{From, Into};
use fixedbitset::FixedBitSet;
use indexmap::IndexSet;
use raddle_model::{Relation, TaskId};
use raddle_rows::Rows;
use typed_index_collections::{TiSlice, TiVec};

use super::{
    finalizer::{self, MemberWait, MemberWaits},
    graph::Graph,
    ordinal::{self, Ordinals, Waiter},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct NodeId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    Dependency(NodeId),
    Finalizes(NodeId),
    Order(NodeId),
    Group { node: NodeId, group: NodeId },
    Active(NodeId),
}

impl Wait {
    #[must_use]
    pub const fn node(self) -> NodeId {
        match self {
            Self::Dependency(node)
            | Self::Finalizes(node)
            | Self::Order(node)
            | Self::Group { node, .. }
            | Self::Active(node) => node,
        }
    }

    #[must_use]
    pub const fn with(self, node: NodeId) -> Self {
        match self {
            Self::Dependency(_) => Self::Dependency(node),
            Self::Finalizes(_) => Self::Finalizes(node),
            Self::Order(_) => Self::Order(node),
            Self::Group { group, .. } => Self::Group { node, group },
            Self::Active(_) => Self::Active(node),
        }
    }
}

type Adjacency = TiVec<NodeId, Vec<Wait>>;

#[derive(Debug)]
pub struct Waits {
    forward: Rows<NodeId, Wait>,
    reverse: Rows<NodeId, Wait>,
    partial: FixedBitSet,
}

impl Waits {
    pub fn build(graph: &Graph, tasks: &IndexSet<TaskId>) -> Self {
        let node = |task: TaskId| tasks.get_index_of(&task).map(NodeId::from);
        let mut adjacency = task_waits(graph, tasks, &finalizer::waits(graph, tasks), node);
        let ordinals = ordinal::barriers(graph, tasks);
        let first_barrier = adjacency.len();
        let barrier = |index: usize| NodeId::from(first_barrier + index);
        adjacency.extend((0..ordinals.count()).map(|index| {
            let members = ordinals.members(index).iter().filter_map(|&task| node(task));
            members
                .chain(Ordinals::previous(index).map(barrier))
                .map(Wait::Order)
                .collect()
        }));
        guard(&mut adjacency, &ordinals, node, barrier);
        let partial = tasks
            .iter()
            .enumerate()
            .filter(|&(_, &task)| graph.related(task, Relation::DependsOn).count() < graph.declared_dependencies(task))
            .map(|(index, _)| index)
            .collect();
        let forward = adjacency.into_iter().collect::<Rows<_, _>>();
        let reverse = Rows::grouped(
            forward.len(),
            forward.keys().flat_map(|waiter| {
                forward
                    .get(waiter)
                    .iter()
                    .map(move |&wait| (wait.node(), wait.with(waiter)))
            }),
        );
        Self {
            forward,
            reverse,
            partial,
        }
    }

    pub fn nodes(&self) -> impl Iterator<Item = NodeId> {
        self.forward.keys()
    }

    pub fn of(&self, node: NodeId) -> &[Wait] {
        self.forward.get(node)
    }

    pub fn waiters(&self, node: NodeId) -> &[Wait] {
        self.reverse.get(node)
    }

    pub fn is_partial(&self, node: NodeId) -> bool {
        self.partial.contains(node.into())
    }

    pub fn hard_cycle(&self, tasks: usize) -> Option<NodeId> {
        let hard = |wait: &&Wait| {
            usize::from(wait.node()) < tasks
                && matches!(wait, Wait::Dependency(_) | Wait::Finalizes(_) | Wait::Order(_))
        };
        let mut pending = (0..tasks)
            .map(|node| self.of(node.into()).iter().filter(hard).count())
            .collect::<TiVec<NodeId, _>>();
        let mut ready = pending
            .iter_enumerated()
            .filter(|&(_, &count)| count == 0)
            .map(|(node, _)| node)
            .collect::<Vec<_>>();
        while let Some(node) = ready.pop() {
            self.waiters(node).iter().filter(hard).for_each(|wait| {
                let waiter = wait.node();
                pending[waiter] -= 1;
                if pending[waiter] == 0 {
                    ready.push(waiter);
                }
            });
        }
        pending
            .iter_enumerated()
            .find(|&(_, &count)| count > 0)
            .map(|(node, _)| node)
    }
}

fn task_waits(
    graph: &Graph,
    tasks: &IndexSet<TaskId>,
    groups: &MemberWaits,
    node: impl Fn(TaskId) -> Option<NodeId> + Copy,
) -> Adjacency {
    tasks
        .iter()
        .map(|&task| {
            let related = |relation| graph.related(task, relation).filter_map(node);
            let finalizes = graph.finalizes(task).iter().filter_map(|&other| node(other));
            let member = groups[task].iter().filter_map(|&wait| match wait {
                MemberWait::Complete { finalized, group } => Some(Wait::Group {
                    node: node(finalized)?,
                    group: node(group)?,
                }),
                MemberWait::Active(other) => node(other).map(Wait::Active),
            });
            related(Relation::DependsOn)
                .map(Wait::Dependency)
                .chain(finalizes.map(Wait::Finalizes))
                .chain(related(Relation::MustRunAfter).map(Wait::Order))
                .chain(member)
                .collect()
        })
        .collect()
}

fn guard(
    adjacency: &mut Adjacency,
    ordinals: &Ordinals,
    node: impl Fn(TaskId) -> Option<NodeId>,
    barrier: impl Fn(usize) -> NodeId,
) {
    let mut ranks = ranks(adjacency);
    let mut visited = FixedBitSet::with_capacity(adjacency.len());
    ordinals
        .waiters()
        .iter()
        .filter_map(|&Waiter { task, barrier: index }| Some((node(task)?, index)))
        .for_each(|(waiter, index)| {
            let target = barrier(index);
            if acyclic(adjacency, &mut ranks, &mut visited, waiter, target) {
                return;
            }
            ordinals.chain(index).filter_map(|&task| node(task)).for_each(|member| {
                acyclic(adjacency, &mut ranks, &mut visited, waiter, member);
            });
        });
}

fn acyclic(
    adjacency: &mut Adjacency,
    ranks: &mut TiVec<NodeId, usize>,
    visited: &mut FixedBitSet,
    waiter: NodeId,
    target: NodeId,
) -> bool {
    let ordered = ranks[target] < ranks[waiter];
    if !ordered && reaches(adjacency, visited, target, waiter) {
        return false;
    }
    adjacency[waiter].push(Wait::Order(target));
    if !ordered {
        *ranks = self::ranks(adjacency);
    }
    true
}

fn ranks(adjacency: &TiSlice<NodeId, Vec<Wait>>) -> TiVec<NodeId, usize> {
    let mut ranks = TiVec::from(vec![usize::MAX; adjacency.len()]);
    let mut visited = FixedBitSet::with_capacity(adjacency.len());
    let mut pending = Vec::new();
    let mut next = 0;
    adjacency.keys().for_each(|root| {
        pending.push((root, false));
        while let Some((node, expanded)) = pending.pop() {
            if expanded {
                ranks[node] = next;
                next += 1;
            } else if !visited.put(node.into()) {
                pending.push((node, true));
                pending.extend(adjacency[node].iter().map(|wait| (wait.node(), false)));
            }
        }
    });
    ranks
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
