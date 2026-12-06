use super::{
    config::MAX_SELECTION_CHANGE,
    entities::{ComponentId, EdgeId, ModuleId, NodeId, Replacement},
    state::ResolveState,
    version::compare,
};

impl ResolveState<'_> {
    pub fn change_selection(&mut self, module: ModuleId, selected: ComponentId) {
        let previous = self.modules[module].selected.replace(selected);
        let owner = self.components[selected].module;
        if owner == module {
            self.unreplace(module);
        } else {
            self.modules[module].replacement = Replacement::Replaced;
            let target = self.pending_module(owner);
            self.modules[target].hard_edges += self.modules[module].hard_edges;
        }
        self.evict_other_components(module, selected);
        if let Some(previous) = previous.filter(|&previous| previous != selected) {
            (0..self.components[previous].nodes.len()).for_each(|index| {
                let node = self.components[previous].nodes[index];
                let node = self.capability_target(node);
                self.restart_incoming_edges(node);
            });
        }
        (0..self.modules[module].selectors.list.len()).for_each(|index| {
            let selector = self.modules[module].selectors.list[index];
            self.override_selection(selector, selected);
        });
        self.attach_unattached_edges(module);
    }

    pub fn attach_unattached_edges(&mut self, module: ModuleId) {
        (0..self.modules[module].unattached.len()).for_each(|_| {
            if let Some(edge) = self.modules[module].unattached.pop_front() {
                self.edges[edge].unattached = false;
                self.retarget(edge);
            }
        });
    }

    pub fn disconnect_incoming_edge(&mut self, module: ModuleId, removal: NodeId, edge: EdgeId) {
        self.remove_unattached_edge(module, edge);
        let needs_selection = self.clear_selector(edge);
        let pending = !self.edges[edge].dependency.constraint && {
            self.modules[module].hard_edges -= 1;
            self.is_pending(module)
        };
        if pending {
            self.clear_incoming_constraints(module, removal);
        }
        let state = &self.modules[module];
        if needs_selection && !pending && !state.selectors.list.is_empty() && state.selected.is_some() {
            self.maybe_update_selection(module).ok();
        }
    }

    pub fn maybe_update_selection(&mut self, module: ModuleId) -> Result<(), usize> {
        let state = &mut self.modules[module];
        if state.replacement == Replacement::Replaced {
            return Ok(());
        }
        if !state.root && state.selectors.defer {
            state.selectors.defer = false;
            return Ok(());
        }
        let selected = self.select_best(module)?;
        match self.modules[module].selected {
            None => self.select(module, selected),
            Some(current) if current != selected => {
                self.modules[module].changes += 1;
                if self.modules[module].changes > MAX_SELECTION_CHANGE && self.keeps_selection(current, selected) {
                    return Ok(());
                }
                self.change_selection(module, selected);
            }
            Some(_) => {}
        }
        Ok(())
    }

    fn keeps_selection(&self, current: ComponentId, selected: ComponentId) -> bool {
        compare(
            self.components[selected].key.version(),
            self.components[current].key.version(),
        )
        .is_le()
    }

    pub fn restart_incoming_edges(&mut self, node: NodeId) {
        let mut cursor = 0;
        (0..self.nodes[node].incoming.len()).for_each(|_| {
            let Some(&edge) = self.nodes[node].incoming.get(cursor) else {
                return;
            };
            self.retarget(edge);
            cursor += usize::from(self.nodes[node].incoming.get(cursor) == Some(&edge));
        });
    }
}
