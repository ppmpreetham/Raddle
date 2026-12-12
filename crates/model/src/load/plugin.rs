use serde::Deserialize;
use strum::{Display, EnumIter, EnumString};

use super::{
    Compatibility, JavaVersion,
    config::{BASE_EXTENSION, BUILD_RULE_DESCRIPTION, CLEAN_RULE_DESCRIPTION, JAVA_EXTENSION, SOURCE_SETS_EXTENSION},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Convention {
    CleanRule,
    IntegrationStatus,
    JvmEcosystem,
    JavaExtension,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString, EnumIter, Display)]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum Plugin {
    Base,
    JvmEcosystem,
    Java,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Feature {
    JavadocJar,
    SourcesJar,
}

#[derive(Debug, Clone, Copy)]
pub struct Conventions<'a> {
    pub compatibility: Compatibility,
    pub name: &'a str,
    pub version: &'a str,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct JavaFile {
    source_compatibility: Option<JavaVersion>,
    target_compatibility: Option<JavaVersion>,
    #[serde(default)]
    with_javadoc_jar: bool,
    #[serde(default)]
    with_sources_jar: bool,
}

impl JavaFile {
    pub(crate) const fn compatibility(&self) -> Compatibility {
        Compatibility {
            source: self.source_compatibility,
            target: self.target_compatibility,
        }
    }

    pub(crate) fn features(&self) -> impl Iterator<Item = Feature> {
        [
            (Feature::JavadocJar, self.with_javadoc_jar),
            (Feature::SourcesJar, self.with_sources_jar),
        ]
        .into_iter()
        .filter_map(|(feature, enabled)| enabled.then_some(feature))
    }
}

impl Plugin {
    pub(crate) const fn rules(self) -> &'static [&'static str] {
        match self {
            Self::Base => &[CLEAN_RULE_DESCRIPTION, BUILD_RULE_DESCRIPTION],
            Self::JvmEcosystem | Self::Java => &[],
        }
    }

    pub(crate) const fn applied(self) -> &'static [Self] {
        match self {
            Self::Base => &[Self::Base],
            Self::JvmEcosystem => &[Self::JvmEcosystem],
            Self::Java => &[Self::Base, Self::JvmEcosystem, Self::Java],
        }
    }

    pub(crate) const fn extension(self) -> &'static str {
        match self {
            Self::Base => BASE_EXTENSION,
            Self::JvmEcosystem => SOURCE_SETS_EXTENSION,
            Self::Java => JAVA_EXTENSION,
        }
    }

    pub(crate) const fn applies(self, convention: Convention) -> bool {
        match (self, convention) {
            (Self::Base, Convention::CleanRule | Convention::IntegrationStatus)
            | (Self::JvmEcosystem, Convention::JvmEcosystem)
            | (Self::Java, Convention::JavaExtension) => true,
            (Self::Base, Convention::JvmEcosystem | Convention::JavaExtension)
            | (
                Self::JvmEcosystem,
                Convention::CleanRule | Convention::IntegrationStatus | Convention::JavaExtension,
            )
            | (Self::Java, Convention::CleanRule | Convention::IntegrationStatus | Convention::JvmEcosystem) => false,
        }
    }
}
