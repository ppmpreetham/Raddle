use std::collections::VecDeque;

use derive_more::{From, Into};
use raddle_model::{ConfigurationId, ProjectId};

use super::{
    descriptor::{Attribute, Capability, Coordinates, Dependency, Metadata, Target},
    exclude::ExcludeSpec,
    version::Constraint,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct ModuleId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct ComponentId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct NodeId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct EdgeId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct SelectorId(usize);

pub const ROOT: NodeId = NodeId(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleKey<'a> {
    Module(Coordinates<'a>),
    Project(ProjectId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentKey<'a> {
    Module {
        module: Coordinates<'a>,
        version: &'a str,
    },
    Project {
        project: ProjectId,
        module: Coordinates<'a>,
        version: &'a str,
    },
}

impl<'a> ComponentKey<'a> {
    pub const fn module(self) -> ModuleKey<'a> {
        match self {
            Self::Module { module, .. } | Self::Project { module, .. } => ModuleKey::Module(module),
        }
    }

    pub const fn version(self) -> &'a str {
        match self {
            Self::Module { version, .. } | Self::Project { version, .. } => version,
        }
    }
}

impl<'a> Target<'a> {
    pub const fn module(self) -> ModuleKey<'a> {
        match self {
            Self::Module { module, .. } => ModuleKey::Module(module),
            Self::Project(project) => ModuleKey::Project(project),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Configuration(ConfigurationId),
    Runtime,
    Module(usize),
    Platform,
}

#[derive(Debug, Clone, Copy)]
pub enum Resolved<'a> {
    Pending,
    Project,
    Module(&'a Metadata<'a>),
    Virtual,
    Failed(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct Choice<'a> {
    pub(super) component: ComponentKey<'a>,
    pub(super) rejected: bool,
    pub(super) unmatched: &'a [&'a str],
    pub(super) by_rule: &'a [(&'a str, Option<&'a str>)],
}

pub type IdResult<'a> = Result<Choice<'a>, usize>;

#[derive(Debug, Default)]
pub struct Selectors {
    pub(super) list: Vec<SelectorId>,
    pub(super) defer: bool,
    pub(super) forced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replacement {
    Own,
    Replaced,
    Overridden,
}

#[derive(Debug)]
pub struct ModuleState<'a> {
    pub(super) key: ModuleKey<'a>,
    pub(super) root: bool,
    pub(super) unattached: VecDeque<EdgeId>,
    pub(super) versions: Vec<ComponentId>,
    pub(super) selectors: Selectors,
    pub(super) selected: Option<ComponentId>,
    pub(super) changes: usize,
    pub(super) in_conflict: bool,
    pub(super) replacement: Replacement,
    pub(super) hard_edges: usize,
    pub(super) providers: Vec<NodeId>,
    pub(super) platform: PlatformState,
    pub(super) owners: Vec<ModuleId>,
}

#[derive(Debug, Default)]
pub struct PlatformState {
    pub(super) participants: Vec<ModuleId>,
    pub(super) orphans: Vec<EdgeId>,
    pub(super) forced_participant: bool,
}

#[derive(Debug)]
pub struct ComponentState<'a> {
    pub(super) module: ModuleId,
    pub(super) key: ComponentKey<'a>,
    pub(super) nodes: Vec<NodeId>,
    pub(super) resolved: Resolved<'a>,
    pub(super) evicted: bool,
    pub(super) rejected: bool,
    pub(super) conflict: Vec<ComponentId>,
    pub(super) causes: Vec<Cause<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause<'a> {
    VersionConflict,
    Replaced { from: ModuleId, to: Coordinates<'a> },
    LatestCapability(Capability<'a>),
    ExplicitCapability(NodeId),
    CapabilityBecause(Capability<'a>, &'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrictVersions<'a>(pub(super) &'a [Coordinates<'a>]);

impl StrictVersions<'_> {
    pub const EMPTY: Self = Self(&[]);

    pub fn contains(self, module: Coordinates<'_>) -> bool {
        self.0.binary_search(&module).is_ok()
    }
}

#[derive(Debug)]
pub enum Visited {
    No,
    Current,
    Previous(Vec<EdgeId>),
}

#[derive(Debug)]
pub struct NodeState<'a> {
    pub(super) component: ComponentId,
    pub(super) variant: Variant,
    pub(super) transitive: bool,
    pub(super) queued: bool,
    pub(super) refresh: bool,
    pub(super) edges: Option<(usize, usize)>,
    pub(super) incoming: Vec<EdgeId>,
    pub(super) outgoing: Vec<EdgeId>,
    pub(super) transitive_edges: usize,
    pub(super) incoming_hash: usize,
    pub(super) previous_incoming: (usize, usize),
    pub(super) filter: Option<ExcludeSpec<'a>>,
    pub(super) filtered: Option<(ExcludeSpec<'a>, Vec<EdgeId>)>,
    pub(super) visited: Visited,
    pub(super) previous_filter: Option<ExcludeSpec<'a>>,
    pub(super) own_strict: Option<StrictVersions<'a>>,
    pub(super) ancestors_strict: Option<StrictVersions<'a>>,
    pub(super) previous_ancestors: Option<StrictVersions<'a>>,
    pub(super) inheritable: Option<StrictVersions<'a>>,
    pub(super) endorsed: Option<StrictVersions<'a>>,
    pub(super) activated: Vec<(ModuleId, EdgeId)>,
    pub(super) upcoming: Vec<ModuleId>,
    pub(super) recompute: Vec<EdgeId>,
    pub(super) capability_conflicts: usize,
    pub(super) capability_replacement: Option<NodeId>,
    pub(super) capability_reject: Option<(Capability<'a>, Vec<NodeId>)>,
}

#[derive(Debug)]
pub struct EdgeState<'a> {
    pub(super) from: NodeId,
    pub(super) requested: Target<'a>,
    pub(super) forced: bool,
    pub(super) rule: Rule<'a>,
    pub(super) dependency: &'a Dependency<'a>,
    pub(super) attributes: &'a [Attribute<'a>],
    pub(super) transitive: bool,
    pub(super) selector: Option<SelectorId>,
    pub(super) targets: Vec<NodeId>,
    pub(super) unattached: bool,
    pub(super) transitive_exclusions: Option<ExcludeSpec<'a>>,
    pub(super) exclusions: Option<ExcludeSpec<'a>>,
    pub(super) failure: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule<'a> {
    Unruled,
    Selected(&'a [Option<&'a str>]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reuse {
    Never,
    Reusable,
    Spent,
}

impl Reuse {
    pub fn mark(&mut self) -> bool {
        std::mem::replace(self, Self::Reusable) == Self::Never
    }

    pub fn consume(&mut self) {
        if *self == Self::Reusable {
            *self = Self::Spent;
        }
    }
}

#[derive(Debug)]
pub struct SelectorState<'a> {
    pub(super) target: Target<'a>,
    pub(super) by_ancestor: bool,
    pub(super) constraint: Option<Constraint<'a>>,
    pub(super) module: ModuleId,
    pub(super) requires_selection: bool,
    pub(super) reuse: Reuse,
    pub(super) edges: usize,
    pub(super) forcing: usize,
    pub(super) soft_forcing: usize,
    pub(super) locking: usize,
    pub(super) result: Option<IdResult<'a>>,
    pub(super) prefer: Option<IdResult<'a>>,
}

#[derive(Debug, Default)]
pub struct Conflicts {
    pub(super) pending: VecDeque<Vec<ModuleId>>,
    pub(super) seen: Vec<ModuleId>,
    pub(super) replaced: Vec<(ModuleId, ModuleId)>,
}

#[derive(Debug, Default)]
pub struct CapabilityConflict {
    pub(super) nodes: Vec<NodeId>,
    pub(super) dependents: Vec<(NodeId, Vec<NodeId>)>,
}

#[derive(Debug)]
pub struct CapabilityTracker<'a> {
    pub(super) group: &'a str,
    pub(super) name: &'a str,
    pub(super) appendix: &'a str,
    pub(super) candidates: Vec<NodeId>,
    pub(super) previous: Vec<Vec<NodeId>>,
    pub(super) pending: Option<CapabilityConflict>,
}

#[derive(Debug, Default)]
pub struct CapabilityConflicts<'a> {
    pub(super) trackers: Vec<CapabilityTracker<'a>>,
    pub(super) queue: VecDeque<usize>,
}
