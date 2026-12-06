use std::{fmt, path::PathBuf};

use raddle_model::ConfigurationId;

use super::{
    descriptor::{Artifact, Coordinates, Location, Metadata, Target, Variant as ModuleVariant},
    entities::{ComponentKey, EdgeId, NodeId, ROOT, Resolved, Variant},
    error::Failure,
    repository::Root,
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
        repository: usize,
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
                .for_each(|&target| {
                    if !std::mem::replace(&mut seen[usize::from(target)], true) {
                        order.push(target);
                    }
                });
        }
        self.order = order;
        self
    }

    pub fn into_failure(mut self) -> Result<Self, Failure> {
        let failure = self.aborted.or_else(|| {
            self.order
                .iter()
                .flat_map(|&node| &self.nodes[node].outgoing)
                .find_map(|&edge| self.failure(edge))
        });
        match failure {
            Some(failure) => Err(self.failures.swap_remove(failure)),
            None => Ok(self),
        }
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
                        repository: metadata.repository,
                        variant: &metadata.variants[index],
                    }
                }
                (Variant::Runtime | Variant::Module(_), ..) => Visit::Unresolved,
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
        incoming.iter().enumerate().filter_map(|(index, &edge)| {
            let artifact = self.edges[edge].dependency.artifact?;
            let seen = incoming[..index]
                .iter()
                .any(|&known| self.edges[known].dependency.artifact == Some(artifact));
            (!seen).then_some(artifact)
        })
    }

    pub fn find(
        &self,
        repository: usize,
        key: (&str, &str, &str),
        locate: impl FnOnce(Root<'_>) -> Vec<Location>,
    ) -> Result<Result<PathBuf, Vec<Location>>, Failure> {
        self.repositories.find(repository, key, locate)
    }

    #[must_use]
    pub fn edges(&self, node: NodeId) -> &[EdgeId] {
        &self.nodes[node].outgoing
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
                (Target::Project(project), ComponentKey::Project(actual)) if project == actual => Ok(()),
                _ => write!(f, " -> {}", self.component_display(selected)),
            }
        })
    }
}
