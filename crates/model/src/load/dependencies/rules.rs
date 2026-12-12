use std::time::Duration;

use super::{
    ArtifactSelection, AttributeValue, CapabilityRequest, Deserialize, Error, FailOn, IndexMap, NotationError,
    PlatformCategory, Spanned, capability,
};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct StrategyFile {
    #[serde(default)]
    pub force: Vec<Spanned<String>>,
    #[serde(default)]
    pub fail_on: Vec<FailOn>,
    #[serde(default)]
    pub substitute: Vec<SubstitutionFile>,
    #[serde(default)]
    pub each_dependency: Vec<EachDependencyFile>,
    #[serde(default)]
    pub component_selection: Vec<ComponentSelectionFile>,
    #[serde(default, with = "humantime_serde")]
    pub cache_dynamic_versions_for: Option<Duration>,
    #[serde(default, with = "humantime_serde")]
    pub cache_changing_modules_for: Option<Duration>,
    #[serde(default)]
    pub prefer_project_modules: bool,
    #[serde(default)]
    pub capabilities: Vec<CapabilityRuleFile>,
    pub dependency_locking: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct CapabilityRuleTable {
    pub capability: Option<Spanned<String>>,
    #[serde(default)]
    pub select_highest_version: bool,
    pub select: Option<Spanned<String>>,
    pub variant: Option<String>,
    pub because: Option<String>,
}

#[derive(Debug)]
pub enum CapabilityChoice {
    Highest,
    Select {
        select: Spanned<String>,
        variant: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "CapabilityRuleTable")]
pub struct CapabilityRuleFile {
    pub capability: Option<Spanned<String>>,
    pub choice: CapabilityChoice,
    pub because: Option<String>,
}

#[derive(Debug, Error)]
pub enum CapabilityRuleProblem {
    #[error("A capability rule declares exactly one of 'select-highest-version' or 'select'.")]
    Choice,
    #[error("A capability rule declares 'variant' only together with 'select'.")]
    Variant,
}

impl TryFrom<CapabilityRuleTable> for CapabilityRuleFile {
    type Error = CapabilityRuleProblem;

    fn try_from(table: CapabilityRuleTable) -> Result<Self, CapabilityRuleProblem> {
        let choice = match (table.select_highest_version, table.select, table.variant) {
            (true, None, None) => CapabilityChoice::Highest,
            (true, None, Some(_)) => return Err(CapabilityRuleProblem::Variant),
            (false, Some(select), variant) => CapabilityChoice::Select { select, variant },
            (true, Some(_), _) | (false, None, _) => return Err(CapabilityRuleProblem::Choice),
        };
        Ok(Self {
            capability: table.capability,
            choice,
            because: table.because,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct SubstitutionTable {
    pub module: Option<Spanned<String>>,
    pub project: Option<Spanned<String>>,
    pub using: Option<Spanned<String>>,
    pub using_project: Option<Spanned<String>>,
    #[serde(default)]
    pub attributes: IndexMap<String, AttributeValue>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub platform: bool,
    #[serde(default)]
    pub enforced_platform: bool,
    pub classifier: Option<String>,
    pub artifacts: Option<ArtifactChoice>,
    pub because: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ComponentSelectionFile {
    pub module: Spanned<String>,
    pub reject: Vec<String>,
    pub because: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct EachDependencyFile {
    pub module: Spanned<String>,
    pub use_version: Option<String>,
    pub use_target: Option<Spanned<String>>,
    pub because: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtifactChoice {
    WithoutClassifier,
    WithoutSelectors,
}

#[derive(Debug)]
pub enum SelectorFile {
    Module(Spanned<String>),
    Project(Spanned<String>),
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "SubstitutionTable")]
pub struct SubstitutionFile {
    pub substituted: SelectorFile,
    pub target: SelectorFile,
    pub attributes: Vec<(String, AttributeValue)>,
    pub category: Option<PlatformCategory>,
    pub capabilities: Vec<CapabilityRequest>,
    pub artifacts: ArtifactSelection,
    pub because: Option<String>,
}

#[derive(Debug, Error)]
pub enum SubstitutionProblem {
    #[error("A substitution declares exactly one of 'module' or 'project'.")]
    Substituted,
    #[error("A substitution declares exactly one of 'using' or 'using-project'.")]
    Target,
    #[error("A substitution target declares at most one of 'attributes', 'platform' or 'enforced-platform'.")]
    Category,
    #[error("A substitution declares at most one of 'classifier' or 'artifacts'.")]
    Artifacts,
    #[error(
        "Only a 'using' module target declares 'attributes', 'capabilities', 'features', a platform or artifact selectors."
    )]
    Project,
    #[error(transparent)]
    Notation(#[from] NotationError),
}

impl TryFrom<SubstitutionTable> for SubstitutionFile {
    type Error = SubstitutionProblem;

    fn try_from(table: SubstitutionTable) -> Result<Self, SubstitutionProblem> {
        let selector = |module, project, problem| match (module, project) {
            (Some(module), None) => Ok(SelectorFile::Module(module)),
            (None, Some(project)) => Ok(SelectorFile::Project(project)),
            _ => Err(problem),
        };
        let category = match (table.platform, table.enforced_platform, table.attributes.is_empty()) {
            (false, false, _) => None,
            (true, false, true) => Some(PlatformCategory::Regular),
            (false, true, true) => Some(PlatformCategory::Enforced),
            _ => return Err(SubstitutionProblem::Category),
        };
        let artifacts = match (table.classifier, table.artifacts) {
            (None, None) => ArtifactSelection::Kept,
            (Some(classifier), None) => ArtifactSelection::Jar(Some(classifier)),
            (None, Some(ArtifactChoice::WithoutClassifier)) => ArtifactSelection::Jar(None),
            (None, Some(ArtifactChoice::WithoutSelectors)) => ArtifactSelection::Without,
            (Some(_), Some(_)) => return Err(SubstitutionProblem::Artifacts),
        };
        let capabilities = table
            .capabilities
            .iter()
            .map(|notation| capability(notation).map(CapabilityRequest::Specific))
            .chain(
                table
                    .features
                    .into_iter()
                    .map(|feature| Ok(CapabilityRequest::Feature(feature))),
            )
            .try_fold(Vec::new(), |mut unique, request| {
                let request = request?;
                if !unique.contains(&request) {
                    unique.push(request);
                }
                Ok::<_, NotationError>(unique)
            })?;
        let attributes = table.attributes.into_iter().collect::<Vec<_>>();
        let detailed = !attributes.is_empty()
            || category.is_some()
            || !capabilities.is_empty()
            || artifacts != ArtifactSelection::Kept;
        if detailed && table.using_project.is_some() {
            return Err(SubstitutionProblem::Project);
        }
        Ok(Self {
            substituted: selector(table.module, table.project, SubstitutionProblem::Substituted)?,
            target: selector(table.using, table.using_project, SubstitutionProblem::Target)?,
            attributes,
            category,
            capabilities,
            artifacts,
            because: table.because,
        })
    }
}
