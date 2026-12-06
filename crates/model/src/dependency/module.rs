use std::{fmt, str::FromStr};

use serde::Deserialize;

use super::{
    NotationError, RichVersion, VersionConstraint,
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

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exclude {
    group: Option<String>,
    module: Option<String>,
}

impl Exclude {
    #[must_use]
    pub const fn new(group: Option<String>, module: Option<String>) -> Self {
        Self { group, module }
    }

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
pub struct ModuleDependency {
    module: Module,
    version: VersionConstraint,
    classifier: Option<String>,
    extension: Option<String>,
    transitive: bool,
    changing: bool,
    excludes: Vec<Exclude>,
}

impl ModuleDependency {
    #[must_use]
    pub const fn module(&self) -> &Module {
        &self.module
    }

    #[must_use]
    pub const fn version(&self) -> &VersionConstraint {
        &self.version
    }

    #[must_use]
    pub fn classifier(&self) -> Option<&str> {
        self.classifier.as_deref()
    }

    #[must_use]
    pub fn extension(&self) -> Option<&str> {
        self.extension.as_deref()
    }

    #[must_use]
    pub const fn is_transitive(&self) -> bool {
        self.transitive
    }

    #[must_use]
    pub const fn is_changing(&self) -> bool {
        self.changing
    }

    #[must_use]
    pub fn excludes(&self) -> &[Exclude] {
        &self.excludes
    }

    pub(crate) fn into_target(self) -> (Module, VersionConstraint) {
        (self.module, self.version)
    }

    pub(crate) fn configured(
        mut self,
        (transitive, changing): (Option<bool>, bool),
        excludes: Vec<Exclude>,
        version: Option<RichVersion>,
    ) -> Self {
        self.transitive = transitive.unwrap_or(self.transitive);
        self.changing = changing;
        self.excludes.extend(excludes);
        if let Some(rich) = version {
            self.version = self.version.configured(rich);
        }
        self
    }
}

impl fmt::Display for ModuleDependency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.module)?;
        if self.version.is_empty() {
            return Ok(());
        }
        write!(f, "{MODULE_SEPARATOR}{}", self.version)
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
            classifier,
            transitive: extension.is_none(),
            extension: extension.map(str::to_owned),
            changing: false,
            excludes: Vec::new(),
        })
    }
}
