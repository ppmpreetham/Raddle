use std::iter;

use enum_map::Enum;
use indexmap::IndexSet;
use raddle_model::{Role, TaskId};
use raddle_rows::Rows;
use strum::EnumCount;
use typed_index_collections::TiVec;

use super::graph::{Graph, Ordinal};

#[derive(Debug, Clone, Copy)]
pub struct Waiter {
    pub task: TaskId,
    pub barrier: usize,
}

#[derive(Debug)]
pub struct Ordinals {
    members: Rows<usize, TaskId>,
    waiters: Vec<Waiter>,
}

impl Ordinals {
    pub const fn count(&self) -> usize {
        self.members.len()
    }

    pub fn members(&self, barrier: usize) -> &[TaskId] {
        self.members.get(barrier)
    }

    pub const fn previous(barrier: usize) -> Option<usize> {
        barrier.checked_sub(Role::COUNT)
    }

    pub fn waiters(&self) -> &[Waiter] {
        &self.waiters
    }

    pub fn chain(&self, barrier: usize) -> impl Iterator<Item = &TaskId> {
        iter::successors(Some(barrier), |&barrier| Self::previous(barrier)).flat_map(|barrier| self.members(barrier))
    }
}

pub fn barriers(graph: &Graph, tasks: &IndexSet<TaskId>) -> Ordinals {
    let ordinals = ordinals(graph, tasks);
    let classified = || {
        tasks
            .iter()
            .filter_map(|&task| Some((task, graph.role(task)?, ordinals[task]?)))
    };
    let groups = classified().map(|(_, _, ordinal)| ordinal).max().unwrap_or_default();
    let index = |role: Role, ordinal: Ordinal| ordinal * Role::COUNT + role.into_usize();
    let members = Rows::grouped(
        groups * Role::COUNT,
        classified()
            .filter(|&(_, _, ordinal)| ordinal < groups)
            .map(|(task, role, ordinal)| (index(role, ordinal), task)),
    );
    let waiters = classified()
        .filter_map(|(task, role, ordinal)| {
            Some(Waiter {
                task,
                barrier: index(opposite(role), ordinal.checked_sub(1)?),
            })
        })
        .collect();
    Ordinals { members, waiters }
}

fn ordinals(graph: &Graph, tasks: &IndexSet<TaskId>) -> TiVec<TaskId, Option<Ordinal>> {
    let mut ordinals = (0..graph.task_count())
        .map(|task| graph.ordinal(task.into()))
        .collect::<TiVec<TaskId, _>>();
    tasks.iter().for_each(|&task| {
        let highest = graph
            .hard_successors(task)
            .filter_map(|successor| ordinals[successor])
            .max();
        if highest > ordinals[task] {
            ordinals[task] = highest;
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
