use serde::Deserialize;

use typed_index_collections::TiVec;

use super::{ConfigurationId, Module, ProjectId, VersionConstraint};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailOn {
    VersionConflict,
    DynamicVersions,
    ChangingVersions,
    NonReproducibleResolution,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentSelector {
    Module(Module),
    Version { module: Module, version: VersionConstraint },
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
}

#[derive(Debug, Default)]
pub struct ResolutionStrategy {
    pub(crate) forced: Vec<(Module, VersionConstraint)>,
    pub(crate) fail_on: Vec<FailOn>,
    pub(crate) substitutions: Vec<Substitution>,
}

#[derive(Debug, Clone, Copy)]
pub enum ComponentRequest<'a> {
    Module { group: &'a str, name: &'a str },
    Project(ProjectId),
}

impl ResolutionStrategy {
    #[must_use]
    pub fn forced(&self, group: &str, name: &str) -> Option<&VersionConstraint> {
        self.forced
            .iter()
            .rev()
            .find(|(module, _)| module.group() == group && module.name() == name)
            .map(|(_, version)| version)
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
    ) -> Option<(&Substitute, bool)> {
        let same = |module: &Module, group: &str, name: &str| module.group() == group && module.name() == name;
        self.substitutions.iter().fold(None, |chosen, substitution| {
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
            Some((&substitution.target, chosen.is_some_and(|(_, forced)| forced) || force))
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
}

impl Strategies {
    #[must_use]
    pub fn strategy(&self, configuration: ConfigurationId) -> &ResolutionStrategy {
        &self.configurations[configuration]
    }

    #[must_use]
    pub fn replacement(&self, project: ProjectId, group: &str, name: &str) -> Option<&Module> {
        self.replacements[project]
            .iter()
            .find(|replacement| replacement.source.group() == group && replacement.source.name() == name)
            .map(|replacement| &replacement.target)
    }
}
