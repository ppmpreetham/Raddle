use raddle_model::{Build, ConfigurationId, Declared};

use super::{
    config::{FIXPOINT_ROUNDS, MODULE_SEPARATOR},
    conflict::{self, Selected},
    error::Failure,
    graph::{Component, Edge, Graph, NodeId, Request, Requested, Resolution, Store, Version},
    metadata,
    repository::{self, Repositories},
    version::{Selector, compare},
    walk::Walk,
};

pub struct Resolver<'b> {
    store: Store<'b>,
    cache: Vec<(Request<'b>, Version<'b>, Result<usize, usize>)>,
    selections: Vec<(Request<'b>, Result<Version<'b>, usize>)>,
    candidates: Vec<(Request<'b>, Vec<Version<'b>>)>,
}

impl<'b> Resolver<'b> {
    pub fn new(build: &'b Build, configuration: ConfigurationId) -> Self {
        let project = build.configurations().get(configuration).project();
        Self {
            store: Store {
                build,
                repositories: Repositories::new(build, build.configurations().repositories(project)),
                metadata: Vec::new(),
                listed: Vec::new(),
                failures: Vec::new(),
            },
            cache: Vec::new(),
            selections: Vec::new(),
            candidates: Vec::new(),
        }
    }

    pub fn resolve(mut self, root: ConfigurationId) -> Resolution<'b> {
        let mut selected = Selected::new();
        let mut graph = Graph::new(root);
        for _ in 0..FIXPOINT_ROUNDS {
            let walk = self.walk(root, &selected);
            let chosen = conflict::choose(&self.store, &self.candidates);
            graph = walk.into_graph();
            if conflict::same_selection(&self.store, &chosen, &selected) {
                break;
            }
            selected = chosen;
        }
        Resolution {
            store: self.store,
            graph,
        }
    }

    fn walk(&mut self, root: ConfigurationId, selected: &Selected<'b>) -> Walk<'b> {
        let mut walk = Walk::new(root);
        while let Some(node) = walk.next() {
            let edges = self
                .children(&walk, node)
                .into_iter()
                .filter_map(|child| self.edge(&mut walk, node, child, selected))
                .collect();
            walk.connect(node, edges);
        }
        walk
    }

    fn children(&self, walk: &Walk<'b>, node: NodeId) -> Vec<Requested<'b>> {
        let (component, loaded) = walk.component(node);
        match component {
            Component::Root(configuration) | Component::Project(configuration) => self
                .store
                .build
                .configurations()
                .dependencies(configuration)
                .filter_map(|dependency| match dependency {
                    Declared::Module(module) => Some(Requested::Module(Request::Declared(module))),
                    Declared::Library {
                        module,
                        version,
                        transitive,
                        excludes,
                    } => Some(Requested::Module(Request::Library {
                        module,
                        version,
                        transitive,
                        excludes,
                    })),
                    Declared::Project(target) => Some(Requested::Project(target)),
                    Declared::Files(_) => None,
                })
                .collect(),
            Component::Module { .. } => loaded
                .into_iter()
                .flat_map(|metadata| {
                    (0..self.store.metadata[metadata].dependencies.len())
                        .map(move |index| Requested::Module(Request::Pom { metadata, index }))
                })
                .collect(),
        }
    }

    fn edge(
        &mut self,
        walk: &mut Walk<'b>,
        parent: NodeId,
        child: Requested<'b>,
        selected: &Selected<'b>,
    ) -> Option<Edge<'b>> {
        let outcome = match child {
            Requested::Project(configuration) => {
                let target = walk.node(&self.store, Component::Project(configuration), None);
                if self.store.build.configurations().get(configuration).is_transitive() {
                    let path = walk.path(&self.store, parent, None);
                    walk.reach(&self.store, target, path);
                }
                Ok(target)
            }
            Requested::Module(request) if walk.excluded(&self.store, parent, request) => return None,
            Requested::Module(request) => self.module(walk, parent, request, selected),
        };
        Some(Edge {
            requested: child,
            outcome,
        })
    }

    fn module(
        &mut self,
        walk: &mut Walk<'b>,
        parent: NodeId,
        request: Request<'b>,
        selected: &Selected<'b>,
    ) -> Result<NodeId, usize> {
        let candidate = self.selection(request)?;
        self.candidate(request, candidate);
        let version = selected
            .iter()
            .find(|&&(known, _)| self.store.same_module(known, request))
            .map_or(candidate, |&(_, version)| version);
        let loaded = self.load(request, version)?;
        let node = walk.node(&self.store, Component::Module { request, version }, Some(loaded));
        walk.request_artifact(&self.store, node, request);
        let transitive = match request {
            Request::Declared(dependency) => dependency.is_transitive(),
            Request::Library { transitive, .. } => transitive,
            Request::Pom { .. } => true,
        };
        if transitive {
            let path = walk.path(&self.store, parent, Some(request));
            walk.reach(&self.store, node, path);
        }
        Ok(node)
    }

    fn candidate(&mut self, request: Request<'b>, version: Version<'b>) {
        let store = &self.store;
        match self
            .candidates
            .iter_mut()
            .find(|(known, _)| store.same_module(*known, request))
        {
            Some((_, versions))
                if versions
                    .iter()
                    .any(|&known| store.version(known) == store.version(version)) => {}
            Some((_, versions)) => versions.push(version),
            None => self.candidates.push((request, vec![version])),
        }
    }

    fn selection(&mut self, request: Request<'b>) -> Result<Version<'b>, usize> {
        let selector = self.store.view(request).selector;
        if let Some(&(_, cached)) = self
            .selections
            .iter()
            .find(|&&(known, _)| self.store.same_module(known, request) && self.store.view(known).selector == selector)
        {
            return cached;
        }
        let selected = self.select(request).map_err(|failure| self.fail(failure));
        self.selections.push((request, selected));
        selected
    }

    fn fail(&mut self, failure: Failure) -> usize {
        self.store
            .failures
            .iter()
            .position(|known| *known == failure)
            .unwrap_or_else(|| {
                self.store.failures.push(failure);
                self.store.failures.len() - 1
            })
    }

    fn select(&mut self, request: Request<'b>) -> Result<Version<'b>, Failure> {
        let view = self.store.view(request);
        let notation = || {
            format!(
                "{}{MODULE_SEPARATOR}{}{MODULE_SEPARATOR}{}",
                view.group, view.name, view.selector
            )
        };
        let selector = match Selector::parse(view.selector) {
            Selector::Exact("") => {
                return Err(Failure::NotFound {
                    notation: notation(),
                    locations: Vec::new(),
                });
            }
            Selector::Exact(version) if version == view.selector => return Ok(Version::Requested(request)),
            Selector::Exact(version) => {
                let version = version.to_owned();
                return Ok(self.listed(version));
            }
            dynamic => dynamic,
        };
        let mut versions = Vec::new();
        let locations = self
            .store
            .repositories
            .roots()
            .filter_map(|(_, root)| repository::versions(root.ok()?, view.group, view.name, &mut versions))
            .collect::<Vec<_>>();
        if versions.is_empty() {
            return Err(Failure::NoVersions {
                notation: notation(),
                module: format!("{}{MODULE_SEPARATOR}{}", view.group, view.name),
                locations,
            });
        }
        let best = versions
            .iter()
            .enumerate()
            .filter(|(_, version)| selector.accepts(version))
            .max_by(|(_, left), (_, right)| compare(left, right))
            .map(|(index, _)| index)
            .ok_or_else(|| Failure::NoMatch { notation: notation() })?;
        Ok(self.listed(versions.swap_remove(best)))
    }

    fn listed(&mut self, version: String) -> Version<'b> {
        let index = self
            .store
            .listed
            .iter()
            .position(|listed| *listed == version)
            .unwrap_or_else(|| {
                self.store.listed.push(version);
                self.store.listed.len() - 1
            });
        Version::Listed(index)
    }

    fn load(&mut self, request: Request<'b>, version: Version<'b>) -> Result<usize, usize> {
        if let Some(&(.., cached)) = self.cache.iter().find(|&&(known, known_version, _)| {
            self.store.same_module(known, request) && self.store.version(known_version) == self.store.version(version)
        }) {
            return cached;
        }
        let view = self.store.view(request);
        let located = metadata::located(
            &self.store.repositories,
            view.group,
            view.name,
            self.store.version(version),
        );
        let loaded = match located {
            Ok(metadata) => {
                self.store.metadata.push(metadata);
                Ok(self.store.metadata.len() - 1)
            }
            Err(failure) => Err(self.fail(failure)),
        };
        self.cache.push((request, version, loaded));
        loaded
    }
}
