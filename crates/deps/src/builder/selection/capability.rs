use super::{
    descriptor::Capability,
    entities::{ComponentId, ComponentKey, NodeId, Resolved, Variant},
    state::ResolveState,
};

impl<'a> ResolveState<'a> {
    pub fn declared_capabilities(&self, node: NodeId) -> &'a [Capability<'a>] {
        match (
            self.nodes[node].variant,
            self.components[self.nodes[node].component].resolved,
        ) {
            (Variant::Module(index), Resolved::Module(metadata)) => metadata.variants[index].capabilities,
            (_, Resolved::Module(metadata)) => metadata.capabilities,
            _ => &[],
        }
    }

    pub fn implicit_capability(&self, component: ComponentId) -> Option<Capability<'a>> {
        match self.components[component].key {
            ComponentKey::Module { module, version } => Some(Capability {
                group: module.group,
                name: module.name,
                version: Some(version),
                appendix: "",
            }),
            ComponentKey::Project(_) => None,
        }
    }

    pub fn find_capability(&self, node: NodeId, (group, name, appendix): (&str, &str, &str)) -> Option<Capability<'a>> {
        match self.declared_capabilities(node) {
            [] => self
                .implicit_capability(self.nodes[node].component)
                .filter(|implicit| implicit.is(group, name, appendix)),
            declared => declared
                .iter()
                .copied()
                .find(|capability| capability.is(group, name, appendix)),
        }
    }

    pub fn capability_target(&mut self, node: NodeId) -> NodeId {
        let mut node = node;
        while let Some(winner) = self.nodes[node].capability_replacement {
            let component = self.nodes[winner].component;
            if self.modules[self.components[component].module].selected != Some(component) {
                self.nodes[node].capability_replacement = None;
                break;
            }
            node = winner;
        }
        node
    }
}
