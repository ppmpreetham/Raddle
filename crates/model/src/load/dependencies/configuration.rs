use std::collections::BTreeMap;

use indexmap::IndexMap;
use serde::Deserialize;
use toml::Spanned;

use super::{
    AttributeValue, Compatibility, ConfigurationNoun, Exclude, Feature, JavaVersion, Name, StrategyFile, Usage,
    config::{COMPILE_CLASSPATH, RUNTIME_CLASSPATH, TEST_COMPILE_CLASSPATH, TEST_RUNTIME_CLASSPATH},
};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Consistency {
    UseCompileClasspathVersions,
    UseRuntimeClasspathVersions,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct JavaFile {
    pub consistent_resolution: Option<Consistency>,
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

impl Consistency {
    const fn links(self) -> [(&'static str, &'static str); 3] {
        match self {
            Self::UseCompileClasspathVersions => [
                (RUNTIME_CLASSPATH, COMPILE_CLASSPATH),
                (TEST_RUNTIME_CLASSPATH, TEST_COMPILE_CLASSPATH),
                (TEST_COMPILE_CLASSPATH, COMPILE_CLASSPATH),
            ],
            Self::UseRuntimeClasspathVersions => [
                (COMPILE_CLASSPATH, RUNTIME_CLASSPATH),
                (TEST_COMPILE_CLASSPATH, TEST_RUNTIME_CLASSPATH),
                (TEST_RUNTIME_CLASSPATH, RUNTIME_CLASSPATH),
            ],
        }
    }

    pub(crate) fn apply(self, configurations: &mut BTreeMap<Name<ConfigurationNoun>, ConfigurationFile>) {
        self.links().into_iter().for_each(|(name, source)| {
            if let Some((_, file)) = configurations.iter_mut().find(|(known, _)| known.as_str() == name) {
                file.consistent_with(source);
            }
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Consumable,
    Resolvable,
    DependencyScope,
    ResolvableDependencyScope,
}

impl Role {
    const fn usage(self) -> Usage {
        let (resolvable, consumable, declarable) = match self {
            Self::Consumable => (false, true, false),
            Self::Resolvable => (true, false, false),
            Self::DependencyScope => (false, false, true),
            Self::ResolvableDependencyScope => (true, false, true),
        };
        Usage {
            resolvable,
            consumable,
            declarable,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ConfigurationFile {
    pub description: Option<String>,
    #[serde(default)]
    pub extends_from: Vec<Spanned<String>>,
    pub transitive: Option<bool>,
    pub role: Option<Role>,
    pub can_be_resolved: Option<bool>,
    pub can_be_consumed: Option<bool>,
    pub can_be_declared: Option<bool>,
    #[serde(default)]
    pub artifacts: Vec<Spanned<String>>,
    pub resolution_strategy: Option<StrategyFile>,
    #[serde(default)]
    pub attributes: IndexMap<String, AttributeValue>,
    pub resolve_consistently_with: Option<Spanned<String>>,
    #[serde(default)]
    pub exclude: Vec<Exclude>,
    pub target_jvm_from: Option<Spanned<String>>,
}

impl ConfigurationFile {
    pub(crate) fn configure(mut self, configuration: Self) -> Self {
        let Self {
            description,
            extends_from,
            transitive,
            role,
            can_be_resolved,
            can_be_consumed,
            can_be_declared,
            artifacts,
            resolution_strategy,
            attributes,
            resolve_consistently_with,
            exclude,
            target_jvm_from,
        } = configuration;
        self.description = description.or(self.description);
        self.extends_from.extend(extends_from);
        self.transitive = transitive.or(self.transitive);
        self.role = self.role.or(role);
        self.can_be_resolved = can_be_resolved.or(self.can_be_resolved);
        self.can_be_consumed = can_be_consumed.or(self.can_be_consumed);
        self.can_be_declared = can_be_declared.or(self.can_be_declared);
        self.artifacts.extend(artifacts);
        self.resolution_strategy = resolution_strategy.or(self.resolution_strategy);
        self.attributes.extend(attributes);
        self.resolve_consistently_with = resolve_consistently_with.or(self.resolve_consistently_with);
        self.exclude.extend(exclude);
        self.target_jvm_from = target_jvm_from.or(self.target_jvm_from);
        self
    }

    fn consistent_with(&mut self, source: &str) {
        self.resolve_consistently_with = Some(Spanned::new(0..0, source.to_owned()));
    }

    pub(crate) fn usage(&self) -> Result<Usage, (&'static str, bool)> {
        let requested = [
            ("setCanBeResolved", self.can_be_resolved),
            ("setCanBeConsumed", self.can_be_consumed),
            ("setCanBeDeclared", self.can_be_declared),
        ];
        let Some(role) = self.role else {
            let [resolvable, consumable, declarable] = requested.map(|(_, value)| value.unwrap_or(true));
            return Ok(Usage {
                resolvable,
                consumable,
                declarable,
            });
        };
        let usage = role.usage();
        let locked = [usage.resolvable, usage.consumable, usage.declarable];
        requested
            .into_iter()
            .zip(locked)
            .find_map(|((method, value), locked)| value.filter(|&value| value != locked).map(|value| (method, value)))
            .map_or(Ok(usage), Err)
    }
}
