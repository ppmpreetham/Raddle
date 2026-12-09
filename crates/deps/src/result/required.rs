use std::{collections::VecDeque, fmt};

use raddle_model::{Build, ConfigurationId};
use raddle_text::prefixed;
use smallvec::SmallVec;
use thiserror::Error;

use super::{
    builder::{ComponentId, EdgeId, Resolution},
    config::{CAUSE_INDENT, CAUSE_OFFSET, CAUSE_STEP},
    error::Failure,
};

pub fn failed(build: &Build, configuration: ConfigurationId, failures: Box<[Required]>) -> ResolveError {
    ResolveError::Failed {
        configuration: build
            .configurations()
            .get(configuration)
            .display(build.projects())
            .to_string()
            .into_boxed_str(),
        failures,
    }
}

pub fn single(failure: Failure) -> Box<[Required]> {
    Box::from([Required {
        failure,
        paths: Box::default(),
    }])
}

pub fn failures<'r>(
    resolution: Resolution<'r>,
    build: &Build,
    configuration: ConfigurationId,
) -> Result<Resolution<'r>, Box<[Required]>> {
    let project = build.configurations().get(configuration).project();
    let root = build.projects().display(project).to_string();
    resolution.into_failures(|resolution, index| paths(resolution, index, &root))
}

fn failing<'s>(resolution: &'s Resolution<'_>) -> impl Iterator<Item = (EdgeId, usize)> + 's {
    resolution
        .nodes()
        .flat_map(move |(node, _)| resolution.edges(node))
        .filter_map(move |edge| Some((edge, resolution.failure(edge)?)))
}

fn paths(resolution: &Resolution<'_>, index: usize, root: &str) -> Box<[String]> {
    let mut starts = SmallVec::<[ComponentId; 4]>::new();
    failing(resolution)
        .filter(|&(_, failure)| failure == index)
        .for_each(|(edge, _)| {
            let origin = resolution.origin(edge);
            if !starts.contains(&origin) {
                starts.push(origin);
            }
        });
    starts
        .into_iter()
        .filter_map(|start| {
            let chain = chain(resolution, start);
            let (_, rest) = chain.split_first()?;
            Some(rest.iter().fold(root.to_owned(), |mut path, &component| {
                path.push_str(" > ");
                path.push_str(&resolution.component_display(component).to_string());
                path
            }))
        })
        .collect()
}

fn chain(resolution: &Resolution<'_>, start: ComponentId) -> Vec<ComponentId> {
    let mut predecessors: Vec<(ComponentId, Option<ComponentId>)> = vec![(start, None)];
    let mut queue = VecDeque::from([start]);
    while let Some(current) = queue.pop_front() {
        let mut dependents = resolution
            .incoming(current)
            .map(|edge: EdgeId| resolution.origin(edge))
            .peekable();
        if dependents.peek().is_none() {
            let mut chain = Vec::new();
            let mut walk = Some(current);
            while let Some(component) = walk {
                chain.push(component);
                walk = predecessors
                    .iter()
                    .find(|&&(known, _)| known == component)
                    .and_then(|&(_, previous)| previous);
            }
            return chain;
        }
        dependents.for_each(|next| {
            if !predecessors.iter().any(|&(known, _)| known == next) {
                predecessors.push((next, Some(current)));
                queue.push_back(next);
            }
        });
    }
    Vec::new()
}

#[derive(Debug)]
pub struct Required {
    pub failure: Failure,
    pub paths: Box<[String]>,
}

impl fmt::Display for Required {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.failure)?;
        if self.paths.is_empty() {
            return Ok(());
        }
        f.write_str("\nRequired by:")?;
        self.paths.iter().try_for_each(|path| write!(f, "\n    {path}"))
    }
}

impl std::error::Error for Required {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        std::error::Error::source(&self.failure)
    }
}

struct Causes<'a>(&'a [Required]);

impl fmt::Display for Causes<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|required| nested(f, required, std::error::Error::source(required), 1))
    }
}

fn nested(
    f: &mut fmt::Formatter<'_>,
    message: &dyn fmt::Display,
    source: Option<&(dyn std::error::Error + 'static)>,
    level: usize,
) -> fmt::Result {
    let (head, tail) = (level * CAUSE_STEP - CAUSE_OFFSET, level * CAUSE_STEP);
    let indent = CAUSE_INDENT.get(..tail).unwrap_or(CAUSE_INDENT);
    write!(f, "\n{:head$}> {}", "", prefixed(message, indent))?;
    source.map_or(Ok(()), |source| nested(f, source, source.source(), level + 1))
}

#[derive(Debug, Error)]
pub enum ResolveError {
    #[error("Could not resolve all files for {configuration}.{}", Causes(.failures))]
    Failed {
        configuration: Box<str>,
        failures: Box<[Required]>,
    },
    #[error("Resolving dependency {configuration} is not allowed as it is defined as 'canBeResolved=false'.")]
    Unresolvable { configuration: String },
    #[error("{0}")]
    Verification(#[from] VerificationError),
    #[error("{0}")]
    Unverified(String),
}

#[derive(Debug, Error)]
pub enum VerificationError {
    #[error("Unable to read dependency verification metadata")]
    Unreadable,
    #[error("Invalid dependency verification metadata file: Missing attribute: {0}")]
    Missing(&'static str),
    #[error("Invalid dependency verification metadata file: {0}")]
    Pattern(#[from] regex::Error),
    #[error("Writing dependency verification metadata with pgp keys or key servers is not supported")]
    Keys,
    #[error(
        "Generating a file with signature verification requires at least one checksum type (sha256 or sha512) as fallback."
    )]
    PgpFallback,
    #[error(
        "The following trusted GPG IDs are not in a minimum 160-bit fingerprint format (For more on this, please refer to https://docs.gradle.org/current/userguide/securing_dependencies.html#sec:understanding-signature-verification in the Gradle documentation.):\n  - '{0}'"
    )]
    ShortKey(String),
    #[error(
        "No enum constant org.gradle.api.internal.artifacts.verification.verifier.DependencyVerificationConfiguration.KeyringFormat.{0}"
    )]
    KeyringFormat(String),
    #[error("Generating pgp verification metadata is not supported")]
    Pgp,
    #[error("Unable to write dependency verification metadata")]
    Unwritable,
}

impl From<(Failure, Box<[String]>)> for Required {
    fn from((failure, paths): (Failure, Box<[String]>)) -> Self {
        Self { failure, paths }
    }
}
