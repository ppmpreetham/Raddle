mod platform;
mod strict;

use super::{
    config, declared, descriptor, entities,
    entities::{EdgeId, EdgeState, ModuleId, ModuleKey, NodeId, ROOT, Rule, StrictVersions, Variant, Visited},
    exclude,
    exclude::ExcludeSpec,
    state,
    state::ResolveState,
    version,
};

impl<'a> ResolveState<'a> {
    pub fn module_resolution_filter(&mut self, node: NodeId) -> ExcludeSpec<'a> {
        let state = &self.nodes[node];
        let incoming = (state.incoming.len(), state.incoming_hash);
        if incoming.0 == 0 {
            return self.own_exclusions(node).unwrap_or(ExcludeSpec::NOTHING);
        }
        if let Some(cached) = state.filter.filter(|_| state.previous_incoming == incoming) {
            return cached;
        }
        let edge_exclusions = (0..incoming.0).fold(None, |intersection, index| {
            let edge = self.nodes[node].incoming[index];
            if !self.edges[edge].transitive || intersection == Some(ExcludeSpec::NOTHING) {
                return intersection;
            }
            let exclusions = self.exclusions(edge);
            Some(intersection.map_or(exclusions, |known| self.exclusions.all_of(known, exclusions)))
        });
        let edges = edge_exclusions.unwrap_or(ExcludeSpec::NOTHING);
        let result = self
            .own_exclusions(node)
            .map_or(edges, |own| self.exclusions.any_of(edges, own));
        let state = &mut self.nodes[node];
        state.previous_incoming = incoming;
        state.filter = Some(result);
        result
    }

    fn own_exclusions(&mut self, node: NodeId) -> Option<ExcludeSpec<'a>> {
        let excludes = self.node_excludes(node);
        (!excludes.is_empty()).then(|| self.exclusions.exclude_any(excludes))
    }

    pub fn visit_outgoing_dependencies(&mut self, node: NodeId, discovered: &mut Vec<EdgeId>) {
        let filter = self.module_resolution_filter(node);
        let state = &self.nodes[node];
        if state.refresh
            || state.own_strict.is_none()
            || state.filtered.as_ref().is_none_or(|(cached, _)| *cached != filter)
        {
            self.update_filtered_edges(node, filter);
            self.update_own_strict(node);
        }
        let Some(ancestors) = self.update_ancestors_strict(node) else {
            if !self.nodes[node].upcoming.is_empty() {
                self.release_deferred_selections(node);
            }
            return;
        };
        self.visit_dependencies_of(node, filter, ancestors, discovered);
        self.nodes[node].previous_filter = Some(filter);
        self.nodes[node].previous_ancestors = Some(ancestors);
    }

    fn visit_dependencies_of(
        &mut self,
        node: NodeId,
        filter: ExcludeSpec<'a>,
        ancestors: StrictVersions<'a>,
        discovered: &mut Vec<EdgeId>,
    ) {
        let owner_edges_only = self.nodes[node].transitive_edges == 0 && node != ROOT;
        let owner_edges = owner_edges_only && self.has_only_owner_edges(node, self.node_strong_opinion(node));
        let state = &self.nodes[node];
        let same_edges = match (owner_edges_only, &state.visited, &state.filtered) {
            (true, visited, _) => matches!(visited, Visited::No) && owner_edges,
            (false, _, _) if state.refresh => false,
            (false, Visited::Current, _) => true,
            (false, Visited::Previous(previous), Some((_, filtered))) => previous == filtered,
            (false, Visited::No | Visited::Previous(_), _) => false,
        };
        if !same_edges {
            self.remove_outgoing_edges(node);
            if !owner_edges_only {
                self.visit_dependencies(node, filter, ancestors, discovered);
            }
            self.visit_owners(node, (filter, ancestors), discovered);
            return;
        }
        if self.nodes[node].previous_filter != Some(filter) {
            (0..self.nodes[node].outgoing.len()).for_each(|index| {
                let edge = self.nodes[node].outgoing[index];
                self.update_transitive_excludes_and_requeue(edge, filter);
            });
        }
        if self.nodes[node].previous_ancestors != Some(ancestors) {
            (0..self.nodes[node].outgoing.len()).for_each(|index| {
                let edge = self.nodes[node].outgoing[index];
                if self.compute_selector(edge, ancestors, false) {
                    discovered.push(edge);
                }
                (0..self.edges[edge].targets.len())
                    .for_each(|target| self.on_more_selected(self.edges[edge].targets[target]));
            });
        }
        self.visit_new_and_invalidated_dependencies(node, filter, ancestors, discovered);
    }

    fn visit_new_and_invalidated_dependencies(
        &mut self,
        node: NodeId,
        filter: ExcludeSpec<'a>,
        ancestors: StrictVersions<'a>,
        discovered: &mut Vec<EdgeId>,
    ) {
        if !self.nodes[node].upcoming.is_empty() && !self.nodes[node].activated.is_empty() {
            let upcoming = std::mem::take(&mut self.nodes[node].upcoming);
            upcoming.into_iter().for_each(|module| {
                if !self.nodes[node].activated.iter().any(|&(known, _)| known == module) {
                    return;
                }
                if self.is_pending(module) {
                    self.register_constraint_provider(self.pending_module(module), node);
                    return;
                }
                (0..self.nodes[node].activated.len()).for_each(|index| {
                    let (known, edge) = self.nodes[node].activated[index];
                    if known == module {
                        self.link_outgoing_edge(node, edge, module, (filter, ancestors, false), discovered);
                    }
                });
            });
        }
        discovered.append(&mut self.nodes[node].recompute);
    }

    fn visit_dependencies(
        &mut self,
        node: NodeId,
        filter: ExcludeSpec<'a>,
        ancestors: StrictVersions<'a>,
        discovered: &mut Vec<EdgeId>,
    ) {
        self.nodes[node].activated.clear();
        self.nodes[node].upcoming.clear();
        let filtered = self.nodes[node].filtered.take();
        filtered.iter().flat_map(|(_, edges)| edges).for_each(|&edge| {
            self.register_outgoing_edge(node, edge, (filter, ancestors), discovered);
        });
        self.nodes[node].filtered = filtered;
        self.nodes[node].visited = Visited::Current;
    }

    pub fn register_outgoing_edge(
        &mut self,
        node: NodeId,
        edge: EdgeId,
        (filter, ancestors): (ExcludeSpec<'a>, StrictVersions<'a>),
        discovered: &mut Vec<EdgeId>,
    ) {
        let constraint = self.edges[edge].dependency.constraint;
        let module = self.module(self.edges[edge].dependency.target.module());
        let defer = if constraint {
            self.nodes[node].activated.push((module, edge));
            false
        } else {
            self.add_incoming_hard_edge(module)
        };
        if constraint && self.is_pending(module) {
            self.register_constraint_provider(module, node);
        } else {
            self.link_outgoing_edge(node, edge, module, (filter, ancestors, defer), discovered);
        }
    }

    fn link_outgoing_edge(
        &mut self,
        node: NodeId,
        edge: EdgeId,
        module: ModuleId,
        (filter, ancestors, defer): (ExcludeSpec<'a>, StrictVersions<'a>, bool),
        discovered: &mut Vec<EdgeId>,
    ) {
        if !self.edges[edge].dependency.constraint {
            self.update_transitive_excludes(edge, filter);
        }
        self.compute_selector(edge, ancestors, defer);
        self.add_unattached_edge(module, edge);
        discovered.push(edge);
        self.nodes[node].outgoing.push(edge);
    }

    fn edges_of(&mut self, node: NodeId) -> (usize, usize) {
        let dynamic = self.nodes[node].variant == Variant::Platform;
        if let Some(edges) = self.nodes[node].edges.filter(|_| !dynamic) {
            return edges;
        }
        let transitive = self.nodes[node].transitive;
        let dependencies = if dynamic {
            self.platform_dependencies(node)
        } else {
            self.dependencies(node)
        };
        let start = self.edges.len();
        dependencies.iter().for_each(|requested| {
            let (dependency, forced, rule) = match self.substitute(requested) {
                (_, forced, _) if dynamic => (requested, forced, Rule::Unruled),
                substituted => substituted,
            };
            let attributes = self.merged_attributes(dependency);
            self.edges.push(EdgeState {
                from: node,
                requested: requested.target,
                forced: forced || dependency.options.pin.is_forced(),
                rule,
                dependency,
                attributes,
                transitive: transitive && dependency.transitive,
                selector: None,
                targets: Vec::new(),
                unattached: false,
                transitive_exclusions: None,
                exclusions: None,
                failure: None,
            });
        });
        let edges = (start, self.edges.len());
        self.nodes[node].edges = Some(edges);
        edges
    }

    fn update_filtered_edges(&mut self, node: NodeId, filter: ExcludeSpec<'a>) {
        let (start, end) = self.edges_of(node);
        let filtered = (start..end)
            .map(EdgeId::from)
            .filter(|&edge| !self.is_excluded(filter, edge))
            .collect();
        let state = &mut self.nodes[node];
        let previous = state.filtered.replace((filter, filtered));
        if let (Visited::Current, Some((_, previous))) = (&state.visited, previous) {
            state.visited = Visited::Previous(previous);
        }
    }

    fn is_excluded(&self, filter: ExcludeSpec<'a>, edge: EdgeId) -> bool {
        match self.module_key(self.edges[edge].dependency.target.module()) {
            ModuleKey::Module(module) => filter.excludes(module),
            ModuleKey::Project(_) => false,
        }
    }

    pub fn remove_outgoing_edges(&mut self, node: NodeId) {
        if self.nodes[node].previous_filter.is_none() {
            return;
        }
        let mut outgoing = std::mem::take(&mut self.nodes[node].outgoing);
        outgoing.iter().for_each(|&edge| {
            self.detach_from_target_nodes(edge);
            if let Some(selector) = self.edges[edge].selector {
                self.disconnect_incoming_edge(self.selectors[selector].module, node, edge);
            }
        });
        outgoing.clear();
        self.nodes[node].outgoing = outgoing;
        self.cleanup_constraints(node);
        let state = &mut self.nodes[node];
        state.previous_filter = None;
        state.previous_ancestors = None;
        state.visited = Visited::No;
        state.recompute.clear();
        state.refresh = false;
    }

    fn cleanup_constraints(&mut self, node: NodeId) {
        if !self.nodes[node].upcoming.is_empty() {
            self.release_deferred_selections(node);
            self.nodes[node].upcoming.clear();
        }
        let state = &self.nodes[node];
        let previous = match (&state.visited, &state.filtered) {
            (Visited::Previous(previous), _) => previous.as_slice(),
            (Visited::Current, Some((_, filtered))) => filtered.as_slice(),
            (Visited::Current | Visited::No, _) => &[],
        };
        for &edge in previous.iter().filter(|&&edge| self.edges[edge].dependency.constraint) {
            let key = self.edges[edge].dependency.target.module();
            let Some(module) = self.modules.iter().position(|module| module.key == key) else {
                continue;
            };
            let module = &mut self.modules[ModuleId::from(module)];
            if module.hard_edges == 0 {
                module.providers.retain(|&known| known != node);
            }
        }
    }
}
