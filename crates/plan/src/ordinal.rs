use std::collections::HashMap;

use enum_map::Enum;
use indexmap::{IndexMap, IndexSet};
use raddle_model::{Relation, Role, TaskId};
use smallvec::SmallVec;
use strum::EnumCount;

use super::graph::Graph;

type Ordinal = usize;

pub type Barrier = (Vec<TaskId>, Option<usize>);

pub type Barriers = (Vec<Barrier>, Vec<(TaskId, usize)>);

pub fn barriers(graph: &Graph, tasks: &IndexSet<TaskId>, entries: &IndexMap<TaskId, Ordinal>) -> Barriers {
    let ordinals = ordinals(graph, tasks, entries);
    let classified = tasks
        .iter()
        .filter_map(|&task| Some((task, graph.role(task)?, *ordinals.get(&task)?)))
        .collect::<Vec<_>>();
    let groups = classified
        .iter()
        .map(|&(_, _, ordinal)| ordinal)
        .max()
        .unwrap_or_default();
    let index = |role: Role, ordinal: Ordinal| ordinal * Role::COUNT + role.into_usize();
    let mut barriers = (0..groups * Role::COUNT)
        .map(|barrier| (Vec::new(), barrier.checked_sub(Role::COUNT)))
        .collect::<Vec<Barrier>>();
    let mut waiters = Vec::new();
    classified.into_iter().for_each(|(task, role, ordinal)| {
        if ordinal < groups {
            barriers[index(role, ordinal)].0.push(task);
        }
        if let Some(previous) = ordinal.checked_sub(1) {
            waiters.push((task, index(opposite(role), previous)));
        }
    });
    (barriers, waiters)
}

fn ordinals(graph: &Graph, tasks: &IndexSet<TaskId>, entries: &IndexMap<TaskId, Ordinal>) -> HashMap<TaskId, Ordinal> {
    let mut ordinals = HashMap::<TaskId, Ordinal>::new();
    entries.iter().for_each(|(&entry, &ordinal)| {
        let mut pending = SmallVec::<[TaskId; 16]>::from_elem(entry, 1);
        while let Some(task) = pending.pop() {
            if ordinals.get(&task).is_some_and(|&current| current <= ordinal) {
                continue;
            }
            ordinals.insert(task, ordinal);
            pending.extend(graph.related(task, Relation::DependsOn));
        }
    });
    tasks.iter().for_each(|&task| {
        let highest = graph
            .hard_successors(task)
            .filter_map(|successor| ordinals.get(&successor).copied())
            .max();
        if let Some(highest) = highest.filter(|&highest| ordinals.get(&task).is_none_or(|&current| current < highest)) {
            ordinals.insert(task, highest);
        }
    });
    ordinals
}

const fn opposite(role: Role) -> Role {
    match role {
        Role::Destroyer => Role::Producer,
        Role::Producer => Role::Destroyer,
    }
}
