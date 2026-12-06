use raddle_model::FailOn;

use super::{
    descriptor::Target,
    entities::{ComponentId, EdgeId, ModuleId, Resolved, SelectorId},
    state::ResolveState,
    version::Constraint,
};

impl ResolveState<'_> {
    pub fn validate(&mut self) {
        let strategy = self.build.strategies().strategy(self.root);
        (0..self.modules.len()).map(ModuleId::from).for_each(|module| {
            let Some(selected) = self.modules[module].selected else {
                if self.is_virtual_platform(module) {
                    self.validate_platform_forces(module);
                }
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
            if self.is_virtual_platform(module) {
                self.validate_platform_forces(module);
            }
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

    fn validate_platform_forces(&mut self, platform: ModuleId) {
        let mut current = self.forced_platform_selection(platform);
        let mut forced = Vec::new();
        let mut multiple = false;
        for index in 0..self.modules[platform].platform.participants.len() {
            let participant = self.modules[platform].platform.participants[index];
            let Some(selected) = self.modules[participant].selected else {
                continue;
            };
            let incoming = self.components[selected]
                .nodes
                .iter()
                .flat_map(|&node| &self.nodes[node].incoming)
                .copied()
                .collect::<Vec<_>>();
            for edge in incoming {
                let Some(selector) = self.edges[edge].selector else {
                    continue;
                };
                if !self.is_forced_selector(selector) || self.is_soft_forced_selector(selector) {
                    continue;
                }
                let Target::Module { version, .. } = self.selectors[selector].target else {
                    continue;
                };
                if self.components[self.nodes[self.edges[edge].from].component].module == platform {
                    continue;
                }
                forced.push(edge);
                let version = version.required();
                match current {
                    None => current = Some(version),
                    Some(known) => multiple |= known != version,
                }
            }
        }
        if multiple {
            forced.into_iter().for_each(|edge| {
                let reason = format!(
                    "Multiple forces on different versions for virtual platform {}",
                    self.module_display(platform)
                );
                self.fail_edge(edge, reason);
            });
        }
    }

    fn forced_platform_selection(&self, platform: ModuleId) -> Option<&str> {
        let selected = self.modules[platform].selected?;
        self.components[selected]
            .nodes
            .iter()
            .filter(|&&node| self.is_selected(node))
            .flat_map(|&node| &self.nodes[node].incoming)
            .any(|&edge| {
                let pin = self.edges[edge].dependency.options.pin;
                !pin.is_aligned() && pin.is_forced()
            })
            .then(|| self.components[selected].key.version())
    }
}
