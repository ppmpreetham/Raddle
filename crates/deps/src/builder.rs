mod edge;
mod entities;
mod filter;
mod module;
mod node;
mod result;
mod select;
mod selector;
mod state;

use std::marker::PhantomData;

use bumpalo::Bump;
use raddle_model::{Build, ConfigurationId};

use super::{config, descriptor, error, exclude, metadata, repository, version};

pub use entities::{EdgeId, NodeId, ROOT};
pub use result::{Resolution, Visit};
use state::ResolveState;

pub struct Traversing;

pub struct Traversed;

pub struct DependencyGraphBuilder<'a, Phase> {
    state: ResolveState<'a>,
    phase: PhantomData<Phase>,
}

impl<'a> DependencyGraphBuilder<'a, Traversing> {
    pub fn new(build: &'a Build, arena: &'a Bump, root: ConfigurationId) -> Self {
        Self {
            state: ResolveState::new(build, arena, root),
            phase: PhantomData,
        }
    }

    pub fn traverse(mut self) -> DependencyGraphBuilder<'a, Traversed> {
        let state = &mut self.state;
        state.on_more_selected(ROOT);
        let mut edges = Vec::new();
        while let Some(node) = state.pop() {
            if !state.is_selected(node) {
                state.remove_outgoing_edges(node);
                continue;
            }
            edges.clear();
            state.visit_outgoing_dependencies(node, &mut edges);
            state.perform_selection(&edges);
            edges.iter().for_each(|&edge| state.attach_to_target_nodes(edge));
        }
        DependencyGraphBuilder {
            state: self.state,
            phase: PhantomData,
        }
    }
}

impl<'a> DependencyGraphBuilder<'a, Traversed> {
    pub fn assemble(self) -> Resolution<'a> {
        self.state.assemble()
    }
}
