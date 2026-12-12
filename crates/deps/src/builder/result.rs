use std::fmt;

use bumpalo::Bump;
use smallvec::SmallVec;

use raddle_model::ConfigurationId;

use super::{
    descriptor::{Artifact, Attribute, Coordinates, Metadata, Target, Variant as ModuleVariant},
    entities::{ComponentId, ComponentKey, EdgeId, NodeId, ROOT, Resolved, Variant},
    error::Failure,
    state::ResolveState,
};

pub enum Visit<'a> {
    Configuration {
        configuration: ConfigurationId,
        root: bool,
    },
    Module {
        module: Coordinates<'a>,
        version: &'a str,
        metadata: &'a Metadata<'a>,
    },
    Variant {
        module: Coordinates<'a>,
        version: &'a str,
        metadata: &'a Metadata<'a>,
        variant: &'a ModuleVariant<'a>,
    },
    Unresolved,
}

pub type Resolution<'a> = ResolveState<'a>;

impl<'a> ResolveState<'a> {
    pub(super) fn assemble(mut self) -> Self {
        let mut seen = vec![false; self.nodes.len()];
        let mut order = vec![ROOT];
        seen[usize::from(ROOT)] = true;
        let mut next = 0;
        while let Some(&node) = order.get(next) {
            next += 1;
            self.nodes[node]
                .outgoing
                .iter()
                .filter(|&&edge| !self.edges[edge].dependency.constraint)
                .flat_map(|&edge| &self.edges[edge].targets)
                .filter(|&&target| !self.is_virtual_platform(self.components[self.nodes[target].component].module))
                .for_each(|&target| {
                    if !std::mem::replace(&mut seen[usize::from(target)], true) {
                        order.push(target);
                    }
                });
        }
        self.order = order;
        self
    }

    pub const fn arena(&self) -> &'a Bump {
        self.arena
    }

    pub fn into_failures<T: From<(Failure, Box<[String]>)>>(
        mut self,
        paths: impl Fn(&Self, usize) -> Box<[String]>,
    ) -> Result<Self, Box<[T]>> {
        let mut order = SmallVec::<[usize; 4]>::new();
        let failing = self.order.iter().flat_map(|&node| self.edges(node));
        self.aborted
            .into_iter()
            .chain(failing.filter_map(|edge| self.failure(edge)))
            .take(if self.aborted.is_some() { 1 } else { usize::MAX })
            .for_each(|index| {
                if !order.contains(&index) {
                    order.push(index);
                }
            });
        if order.is_empty() {
            return Ok(self);
        }
        let paths = order
            .iter()
            .map(|&index| self.aborted.map_or_else(|| paths(&self, index), |_| Box::default()))
            .collect::<SmallVec<[_; 4]>>();
        Err(order
            .iter()
            .zip(paths)
            .filter_map(|(&index, paths)| {
                let failure = std::mem::replace(self.failures.get_mut(index)?, Failure::Local(String::new()));
                Some(T::from((failure, paths)))
            })
            .collect())
    }

    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, Visit<'a>)> {
        self.order.iter().map(|&node| {
            let state = &self.nodes[node];
            let component = &self.components[state.component];
            let visit = match (state.variant, component.resolved, component.key) {
                (Variant::Configuration(configuration), ..) => Visit::Configuration {
                    configuration,
                    root: node == ROOT,
                },
                (Variant::Runtime, Resolved::Module(metadata), ComponentKey::Module { module, version }) => {
                    Visit::Module {
                        module,
                        version,
                        metadata,
                    }
                }
                (Variant::Module(index), Resolved::Module(metadata), ComponentKey::Module { module, version }) => {
                    Visit::Variant {
                        module,
                        version,
                        metadata,
                        variant: &metadata.variants[index],
                    }
                }
                (Variant::Runtime | Variant::Module(_) | Variant::Platform, ..) => Visit::Unresolved,
            };
            (node, visit)
        })
    }

    pub fn is_rejected(&self, node: NodeId) -> bool {
        self.components[self.nodes[node].component].rejected
    }

    pub fn abort(&mut self, failure: Failure) {
        if self.aborted.is_none() {
            self.aborted = Some(self.fail(failure));
        }
    }

    pub fn has_failures(&self) -> bool {
        self.aborted.is_some()
            || self
                .order
                .iter()
                .flat_map(|&node| &self.nodes[node].outgoing)
                .any(|&edge| self.failure(edge).is_some())
    }

    pub fn artifacts(&self, node: NodeId) -> impl Iterator<Item = Artifact<'a>> {
        let incoming = &self.nodes[node].incoming;
        let requested = move |edge: EdgeId| self.edges[edge].dependency.artifacts;
        incoming.iter().enumerate().flat_map(move |(index, &edge)| {
            let seen = move |artifact: &Artifact<'a>| {
                incoming[..index]
                    .iter()
                    .any(|&known| requested(known).contains(artifact))
            };
            requested(edge).iter().copied().filter(move |artifact| !seen(artifact))
        })
    }

    pub fn plain(&self, node: NodeId) -> bool {
        let incoming = &self.nodes[node].incoming;
        incoming.is_empty()
            || incoming
                .iter()
                .any(|&edge| self.edges[edge].dependency.artifacts.is_empty())
    }

    pub fn edges(&self, node: NodeId) -> impl Iterator<Item = EdgeId> + Clone {
        self.nodes[node]
            .outgoing
            .iter()
            .copied()
            .filter(|&edge| !self.is_hidden(edge))
    }

    fn is_hidden(&self, edge: EdgeId) -> bool {
        self.edges[edge]
            .targets
            .first()
            .is_some_and(|&target| self.is_virtual_platform(self.components[self.nodes[target].component].module))
    }

    #[must_use]
    pub fn has_constraints(&self) -> bool {
        self.order
            .iter()
            .flat_map(|&node| &self.nodes[node].outgoing)
            .any(|&edge| self.edges[edge].dependency.constraint)
    }

    #[must_use]
    pub fn is_constraint(&self, edge: EdgeId) -> bool {
        self.edges[edge].dependency.constraint
    }

    #[must_use]
    pub fn target(&self, edge: EdgeId) -> Option<NodeId> {
        self.failure(edge).is_none().then(|| self.first_target(edge)).flatten()
    }

    #[must_use]
    pub fn label(&self, edge: EdgeId) -> impl fmt::Display {
        fmt::from_fn(move |f| {
            write!(f, "{}", self.selector_display(edge))?;
            let Some(selected) = self.target(edge).map(|node| self.nodes[node].component) else {
                return Ok(());
            };
            match (self.edges[edge].requested, self.components[selected].key) {
                (
                    Target::Module { module, version },
                    ComponentKey::Module {
                        module: chosen,
                        version: actual,
                    },
                ) if module == chosen => {
                    if version.is_required_only() && version.required() == actual {
                        Ok(())
                    } else {
                        write!(f, " -> {actual}")
                    }
                }
                (Target::Project(project), ComponentKey::Project { project: actual, .. }) if project == actual => {
                    Ok(())
                }
                _ => write!(f, " -> {}", self.component_display(selected)),
            }
        })
    }

    pub fn dependency_results(&self) -> Vec<EdgeId> {
        let mut visited = vec![self.nodes[ROOT].component];
        let mut results = Vec::new();
        self.collect_results(self.nodes[ROOT].component, &mut visited, &mut results);
        results
    }

    fn collect_results(&self, component: ComponentId, visited: &mut Vec<ComponentId>, results: &mut Vec<EdgeId>) {
        let edges = self.components[component]
            .nodes
            .iter()
            .filter(|&&node| self.order.contains(&node))
            .flat_map(|&node| self.edges(node));
        for edge in edges {
            results.push(edge);
            if let Some(selected) = self.selected(edge)
                && !visited.contains(&selected)
            {
                visited.push(selected);
                self.collect_results(selected, visited, results);
            }
        }
    }

    pub fn selected(&self, edge: EdgeId) -> Option<ComponentId> {
        self.target(edge).map(|node| self.nodes[node].component)
    }

    pub fn origin(&self, edge: EdgeId) -> ComponentId {
        self.nodes[self.edges[edge].from].component
    }

    pub fn incoming(&self, component: ComponentId) -> impl Iterator<Item = EdgeId> {
        self.components[component]
            .nodes
            .iter()
            .flat_map(|&node| &self.nodes[node].incoming)
            .copied()
            .filter(|&edge| self.order.contains(&self.edges[edge].from))
    }

    pub fn requested(&self, edge: EdgeId) -> Target<'a> {
        self.edges[edge].requested
    }

    pub fn attempted(&self, edge: EdgeId) -> Target<'a> {
        self.edges[edge].dependency.target
    }

    pub fn component_key(&self, component: ComponentId) -> ComponentKey<'a> {
        self.components[component].key
    }

    pub fn selected_variants(&self, component: ComponentId) -> impl Iterator<Item = NodeId> {
        self.components[component]
            .nodes
            .iter()
            .copied()
            .filter(|node| self.order.contains(node))
    }

    pub fn failure_message(&self, edge: EdgeId) -> Option<&Failure> {
        self.failure(edge).map(|failure| &self.failures[failure])
    }

    pub fn edge_attributes(&self, edge: EdgeId) -> &'a [Attribute<'a>] {
        self.edges[edge].dependency.attributes
    }

    pub const fn consumer(&self) -> &'a [Attribute<'a>] {
        self.consumer
    }
}
