use std::{io, path::PathBuf};

use raddle_model::IDENTIFIER_PATTERN;
use thiserror::Error;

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
    #[error("Could not parse file '{}'.", .path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: roxmltree::Error,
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

#[derive(Debug, Error)]
pub enum Reason {
    #[error("{0} cannot be empty.")]
    Empty(&'static str),
    #[error("{field} ({value}) is not a valid Maven identifier ({IDENTIFIER_PATTERN}).")]
    Identifier { field: &'static str, value: String },
    #[error("{field} cannot contain ISO control character '\\u{code:04x}'.")]
    Control { field: &'static str, code: u32 },
    #[error("{field} cannot contain '{character}'.")]
    Character { field: &'static str, character: char },
    #[error("artifact file does not exist: '{}'", .0.display())]
    Missing(PathBuf),
    #[error("artifact file is a directory: '{}'", .0.display())]
    Directory(PathBuf),
}
