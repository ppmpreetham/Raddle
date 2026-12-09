mod digest;
mod keys;
mod signature;

pub use digest::{Digest, Kind, encoded};

pub use keys::Session;

use keys::Keys;

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use regex::Regex;
use roxmltree::{Document, Node};

use super::{
    config::{
        DIGEST_BUFFER, HEX_DIGITS, HEX_UPPER, HKP_PORT, HKP_SCHEME, KEY_LOOKUP, KEY_SERVERS, KEYRING_FILES,
        MINIMUM_FINGERPRINT, VERIFICATION_FILE, VERIFICATION_PGP,
    },
    error::Failure,
    required::VerificationError,
    xml::{children, flag},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Checksum,
    Missing,
    Deleted,
    Unsigned,
    IgnoredOnly,
    Invalid,
    Corrupt,
    Signature { untrusted: bool },
}

impl Problem {
    pub const fn is_compromised(self) -> bool {
        !matches!(self, Self::Missing | Self::Signature { untrusted: true })
    }

    pub const fn fails_signature(self) -> bool {
        matches!(self, Self::Invalid | Self::Corrupt | Self::Signature { .. })
    }

    pub const fn fails_build(self) -> bool {
        !matches!(self, Self::Unsigned | Self::IgnoredOnly | Self::Invalid)
    }

    const fn is_fatal(self) -> bool {
        matches!(self, Self::Corrupt | Self::Signature { .. })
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

impl Trusted<'_> {
    fn matches(&self, (group, name, version): (&str, &str, &str), file: &str) -> bool {
        let matches = |matcher: &Option<Matcher<'_>>, value: &str| {
            matcher.as_ref().is_none_or(|matcher| match matcher {
                Matcher::Exact(expected) => *expected == value,
                Matcher::Pattern(pattern) => pattern.is_match(value),
            })
        };
        matches(&self.group, group)
            && matches(&self.name, name)
            && matches(&self.version, version)
            && matches(&self.file, file)
    }
}

pub struct Verification<'d> {
    components: Vec<Indexed<'d>>,
    verify_metadata: bool,
    trusted: Vec<Trusted<'d>>,
    keys: Keys<'d>,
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

pub fn signs(document: &Document<'_>) -> bool {
    flag(
        children(document.root_element(), "configuration").next(),
        "verify-signatures",
        false,
    )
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
                if let Some(short) = children(artifact, "pgp")
                    .filter_map(|key| key.attribute("value"))
                    .find(|key| key.len() < MINIMUM_FINGERPRINT)
                {
                    return Err(VerificationError::ShortKey(short.to_owned()));
                }
                artifact
                    .children()
                    .filter(|checksum| Kind::parse(checksum.tag_name().name()).is_some())
                    .try_for_each(|checksum| required(checksum, &["value"]))
            })
        })
}

impl<'d> Verification<'d> {
    pub fn new(document: &'d Document<'d>, dir: &Path, session: &'d Session) -> Result<Self, VerificationError> {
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
            keys: Keys::new(configuration, dir, session)?,
        })
    }

    pub const fn verifies_metadata(&self) -> bool {
        self.verify_metadata
    }

    pub const fn verifies_signatures(&self) -> bool {
        self.keys.verifies()
    }

    pub const fn key_servers_disabled(&self) -> bool {
        self.keys.servers_disabled()
    }

    pub fn verify(
        &mut self,
        (coordinates, file): ((&str, &str, &str), &str),
        (path, signature): (&Path, Option<&Path>),
        download: &mut impl FnMut(&str, &str) -> Result<Option<PathBuf>, Failure>,
        report: &mut impl FnMut(Problem),
    ) {
        if self.trusted.iter().any(|trusted| trusted.matches(coordinates, file)) {
            return;
        }
        if !path.is_file() {
            return report(Problem::Deleted);
        }
        let first = self.components.partition_point(|&(known, _)| known < coordinates);
        let declared = self.components[first..]
            .iter()
            .take_while(|&&(known, _)| known == coordinates)
            .flat_map(|&(_, component)| children(component, "artifact"))
            .find(|artifact| artifact.attribute("name") == Some(file));
        let checksums = declared
            .into_iter()
            .flat_map(|artifact| artifact.children())
            .filter_map(|checksum| Kind::parse(checksum.tag_name().name()).map(|kind| (kind, checksum)));
        let signed = signature.map(|signature| {
            self.keys
                .check((coordinates, file), declared, (path, signature), download)
        });
        match (declared, signed) {
            (Some(_), None) if self.keys.verifies() => report(Problem::Unsigned),
            (_, Some(Some(problem))) => {
                report(problem);
                if problem.is_fatal() {
                    return;
                }
            }
            (Some(_), Some(None)) if checksums.clone().next().is_none() => return,
            (None, Some(None)) => return,
            (Some(_), None | Some(None)) | (None, None) => {}
        }
        if declared.is_none() || checksums.clone().next().is_none() {
            return report(Problem::Missing);
        }
        let Some(digest) = Kind::digests(path, checksums.clone().map(|(kind, _)| kind)) else {
            return report(Problem::Deleted);
        };
        checksums.for_each(|(kind, checksum)| {
            let accepted = digest(kind).is_some_and(|actual| {
                checksum.attribute("value").is_some_and(|value| actual.matches(value))
                    || children(checksum, "also-trust")
                        .filter_map(|also| also.attribute("value"))
                        .any(|value| actual.matches(value))
            });
            if !accepted {
                report(Problem::Checksum);
            }
        });
    }
}
