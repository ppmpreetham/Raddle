mod conflict;
mod edge;
mod entities;
mod exclude;
mod message;
mod module;
mod node;
mod pending;
mod result;
mod selection;
mod state;
mod validate;

use std::marker::PhantomData;

use bumpalo::Bump;
use raddle_model::{Build, ConfigurationId};

use descriptor::Dependency;

use super::{config, declared, descriptor, error, metadata, repository, version};

pub use entities::{ComponentId, ComponentKey, EdgeId, NodeId, ROOT};
pub use result::{Resolution, Visit};
use state::ResolveState;

pub struct Traversing;

pub struct Traversed;

pub struct Validated;

pub struct DependencyGraphBuilder<'a, Phase> {
    state: ResolveState<'a>,
    phase: PhantomData<Phase>,
}

impl<'a> DependencyGraphBuilder<'a, Traversing> {
    pub fn new(build: &'a Build, arena: &'a Bump, root: ConfigurationId, locks: &'a [Dependency<'a>]) -> Self {
        Self {
            state: ResolveState::new(build, arena, root, locks).rooted(),
            phase: PhantomData,
        }
    }

    pub fn traverse(mut self) -> DependencyGraphBuilder<'a, Traversed> {
        let state = &mut self.state;
        state.on_more_selected(ROOT);
        let mut edges = Vec::new();
        loop {
            if let Some(node) = state.pop_strict_reset() {
                state.reset_ancestors_strict(node);
                continue;
            }
            let Some(node) = state.pop() else {
                if state.has_conflicts() {
                    state.resolve_next_conflict();
                    continue;
                }
                if state.has_capability_conflicts() && state.resolve_next_capability_conflict() {
                    continue;
                }
                break;
            };
            if !state.should_build_subgraph(node) {
                state.remove_outgoing_edges(node);
                continue;
            }
            if state.register_capability_candidate(node) {
                continue;
            }
            edges.clear();
            state.visit_outgoing_dependencies(node, &mut edges);
            state.perform_selection(&edges);
            edges.iter().for_each(|&edge| state.attach_to_target_nodes(edge));
            state.update_inheritable_strict(node);
        }
        DependencyGraphBuilder {
            state: self.state,
            phase: PhantomData,
        }
    }
}

impl<'a> DependencyGraphBuilder<'a, Traversed> {
    pub fn validate(mut self) -> DependencyGraphBuilder<'a, Validated> {
        self.state.validate();
        DependencyGraphBuilder {
            state: self.state,
            phase: PhantomData,
        }
    }
}

impl<'a> DependencyGraphBuilder<'a, Validated> {
    pub fn assemble(self) -> Resolution<'a> {
        self.state.assemble()
    }
}
