use super::{
    entities::{Cause, ComponentId, EdgeId, ModuleId, ModuleKey},
    state::ResolveState,
};

impl ResolveState<'_> {
    pub fn perform_selection(&mut self, edges: &[EdgeId]) {
        edges.iter().for_each(|&edge| {
            let Some(selector) = self.edges[edge].selector else {
                return;
            };
            let module = self.selectors[selector].module;
            if !self.can_affect_selection(selector) || self.modules[module].selectors.list.is_empty() {
                return;
            }
            let current = self.modules[module].selected;
            if self.maybe_update_selection(module).is_ok() && current.is_none() {
                self.register_candidate(module);
            }
        });
    }

    fn replaced_by(&mut self, module: ModuleId) -> Option<ModuleId> {
        let ModuleKey::Module(coordinates) = self.modules[module].key else {
            return None;
        };
        let configurations = self.build.configurations();
        let project = configurations.get(self.root).project();
        let target = self
            .build
            .strategies()
            .replacement(project, coordinates.group, coordinates.name)?;
        Some(self.module(ModuleKey::Module(target.into())))
    }

    fn register_candidate(&mut self, module: ModuleId) {
        let replaced_by = self.replaced_by(module);
        let Some(index) = self.new_conflict_element(module, replaced_by) else {
            return;
        };
        (0..self.conflicts.pending[index].len()).for_each(|participant| {
            let participant = self.conflicts.pending[index][participant];
            self.mark_in_module_conflict(participant);
        });
    }

    fn new_conflict_element(&mut self, element: ModuleId, replaced_by: Option<ModuleId>) -> Option<usize> {
        let conflicts = &mut self.conflicts;
        if !conflicts.seen.contains(&element) {
            conflicts.seen.push(element);
        }
        let replaces = replaced_by.filter(|&by| {
            if !conflicts.replaced.contains(&(by, element)) {
                conflicts.replaced.push((by, element));
            }
            conflicts.seen.contains(&by)
        });
        let mut participants: Vec<ModuleId> = conflicts
            .replaced
            .iter()
            .filter(|&&(by, _)| by == element)
            .map(|&(_, replaced)| replaced)
            .collect::<Vec<_>>();
        if participants.is_empty() && replaces.is_none() {
            return None;
        }
        absorb(&mut participants, [element].into_iter().chain(replaces));
        let mut merged: Option<usize> = None;
        let mut index = 0;
        while index < conflicts.pending.len() {
            if conflicts.pending[index]
                .iter()
                .any(|module| participants.contains(module))
            {
                if let Some(target) = merged {
                    let absorbed = conflicts.pending.remove(index).unwrap_or_default();
                    absorb(&mut conflicts.pending[target], absorbed);
                    continue;
                }
                merged = Some(index);
            }
            index += 1;
        }
        if let Some(target) = merged {
            absorb(&mut conflicts.pending[target], participants);
            return Some(target);
        }
        conflicts.pending.push_back(participants);
        Some(conflicts.pending.len() - 1)
    }

    pub fn has_conflicts(&self) -> bool {
        !self.conflicts.pending.is_empty()
    }

    pub fn resolve_next_conflict(&mut self) {
        let Some(participants) = self.conflicts.pending.pop_front() else {
            return;
        };
        let winner = participants
            .iter()
            .copied()
            .find(|&participant| {
                let configurations = self.build.configurations();
                let project = configurations.get(self.root).project();
                let ModuleKey::Module(coordinates) = self.modules[participant].key else {
                    return true;
                };
                self.build
                    .strategies()
                    .replacement(project, coordinates.group, coordinates.name)
                    .is_none_or(|target| {
                        let target = ModuleKey::Module(target.into());
                        !participants.iter().any(|&known| self.modules[known].key == target)
                    })
            })
            .expect("module replacements never form a cycle");
        let selected = self.modules[winner]
            .selected
            .expect("a module in conflict has a selection");
        self.set_replacement_reasons(&participants, selected);
        self.resolve_module_conflict(winner, selected);
        participants
            .into_iter()
            .filter(|&participant| participant != winner)
            .for_each(|participant| self.resolve_module_conflict(participant, selected));
    }

    fn set_replacement_reasons(&mut self, participants: &[ModuleId], selected: ComponentId) {
        let project = self.build.configurations().get(self.root).project();
        participants.iter().for_each(|&participant| {
            let ModuleKey::Module(coordinates) = self.modules[participant].key else {
                return;
            };
            if let Some(target) = self
                .build
                .strategies()
                .replacement(project, coordinates.group, coordinates.name)
            {
                self.components[selected].causes.push(Cause::Replaced {
                    from: participant,
                    to: target.into(),
                });
            }
        });
    }

    fn mark_in_module_conflict(&mut self, module: ModuleId) {
        self.modules[module].in_conflict = true;
        if let Some(selected) = self.modules[module].selected {
            (0..self.components[selected].nodes.len()).for_each(|index| {
                self.on_fewer_selected(self.components[selected].nodes[index]);
            });
        }
        self.unreplace(module);
    }

    fn resolve_module_conflict(&mut self, module: ModuleId, selected: ComponentId) {
        self.modules[module].in_conflict = false;
        if self.components[selected].module == module {
            (0..self.components[selected].nodes.len()).for_each(|index| {
                self.on_more_selected(self.components[selected].nodes[index]);
            });
            self.attach_unattached_edges(module);
        } else {
            self.change_selection(module, selected);
        }
    }
}

fn absorb(target: &mut Vec<ModuleId>, modules: impl IntoIterator<Item = ModuleId>) {
    modules.into_iter().for_each(|module| {
        if !target.contains(&module) {
            target.push(module);
        }
    });
}
