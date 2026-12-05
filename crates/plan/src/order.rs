use std::collections::VecDeque;

use indexmap::IndexSet;
use itertools::Itertools;
use raddle_model::{Relation, TaskId};
use rustc_hash::FxHashSet;
use smallvec::SmallVec;
use typed_index_collections::TiVec;

use super::{ExecutionPlan, PlanError, cycle, graph::Graph, request::Requested};

type Segment = usize;
type Edge = (TaskId, TaskId);

pub fn order<'a>(graph: &Graph<'a>, requested: Requested<'a>) -> Result<ExecutionPlan<'a>, PlanError> {
    Walk::new(graph)
        .run(graph, graph.requested())
        .and_then(|tasks| ExecutionPlan::new(graph, tasks, requested))
}

#[derive(Default)]
struct Walk {
    should: TiVec<TaskId, SmallVec<[TaskId; 4]>>,
    queue: VecDeque<(TaskId, Segment)>,
    visiting: FxHashSet<(TaskId, Segment)>,
    path: Vec<TaskId>,
    walked: Vec<Edge>,
    snapshots: TiVec<TaskId, Option<usize>>,
    plan: IndexSet<TaskId>,
    segments: Segment,
}

impl Walk {
    fn new(graph: &Graph) -> Self {
        let mut should = TiVec::from(vec![SmallVec::new(); graph.task_count()]);
        graph
            .tasks()
            .for_each(|task| should[task] = graph.related(task, Relation::ShouldRunAfter).collect());
        Self {
            should,
            snapshots: TiVec::from(vec![None; graph.task_count()]),
            ..Self::default()
        }
    }

    fn run(mut self, graph: &Graph, entries: impl Iterator<Item = TaskId>) -> Result<IndexSet<TaskId>, PlanError> {
        entries.filter(|&task| graph.includes(task)).for_each(|task| {
            let segment = self.next_segment();
            self.queue.push_back((task, segment));
        });
        while let Some(&(task, segment)) = self.queue.front() {
            if self.plan.contains(&task) {
                self.discard(task, segment);
            } else if self.visiting.insert((task, segment)) {
                self.visit(graph, task, segment)?;
            } else {
                self.discard(task, segment);
                self.path.pop();
                self.plan.insert(task);
            }
        }
        Ok(self.plan)
    }

    fn visit(&mut self, graph: &Graph, task: TaskId, segment: Segment) -> Result<(), PlanError> {
        if let Some(&previous) = self.path.last()
            && self.should[previous].contains(&task)
        {
            self.walked.push((previous, task));
        }
        let visiting = &self.visiting;
        self.should[task].retain(|successor| !visiting.contains(&(*successor, segment)));
        if !self.should[task].is_empty() {
            self.snapshots[task] = Some(self.plan.len());
        }
        graph.related(task, Relation::FinalizedBy).for_each(|finalizer| {
            let finalizer_segment = self.next_segment();
            self.add_finalizer(graph, finalizer, finalizer_segment);
        });
        let successors = self.should[task]
            .iter()
            .copied()
            .chain(graph.finalizes(task).iter().copied())
            .chain(graph.related(task, Relation::MustRunAfter))
            .chain(graph.related(task, Relation::DependsOn))
            .collect::<SmallVec<[TaskId; 16]>>();
        let cyclic = successors
            .iter()
            .position(|&successor| self.visiting.contains(&(successor, segment)));
        successors[..cyclic.unwrap_or(successors.len())]
            .iter()
            .rev()
            .for_each(|&successor| self.queue.push_front((successor, segment)));
        if let Some(index) = cyclic {
            let edge = self
                .walked
                .pop()
                .ok_or_else(|| cycle::error(graph, successors[index]))?;
            self.restore(edge);
        }
        self.path.push(task);
        Ok(())
    }

    fn add_finalizer(&mut self, graph: &Graph, finalizer: TaskId, segment: Segment) {
        if self.queue.iter().any(|&(task, _)| task == finalizer) {
            return;
        }
        let finalized = graph.finalizes(finalizer);
        let position = self
            .queue
            .iter()
            .positions(|(task, _)| finalized.contains(task))
            .max()
            .unwrap_or(1)
            .max(1);
        self.queue.insert(position, (finalizer, segment));
    }

    fn restore(&mut self, (from, to): Edge) {
        self.should[from].retain(|successor| *successor != to);
        while self.path.pop().is_some_and(|task| task != from) {}
        while let Some(&(task, segment)) = self.queue.front() {
            self.visiting.remove(&(task, segment));
            if task == from {
                break;
            }
            self.queue.pop_front();
        }
        if let Some(count) = self.snapshots[from] {
            self.plan.truncate(count);
        }
    }

    fn discard(&mut self, task: TaskId, segment: Segment) {
        self.queue.pop_front();
        self.visiting.remove(&(task, segment));
        if self.walked.last().is_some_and(|&(_, to)| to == task) {
            self.walked.pop();
        }
    }

    const fn next_segment(&mut self) -> Segment {
        self.segments += 1;
        self.segments - 1
    }
}
