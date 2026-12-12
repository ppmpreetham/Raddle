use serde::Deserialize;
use strum::{Display, EnumIter, EnumString};
use typed_index_collections::TiSlice;

use super::{
    Action, Compatibility, Configurations, JavaVersion, ProjectId, Tasks,
    config::{
        BASE_EXTENSION, BUILD_RULE_DESCRIPTION, CLEAN_RULE_DESCRIPTION, JAVA_EXTENSION, SOURCE_SETS_EXTENSION,
        TARGET_JVM_INFERENCE,
    },
    java_home, java_version,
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

pub fn target_jvm(tasks: &Tasks, configurations: &mut Configurations, plugins: &TiSlice<ProjectId, Vec<Plugin>>) {
    let java = |project: ProjectId| {
        plugins[project]
            .iter()
            .any(|plugin| plugin.applies(Convention::JavaExtension))
    };
    let toolchain = plugins
        .keys()
        .any(java)
        .then(|| java_home().as_deref().and_then(java_version))
        .flatten();
    tasks.ids().filter(|&task| java(tasks.project(task))).for_each(|task| {
        let inferred = TARGET_JVM_INFERENCE
            .iter()
            .find(|(name, _)| tasks.path(task).name() == Some(*name));
        if let (Some((_, names)), Some(Action::JavaCompile(compile))) = (inferred, tasks.spec(task).action())
            && let Some(version) = compile.target_jvm(toolchain)
        {
            names
                .iter()
                .for_each(|name| configurations.target_jvm(tasks.project(task), name, version));
        }
    });
}
