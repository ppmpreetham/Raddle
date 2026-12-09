use indexmap::IndexMap;
use serde::Deserialize;
use toml::Spanned;

use super::{AttributeValue, StrategyFile, Usage};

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
        self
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
