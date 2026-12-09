use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;

use typed_index_collections::TiVec;

use super::{
    AttributeSchema, ComponentDetails, ComponentRule, ConfigurationId, Module, ModulePattern, PlatformOwner, ProjectId,
    Transform, VersionConstraint,
    dependency::{ArtifactSelection, Content, DependencyRule, Exclusive, Substitute},
};

fn matches(pattern: &ModulePattern, group: &str, name: &str) -> bool {
    pattern.group.as_deref().is_none_or(|known| known == group)
        && pattern.name.as_deref().is_none_or(|known| known == name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailOn {
    VersionConflict,
    DynamicVersions,
    ChangingVersions,
    NonReproducibleResolution,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LockMode {
    #[default]
    Default,
    Strict,
    Lenient,
}

#[derive(Debug, Default)]
pub struct Locking {
    pub(crate) all: bool,
    pub(crate) mode: LockMode,
    pub(crate) file: PathBuf,
    pub(crate) ignored: Vec<String>,
}

impl Locking {
    #[must_use]
    pub const fn mode(&self) -> LockMode {
        self.mode
    }

    #[must_use]
    pub fn file(&self) -> &Path {
        &self.file
    }

    #[must_use]
    pub fn ignored(&self) -> &[String] {
        &self.ignored
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentSelector {
    Module(Module),
    Version { module: Module, version: VersionConstraint },
    Project(ProjectId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Substitution {
    pub(crate) substituted: ComponentSelector,
    pub target: Substitute,
    pub artifacts: ArtifactSelection,
    pub because: Option<String>,
}

#[derive(Debug, Default)]
pub struct ResolutionStrategy {
    pub(crate) forced: Vec<(Module, VersionConstraint)>,
    pub(crate) fail_on: Vec<FailOn>,
    pub(crate) substitutions: Vec<Substitution>,
    pub(crate) rules: Vec<DependencyRule>,
    pub(crate) selection: Vec<SelectionRule>,
    pub cache_dynamic_versions_for: Option<Duration>,
    pub cache_changing_modules_for: Option<Duration>,
    pub(crate) capabilities: Vec<CapabilityRule>,
    pub(crate) locking: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilitySelect {
    pub module: Module,
    pub version: String,
    pub variant: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionRule {
    pub pattern: ModulePattern,
    pub reject: Vec<String>,
    pub because: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityRule {
    pub(crate) capability: Option<Module>,
    pub(crate) highest: bool,
    pub(crate) selected: Option<CapabilitySelect>,
    pub(crate) because: Option<String>,
}

impl CapabilityRule {
    #[must_use]
    pub fn applies_to(&self, group: &str, name: &str, appendix: &str) -> bool {
        self.capability.as_ref().is_none_or(|capability| {
            capability.group() == group
                && capability
                    .name()
                    .strip_suffix(appendix)
                    .is_some_and(|base| base == name)
        })
    }

    #[must_use]
    pub const fn selects_highest_version(&self) -> bool {
        self.highest
    }

    #[must_use]
    pub const fn selected(&self) -> Option<&CapabilitySelect> {
        self.selected.as_ref()
    }

    #[must_use]
    pub fn because(&self) -> Option<&str> {
        self.because.as_deref()
    }
}

#[derive(Debug, Clone, Copy)]
pub enum ComponentRequest<'a> {
    Module { group: &'a str, name: &'a str },
    Project(ProjectId),
}

impl ResolutionStrategy {
    pub fn each_dependency<'s>(&'s self, group: &'s str, name: &'s str) -> impl Iterator<Item = &'s DependencyRule> {
        self.rules
            .iter()
            .filter(move |rule| matches(&rule.pattern, group, name))
    }

    pub fn component_selection<'s>(&'s self, group: &'s str, name: &'s str) -> impl Iterator<Item = &'s SelectionRule> {
        self.selection
            .iter()
            .filter(move |rule| matches(&rule.pattern, group, name))
    }

    #[must_use]
    pub fn forced(&self, group: &str, name: &str) -> Option<&VersionConstraint> {
        self.forced
            .iter()
            .rev()
            .find(|(module, _)| module.group() == group && module.name() == name)
            .map(|(_, version)| version)
    }

    #[must_use]
    pub fn capability_rules(&self) -> &[CapabilityRule] {
        &self.capabilities
    }

    #[must_use]
    pub fn fails_on(&self, failure: FailOn) -> bool {
        self.fail_on.contains(&failure)
            || (failure != FailOn::VersionConflict && self.fail_on.contains(&FailOn::NonReproducibleResolution))
    }

    pub fn substitute(
        &self,
        requested: ComponentRequest<'_>,
        version: impl Fn(&VersionConstraint) -> bool,
    ) -> Option<(usize, &Substitution, bool)> {
        let same = |module: &Module, group: &str, name: &str| module.group() == group && module.name() == name;
        self.substitutions
            .iter()
            .enumerate()
            .fold(None, |chosen, (index, substitution)| {
                let matched = match (requested, &substitution.substituted) {
                    (ComponentRequest::Module { group, name }, ComponentSelector::Module(module)) => {
                        same(module, group, name)
                    }
                    (
                        ComponentRequest::Module { group, name },
                        ComponentSelector::Version {
                            module,
                            version: expected,
                        },
                    ) => same(module, group, name) && version(expected),
                    (ComponentRequest::Project(project), ComponentSelector::Project(expected)) => project == *expected,
                    _ => false,
                };
                if !matched {
                    return chosen;
                }
                let force = match (&substitution.substituted, &substitution.target) {
                    (ComponentSelector::Module(module), Substitute::Module { module: target, .. }) => module == target,
                    _ => false,
                };
                Some((
                    index,
                    substitution,
                    chosen.is_some_and(|(_, _, forced)| forced) || force,
                ))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub(crate) source: Module,
    pub(crate) target: Module,
}

#[derive(Debug, Default)]
pub struct Strategies {
    pub(crate) configurations: TiVec<ConfigurationId, ResolutionStrategy>,
    pub(crate) replacements: TiVec<ProjectId, Vec<Replacement>>,
    pub(crate) locking: TiVec<ProjectId, Locking>,
    pub(crate) components: TiVec<ProjectId, Vec<ComponentRule>>,
    pub(crate) jvm_ecosystem: TiVec<ProjectId, bool>,
    pub(crate) schemas: TiVec<ProjectId, AttributeSchema>,
    pub(crate) transforms: TiVec<ProjectId, Vec<Transform>>,
    pub(crate) contents: TiVec<ProjectId, (Vec<Content>, Vec<Exclusive>)>,
}

impl Strategies {
    #[must_use]
    pub fn strategy(&self, configuration: ConfigurationId) -> &ResolutionStrategy {
        &self.configurations[configuration]
    }

    #[must_use]
    pub fn schema(&self, project: ProjectId) -> Option<&AttributeSchema> {
        self.schemas.get(project)
    }

    #[must_use]
    pub fn repository_content(&self, project: ProjectId) -> (&[Content], &[Exclusive]) {
        self.contents
            .get(project)
            .map_or((&[], &[]), |(contents, exclusive)| (contents, exclusive))
    }

    #[must_use]
    pub fn transforms(&self, project: ProjectId) -> &[Transform] {
        self.transforms.get(project).map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn has_jvm_ecosystem(&self, project: ProjectId) -> bool {
        self.jvm_ecosystem.get(project).copied().unwrap_or(false)
    }

    fn rules(&self, project: ProjectId, group: &str, name: &str) -> impl Iterator<Item = &ComponentRule> {
        self.components
            .get(project)
            .into_iter()
            .flatten()
            .filter(move |rule| matches(&rule.pattern, group, name))
    }

    pub fn owners(&self, project: ProjectId, group: &str, name: &str) -> impl Iterator<Item = &PlatformOwner> {
        self.rules(project, group, name).flat_map(|rule| &rule.owners)
    }

    pub fn details(&self, project: ProjectId, group: &str, name: &str) -> impl Iterator<Item = &ComponentDetails> {
        self.rules(project, group, name).map(|rule| &rule.details)
    }

    #[must_use]
    pub fn locking(&self, project: ProjectId) -> &Locking {
        &self.locking[project]
    }

    #[must_use]
    pub fn is_locked(&self, project: ProjectId, configuration: ConfigurationId) -> bool {
        self.configurations[configuration]
            .locking
            .unwrap_or(self.locking[project].all)
    }

    #[must_use]
    pub fn replacement(&self, project: ProjectId, group: &str, name: &str) -> Option<&Module> {
        self.replacements[project]
            .iter()
            .find(|replacement| replacement.source.group() == group && replacement.source.name() == name)
            .map(|replacement| &replacement.target)
    }
}
