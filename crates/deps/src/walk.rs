use std::collections::VecDeque;

use raddle_model::ConfigurationId;

use super::graph::{Component, Edge, ExcludeRef, Graph, NodeId, ROOT, Request, Store};

pub struct Walk<'b> {
    graph: Graph<'b>,
    queue: VecDeque<NodeId>,
    excludes: Vec<Option<Vec<ExcludeRef<'b>>>>,
}

impl<'b> Walk<'b> {
    pub(crate) fn new(root: ConfigurationId) -> Self {
        Self {
            graph: Graph::new(root),
            queue: VecDeque::from([ROOT]),
            excludes: vec![Some(Vec::new())],
        }
    }

    pub(crate) fn next(&mut self) -> Option<NodeId> {
        self.queue.pop_front()
    }

    pub(crate) fn component(&self, node: NodeId) -> (Component<'b>, Option<usize>) {
        (self.graph.components[node], self.graph.loaded[node])
    }

    pub(crate) fn node(&mut self, store: &Store<'b>, component: Component<'b>, loaded: Option<usize>) -> NodeId {
        self.graph.node(store, component, loaded).0
    }

    pub(crate) fn connect(&mut self, node: NodeId, edges: Vec<Edge<'b>>) {
        self.graph.edges[node] = edges;
    }

    pub(crate) fn request_artifact(&mut self, store: &Store<'b>, node: NodeId, request: Request<'b>) {
        let view = store.view(request);
        let artifact = (view.classifier, view.extension);
        let known = self.graph.artifacts[node].iter().any(|&known| {
            let known = store.view(known);
            (known.classifier, known.extension) == artifact
        });
        if artifact != (None, None) && !known {
            self.graph.artifacts[node].push(request);
        }
    }

    pub(crate) fn into_graph(self) -> Graph<'b> {
        self.graph
    }

    pub(crate) fn excluded(&self, store: &Store<'b>, node: NodeId, request: Request<'b>) -> bool {
        let module = store.view(request);
        self.excludes
            .get(node)
            .into_iter()
            .flatten()
            .flatten()
            .any(|&exclude| store.excludes(exclude, &module))
    }

    pub(crate) fn path(&self, store: &Store<'b>, node: NodeId, request: Option<Request<'b>>) -> Vec<ExcludeRef<'b>> {
        let inherited = self.excludes.get(node).into_iter().flatten().flatten().copied();
        let own: Vec<ExcludeRef<'b>> = match request {
            Some(Request::Declared(dependency)) => dependency.excludes().iter().map(ExcludeRef::Declared).collect(),
            Some(Request::Library { excludes, .. }) => excludes.iter().map(ExcludeRef::Declared).collect(),
            Some(Request::Pom { metadata, index }) => {
                (0..store.metadata[metadata].dependencies[index].exclusions.len())
                    .map(|exclusion| ExcludeRef::Pom {
                        metadata,
                        dependency: index,
                        index: exclusion,
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        inherited.chain(own).collect()
    }

    pub(crate) fn reach(&mut self, store: &Store<'b>, node: NodeId, path: Vec<ExcludeRef<'b>>) {
        if self.excludes.len() <= node {
            self.excludes.resize_with(node + 1, || None);
        }
        match &mut self.excludes[node] {
            slot @ None => {
                *slot = Some(path);
                self.queue.push_back(node);
            }
            Some(current) => {
                let before = current.len();
                current.retain(|&known| path.iter().any(|&other| store.same_exclude(known, other)));
                if current.len() < before {
                    self.queue.push_back(node);
                }
            }
        }
    }
}
