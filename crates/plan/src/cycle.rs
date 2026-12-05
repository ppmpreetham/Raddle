use std::fmt::Write;

use fixedbitset::FixedBitSet;

use petgraph::{algo::tarjan_scc, graphmap::DiGraphMap};
use raddle_model::TaskId;
use raddle_text::tree;
use smallvec::SmallVec;

use super::{PlanError, graph::Graph};

pub fn error(graph: &Graph, start: TaskId) -> PlanError {
    let reachable = reachable(graph, start);
    let mut cycle = tarjan_scc(&reachable)
        .into_iter()
        .find(|tasks| tasks.len() > 1 || tasks.first().is_some_and(|&task| reachable.contains_edge(task, task)))
        .unwrap_or_else(|| vec![start]);
    cycle.sort_unstable();
    let root = cycle.first().copied().unwrap_or(start);
    let rendered = tree(
        root,
        |task| {
            cycle
                .iter()
                .copied()
                .filter(move |&child| graph.hard_successors(task).any(|next| next == child))
        },
        |out, task| write!(out, "{}", graph.task_path(task)),
    );
    PlanError::Cycle(rendered)
}

fn reachable(graph: &Graph, start: TaskId) -> DiGraphMap<TaskId, ()> {
    let mut reachable = DiGraphMap::new();
    let mut pending = vec![start];
    let mut seen = FixedBitSet::with_capacity(graph.task_count());
    while let Some(task) = pending.pop() {
        if seen.put(task.into()) {
            continue;
        }
        reachable.add_node(task);
        let successors = graph.hard_successors(task).collect::<SmallVec<[TaskId; 16]>>();
        successors.iter().rev().for_each(|&successor| {
            reachable.add_edge(task, successor, ());
        });
        pending.extend(successors);
    }
    reachable
}
