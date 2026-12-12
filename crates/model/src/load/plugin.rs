use strum::{Display, EnumIter, EnumString};

use super::config::{BUILD_RULE_DESCRIPTION, CLEAN_RULE_DESCRIPTION};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Convention {
    CleanRule,
    IntegrationStatus,
    JvmEcosystem,
    JavaComponent,
    Publishing,
    MavenPublications,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString, EnumIter, Display)]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum Plugin {
    Base,
    JvmEcosystem,
    Java,
    Publishing,
    MavenPublish,
}

impl Plugin {
    pub(crate) const fn rules(self) -> &'static [&'static str] {
        match self {
            Self::Base => &[CLEAN_RULE_DESCRIPTION, BUILD_RULE_DESCRIPTION],
            Self::JvmEcosystem | Self::Java | Self::Publishing | Self::MavenPublish => &[],
        }
    }

    pub(crate) const fn applied(self) -> &'static [Self] {
        match self {
            Self::Base => &[Self::Base],
            Self::JvmEcosystem => &[Self::JvmEcosystem],
            Self::Java => &[Self::Base, Self::JvmEcosystem, Self::Java],
            Self::Publishing => &[Self::Publishing],
            Self::MavenPublish => &[Self::Publishing, Self::MavenPublish],
        }
    }

    pub(crate) const fn applies(self, convention: Convention) -> bool {
        match (self, convention) {
            (Self::Base, Convention::CleanRule | Convention::IntegrationStatus)
            | (Self::JvmEcosystem, Convention::JvmEcosystem)
            | (Self::Java, Convention::JavaComponent)
            | (Self::Publishing, Convention::Publishing)
            | (Self::MavenPublish, Convention::MavenPublications) => true,
            (Self::Base | Self::JvmEcosystem | Self::Java | Self::Publishing | Self::MavenPublish, _) => false,
        }
    }
}
