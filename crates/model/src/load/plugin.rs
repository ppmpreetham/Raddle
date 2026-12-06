use strum::{Display, EnumIter, EnumString};

use super::config::{BUILD_RULE_DESCRIPTION, CLEAN_RULE_DESCRIPTION};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Convention {
    CleanRule,
    IntegrationStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString, EnumIter, Display)]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum Plugin {
    Base,
}

impl Plugin {
    pub(crate) const fn rules(self) -> &'static [&'static str] {
        match self {
            Self::Base => &[CLEAN_RULE_DESCRIPTION, BUILD_RULE_DESCRIPTION],
        }
    }

    pub(crate) const fn applies(self, convention: Convention) -> bool {
        match (self, convention) {
            (Self::Base, Convention::CleanRule | Convention::IntegrationStatus) => true,
        }
    }
}
