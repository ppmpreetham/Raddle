use std::{fmt, str::FromStr};

use serde::Deserialize;

use super::{
    AttributeValue, Declared, NotationError, RichVersion, VersionConstraint,
    config::{ARTIFACT_SEPARATOR, MODULE_SEPARATOR},
};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Module {
    group: String,
    name: String,
}

impl Module {
    #[must_use]
    pub const fn new(group: String, name: String) -> Self {
        Self { group, name }
    }

    #[must_use]
    pub fn group(&self) -> &str {
        &self.group
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{MODULE_SEPARATOR}{}", self.group, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exclude {
    group: Option<String>,
    module: Option<String>,
}

impl Exclude {
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        self.group.as_deref()
    }

    #[must_use]
    pub fn module(&self) -> Option<&str> {
        self.module.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapabilityRequest {
    Specific(Module),
    Feature(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleDependency {
    module: Module,
    version: VersionConstraint,
    artifact: Option<String>,
    transitive: bool,
    changing: bool,
    endorse: bool,
    excludes: Vec<Exclude>,
    attributes: Vec<(String, AttributeValue)>,
    capabilities: Vec<CapabilityRequest>,
    reason: Option<String>,
}

impl ModuleDependency {
    pub(crate) fn declared(&self) -> Declared<'_> {
        Declared::Module {
            module: &self.module,
            version: &self.version,
            artifact: self.artifact.as_deref().map(|artifact| {
                let (classifier, extension) = artifact
                    .split_once(ARTIFACT_SEPARATOR)
                    .map_or((artifact, None), |(classifier, extension)| {
                        (classifier, Some(extension))
                    });
                (Some(classifier).filter(|classifier| !classifier.is_empty()), extension)
            }),
            transitive: self.transitive,
            changing: self.changing,
            endorse: self.endorse,
            excludes: &self.excludes,
            attributes: &self.attributes,
            capabilities: &self.capabilities,
            reason: self.reason.as_deref(),
        }
    }

    pub(crate) fn into_target(self) -> (Module, VersionConstraint) {
        (self.module, self.version)
    }

    pub(crate) fn into_constraint(self) -> (Module, VersionConstraint, Option<String>) {
        (self.module, self.version, self.reason)
    }

    pub(crate) fn requesting(
        mut self,
        attributes: Vec<(String, AttributeValue)>,
        capabilities: Vec<CapabilityRequest>,
        reason: Option<String>,
    ) -> Self {
        self.attributes = attributes;
        self.capabilities = capabilities;
        self.reason = reason;
        self
    }

    pub(crate) fn configured(
        mut self,
        (transitive, changing, endorse): (Option<bool>, bool, bool),
        excludes: Vec<Exclude>,
        version: Option<RichVersion>,
    ) -> Self {
        self.transitive = transitive.unwrap_or(self.transitive);
        self.changing = changing;
        self.endorse = endorse;
        self.excludes.extend(excludes);
        if let Some(rich) = version {
            self.version = self.version.configured(&rich);
        }
        self
    }
}

impl FromStr for ModuleDependency {
    type Err = NotationError;

    fn from_str(notation: &str) -> Result<Self, NotationError> {
        let invalid = || NotationError(notation.to_owned());
        let (coordinates, extension) = notation
            .split_once(ARTIFACT_SEPARATOR)
            .map_or((notation, None), |(coordinates, extension)| {
                (coordinates, Some(extension))
            });
        let mut parts = coordinates.split(MODULE_SEPARATOR);
        let mut part = || parts.next().filter(|part| !part.is_empty()).map(str::to_owned);
        let (Some(group), Some(name)) = (part(), part()) else {
            return Err(invalid());
        };
        let (version, classifier) = (part(), part());
        if parts.next().is_some() || extension.is_some_and(str::is_empty) {
            return Err(invalid());
        }
        Ok(Self {
            module: Module::new(group, name),
            version: VersionConstraint::parse(&version.unwrap_or_default()).ok_or_else(invalid)?,
            artifact: match (classifier, extension) {
                (None, None) => None,
                (classifier, None) => classifier,
                (classifier, Some(extension)) => Some(format!(
                    "{}{ARTIFACT_SEPARATOR}{extension}",
                    classifier.unwrap_or_default()
                )),
            },
            transitive: extension.is_none(),
            changing: false,
            endorse: false,
            excludes: Vec::new(),
            attributes: Vec::new(),
            capabilities: Vec::new(),
            reason: None,
        })
    }
}
