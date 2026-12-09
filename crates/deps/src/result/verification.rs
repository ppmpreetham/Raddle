mod digest;

pub use digest::{Digest, Kind};

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use regex::Regex;
use roxmltree::{Document, Node};

use super::{
    config::{DIGEST_BUFFER, HEX_DIGITS, VERIFICATION_FILE, VERIFICATION_PGP},
    error::VerificationError,
    xml::{children, flag},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Checksum,
    Missing,
    Deleted,
}

impl Problem {
    pub const fn is_compromised(self) -> bool {
        matches!(self, Self::Checksum | Self::Deleted)
    }
}

enum Matcher<'d> {
    Exact(&'d str),
    Pattern(Regex),
}

struct Trusted<'d> {
    group: Option<Matcher<'d>>,
    name: Option<Matcher<'d>>,
    version: Option<Matcher<'d>>,
    file: Option<Matcher<'d>>,
}

type Indexed<'d> = ((&'d str, &'d str, &'d str), Node<'d, 'd>);

pub struct Verification<'d> {
    components: Vec<Indexed<'d>>,
    verify_metadata: bool,
    trusted: Vec<Trusted<'d>>,
}

pub fn path(root: &Path) -> PathBuf {
    VERIFICATION_FILE
        .iter()
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

pub fn read(root: &Path) -> Result<Option<String>, VerificationError> {
    match fs::read_to_string(path(root)) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(VerificationError::Unreadable),
    }
}

pub fn parse(text: &str) -> Result<Document<'_>, VerificationError> {
    Document::parse(text).map_err(|_| VerificationError::Unreadable)
}

fn matcher<'d>(node: Node<'d, '_>, name: &str, regex: bool) -> Result<Option<Matcher<'d>>, regex::Error> {
    let pattern = |value| Regex::new(&format!("^(?:{value})$")).map(Matcher::Pattern);
    node.attribute(name)
        .map(|value| {
            if regex {
                pattern(value)
            } else {
                Ok(Matcher::Exact(value))
            }
        })
        .transpose()
}

fn trusted<'d>(node: Node<'d, '_>) -> Result<Trusted<'d>, VerificationError> {
    let regex = node
        .attribute("regex")
        .is_some_and(|regex| regex.eq_ignore_ascii_case("true"));
    Ok(Trusted {
        group: matcher(node, "group", regex)?,
        name: matcher(node, "name", regex)?,
        version: matcher(node, "version", regex)?,
        file: matcher(node, "file", regex)?,
    })
}

fn checked(root: Node<'_, '_>) -> Result<(), VerificationError> {
    let required = |node: Node<'_, '_>, names: &[&'static str]| {
        names
            .iter()
            .find(|name| node.attribute(**name).is_none())
            .map_or(Ok(()), |&name| Err(VerificationError::Missing(name)))
    };
    children(root, "components")
        .flat_map(|components| children(components, "component"))
        .try_for_each(|component| {
            required(component, &["group", "name", "version"])?;
            children(component, "artifact").try_for_each(|artifact| {
                required(artifact, &["name"])?;
                artifact
                    .children()
                    .filter(|checksum| Kind::parse(checksum.tag_name().name()).is_some())
                    .try_for_each(|checksum| required(checksum, &["value"]))
            })
        })
}

impl<'d> Verification<'d> {
    pub fn new(document: &'d Document<'d>) -> Result<Self, VerificationError> {
        let root = document.root_element();
        checked(root)?;
        let configuration = children(root, "configuration").next();
        let trusted = configuration
            .into_iter()
            .flat_map(|configuration| children(configuration, "trusted-artifacts"))
            .flat_map(|artifacts| children(artifacts, "trust"))
            .map(trusted)
            .collect::<Result<_, _>>()?;
        let mut components = children(root, "components")
            .flat_map(|components| children(components, "component"))
            .map(|component| {
                let attribute = |name| component.attribute(name).unwrap_or_default();
                ((attribute("group"), attribute("name"), attribute("version")), component)
            })
            .collect::<Vec<_>>();
        components.sort_by_key(|&(key, _)| key);
        Ok(Self {
            components,
            verify_metadata: flag(configuration, "verify-metadata", true),
            trusted,
        })
    }

    pub const fn verifies_metadata(&self) -> bool {
        self.verify_metadata
    }

    fn is_trusted(&self, (group, name, version): (&str, &str, &str), file: &str) -> bool {
        let matches = |matcher: &Option<Matcher<'_>>, value: &str| {
            matcher.as_ref().is_none_or(|matcher| match matcher {
                Matcher::Exact(expected) => *expected == value,
                Matcher::Pattern(pattern) => pattern.is_match(value),
            })
        };
        self.trusted.iter().any(|trusted| {
            matches(&trusted.group, group)
                && matches(&trusted.name, name)
                && matches(&trusted.version, version)
                && matches(&trusted.file, file)
        })
    }

    pub fn verify(&self, coordinates: (&str, &str, &str), file: &str, path: &Path) -> Option<Problem> {
        self.problem(coordinates, file, path)
            .filter(|_| !self.is_trusted(coordinates, file))
    }

    fn problem(&self, (group, name, version): (&str, &str, &str), file: &str, path: &Path) -> Option<Problem> {
        if !path.is_file() {
            return Some(Problem::Deleted);
        }
        let key = (group, name, version);
        let first = self.components.partition_point(|&(known, _)| known < key);
        let declared = self.components[first..]
            .iter()
            .take_while(|&&(known, _)| known == key)
            .flat_map(|&(_, component)| children(component, "artifact"))
            .find(|artifact| artifact.attribute("name") == Some(file));
        let mut checksums = declared
            .into_iter()
            .flat_map(|artifact| artifact.children())
            .filter_map(|checksum| Kind::parse(checksum.tag_name().name()).map(|kind| (kind, checksum)));
        if checksums.clone().next().is_none() {
            return Some(Problem::Missing);
        }
        let Some(digest) = Kind::digests(path, checksums.clone().map(|(kind, _)| kind)) else {
            return Some(Problem::Deleted);
        };
        checksums.find_map(|(kind, checksum)| {
            let actual = digest(kind)?;
            let accepted = checksum.attribute("value").is_some_and(|value| actual.matches(value))
                || children(checksum, "also-trust")
                    .filter_map(|also| also.attribute("value"))
                    .any(|value| actual.matches(value));
            (!accepted).then_some(Problem::Checksum)
        })
    }
}
