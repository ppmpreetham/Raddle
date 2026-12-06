use raddle_model::FailOn;

use super::{
    entities::{ComponentId, EdgeId, ModuleId, Resolved, SelectorId},
    state::ResolveState,
    version::Constraint,
};

impl ResolveState<'_> {
    pub fn validate(&mut self) {
        let strategy = self.build.strategies().strategy(self.root);
        (0..self.modules.len()).map(ModuleId::from).for_each(|module| {
            let Some(selected) = self.modules[module].selected else {
                return;
            };
            if self.components[selected].rejected {
                self.each_incoming(selected, |state, edge| {
                    let reason = state.rejection(module);
                    state.fail_edge(edge, reason);
                });
                (0..self.modules[module].unattached.len()).for_each(|index| {
                    let edge = self.modules[module].unattached[index];
                    let reason = self.rejection(module);
                    self.fail_edge(edge, reason);
                });
                return;
            }
            let replaced = (0..self.components[selected].nodes.len()).all(|index| {
                let node = self.components[selected].nodes[index];
                self.capability_target(node) != node
            });
            if replaced {
                return;
            }
            (0..self.components[selected].nodes.len()).for_each(|index| {
                let node = self.components[selected].nodes[index];
                if self.nodes[node].capability_reject.is_some() {
                    (0..self.nodes[node].incoming.len()).for_each(|edge| {
                        let edge = self.nodes[node].incoming[edge];
                        let reason = self.capability_rejection(node);
                        self.fail_edge(edge, reason);
                    });
                }
            });
            if strategy.fails_on(FailOn::DynamicVersions) {
                self.validate_dynamic_selectors(module, selected);
            }
            if strategy.fails_on(FailOn::ChangingVersions) {
                self.validate_changing_versions(selected);
            }
            if strategy.fails_on(FailOn::VersionConflict) {
                self.validate_version_conflicts(module, selected);
            }
        });
    }

    fn each_incoming(&mut self, selected: ComponentId, mut visit: impl FnMut(&mut Self, EdgeId)) {
        (0..self.components[selected].nodes.len()).for_each(|index| {
            let node = self.components[selected].nodes[index];
            (0..self.nodes[node].incoming.len()).for_each(|edge| visit(self, self.nodes[node].incoming[edge]));
        });
    }

    fn validate_dynamic_selectors(&mut self, module: ModuleId, selected: ComponentId) {
        let selectors = &self.modules[module].selectors.list;
        let constraint = |selector: SelectorId| self.selectors[selector].constraint;
        let dynamic = |selector: SelectorId| constraint(selector).is_some_and(Constraint::is_dynamic);
        if selectors.is_empty() || !selectors.iter().any(|&selector| dynamic(selector)) {
            return;
        }
        let version = self.components[selected].key.version();
        let all_dynamic = selectors.iter().all(|&selector| dynamic(selector));
        let accepted = !all_dynamic
            && selectors
                .iter()
                .try_fold(false, |accepted, &selector| match constraint(selector) {
                    Some(constraint) if constraint.is_dynamic() && !constraint.can_be_stable() => Err(()),
                    Some(constraint) if !constraint.is_dynamic() => Ok(accepted || constraint.accepts(version)),
                    Some(_) | None => Ok(accepted),
                })
                .unwrap_or(false);
        if !accepted {
            self.each_incoming(selected, |state, edge| {
                let reason = format!(
                    "Could not resolve {}: Resolution strategy disallows usage of dynamic versions",
                    state.attempted_display(edge)
                );
                state.fail_edge(edge, reason);
            });
        }
    }

    fn validate_changing_versions(&mut self, selected: ComponentId) {
        let changing = matches!(self.components[selected].resolved, Resolved::Module(metadata) if metadata.changing);
        self.each_incoming(selected, |state, edge| {
            if changing || state.edges[edge].dependency.options.changing {
                let reason = format!(
                    "Could not resolve {}: Resolution strategy disallows usage of changing versions",
                    state.attempted_display(edge)
                );
                state.fail_edge(edge, reason);
            }
        });
    }

    fn validate_version_conflicts(&mut self, module: ModuleId, selected: ComponentId) {
        if self.components[selected].conflict.is_empty() {
            return;
        }
        self.each_incoming(selected, |state, edge| {
            let reason = state.version_conflict(module, selected).to_string();
            state.fail_edge(edge, reason);
        });
    }
}
