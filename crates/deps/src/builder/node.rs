use super::{
    descriptor::Target,
    entities::{EdgeId, EdgeState, NodeId, ROOT, Visited},
    exclude::ExcludeSpec,
    state::ResolveState,
};

impl<'a> ResolveState<'a> {
    pub fn is_selected(&self, node: NodeId) -> bool {
        node == ROOT || !self.nodes[node].incoming.is_empty()
    }

    pub fn visit_outgoing_dependencies(&mut self, node: NodeId, discovered: &mut Vec<EdgeId>) {
        let filter = self.module_resolution_filter(node);
        if self.nodes[node]
            .filtered
            .as_ref()
            .is_none_or(|(cached, _)| *cached != filter)
        {
            self.update_filtered_edges(node, filter);
        }
        let state = &self.nodes[node];
        let owner_edges_only = state.transitive_edges == 0 && node != ROOT;
        let same_edges = match (owner_edges_only, &state.visited, &state.filtered) {
            (true, visited, _) => matches!(visited, Visited::No) && state.outgoing.is_empty(),
            (false, Visited::Current, _) => true,
            (false, Visited::Previous(previous), Some((_, filtered))) => previous == filtered,
            (false, Visited::No | Visited::Previous(_), _) => false,
        };
        if same_edges {
            if self.nodes[node].previous_filter != Some(filter) {
                (0..self.nodes[node].outgoing.len()).for_each(|index| {
                    let edge = self.nodes[node].outgoing[index];
                    self.update_transitive_excludes_and_requeue(edge, filter);
                });
            }
        } else {
            self.remove_outgoing_edges(node);
            if !owner_edges_only {
                self.visit_dependencies(node, filter, discovered);
            }
        }
        self.nodes[node].previous_filter = Some(filter);
    }

    fn visit_dependencies(&mut self, node: NodeId, filter: ExcludeSpec<'a>, discovered: &mut Vec<EdgeId>) {
        let filtered = self.nodes[node].filtered.take();
        filtered.iter().flat_map(|(_, edges)| edges).for_each(|&edge| {
            let module = self.module(self.edges[edge].dependency.target.module());
            self.update_transitive_excludes(edge, filter);
            self.compute_selector(edge);
            self.add_unattached_edge(module, edge);
            discovered.push(edge);
            self.nodes[node].outgoing.push(edge);
        });
        self.nodes[node].filtered = filtered;
        self.nodes[node].visited = Visited::Current;
    }

    fn edges_of(&mut self, node: NodeId) -> (usize, usize) {
        if let Some(edges) = self.nodes[node].edges {
            return edges;
        }
        let transitive = self.nodes[node].transitive;
        let start = self.edges.len();
        self.dependencies(node).iter().for_each(|dependency| {
            self.edges.push(EdgeState {
                dependency,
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
        match self.edges[edge].dependency.target {
            Target::Module { module, .. } => filter.excludes(module),
            Target::Project(_) => false,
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
                self.disconnect_incoming_edge(self.selectors[selector].module, edge);
            }
        });
        outgoing.clear();
        let state = &mut self.nodes[node];
        state.outgoing = outgoing;
        state.previous_filter = None;
        state.visited = Visited::No;
    }
}
