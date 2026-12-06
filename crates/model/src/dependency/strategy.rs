use super::{Module, ModuleDependency, ProjectId, VersionConstraint};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ConflictResolution {
    #[default]
    Latest,
    Strict,
    PreferProjectModules,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentSelector {
    Module(Module),
    Version(ModuleDependency),
    Project(ProjectId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Substitute {
    Module { module: Module, version: VersionConstraint },
    Project(ProjectId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Substitution {
    pub(crate) substituted: ComponentSelector,
    pub(crate) target: Substitute,
    pub(crate) because: Option<String>,
}

#[derive(Debug, Default)]
pub struct ResolutionStrategy {
    pub(crate) forced: Vec<ModuleDependency>,
    pub(crate) conflict: ConflictResolution,
    pub(crate) fail_on_dynamic: bool,
    pub(crate) fail_on_changing: bool,
    pub(crate) substitutions: Vec<Substitution>,
}

impl ResolutionStrategy {
    #[must_use]
    pub fn forced(&self) -> &[ModuleDependency] {
        &self.forced
    }

    #[must_use]
    pub const fn conflict(&self) -> ConflictResolution {
        self.conflict
    }

    #[must_use]
    pub const fn fails_on_dynamic(&self) -> bool {
        self.fail_on_dynamic
    }

    #[must_use]
    pub const fn fails_on_changing(&self) -> bool {
        self.fail_on_changing
    }

    #[must_use]
    pub fn substitutions(&self) -> &[Substitution] {
        &self.substitutions
    }
}

impl Substitution {
    #[must_use]
    pub const fn substituted(&self) -> &ComponentSelector {
        &self.substituted
    }

    #[must_use]
    pub const fn target(&self) -> &Substitute {
        &self.target
    }

    #[must_use]
    pub fn because(&self) -> Option<&str> {
        self.because.as_deref()
    }
}
