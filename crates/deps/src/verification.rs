use std::{fmt::Write as _, fs, io::ErrorKind, path::Path};

use md5::Md5;
use regex::Regex;
use roxmltree::{Document, Node};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};

use super::config::VERIFICATION_FILE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl Kind {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "md5" => Some(Self::Md5),
            "sha1" => Some(Self::Sha1),
            "sha256" => Some(Self::Sha256),
            "sha512" => Some(Self::Sha512),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Md5 => "md5",
            Self::Sha1 => "sha1",
            Self::Sha256 => "sha256",
            Self::Sha512 => "sha512",
        }
    }

    pub fn digest(self, bytes: &[u8]) -> String {
        let digest = match self {
            Self::Md5 => Md5::digest(bytes).to_vec(),
            Self::Sha1 => Sha1::digest(bytes).to_vec(),
            Self::Sha256 => Sha256::digest(bytes).to_vec(),
            Self::Sha512 => Sha512::digest(bytes).to_vec(),
        };
        digest
            .iter()
            .fold(String::with_capacity(digest.len() * 2), |mut hex, byte| {
                write!(hex, "{byte:02x}").ok();
                hex
            })
    }
}

struct Checksum {
    kind: Kind,
    value: String,
    also: Vec<String>,
}

struct Artifact {
    name: String,
    checksums: Vec<Checksum>,
}

struct Component {
    coordinates: (String, String, String),
    artifacts: Vec<Artifact>,
}

enum Matcher {
    Exact(String),
    Pattern(Regex),
}

impl Matcher {
    fn matches(&self, value: &str) -> bool {
        match self {
            Self::Exact(expected) => expected == value,
            Self::Pattern(pattern) => pattern.is_match(value),
        }
    }
}

struct Trusted {
    group: Option<Matcher>,
    name: Option<Matcher>,
    version: Option<Matcher>,
    file: Option<Matcher>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem<'v> {
    Checksum {
        kind: Kind,
        expected: &'v str,
        actual: String,
    },
    Missing,
    Deleted,
}

impl Problem<'_> {
    pub const fn is_compromised(&self) -> bool {
        matches!(self, Self::Checksum { .. } | Self::Deleted)
    }
}

pub struct Verification {
    verify_metadata: bool,
    trusted: Vec<Trusted>,
    components: Vec<Component>,
}

fn invalid(message: &str) -> String {
    format!("Invalid dependency verification metadata file: {message}")
}

fn attribute<'d>(node: Node<'d, '_>, name: &str) -> Result<&'d str, String> {
    node.attribute(name)
        .ok_or_else(|| invalid(&format!("Missing attribute: {name}")))
}

fn children<'d, 'i>(node: Node<'d, 'i>, name: &'static str) -> impl Iterator<Item = Node<'d, 'i>> {
    node.children()
        .filter(move |child| child.is_element() && child.tag_name().name() == name)
}

fn matcher(node: Node<'_, '_>, name: &str, regex: bool) -> Result<Option<Matcher>, String> {
    node.attribute(name)
        .map(|value| {
            if regex {
                Regex::new(&format!("^(?:{value})$"))
                    .map(Matcher::Pattern)
                    .map_err(|error| invalid(&error.to_string()))
            } else {
                Ok(Matcher::Exact(value.to_owned()))
            }
        })
        .transpose()
}

fn trusted(node: Node<'_, '_>) -> Result<Trusted, String> {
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

fn artifact(node: Node<'_, '_>) -> Result<Artifact, String> {
    let checksums = node
        .children()
        .filter(Node::is_element)
        .filter_map(|checksum| Kind::parse(checksum.tag_name().name()).map(|kind| (kind, checksum)))
        .map(|(kind, checksum)| {
            let also = children(checksum, "also-trust")
                .map(|also| attribute(also, "value").map(str::to_owned))
                .collect::<Result<_, _>>()?;
            Ok(Checksum {
                kind,
                value: attribute(checksum, "value")?.to_owned(),
                also,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Artifact {
        name: attribute(node, "name")?.to_owned(),
        checksums,
    })
}

fn component(node: Node<'_, '_>) -> Result<Component, String> {
    let coordinates = (
        attribute(node, "group")?.to_owned(),
        attribute(node, "name")?.to_owned(),
        attribute(node, "version")?.to_owned(),
    );
    Ok(Component {
        coordinates,
        artifacts: children(node, "artifact").map(artifact).collect::<Result<_, _>>()?,
    })
}

impl Verification {
    pub fn load(root: &Path) -> Result<Option<Self>, String> {
        let path = VERIFICATION_FILE
            .iter()
            .fold(root.to_path_buf(), |path, part| path.join(part));
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Unable to read dependency verification metadata".to_owned()),
        };
        let document =
            Document::parse(&text).map_err(|_| "Unable to read dependency verification metadata".to_owned())?;
        let root = document.root_element();
        let configuration = children(root, "configuration").next();
        let trusted = configuration
            .into_iter()
            .flat_map(|configuration| children(configuration, "trusted-artifacts"))
            .flat_map(|artifacts| children(artifacts, "trust"))
            .map(trusted)
            .collect::<Result<_, _>>()?;
        let components = children(root, "components")
            .flat_map(|components| children(components, "component"))
            .map(component)
            .collect::<Result<_, _>>()?;
        let verify_metadata = configuration
            .and_then(|configuration| children(configuration, "verify-metadata").next())
            .and_then(|node| node.text())
            .is_none_or(|value| value.trim().eq_ignore_ascii_case("true"));
        Ok(Some(Self {
            verify_metadata,
            trusted,
            components,
        }))
    }

    pub const fn verifies_metadata(&self) -> bool {
        self.verify_metadata
    }

    fn is_trusted(&self, (group, name, version): (&str, &str, &str), file: &str) -> bool {
        let matches =
            |matcher: &Option<Matcher>, value: &str| matcher.as_ref().is_none_or(|matcher| matcher.matches(value));
        self.trusted.iter().any(|trusted| {
            matches(&trusted.group, group)
                && matches(&trusted.name, name)
                && matches(&trusted.version, version)
                && matches(&trusted.file, file)
        })
    }

    pub fn verify(&self, coordinates: (&str, &str, &str), file: &str, path: &Path) -> Option<Problem<'_>> {
        let problem = self.problem(coordinates, file, path)?;
        (!self.is_trusted(coordinates, file)).then_some(problem)
    }

    fn problem(&self, (group, name, version): (&str, &str, &str), file: &str, path: &Path) -> Option<Problem<'_>> {
        let Ok(bytes) = fs::read(path) else {
            return Some(Problem::Deleted);
        };
        let declared = self
            .components
            .iter()
            .filter(|component| component.coordinates.0 == group && component.coordinates.1 == name)
            .filter(|component| component.coordinates.2 == version)
            .flat_map(|component| &component.artifacts)
            .find(|artifact| artifact.name == file);
        let Some(artifact) = declared.filter(|artifact| !artifact.checksums.is_empty()) else {
            return Some(Problem::Missing);
        };
        artifact.checksums.iter().find_map(|checksum| {
            let actual = checksum.kind.digest(&bytes);
            let accepted = checksum.value == actual || checksum.also.contains(&actual);
            (!accepted).then(|| Problem::Checksum {
                kind: checksum.kind,
                expected: &checksum.value,
                actual,
            })
        })
    }
}
