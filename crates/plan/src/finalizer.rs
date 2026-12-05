use std::collections::{BTreeSet, HashMap};

use fixedbitset::FixedBitSet;
use indexmap::IndexSet;
use raddle_model::{Relation, TaskId};
use smallvec::SmallVec;

use super::graph::Graph;

type Groups = SmallVec<[TaskId; 2]>;

struct Members {
    list: Vec<TaskId>,
    set: FixedBitSet,
}

impl Members {
    fn contains(&self, task: TaskId) -> bool {
        self.set.contains(task.into())
    }
}

pub fn waits(graph: &Graph, tasks: &IndexSet<TaskId>, entries: &IndexSet<TaskId>) -> HashMap<TaskId, BTreeSet<TaskId>> {
    let required = required(graph, entries);
    let members = tasks
        .iter()
        .copied()
        .filter(|&finalizer| !required.contains(finalizer.into()) && !graph.finalizes(finalizer).is_empty())
        .map(|finalizer| (finalizer, members(graph, &required, finalizer)))
        .collect::<HashMap<_, _>>();
    let mut groups = HashMap::<TaskId, Groups>::new();
    members.iter().for_each(|(&finalizer, members)| {
        groups.entry(finalizer).or_default().push(finalizer);
        members
            .list
            .iter()
            .for_each(|&member| groups.entry(member).or_default().push(finalizer));
    });
    let reachable = members
        .keys()
        .map(|&finalizer| (finalizer, reachable(graph, &required, &groups, finalizer)))
        .collect::<HashMap<_, _>>();
    let mut waits = HashMap::<TaskId, BTreeSet<TaskId>>::new();
    members.iter().for_each(|(&finalizer, members)| {
        let has_cycle = |finalized: &TaskId| {
            let groups = groups.get(finalized).into_iter().flatten();
            groups
                .into_iter()
                .any(|group| reachable[group].contains(finalizer.into()))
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
            let member_waits = waits.entry(member).or_default();
            member_waits.extend(&block_on);
            if !blocked.is_empty() && !blocked.contains(&member) && !dependencies.contains(member.into()) {
                member_waits.extend(&blocked);
            }
        });
    });
    waits
}

fn required(graph: &Graph, entries: &IndexSet<TaskId>) -> FixedBitSet {
    let mut required = FixedBitSet::with_capacity(graph.task_count());
    let mut pending = entries.iter().copied().collect::<Vec<_>>();
    while let Some(task) = pending.pop() {
        if !required.put(task.into()) {
            pending.extend(graph.related(task, Relation::DependsOn));
        }
    }
    required
}

fn members(graph: &Graph, required: &FixedBitSet, finalizer: TaskId) -> Members {
    let mut set = FixedBitSet::with_capacity(graph.task_count());
    let mut list = Vec::new();
    let mut pending = graph.related(finalizer, Relation::DependsOn).collect::<Vec<_>>();
    while let Some(task) = pending.pop() {
        if required.contains(task.into()) || set.put(task.into()) {
            continue;
        }
        list.push(task);
        pending.extend(graph.related(task, Relation::DependsOn));
    }
    Members { list, set }
}

fn reachable(graph: &Graph, required: &FixedBitSet, groups: &HashMap<TaskId, Groups>, from: TaskId) -> FixedBitSet {
    let mut reached = FixedBitSet::with_capacity(graph.task_count());
    let mut seen = FixedBitSet::with_capacity(graph.task_count());
    let mut pending = graph.finalizes(from).to_vec();
    while let Some(task) = pending.pop() {
        if seen.put(task.into()) || required.contains(task.into()) {
            continue;
        }
        groups.get(&task).into_iter().flatten().for_each(|&group| {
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
    let mut pending = blocked.to_vec();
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
