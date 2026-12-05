use std::{cmp::Reverse, collections::BinaryHeap};

use raddle_plan::{ExecutionPlan, NodeId, Progress, Wait};
use rustc_hash::FxHashMap;
use typed_index_collections::TiVec;

#[derive(Debug, Default)]
struct Gate {
    remaining: usize,
    ran: bool,
}

pub struct Readiness {
    progress: TiVec<NodeId, Progress>,
    pending: TiVec<NodeId, usize>,
    active: TiVec<NodeId, usize>,
    open: TiVec<NodeId, usize>,
    gates: FxHashMap<(NodeId, NodeId), Gate>,
    ready: BinaryHeap<Reverse<NodeId>>,
}

impl Readiness {
    pub fn new(plan: &ExecutionPlan) -> Self {
        let mut gates = FxHashMap::<(NodeId, NodeId), Gate>::default();
        let mut open: TiVec<NodeId, usize> = plan.nodes().map(|_| 0).collect();
        let mut active: TiVec<NodeId, usize> = plan.nodes().map(|_| 0).collect();
        let pending = plan
            .nodes()
            .map(|node| {
                let mut plain = 0;
                plan.waits(node).iter().for_each(|wait| match *wait {
                    Wait::Active(_) => active[node] += 1,
                    Wait::Group { group, .. } => {
                        let gate = gates.entry((node, group)).or_default();
                        open[node] += usize::from(gate.remaining == 0);
                        gate.remaining += 1;
                    }
                    Wait::Dependency(_) | Wait::Finalizes(_) | Wait::Order(_) => plain += 1,
                });
                plain + usize::from(active[node] > 0) + usize::from(open[node] > 0)
            })
            .collect::<TiVec<NodeId, usize>>();
        Self {
            progress: plan.nodes().map(|_| Progress::Waiting).collect(),
            ready: pending
                .iter_enumerated()
                .filter(|&(_, &count)| count == 0)
                .map(|(node, _)| Reverse(node))
                .collect(),
            pending,
            active,
            open,
            gates,
        }
    }

    pub fn progress(&self, node: NodeId) -> Progress {
        self.progress[node]
    }

    pub fn pop(&mut self) -> Option<NodeId> {
        self.ready.pop().map(|Reverse(node)| node)
    }

    pub fn defer(&mut self, nodes: impl IntoIterator<Item = NodeId>) {
        self.ready.extend(nodes.into_iter().map(Reverse));
    }

    pub fn start(&mut self, plan: &ExecutionPlan, node: NodeId) {
        self.progress[node] = Progress::Running;
        plan.waiters(node).iter().for_each(|wait| {
            if let Wait::Active(waiter) = *wait
                && self.active[waiter] > 0
            {
                self.active[waiter] = 0;
                self.release(waiter);
            }
        });
    }

    pub fn settle(&mut self, plan: &ExecutionPlan, node: NodeId, progress: Progress) {
        self.progress[node] = progress;
        plan.waiters(node).iter().for_each(|wait| match *wait {
            Wait::Active(waiter) => self.activate(waiter),
            Wait::Group { node: waiter, group } => self.pass(waiter, group, progress.ran()),
            Wait::Dependency(waiter) | Wait::Finalizes(waiter) | Wait::Order(waiter) => self.release(waiter),
        });
    }

    pub fn is_stalled(&self) -> bool {
        !self.progress.iter().all(|progress| progress.is_settled())
    }

    fn activate(&mut self, waiter: NodeId) {
        match self.active[waiter] {
            0 => {}
            1 => {
                self.active[waiter] = 0;
                self.release(waiter);
            }
            left => self.active[waiter] = left - 1,
        }
    }

    fn pass(&mut self, waiter: NodeId, group: NodeId, ran: bool) {
        let Some(gate) = self.gates.get_mut(&(waiter, group)) else {
            return;
        };
        gate.remaining -= 1;
        gate.ran |= ran;
        if gate.remaining > 0 || self.open[waiter] == 0 {
            return;
        }
        self.open[waiter] = if gate.ran { 0 } else { self.open[waiter] - 1 };
        if self.open[waiter] == 0 {
            self.release(waiter);
        }
    }

    fn release(&mut self, node: NodeId) {
        self.pending[node] -= 1;
        if self.pending[node] == 0 {
            self.ready.push(Reverse(node));
        }
    }
}
