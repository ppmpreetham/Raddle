use fixedbitset::FixedBitSet;

use super::{
    descriptor::{Capability, Coordinates},
    entities::{CapabilityConflict, CapabilityTracker, ComponentId, ModuleId, ModuleKey, NodeId, ROOT, Variant},
    state::ResolveState,
};

fn same_set(left: &[NodeId], right: &[NodeId]) -> bool {
    left.len() == right.len() && left.iter().all(|node| right.contains(node))
}

impl<'a> ResolveState<'a> {
    pub fn register_capability_candidate(&mut self, node: NodeId) -> bool {
        let capabilities = self.declared_capabilities(node);
        let component = self.nodes[node].component;
        let implicit = self.implicit_capability(component);
        let has_seen = |state: &Self| implicit.is_some_and(|implicit| state.tracker(implicit).is_some());
        if capabilities.is_empty() {
            return match implicit {
                Some(implicit) if self.has_more_than_one_variant_aware_node(component) || has_seen(self) => {
                    self.register_capability(node, implicit)
                }
                Some(_) | None => false,
            };
        }
        let default_has_conflict = has_seen(self);
        let many = self.has_more_than_one_variant_aware_node(component);
        capabilities.iter().fold(false, |found, &capability| {
            if Some(capability) != implicit || default_has_conflict || many {
                self.register_capability(node, capability) || found
            } else {
                found
            }
        })
    }

    fn tracker(&self, capability: Capability<'_>) -> Option<usize> {
        self.capabilities
            .trackers
            .iter()
            .position(|tracker| capability.is(tracker.group, tracker.name, tracker.appendix))
    }

    fn has_more_than_one_variant_aware_node(&self, component: ComponentId) -> bool {
        self.components[component]
            .nodes
            .iter()
            .filter(|&&node| matches!(self.nodes[node].variant, Variant::Module(_)))
            .filter(|&&node| self.is_selected(node))
            .nth(1)
            .is_some()
    }

    fn register_capability(&mut self, node: NodeId, capability: Capability<'a>) -> bool {
        let tracker = self.tracker(capability).unwrap_or_else(|| {
            self.capabilities.trackers.push(CapabilityTracker {
                group: capability.group,
                name: capability.name,
                appendix: capability.appendix,
                candidates: Vec::new(),
                previous: Vec::new(),
                pending: None,
            });
            self.capabilities.trackers.len() - 1
        });
        self.remove_deselected_candidates(tracker);
        let key = ModuleKey::Module(Coordinates {
            group: capability.group,
            name: capability.name,
        });
        let provider = self.modules.iter().position(|module| module.key == key);
        if let Some(module) = provider.filter(|_| !capability.is_shadowed()) {
            let module = ModuleId::from(module);
            let providers = self.modules[module]
                .versions
                .iter()
                .flat_map(|&version| &self.components[version].nodes)
                .copied()
                .filter(|&potential| {
                    potential != node && self.is_selected(potential) && self.declared_capabilities(potential).is_empty()
                })
                .collect::<Vec<_>>();
            providers
                .into_iter()
                .for_each(|provider| self.add_candidate(tracker, provider));
        }
        let added = !self.capabilities.trackers[tracker].candidates.contains(&node);
        self.add_candidate(tracker, node);
        if !added || self.capabilities.trackers[tracker].candidates.len() < 2 {
            return false;
        }
        let candidates = &self.capabilities.trackers[tracker].candidates;
        let root = candidates
            .contains(&ROOT)
            .then(|| self.components[self.nodes[ROOT].component].module);
        let conflict = candidates
            .iter()
            .copied()
            .filter(|&candidate| {
                root.is_none_or(|root| {
                    candidate == ROOT || self.components[self.nodes[candidate].component].module != root
                })
            })
            .collect::<Vec<_>>();
        if conflict.len() > 1
            && !conflict
                .iter()
                .all(|&candidate| self.nodes[candidate].capability_reject.is_some())
        {
            if self.create_or_update_conflict(tracker, conflict) {
                self.capabilities.queue.push_back(tracker);
            }
            return true;
        }
        false
    }

    fn add_candidate(&mut self, tracker: usize, node: NodeId) {
        let candidates = &mut self.capabilities.trackers[tracker].candidates;
        if !candidates.contains(&node) {
            candidates.push(node);
        }
    }

    fn remove_deselected_candidates(&mut self, tracker: usize) {
        let mut index = 0;
        while let Some(&candidate) = self.capabilities.trackers[tracker].candidates.get(index) {
            if self.is_selected(candidate) {
                index += 1;
                continue;
            }
            let state = &mut self.capabilities.trackers[tracker];
            state.candidates.remove(index);
            let pending = state.pending.as_mut().map(|pending| &mut pending.nodes);
            if let Some(nodes) = pending
                && let Some(position) = nodes.iter().position(|&known| known == candidate)
            {
                nodes.remove(position);
                self.nodes[candidate].capability_conflicts -= 1;
            }
        }
    }

    fn create_or_update_conflict(&mut self, tracker: usize, conflict: Vec<NodeId>) -> bool {
        let fresh = self.capabilities.trackers[tracker].pending.is_none();
        conflict.iter().for_each(|&node| {
            let known = self.capabilities.trackers[tracker]
                .pending
                .as_ref()
                .is_some_and(|pending| pending.nodes.contains(&node));
            if fresh || !known {
                self.mark_in_capability_conflict(node);
            }
        });
        let seen = self.capabilities.trackers[tracker]
            .previous
            .iter()
            .any(|previous| same_set(previous, &conflict));
        let dependents = if seen { self.dependents(&conflict) } else { Vec::new() };
        self.capabilities.trackers[tracker].pending = Some(CapabilityConflict {
            nodes: conflict,
            dependents,
        });
        fresh
    }

    fn mark_in_capability_conflict(&mut self, node: NodeId) {
        self.nodes[node].capability_conflicts += 1;
        if self.nodes[node].capability_conflicts == 1 {
            self.on_fewer_selected(node);
        }
    }

    fn dependents(&self, nodes: &[NodeId]) -> Vec<(NodeId, Vec<NodeId>)> {
        let mut dependents: Vec<(NodeId, Vec<NodeId>)> = Vec::new();
        nodes.iter().for_each(|&node| {
            let reachable = self.reachable_nodes(node);
            nodes
                .iter()
                .filter(|&&dependency| dependency != node && reachable.contains(usize::from(dependency)))
                .for_each(
                    |&dependency| match dependents.iter_mut().find(|(known, _)| *known == dependency) {
                        Some((_, of)) if !of.contains(&node) => of.push(node),
                        Some(_) => {}
                        None => dependents.push((dependency, vec![node])),
                    },
                );
        });
        dependents
    }

    fn reachable_nodes(&self, node: NodeId) -> FixedBitSet {
        let mut visited = FixedBitSet::with_capacity(self.nodes.len());
        let mut pending = vec![node];
        while let Some(next) = pending.pop() {
            self.nodes[next]
                .outgoing
                .iter()
                .flat_map(|&edge| &self.edges[edge].targets)
                .for_each(|&target| {
                    if !visited.put(usize::from(target)) {
                        pending.push(target);
                    }
                });
        }
        visited
    }

    pub fn has_capability_conflicts(&self) -> bool {
        !self.capabilities.queue.is_empty()
    }

    pub fn resolve_next_capability_conflict(&mut self) -> bool {
        let Some(tracker) = self.capabilities.queue.pop_front() else {
            return true;
        };
        let nodes = self.update_clear_and_return_conflict(tracker);
        let valid = nodes.iter().any(|&node| self.nodes[node].capability_reject.is_none());
        if !valid {
            return true;
        }
        let state = &self.capabilities.trackers[tracker];
        let id = (state.group, state.name, state.appendix);
        match self.resolve_capability(id, &nodes) {
            Ok(()) => true,
            Err(failure) => {
                let failure = self.fail(failure);
                self.aborted = Some(failure);
                (0..self.nodes[ROOT].outgoing.len()).for_each(|index| {
                    let edge = self.nodes[ROOT].outgoing[index];
                    self.edges[edge].failure = Some(failure);
                });
                false
            }
        }
    }

    fn update_clear_and_return_conflict(&mut self, tracker: usize) -> Vec<NodeId> {
        let conflict = self.capabilities.trackers[tracker].pending.take().unwrap_or_default();
        let (selected, filtered): (Vec<NodeId>, Vec<NodeId>) = conflict.nodes.iter().partition(|&&node| {
            self.is_selected(node)
                || conflict
                    .dependents
                    .iter()
                    .find(|(known, _)| *known == node)
                    .is_some_and(|(_, of)| of.iter().any(|&dependent| self.is_selected(dependent)))
        });
        filtered
            .iter()
            .for_each(|&node| self.nodes[node].capability_conflicts -= 1);
        if filtered.is_empty() {
            return conflict.nodes;
        }
        let state = &mut self.capabilities.trackers[tracker];
        let previous = std::mem::take(&mut state.candidates);
        state.previous.push(previous);
        state.candidates.extend(&selected);
        selected
    }
}
