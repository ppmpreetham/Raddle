use std::{fmt, path::PathBuf};

use thiserror::Error;

use super::config::{PATH_SEPARATOR, RULE_REJECTED_VERSIONS, SIZE_LIMIT, UNMATCHED_VERSIONS};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Path(PathBuf),
    Url(String),
}

impl Location {
    pub fn file_name(&self) -> &str {
        match self {
            Self::Path(path) => path.file_name().and_then(|name| name.to_str()).unwrap_or_default(),
            Self::Url(url) => url.rsplit(PATH_SEPARATOR).next().unwrap_or_default(),
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(path) => write!(f, "{}", path.display()),
            Self::Url(url) => f.write_str(url),
        }
    }
}

pub struct Locations<'a>(pub &'a [Location]);

impl fmt::Display for Locations<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return Ok(());
        }
        f.write_str("\nSearched in the following locations:")?;
        self.0.iter().try_for_each(|location| write!(f, "\n  - {location}"))
    }
}

pub struct Unmatched<'a>(pub &'a str, pub &'a [String]);

impl fmt::Display for Unmatched<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(title, versions) = *self;
        if versions.is_empty() {
            return Ok(());
        }
        write!(f, "\n{title}:")?;
        versions.iter().take(SIZE_LIMIT).try_for_each(|version| {
            write!(
                f,
                "
  - {version}"
            )
        })?;
        match versions.len().checked_sub(SIZE_LIMIT) {
            Some(more) if more > 0 => write!(
                f,
                "
  - + {more} more"
            ),
            _ => Ok(()),
        }
    }
}

struct Requested<'a>(Option<&'a str>);

impl fmt::Display for Requested<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .map_or(Ok(()), |requested| write!(f, " (Requested: {requested})"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct Reason(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Failure {
    #[error(transparent)]
    Broken(Broken),
    #[error("Could not resolve {selector}.")]
    Resolving {
        selector: String,
        #[source]
        cause: Repository,
    },
    #[error("Could not resolve {selector}.")]
    Unlisted {
        selector: String,
        #[source]
        cause: Listing,
    },
    #[error("{0}")]
    Local(String),
    #[error(
        "Cannot select root node '{0}' as a variant. Configurations should not act as both a resolution root and a variant simultaneously. Be sure to mark configurations meant for resolution as canBeConsumed=false or use the 'resolvable(String)' configuration factory method to create them."
    )]
    RootVariant(String),
    #[error("Could not find {notation}.{}", Locations(.locations))]
    NotFound { notation: String, locations: Vec<Location> },
    #[error("Could not find any matches for {notation} as no versions of {module} are available.{}", Locations(.locations))]
    NoVersions {
        notation: String,
        module: String,
        locations: Vec<Location>,
    },
    #[error(
        "Could not find any version that matches {notation}.{}{}{}",
        Unmatched(UNMATCHED_VERSIONS, .unmatched),
        Unmatched(RULE_REJECTED_VERSIONS, .rejected),
        Locations(.locations)
    )]
    NoMatch {
        notation: String,
        unmatched: Box<[String]>,
        rejected: Box<[String]>,
        locations: Vec<Location>,
    },
    #[error("Could not resolve {selector}{}.", Requested(.requested.as_deref()))]
    Unresolved {
        selector: String,
        requested: Option<String>,
        #[source]
        reason: Reason,
    },
    #[error("No cached version available for offline mode")]
    Offline,
    #[error("Could not download {file} ({notation}): No cached version available for offline mode")]
    OfflineArtifact { file: String, notation: String },
    #[error("Invalid lock state for lock file specified in '{}'. Line: '{line}'", .path.display())]
    LockFileLine { path: PathBuf, line: String },
    #[error("Invalid lock state for {owner}")]
    LockState {
        owner: String,
        #[source]
        reason: Reason,
    },
    #[error("Could not find {file} ({notation}).{}", Locations(.locations))]
    Artifact {
        file: String,
        notation: String,
        locations: Vec<Location>,
    },
    #[error("{0}")]
    Selection(String),
    #[error("{message}")]
    Transform {
        message: String,
        #[source]
        execution: Execution,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct Execution {
    pub message: String,
    #[source]
    pub reason: Reason,
}

impl Failure {
    #[must_use]
    pub fn offline_version(self, notation: impl FnOnce() -> String) -> Self {
        self.offline(notation, "No cached version of")
    }

    #[must_use]
    pub fn offline_listing(self, notation: impl FnOnce() -> String) -> Self {
        self.offline(notation, "No cached version listing for")
    }

    #[must_use]
    pub fn resolving(self, selector: impl Fn() -> String) -> Self {
        match self {
            Self::Broken(cause) => Self::Resolving {
                selector: selector(),
                cause: Repository {
                    selector: selector(),
                    cause,
                },
            },
            other => other,
        }
    }

    #[must_use]
    pub fn listing(self, module: impl FnOnce() -> String, selector: impl FnOnce() -> String) -> Self {
        match self {
            Self::Broken(cause) => Self::Unlisted {
                selector: selector(),
                cause: Listing {
                    module: module(),
                    cause,
                },
            },
            other => other,
        }
    }

    fn offline(self, notation: impl FnOnce() -> String, prefix: &str) -> Self {
        let Self::Offline = self else {
            return self;
        };
        let selector = notation();
        Self::Unresolved {
            reason: Reason(format!("{prefix} {selector} available for offline mode.")),
            selector,
            requested: None,
        }
    }
}

pub struct Listed<'a>(pub &'a [&'a str]);

impl fmt::Display for Listed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().enumerate().try_for_each(|(index, item)| {
            if index > 0 {
                f.write_str(", ")?;
            }
            f.write_str(item)
        })
    }
}

#[derive(Debug, Error)]
pub enum RuleError<'a> {
    #[error("{kind} '{base}' not defined in module {}:{}:{}", .coordinates.0, .coordinates.1, .coordinates.2)]
    Base {
        kind: &'static str,
        base: &'a str,
        coordinates: (&'a str, &'a str, &'a str),
    },
    #[error(
        "Unexpected status '{status}' specified for {}:{}:{}. Expected one of: [{}]",
        .coordinates.0, .coordinates.1, .coordinates.2, Listed(.scheme)
    )]
    Status {
        status: &'a str,
        scheme: &'a [&'a str],
        coordinates: (&'a str, &'a str, &'a str),
    },
    #[error(
        "Cannot add capability {group}:{name} with version {version} because it's already defined with version {defined}"
    )]
    Capability {
        group: &'a str,
        name: &'a str,
        version: &'a str,
        defined: &'a str,
    },
    #[error("Cannot add file {name} (url: {url}) because its url must use '/' as separator")]
    Separator { name: &'a str, url: &'a str },
    #[error("Cannot add file {name} (url: {url}) because it is already defined (url: {defined})")]
    Defined {
        name: &'a str,
        url: &'a str,
        defined: &'a str,
    },
}

#[derive(Debug, Error)]
pub enum IvyError<'d> {
    #[error("invalid conf {conf} for dependency: {}#{};{}", .revision.0, .revision.1, .revision.2)]
    Dependency {
        conf: &'d str,
        revision: (&'d str, &'d str, &'d str),
    },
    #[error("invalid conf {conf} for {}#{};{}", .revision.0, .revision.1, .revision.2)]
    Conf {
        conf: &'d str,
        revision: (&'d str, &'d str, &'d str),
    },
    #[error("missing info element")]
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Broken {
    #[error("Could not parse POM {}: its relocations or imports never end.", .path.display())]
    Cycle { path: PathBuf },
    #[error("Unable to load Maven meta-data from {location}.")]
    MavenMetadata { location: Location },
    #[error("Could not parse module metadata {}: {message}", .path.display())]
    ModuleMetadata { path: PathBuf, message: String },
    #[error("Could not parse Ivy file {}: {message}", .path.display())]
    IvyFile { path: PathBuf, message: String },
    #[error("Could not parse POM {}: {message}", .path.display())]
    Pom { path: PathBuf, message: String },
    #[error("Could not get resource '{url}'.")]
    Resource {
        url: String,
        #[source]
        reason: Reason,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("Could not resolve {selector}.")]
pub struct Repository {
    selector: String,
    #[source]
    cause: Broken,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("Failed to list versions for {module}.")]
pub struct Listing {
    module: String,
    #[source]
    cause: Broken,
}
