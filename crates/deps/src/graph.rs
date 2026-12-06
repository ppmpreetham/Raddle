use std::{fmt, ptr};

use raddle_model::{Build, ConfigurationId, Exclude, Module, ModuleDependency};

use super::{
    config::{MODULE_SEPARATOR, WILDCARD},
    error::Failure,
    repository::Repositories,
};

pub type NodeId = usize;

pub const ROOT: NodeId = 0;

#[derive(Debug)]
pub struct Dependency {
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) selector: String,
    pub(crate) classifier: Option<String>,
    pub(crate) extension: Option<String>,
    pub(crate) exclusions: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct Metadata {
    pub(crate) repository: usize,
    pub(crate) packaging: String,
    pub(crate) dependencies: Vec<Dependency>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request<'b> {
    Declared(&'b ModuleDependency),
    Library {
        module: &'b Module,
        version: &'b str,
        transitive: bool,
        excludes: &'b [Exclude],
    },
    Pom {
        metadata: usize,
        index: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version<'b> {
    Requested(Request<'b>),
    Listed(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component<'b> {
    Root(ConfigurationId),
    Module { request: Request<'b>, version: Version<'b> },
    Project(ConfigurationId),
}

#[derive(Debug, Clone, Copy)]
pub enum Requested<'b> {
    Module(Request<'b>),
    Project(ConfigurationId),
}

#[derive(Debug, Clone, Copy)]
pub struct Edge<'b> {
    pub(crate) requested: Requested<'b>,
    pub(crate) outcome: Result<NodeId, usize>,
}

impl Edge<'_> {
    #[must_use]
    pub fn target(&self) -> Option<NodeId> {
        self.outcome.ok()
    }
}

#[derive(Debug, Clone, Copy)]
pub enum ExcludeRef<'b> {
    Declared(&'b Exclude),
    Pom {
        metadata: usize,
        dependency: usize,
        index: usize,
    },
}

pub struct View<'a> {
    pub group: &'a str,
    pub name: &'a str,
    pub selector: &'a str,
    pub classifier: Option<&'a str>,
    pub extension: Option<&'a str>,
}

pub struct Store<'b> {
    pub(crate) build: &'b Build,
    pub(crate) repositories: Repositories<'b>,
    pub(crate) metadata: Vec<Metadata>,
    pub(crate) listed: Vec<String>,
    pub(crate) failures: Vec<Failure>,
}

impl<'b> Store<'b> {
    pub(crate) fn view(&self, request: Request<'b>) -> View<'_> {
        match request {
            Request::Declared(dependency) => View {
                group: dependency.module().group(),
                name: dependency.module().name(),
                selector: dependency.version(),
                classifier: dependency.classifier(),
                extension: dependency.extension(),
            },
            Request::Library { module, version, .. } => View {
                group: module.group(),
                name: module.name(),
                selector: version,
                classifier: None,
                extension: None,
            },
            Request::Pom { metadata, index } => {
                let dependency = &self.metadata[metadata].dependencies[index];
                View {
                    group: &dependency.group,
                    name: &dependency.artifact,
                    selector: &dependency.selector,
                    classifier: dependency.classifier.as_deref(),
                    extension: dependency.extension.as_deref(),
                }
            }
        }
    }

    pub(crate) fn same_module(&self, left: Request<'b>, right: Request<'b>) -> bool {
        let (left, right) = (self.view(left), self.view(right));
        left.group == right.group && left.name == right.name
    }

    pub(crate) fn version(&self, version: Version<'b>) -> &str {
        match version {
            Version::Requested(request) => self.view(request).selector,
            Version::Listed(index) => &self.listed[index],
        }
    }

    pub(crate) fn excludes(&self, exclude: ExcludeRef<'b>, module: &View<'_>) -> bool {
        match exclude {
            ExcludeRef::Declared(exclude) => exclude.excludes(module.group, module.name),
            ExcludeRef::Pom {
                metadata,
                dependency,
                index,
            } => {
                let (group, name) = &self.metadata[metadata].dependencies[dependency].exclusions[index];
                (group == WILDCARD || group == module.group) && (name == WILDCARD || name == module.name)
            }
        }
    }

    pub(crate) fn same_exclude(&self, left: ExcludeRef<'b>, right: ExcludeRef<'b>) -> bool {
        match (left, right) {
            (ExcludeRef::Declared(left), ExcludeRef::Declared(right)) => ptr::eq(left, right),
            (
                ExcludeRef::Pom {
                    metadata,
                    dependency,
                    index,
                },
                ExcludeRef::Pom {
                    metadata: other,
                    dependency: other_dependency,
                    index: other_index,
                },
            ) => {
                self.metadata[metadata].dependencies[dependency].exclusions[index]
                    == self.metadata[other].dependencies[other_dependency].exclusions[other_index]
            }
            _ => false,
        }
    }

    fn same(&self, left: Component<'b>, right: Component<'b>) -> bool {
        match (left, right) {
            (Component::Module { request: left, .. }, Component::Module { request: right, .. }) => {
                self.same_module(left, right)
            }
            (left, right) => left == right,
        }
    }
}

#[derive(Debug, Default)]
pub struct Graph<'b> {
    pub(crate) components: Vec<Component<'b>>,
    pub(crate) edges: Vec<Vec<Edge<'b>>>,
    pub(crate) artifacts: Vec<Vec<Request<'b>>>,
    pub(crate) loaded: Vec<Option<usize>>,
}

impl<'b> Graph<'b> {
    pub(crate) fn new(root: ConfigurationId) -> Self {
        Self {
            components: vec![Component::Root(root)],
            edges: vec![Vec::new()],
            artifacts: vec![Vec::new()],
            loaded: vec![None],
        }
    }

    pub(crate) fn node(
        &mut self,
        store: &Store<'b>,
        component: Component<'b>,
        loaded: Option<usize>,
    ) -> (NodeId, bool) {
        if let Some(existing) = self.components.iter().position(|&known| store.same(known, component)) {
            return (existing, false);
        }
        self.components.push(component);
        self.edges.push(Vec::new());
        self.artifacts.push(Vec::new());
        self.loaded.push(loaded);
        (self.components.len() - 1, true)
    }
}

pub struct Resolution<'b> {
    pub(crate) store: Store<'b>,
    pub(crate) graph: Graph<'b>,
}

impl<'b> Resolution<'b> {
    #[must_use]
    pub fn edges(&self, node: NodeId) -> &[Edge<'b>] {
        &self.graph.edges[node]
    }

    #[must_use]
    pub fn label(&self, edge: Edge<'b>) -> impl fmt::Display {
        fmt::from_fn(move |f| match edge.requested {
            Requested::Project(configuration) => {
                let build = self.store.build;
                let project = build.configurations().get(configuration).project();
                write!(f, "project {}", build.projects().path(project))
            }
            Requested::Module(request) => {
                let View {
                    group, name, selector, ..
                } = self.store.view(request);
                write!(f, "{group}{MODULE_SEPARATOR}{name}")?;
                if !selector.is_empty() {
                    write!(f, "{MODULE_SEPARATOR}{selector}")?;
                }
                match edge.target().map(|node| self.graph.components[node]) {
                    Some(Component::Module { version, .. }) if self.store.version(version) != selector => {
                        write!(f, " -> {}", self.store.version(version))
                    }
                    _ => Ok(()),
                }
            }
        })
    }
}
