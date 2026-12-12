use super::{
    entities::{ComponentId, ComponentKey, EdgeId, ModuleId, NodeId, ROOT, Resolved, Variant},
    error::Failure,
    exclude::ExcludeSpec,
    state::ResolveState,
};

impl<'a> ResolveState<'a> {
    pub fn target_component(&self, edge: EdgeId) -> Option<ComponentId> {
        let selector = &self.selectors[self.edges[edge].selector?];
        if selector.requires_selection
            || matches!(selector.result, Some(Err(_)))
            || self.modules[selector.module].in_conflict
        {
            return None;
        }
        self.modules[selector.module].selected
    }

    pub fn attach_to_target_nodes(&mut self, edge: EdgeId) {
        let (Some(target), Some(selector)) = (self.target_component(edge), self.edges[edge].selector) else {
            return;
        };
        self.calculate_target_nodes(edge, target);
        if self.edges[edge].targets.is_empty() {
            return;
        }
        (0..self.edges[edge].targets.len()).for_each(|index| {
            let node = self.edges[edge].targets[index];
            self.add_incoming_edge(node, edge);
        });
        self.remove_unattached_edge(self.selectors[selector].module, edge);
    }

    pub fn detach_from_target_nodes(&mut self, edge: EdgeId) {
        let mut targets = std::mem::take(&mut self.edges[edge].targets);
        targets.iter().for_each(|&node| self.remove_incoming_edge(node, edge));
        targets.clear();
        self.edges[edge].targets = targets;
        self.edges[edge].failure = None;
    }

    pub fn retarget(&mut self, edge: EdgeId) {
        self.detach_from_target_nodes(edge);
        let Some(selector) = self.edges[edge].selector else {
            return;
        };
        self.attach_to_target_nodes(edge);
        if self.edges[edge].targets.is_empty() {
            self.add_unattached_edge(self.selectors[selector].module, edge);
        }
    }

    fn calculate_target_nodes(&mut self, edge: EdgeId, target: ComponentId) {
        self.edges[edge].targets.clear();
        self.edges[edge].failure = None;
        let resolved = self.resolve_component(target);
        if self.edges[edge].dependency.constraint {
            match resolved {
                Resolved::Pending => {}
                Resolved::Failed(_) => {
                    let module = self.components[target].module;
                    self.modules[module].platform.orphans.push(edge);
                }
                Resolved::Project | Resolved::Module(_) | Resolved::Virtual => {
                    self.calculate_constraint_targets(edge, target);
                }
            }
            return;
        }
        let variant = match resolved {
            Resolved::Pending => return,
            Resolved::Failed(_) => {
                let module = self.components[target].module;
                self.modules[module].platform.orphans.push(edge);
                return;
            }
            Resolved::Module(metadata) if metadata.variants.iter().any(|variant| variant.ivy.is_some()) => {
                match self.select_ivy(edge, target, metadata) {
                    Ok(indices) => indices.into_iter().for_each(|index| {
                        let node = self.node(target, Variant::Module(index));
                        let node = self.capability_target(node);
                        if !self.edges[edge].targets.contains(&node) {
                            self.edges[edge].targets.push(node);
                        }
                    }),
                    Err(reason) => self.fail_edge(edge, reason),
                }
                return;
            }
            Resolved::Module(metadata) if !metadata.variants.is_empty() => {
                match self.select_variant(edge, target, metadata.variants) {
                    Ok(index) => Variant::Module(index),
                    Err(reason) => {
                        self.fail_edge(edge, reason);
                        return;
                    }
                }
            }
            Resolved::Module(_) => Variant::Runtime,
            Resolved::Virtual => Variant::Platform,
            Resolved::Project => match (self.edges[edge].dependency.configuration, self.components[target].key) {
                (Some(configuration), _) => Variant::Configuration(configuration),
                (None, ComponentKey::Project { project, .. }) => {
                    let (ids, variants) = self.variants[usize::from(project)];
                    let selected = match variants {
                        [legacy] if legacy.attributes.is_empty() => Ok(0),
                        _ => self.select_variant(edge, target, variants),
                    };
                    match selected {
                        Ok(index) => Variant::Configuration(ids[index]),
                        Err(reason) => {
                            self.fail_edge(edge, reason);
                            return;
                        }
                    }
                }
                (None, ComponentKey::Module { .. }) => return,
            },
        };
        let node = self.node(target, variant);
        if node == ROOT {
            if self.aborted.is_none() {
                let root = self
                    .build
                    .configurations()
                    .get(self.root)
                    .display(self.build.projects());
                self.aborted = Some(self.fail(Failure::RootVariant(root.to_string())));
            }
            return;
        }
        let node = self.capability_target(node);
        self.edges[edge].targets.push(node);
    }

    fn calculate_constraint_targets(&mut self, edge: EdgeId, target: ComponentId) {
        let module = self.components[target].module;
        let mut cursor = 0;
        (0..self.modules[module].unattached.len()).for_each(|_| {
            let Some(&unattached) = self.modules[module].unattached.get(cursor) else {
                return;
            };
            if !self.edges[unattached].dependency.constraint {
                self.attach_to_target_nodes(unattached);
            }
            cursor += usize::from(self.modules[module].unattached.get(cursor) == Some(&unattached));
        });
        (0..self.components[target].nodes.len()).for_each(|index| {
            let node = self.components[target].nodes[index];
            let node = self.capability_target(node);
            if node != ROOT && self.is_selected(node) && !self.edges[edge].targets.contains(&node) {
                self.edges[edge].targets.push(node);
            }
        });
        if !self.edges[edge].targets.is_empty() {
            return;
        }
        let failure = self.modules[module]
            .unattached
            .iter()
            .filter(|&&unattached| !self.edges[unattached].dependency.constraint)
            .find_map(|&unattached| {
                self.edges[unattached].failure.or_else(|| {
                    let selector = self.edges[unattached].selector?;
                    self.selectors[selector].result.and_then(Result::err)
                })
            });
        self.edges[edge].failure = failure;
    }

    pub fn resolve_component(&mut self, component: ComponentId) -> Resolved<'a> {
        if let Resolved::Pending = self.components[component].resolved {
            let resolved = match self.components[component].key {
                ComponentKey::Project { .. } => Resolved::Project,
                ComponentKey::Module { .. } if self.is_virtual_platform(self.components[component].module) => {
                    Resolved::Virtual
                }
                ComponentKey::Module { module, version } => self
                    .component_metadata(module, version)
                    .map_or_else(|failure| Resolved::Failed(self.fail(failure)), Resolved::Module),
            };
            self.components[component].resolved = resolved;
        }
        self.components[component].resolved
    }

    pub fn failure(&self, edge: EdgeId) -> Option<usize> {
        let state = &self.edges[edge];
        if let Some(failure) = state.failure {
            return Some(failure);
        }
        let selector = &self.selectors[state.selector?];
        if let Some(Err(failure)) = selector.result {
            return Some(failure);
        }
        let module = &self.modules[selector.module];
        let Some(selected) = module.selected else {
            return module
                .selectors
                .list
                .iter()
                .find_map(|&known| self.selectors[known].result.and_then(Result::err));
        };
        match self.components[selected].resolved {
            Resolved::Failed(failure) => Some(failure),
            Resolved::Pending | Resolved::Project | Resolved::Module(_) | Resolved::Virtual => None,
        }
    }

    pub fn exclusions(&mut self, edge: EdgeId) -> ExcludeSpec<'a> {
        let state = &self.edges[edge];
        if let Some(exclusions) = state.exclusions {
            return exclusions;
        }
        let transitive = state.transitive_exclusions.unwrap_or(ExcludeSpec::NOTHING);
        let exclusions = match state.dependency.excludes {
            [] => transitive,
            excludes => {
                let own = self.exclusions.exclude_any(excludes);
                self.exclusions.any_of(own, transitive)
            }
        };
        self.edges[edge].exclusions = Some(exclusions);
        exclusions
    }

    pub fn update_transitive_excludes(&mut self, edge: EdgeId, filter: ExcludeSpec<'a>) {
        self.edges[edge].transitive_exclusions = Some(filter);
        self.edges[edge].exclusions = None;
    }

    pub fn update_transitive_excludes_and_requeue(&mut self, edge: EdgeId, filter: ExcludeSpec<'a>) {
        self.update_transitive_excludes(edge, filter);
        (0..self.edges[edge].targets.len()).for_each(|index| {
            let node = self.edges[edge].targets[index];
            self.nodes[node].filter = None;
            self.on_more_selected(node);
        });
    }

    pub fn first_target(&self, edge: EdgeId) -> Option<NodeId> {
        self.edges[edge].targets.first().copied()
    }

    pub fn add_unattached_edge(&mut self, module: ModuleId, edge: EdgeId) {
        if !self.edges[edge].unattached {
            self.modules[module].unattached.push_back(edge);
            self.edges[edge].unattached = true;
        }
    }

    pub fn remove_unattached_edge(&mut self, module: ModuleId, edge: EdgeId) {
        let unattached = &mut self.modules[module].unattached;
        if let Some(index) = unattached.iter().position(|&known| known == edge) {
            unattached.remove(index);
            self.edges[edge].unattached = false;
        }
    }

    pub fn add_incoming_edge(&mut self, node: NodeId, edge: EdgeId) {
        let state = &mut self.nodes[node];
        if state.incoming.contains(&edge) {
            return;
        }
        state.filter = None;
        state.incoming.push(edge);
        state.incoming_hash = state.incoming_hash.wrapping_add(edge.into());
        state.transitive_edges += usize::from(self.edges[edge].transitive);
        self.requeue_endorsing_parent(edge);
        self.on_more_selected(node);
    }

    pub fn remove_incoming_edge(&mut self, node: NodeId, edge: EdgeId) {
        let state = &mut self.nodes[node];
        let Some(index) = state.incoming.iter().position(|&known| known == edge) else {
            return;
        };
        state.incoming.remove(index);
        state.filter = None;
        state.incoming_hash = state.incoming_hash.wrapping_sub(edge.into());
        state.transitive_edges -= usize::from(self.edges[edge].transitive);
        self.requeue_endorsing_parent(edge);
        self.strict_resets.push_back(node);
        self.on_fewer_selected(node);
    }

    pub fn requeue_endorsing_parent(&mut self, edge: EdgeId) {
        if self.edges[edge].dependency.options.endorse {
            self.on_more_selected(self.edges[edge].from);
        }
    }
}
