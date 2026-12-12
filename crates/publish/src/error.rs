use std::{fmt, io, path::PathBuf};

use raddle_model::IDENTIFIER_PATTERN;
use thiserror::Error;

use super::config::{ARTIFACT_ID, CLASSIFIER_FIELD, EXTENSION_FIELD, GROUP_ID, VERSION_FIELD};

#[derive(Debug, Error)]
pub enum PublishError {
    #[error(transparent)]
    Generate(#[from] Failure),
    #[error("Failed to publish publication '{publication}' to repository '{repository}'")]
    Publish {
        publication: String,
        repository: String,
        #[source]
        cause: Failure,
    },
}

#[derive(Debug, Error)]
pub enum Failure {
    #[error("Could not write file '{}'.", .path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not read file '{}'.", .path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(
        "Publishing is not able to resolve a dependency on a project with multiple publications that have different coordinates.\nFound the following publications in {project}:{publications}"
    )]
    Coordinates { project: String, publications: String },
    #[error("{0}")]
    MavenLocal(String),
    #[error("Invalid publication '{publication}': {reason}")]
    Invalid { publication: String, reason: Reason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    ArtifactId,
    GroupId,
    Version,
    Extension,
    Classifier,
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ArtifactId => ARTIFACT_ID,
            Self::GroupId => GROUP_ID,
            Self::Version => VERSION_FIELD,
            Self::Extension => EXTENSION_FIELD,
            Self::Classifier => CLASSIFIER_FIELD,
        })
    }
}

#[derive(Debug, Error)]
pub enum Reason {
    #[error("{0} cannot be empty.")]
    Empty(Field),
    #[error("{0} cannot be an empty string. Use null instead.")]
    Blank(Field),
    #[error("{field} ({value}) is not a valid Maven identifier ({IDENTIFIER_PATTERN}).")]
    Identifier { field: Field, value: String },
    #[error("{field} cannot contain ISO control character '\\u{code:04x}'.")]
    Control { field: Field, code: u32 },
    #[error("{field} cannot contain '{character}'.")]
    Character { field: Field, character: char },
    #[error("artifact file does not exist: '{}'", .0.display())]
    Missing(PathBuf),
    #[error("artifact file is a directory: '{}'", .0.display())]
    Directory(PathBuf),
    #[error("multiple artifacts with the identical extension and classifier {0}.")]
    Duplicate(String),
}
