use super::{entities::NodeId, exclude::ExcludeSpec, state::ResolveState};

impl<'a> ResolveState<'a> {
    pub fn module_resolution_filter(&mut self, node: NodeId) -> ExcludeSpec<'a> {
        let state = &self.nodes[node];
        let incoming = (state.incoming.len(), state.incoming_hash);
        if incoming.0 == 0 {
            return ExcludeSpec::NOTHING;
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
        let result = edge_exclusions.unwrap_or(ExcludeSpec::NOTHING);
        let state = &mut self.nodes[node];
        state.previous_incoming = incoming;
        state.filter = Some(result);
        result
    }
}
