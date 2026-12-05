use strum::{Display, EnumIter, EnumString};

use super::config::{BUILD_RULE_DESCRIPTION, CLEAN_RULE_DESCRIPTION};

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString, EnumIter, Display)]
#[strum(serialize_all = "kebab-case")]
pub enum Plugin {
    Base,
}

impl Plugin {
    #[must_use]
    pub const fn rules(self) -> &'static [&'static str] {
        match self {
            Self::Base => &[CLEAN_RULE_DESCRIPTION, BUILD_RULE_DESCRIPTION],
        }
    }

    pub(crate) const fn has_clean_rule(self) -> bool {
        match self {
            Self::Base => true,
        }
    }

    pub(crate) const fn has_integration_status(self) -> bool {
        match self {
            Self::Base => true,
        }
    }
}
