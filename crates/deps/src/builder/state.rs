use std::collections::VecDeque;

use bumpalo::Bump;
use bumpalo::collections::Vec as ArenaVec;
use raddle_model::{AttributeValue, Build, ConfigurationId};
use typed_index_collections::TiVec;

use super::{
    descriptor::{Attribute, AttributeValue as DeclaredValue, Dependency, Target, declared, declared_with},
    entities::{
        CapabilityConflicts, ComponentId, ComponentKey, ComponentState, Conflicts, EdgeId, EdgeState, ModuleId,
        ModuleKey, ModuleState, NodeId, NodeState, ROOT, Replacement, Resolved, Reuse, SelectorId, SelectorState,
        Selectors, Variant, Visited,
    },
    error::Failure,
    exclude::Exclusions,
    repository::Repositories,
    version::{Constraint, Requested},
};

pub struct ResolveState<'a> {
    pub(super) build: &'a Build,
    pub(super) root: ConfigurationId,
    pub(super) arena: &'a Bump,
    pub(super) repositories: Repositories<'a>,
    pub(super) exclusions: Exclusions<'a>,
    pub(super) consumer: &'a [Attribute<'a>],
    pub(super) root_dependencies: &'a [Dependency<'a>],
    pub(super) modules: TiVec<ModuleId, ModuleState<'a>>,
    pub(super) components: TiVec<ComponentId, ComponentState<'a>>,
    pub(super) nodes: TiVec<NodeId, NodeState<'a>>,
    pub(super) edges: TiVec<EdgeId, EdgeState<'a>>,
    pub(super) selectors: TiVec<SelectorId, SelectorState<'a>>,
    pub(super) failures: Vec<Failure>,
    pub(super) queue: VecDeque<NodeId>,
    pub(super) strict_resets: VecDeque<NodeId>,
    pub(super) conflicts: Conflicts,
    pub(super) capabilities: CapabilityConflicts<'a>,
    pub(super) aborted: Option<usize>,
    pub(super) order: Vec<NodeId>,
}

impl<'a> ResolveState<'a> {
    pub fn new(build: &'a Build, arena: &'a Bump, root: ConfigurationId, locks: &'a [Dependency<'a>]) -> Self {
        let configurations = build.configurations();
        let project = configurations.get(root).project();
        let consumer = ArenaVec::from_iter_in(
            configurations.get(root).attributes().iter().map(|(name, value)| {
                let value = match value {
                    AttributeValue::Flag(flag) => DeclaredValue::Flag(*flag),
                    AttributeValue::Number(number) => DeclaredValue::Number(*number),
                    AttributeValue::Text(text) => DeclaredValue::Text(text),
                };
                (name.as_str(), value)
            }),
            arena,
        )
        .into_bump_slice();
        let mut state = Self {
            build,
            root,
            arena,
            repositories: Repositories::new(build, configurations.repositories(project)),
            exclusions: Exclusions::new(arena),
            consumer,
            root_dependencies: declared_with(arena, build, root, locks),
            modules: TiVec::new(),
            components: TiVec::new(),
            nodes: TiVec::new(),
            edges: TiVec::new(),
            selectors: TiVec::new(),
            failures: Vec::new(),
            queue: VecDeque::new(),
            strict_resets: VecDeque::new(),
            conflicts: Conflicts::default(),
            capabilities: CapabilityConflicts::default(),
            aborted: None,
            order: Vec::new(),
        };
        let module = state.module(ModuleKey::Project(project));
        state.modules[module].root = true;
        let component = state.version(module, ComponentKey::Project(project));
        state.select(module, component);
        state.node(component, Variant::Configuration(root));
        state
    }

    pub fn module(&mut self, key: ModuleKey<'a>) -> ModuleId {
        self.modules.iter().position(|module| module.key == key).map_or_else(
            || {
                self.modules.push_and_get_key(ModuleState {
                    key,
                    root: false,
                    unattached: VecDeque::new(),
                    versions: Vec::new(),
                    selectors: Selectors::default(),
                    selected: None,
                    changes: 0,
                    in_conflict: false,
                    replacement: Replacement::Own,
                    hard_edges: 0,
                    providers: Vec::new(),
                })
            },
            ModuleId::from,
        )
    }

    pub fn version(&mut self, module: ModuleId, key: ComponentKey<'a>) -> ComponentId {
        let known = self.modules[module]
            .versions
            .iter()
            .copied()
            .find(|&component| self.components[component].key == key);
        known.unwrap_or_else(|| {
            let component = self.components.push_and_get_key(ComponentState {
                module,
                key,
                nodes: Vec::new(),
                resolved: Resolved::Pending,
                evicted: false,
                rejected: false,
                conflict: Vec::new(),
                causes: Vec::new(),
            });
            self.modules[module].versions.push(component);
            component
        })
    }

    pub fn node(&mut self, component: ComponentId, variant: Variant) -> NodeId {
        let known = self.components[component]
            .nodes
            .iter()
            .copied()
            .find(|&node| self.nodes[node].variant == variant);
        known.unwrap_or_else(|| {
            let transitive = match variant {
                Variant::Configuration(configuration) => self.build.configurations().get(configuration).is_transitive(),
                Variant::Runtime | Variant::Module(_) => true,
            };
            let node = self.nodes.push_and_get_key(NodeState {
                component,
                variant,
                transitive,
                queued: false,
                edges: None,
                incoming: Vec::new(),
                outgoing: Vec::new(),
                transitive_edges: 0,
                incoming_hash: 0,
                previous_incoming: (0, 0),
                filter: None,
                filtered: None,
                visited: Visited::No,
                previous_filter: None,
                own_strict: None,
                ancestors_strict: None,
                previous_ancestors: None,
                inheritable: None,
                endorsed: None,
                activated: Vec::new(),
                upcoming: Vec::new(),
                recompute: Vec::new(),
                capability_conflicts: 0,
                capability_replacement: None,
                capability_reject: None,
            });
            self.components[component].nodes.push(node);
            node
        })
    }

    pub fn selector(&mut self, target: Target<'a>, by_ancestor: bool) -> SelectorId {
        let known = self
            .selectors
            .iter()
            .position(|selector| selector.target == target && selector.by_ancestor == by_ancestor);
        known.map_or_else(
            || {
                let module = self.module(target.module());
                let constraint = match target {
                    Target::Module { .. } if by_ancestor => Some(Constraint::new(Requested::Required(""))),
                    Target::Module { version, .. } => Some(Constraint::new(version)),
                    Target::Project(_) => None,
                };
                self.selectors.push_and_get_key(SelectorState {
                    target,
                    by_ancestor,
                    constraint,
                    module,
                    requires_selection: true,
                    reuse: Reuse::Never,
                    edges: 0,
                    forcing: 0,
                    locking: 0,
                    result: None,
                    prefer: None,
                })
            },
            SelectorId::from,
        )
    }

    pub fn fail(&mut self, failure: Failure) -> usize {
        self.failures
            .iter()
            .position(|known| *known == failure)
            .unwrap_or_else(|| {
                self.failures.push(failure);
                self.failures.len() - 1
            })
    }

    pub fn on_more_selected(&mut self, node: NodeId) {
        if !self.nodes[node].queued {
            self.nodes[node].queued = true;
            self.queue.push_back(node);
        }
    }

    pub fn on_fewer_selected(&mut self, node: NodeId) {
        if !self.nodes[node].queued {
            self.nodes[node].queued = true;
            self.queue.push_front(node);
        }
    }

    pub fn pop_strict_reset(&mut self) -> Option<NodeId> {
        self.strict_resets.pop_front()
    }

    pub fn pop(&mut self) -> Option<NodeId> {
        let node = self.queue.pop_front()?;
        self.nodes[node].queued = false;
        Some(node)
    }

    pub fn dependencies(&self, node: NodeId) -> &'a [Dependency<'a>] {
        match self.nodes[node].variant {
            Variant::Configuration(_) if node == ROOT => self.root_dependencies,
            Variant::Configuration(configuration) => declared(self.arena, self.build, configuration),
            Variant::Module(index) => match self.components[self.nodes[node].component].resolved {
                Resolved::Module(metadata) => metadata.variants[index].dependencies,
                Resolved::Pending | Resolved::Project | Resolved::Failed(_) => &[],
            },
            Variant::Runtime => match self.components[self.nodes[node].component].resolved {
                Resolved::Module(metadata) => metadata.dependencies,
                Resolved::Pending | Resolved::Project | Resolved::Failed(_) => &[],
            },
        }
    }

    pub fn select(&mut self, module: ModuleId, selected: ComponentId) {
        self.modules[module].selected = Some(selected);
        self.unreplace(module);
        self.evict_other_components(module, selected);
    }

    pub fn unreplace(&mut self, module: ModuleId) {
        if self.modules[module].replacement == Replacement::Replaced {
            self.modules[module].replacement = Replacement::Overridden;
        }
    }

    pub fn pending_module(&self, module: ModuleId) -> ModuleId {
        let mut module = module;
        while let (Replacement::Replaced, Some(selected)) =
            (self.modules[module].replacement, self.modules[module].selected)
        {
            let owner = self.components[selected].module;
            if owner == module {
                break;
            }
            module = owner;
        }
        module
    }

    pub fn evict_other_components(&mut self, module: ModuleId, selected: ComponentId) {
        let components = &mut self.components;
        self.modules[module]
            .versions
            .iter()
            .for_each(|&version| components[version].evicted = version != selected);
    }

    pub fn should_build_subgraph(&self, node: NodeId) -> bool {
        let module = self.components[self.nodes[node].component].module;
        self.is_selected(node)
            && self.nodes[node].capability_conflicts == 0
            && !(self.modules[module].in_conflict && node != ROOT)
    }

    pub fn is_selected(&self, node: NodeId) -> bool {
        node == ROOT || !self.nodes[node].incoming.is_empty()
    }
}
