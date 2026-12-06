use super::{Deserialize, Error, FailOn, Spanned};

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
    #[serde(rename = "because")]
    pub _because: Option<String>,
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
}

#[derive(Debug, Error)]
pub enum SubstitutionProblem {
    #[error("A substitution declares exactly one of 'module' or 'project'.")]
    Substituted,
    #[error("A substitution declares exactly one of 'using' or 'using-project'.")]
    Target,
}

impl TryFrom<SubstitutionTable> for SubstitutionFile {
    type Error = SubstitutionProblem;

    fn try_from(table: SubstitutionTable) -> Result<Self, SubstitutionProblem> {
        let selector = |module, project, problem| match (module, project) {
            (Some(module), None) => Ok(SelectorFile::Module(module)),
            (None, Some(project)) => Ok(SelectorFile::Project(project)),
            _ => Err(problem),
        };
        Ok(Self {
            substituted: selector(table.module, table.project, SubstitutionProblem::Substituted)?,
            target: selector(table.using, table.using_project, SubstitutionProblem::Target)?,
        })
    }
}
