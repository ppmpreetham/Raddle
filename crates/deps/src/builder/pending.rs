use super::{
    entities::{EdgeId, ModuleId, NodeId, Replacement},
    state::ResolveState,
};

impl ResolveState<'_> {
    pub fn pending_module(&self, module: ModuleId) -> ModuleId {
        let mut module = module;
        while let (Replacement::Replaced, Some(selected)) =
            (self.modules[module].replacement, self.modules[module].selected)
        {
            let owner = self.components[selected].module;
            if owner == module {
                break;
            }
            module = owner;
        }
        module
    }

    pub fn is_pending(&self, module: ModuleId) -> bool {
        self.modules[module].hard_edges == 0
    }

    pub fn add_incoming_hard_edge(&mut self, module: ModuleId) -> bool {
        let module = self.pending_module(module);
        self.modules[module].hard_edges += 1;
        let providers = std::mem::take(&mut self.modules[module].providers);
        let has_providers = !providers.is_empty();
        providers
            .iter()
            .for_each(|&provider| self.prepare_for_constraint_no_longer_pending(provider, module));
        has_providers
    }

    pub fn register_constraint_provider(&mut self, module: ModuleId, node: NodeId) {
        let providers = &mut self.modules[module].providers;
        if !providers.contains(&node) {
            providers.push(node);
        }
    }

    fn prepare_for_constraint_no_longer_pending(&mut self, node: NodeId, module: ModuleId) {
        let upcoming = &mut self.nodes[node].upcoming;
        if !upcoming.contains(&module) {
            upcoming.push(module);
        }
        self.on_fewer_selected(node);
    }

    pub fn release_deferred_selections(&mut self, node: NodeId) {
        (0..self.nodes[node].upcoming.len()).for_each(|index| {
            let module = self.nodes[node].upcoming[index];
            (0..self.modules[module].unattached.len()).for_each(|unattached| {
                let edge = self.modules[module].unattached[unattached];
                let requires = self.edges[edge]
                    .selector
                    .is_some_and(|selector| self.selectors[selector].requires_selection);
                if requires {
                    self.prepare_to_recompute_edge(self.edges[edge].from, edge);
                }
            });
        });
    }

    fn prepare_to_recompute_edge(&mut self, node: NodeId, edge: EdgeId) {
        let recompute = &mut self.nodes[node].recompute;
        if !recompute.contains(&edge) {
            recompute.push(edge);
        }
        if self.nodes[node].ancestors_strict.is_some() {
            self.on_more_selected(node);
        }
    }

    fn remove_all_incoming_edges(&mut self, node: NodeId) -> Vec<EdgeId> {
        let state = &mut self.nodes[node];
        let removed = std::mem::take(&mut state.incoming);
        if removed.is_empty() {
            return removed;
        }
        state.filter = None;
        state.incoming_hash = 0;
        state.transitive_edges = 0;
        removed.iter().for_each(|&edge| self.requeue_endorsing_parent(edge));
        self.strict_resets.push_back(node);
        self.on_fewer_selected(node);
        removed
    }

    fn disconnect_incoming_constraint(&mut self, module: ModuleId, removal: NodeId, edge: EdgeId) {
        let from = self.edges[edge].from;
        if from != removal {
            self.nodes[from].outgoing.retain(|&known| known != edge);
            self.clear_selector(edge);
        }
        self.register_constraint_provider(module, from);
    }

    pub fn clear_incoming_constraints(&mut self, module: ModuleId, removal: NodeId) {
        if let Some(selected) = self.modules[module].selected {
            (0..self.components[selected].nodes.len()).for_each(|index| {
                let node = self.components[selected].nodes[index];
                self.remove_all_incoming_edges(node)
                    .into_iter()
                    .for_each(|edge| self.disconnect_incoming_constraint(module, removal, edge));
            });
        }
        let unattached = std::mem::take(&mut self.modules[module].unattached);
        unattached.into_iter().for_each(|edge| {
            self.disconnect_incoming_constraint(module, removal, edge);
            self.edges[edge].unattached = false;
        });
    }
}
