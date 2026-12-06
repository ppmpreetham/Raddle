use std::{fmt, path::PathBuf};

use thiserror::Error;

pub struct Locations<'a>(pub &'a [PathBuf]);

impl fmt::Display for Locations<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return Ok(());
        }
        f.write_str("\nSearched in the following locations:")?;
        self.0
            .iter()
            .try_for_each(|location| write!(f, "\n  - {}", location.display()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Failure {
    #[error("{0}")]
    Local(String),
    #[error("Could not find {notation}.{}", Locations(.locations))]
    NotFound { notation: String, locations: Vec<PathBuf> },
    #[error("Could not find any matches for {notation} as no versions of {module} are available.{}", Locations(.locations))]
    NoVersions {
        notation: String,
        module: String,
        locations: Vec<PathBuf>,
    },
    #[error("Could not find any version that matches {notation}.")]
    NoMatch { notation: String },
    #[error("Could not parse POM {}: its relocations or imports never end.", .path.display())]
    Cycle { path: PathBuf },
    #[error("Could not parse POM {}: {message}", .path.display())]
    Pom { path: PathBuf, message: String },
    #[error("Could not find {file} ({notation}).{}", Locations(.locations))]
    Artifact {
        file: String,
        notation: String,
        locations: Vec<PathBuf>,
    },
}

#[derive(Debug, Error)]
pub enum ResolveError {
    #[error("Could not resolve all files for {configuration}.")]
    Failed {
        configuration: String,
        #[source]
        failure: Failure,
    },
    #[error("Resolving dependency {configuration} is not allowed as it is defined as 'canBeResolved=false'.")]
    Unresolvable { configuration: String },
}
