use fixedbitset::FixedBitSet;
use indexmap::IndexSet;
use raddle_model::{Relation, TaskId};
use smallvec::SmallVec;
use typed_index_collections::TiVec;

use super::graph::Graph;

type Groups = SmallVec<[TaskId; 2]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemberWait {
    Complete { finalized: TaskId, group: TaskId },
    Active(TaskId),
}

struct Members {
    list: Vec<TaskId>,
    set: FixedBitSet,
}

impl Members {
    fn contains(&self, task: TaskId) -> bool {
        self.set.contains(task.into())
    }
}

pub type MemberWaits = TiVec<TaskId, SmallVec<[MemberWait; 4]>>;

pub fn waits(graph: &Graph, tasks: &IndexSet<TaskId>) -> MemberWaits {
    let finalizers = tasks
        .iter()
        .copied()
        .filter(|&finalizer| !graph.is_reachable(finalizer) && !graph.finalizes(finalizer).is_empty())
        .map(|finalizer| (finalizer, members(graph, finalizer)))
        .collect::<Vec<_>>();
    let mut groups = TiVec::<TaskId, Groups>::from(vec![Groups::new(); graph.task_count()]);
    finalizers.iter().for_each(|(finalizer, members)| {
        groups[*finalizer].push(*finalizer);
        members.list.iter().for_each(|&member| groups[member].push(*finalizer));
    });
    let mut reachable = TiVec::<TaskId, FixedBitSet>::from(vec![FixedBitSet::new(); graph.task_count()]);
    finalizers
        .iter()
        .for_each(|&(finalizer, _)| reachable[finalizer] = self::reachable(graph, &groups, finalizer));
    let mut waits = MemberWaits::from(vec![SmallVec::new(); graph.task_count()]);
    finalizers.iter().for_each(|(finalizer, members)| {
        let finalizer = *finalizer;
        let has_cycle = |finalized: &TaskId| {
            groups[*finalized]
                .iter()
                .any(|&group| reachable[group].contains(finalizer.into()))
        };
        let (blocked, block_on): (Vec<TaskId>, Vec<TaskId>) = graph
            .finalizes(finalizer)
            .iter()
            .partition(|finalized| has_cycle(finalized));
        let blocked = blocked
            .into_iter()
            .filter(|&finalized| members.contains(finalized))
            .collect::<Vec<_>>();
        let dependencies = dependencies_that_are_members(graph, members, &blocked);
        members.list.iter().for_each(|&member| {
            if blocked.contains(&member) && block_on.is_empty() {
                let finalized = groups[member].iter().flat_map(|&group| graph.finalizes(group));
                let active = finalized
                    .filter(|&&finalized| finalized != member)
                    .map(|&finalized| MemberWait::Active(finalized));
                waits[member].extend(active);
                return;
            }
            waits[member].extend(block_on.iter().map(|&finalized| MemberWait::Complete {
                finalized,
                group: finalizer,
            }));
            if !blocked.is_empty() && !blocked.contains(&member) && !dependencies.contains(member.into()) {
                waits[member].extend(blocked.iter().map(|&finalized| MemberWait::Complete {
                    finalized,
                    group: finalizer,
                }));
            }
        });
    });
    waits.iter_mut().for_each(|member_waits| {
        member_waits.sort_unstable();
        member_waits.dedup();
    });
    waits
}

fn members(graph: &Graph, finalizer: TaskId) -> Members {
    let mut set = FixedBitSet::with_capacity(graph.task_count());
    let mut list = Vec::new();
    let mut pending = graph.related(finalizer, Relation::DependsOn).collect::<Vec<_>>();
    while let Some(task) = pending.pop() {
        if graph.is_reachable(task) || set.put(task.into()) {
            continue;
        }
        list.push(task);
        pending.extend(graph.related(task, Relation::DependsOn));
    }
    Members { list, set }
}

fn reachable(graph: &Graph, groups: &TiVec<TaskId, Groups>, from: TaskId) -> FixedBitSet {
    let mut reached = FixedBitSet::with_capacity(graph.task_count());
    let mut seen = FixedBitSet::with_capacity(graph.task_count());
    let mut pending = SmallVec::<[TaskId; 16]>::from_slice(graph.finalizes(from));
    while let Some(task) = pending.pop() {
        if seen.put(task.into()) || graph.is_reachable(task) {
            continue;
        }
        groups[task].iter().for_each(|&group| {
            reached.insert(group.into());
            pending.extend_from_slice(graph.finalizes(group));
        });
        pending.extend(graph.hard_successors(task));
    }
    reached
}

fn dependencies_that_are_members(graph: &Graph, members: &Members, blocked: &[TaskId]) -> FixedBitSet {
    let mut seen = FixedBitSet::with_capacity(graph.task_count());
    let mut found = FixedBitSet::with_capacity(graph.task_count());
    let mut pending = SmallVec::<[TaskId; 16]>::from_slice(blocked);
    while let Some(task) = pending.pop() {
        if members.contains(task) && !blocked.contains(&task) {
            found.insert(task.into());
        }
        graph
            .hard_successors(task)
            .filter(|&next| !seen.put(next.into()))
            .for_each(|next| pending.push(next));
    }
    found
}
