use bumpalo::collections::Vec as ArenaVec;

use super::{
    descriptor::{Coordinates, Target},
    entities::{EdgeId, NodeId, ROOT, StrictVersions},
    state::ResolveState,
};

impl<'a> ResolveState<'a> {
    fn strict_set(&self, modules: impl Iterator<Item = Coordinates<'a>>) -> StrictVersions<'a> {
        let mut modules = ArenaVec::from_iter_in(modules, self.arena);
        if modules.is_empty() {
            return StrictVersions::EMPTY;
        }
        modules.sort_unstable();
        modules.dedup();
        StrictVersions(modules.into_bump_slice())
    }

    fn union(&self, left: StrictVersions<'a>, right: StrictVersions<'a>) -> StrictVersions<'a> {
        match (left, right) {
            (left, right) if left == right || right == StrictVersions::EMPTY => left,
            (left, right) if left == StrictVersions::EMPTY => right,
            (left, right) => self.strict_set(left.0.iter().chain(right.0).copied()),
        }
    }

    fn intersect(&self, left: StrictVersions<'a>, right: StrictVersions<'a>) -> StrictVersions<'a> {
        if left == right {
            return left;
        }
        self.strict_set(left.0.iter().copied().filter(|&module| right.contains(module)))
    }

    fn minus(&self, left: StrictVersions<'a>, right: StrictVersions<'a>) -> StrictVersions<'a> {
        self.strict_set(left.0.iter().copied().filter(|&module| !right.contains(module)))
    }

    pub fn update_own_strict(&mut self, node: NodeId) {
        let filtered = self.nodes[node].filtered.as_ref().map_or(&[][..], |(_, edges)| edges);
        let own = self.strict_set(
            filtered
                .iter()
                .filter_map(|&edge| match self.edges[edge].dependency.target {
                    Target::Module { module, version } if !version.strict().is_empty() => Some(module),
                    Target::Module { .. } | Target::Project(_) => None,
                }),
        );
        self.nodes[node].own_strict = Some(own);
    }

    pub fn update_ancestors_strict(&mut self, node: NodeId) -> Option<StrictVersions<'a>> {
        let collected = self.collect_ancestors_strict(node);
        let state = &mut self.nodes[node];
        let previous = state.ancestors_strict.or(state.previous_ancestors);
        state.ancestors_strict = match (previous, collected) {
            (Some(previous), Some(collected)) if previous == collected => Some(previous),
            (_, collected) => collected,
        };
        state.ancestors_strict
    }

    fn collect_ancestors_strict(&self, node: NodeId) -> Option<StrictVersions<'a>> {
        if node == ROOT {
            return Some(StrictVersions::EMPTY);
        }
        let incoming = &self.nodes[node].incoming;
        if let [edge] = incoming.as_slice() {
            return self.strict_for_edge(*edge);
        }
        let mut ancestors: Option<StrictVersions<'a>> = None;
        for &edge in incoming {
            if let Some(strict) = self.strict_for_edge(edge) {
                let next = ancestors.map_or(strict, |known| self.intersect(known, strict));
                if next == StrictVersions::EMPTY {
                    return Some(StrictVersions::EMPTY);
                }
                ancestors = Some(next);
            }
        }
        ancestors
    }

    fn strict_for_edge(&self, edge: EdgeId) -> Option<StrictVersions<'a>> {
        self.nodes[self.edges[edge].from].inheritable
    }

    pub fn update_inheritable_strict(&mut self, node: NodeId) {
        if self.nodes[node].ancestors_strict.is_some() {
            self.nodes[node].endorsed = Some(StrictVersions::EMPTY);
        }
        let state = &self.nodes[node];
        let inheritable = match (state.own_strict, state.ancestors_strict, state.endorsed) {
            (Some(own), Some(ancestors), Some(endorsed)) => {
                let strong = self.union(own, ancestors);
                Some(self.union(strong, endorsed))
            }
            _ => None,
        };
        let previous = self.nodes[node].inheritable;
        if previous == inheritable {
            return;
        }
        let grew = match (inheritable, previous) {
            (None, _) => true,
            (Some(inheritable), Some(previous)) => self.minus(inheritable, previous) != StrictVersions::EMPTY,
            (Some(_), None) => false,
        };
        (0..self.nodes[node].outgoing.len()).for_each(|index| {
            let edge = self.nodes[node].outgoing[index];
            (0..self.edges[edge].targets.len()).for_each(|target| {
                let target = self.edges[edge].targets[target];
                if grew {
                    self.strict_resets.push_back(target);
                } else {
                    self.on_more_selected(target);
                }
            });
        });
        self.nodes[node].inheritable = inheritable;
    }

    pub fn reset_ancestors_strict(&mut self, node: NodeId) {
        if node == ROOT || self.nodes[node].ancestors_strict.is_none() {
            return;
        }
        self.nodes[node].ancestors_strict = None;
        self.nodes[node].inheritable = None;
        self.on_more_selected(node);
        let state = &self.nodes[node];
        let targets = state.outgoing.iter().flat_map(|&edge| &self.edges[edge].targets);
        self.strict_resets.extend(targets);
    }
}
