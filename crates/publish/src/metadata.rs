use std::{
    fmt::{self, Display, Formatter, Write},
    time::SystemTime,
};

use roxmltree::{Document, Node};

use super::{
    config::{METADATA_MODEL_VERSION, STAMP_SEPARATOR, TIME_DESIGNATOR, XML_DECLARATION},
    xml::{nested, text},
};

#[derive(Debug, Clone, Copy)]
pub struct Stamp {
    time: SystemTime,
    separator: Option<char>,
}

impl Stamp {
    pub const fn updated(time: SystemTime) -> Self {
        Self { time, separator: None }
    }

    pub const fn snapshot(time: SystemTime) -> Self {
        Self {
            time,
            separator: Some(STAMP_SEPARATOR),
        }
    }
}

struct Digits<'f, 'g> {
    out: &'f mut Formatter<'g>,
    separator: Option<char>,
}

impl Write for Digits<'_, '_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        text.chars().try_for_each(|character| match (character, self.separator) {
            (TIME_DESIGNATOR, Some(separator)) => self.out.write_char(separator),
            (digit, _) if digit.is_ascii_digit() => self.out.write_char(digit),
            _ => Ok(()),
        })
    }
}

impl Display for Stamp {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            Digits {
                out: f,
                separator: self.separator,
            },
            "{}",
            humantime::format_rfc3339_seconds(self.time)
        )
    }
}

pub fn versioning<'a, 'i>(document: &'a Document<'i>) -> Option<Node<'a, 'i>> {
    document
        .root_element()
        .children()
        .find(|node| node.has_tag_name("versioning"))
}

pub fn child<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|child| child.has_tag_name(name))
        .and_then(|child| child.text())
}

pub fn versions<'a>(versioning: Node<'a, '_>) -> impl Iterator<Item = &'a str> {
    versioning
        .children()
        .filter(|node| node.has_tag_name("versions"))
        .flat_map(|versions| versions.children())
        .filter(|node| node.has_tag_name("version"))
        .filter_map(|version| version.text())
}

pub fn build_number(versioning: Node<'_, '_>) -> Option<u32> {
    versioning
        .children()
        .find(|node| node.has_tag_name("snapshot"))
        .and_then(|snapshot| child(snapshot, "buildNumber"))
        .and_then(|number| number.trim().parse().ok())
}

pub struct ModuleMetadata<'a> {
    pub group: &'a str,
    pub artifact: &'a str,
    pub latest: &'a str,
    pub release: Option<&'a str>,
    pub versions: Vec<&'a str>,
    pub updated: SystemTime,
}

impl Display for ModuleMetadata<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{XML_DECLARATION}\n<metadata>")?;
        text(f, 1, "groupId", self.group)?;
        text(f, 1, "artifactId", self.artifact)?;
        nested(f, 1, "versioning", |f| {
            text(f, 2, "latest", self.latest)?;
            self.release
                .map_or(Ok(()), |release| text(f, 2, "release", release))?;
            nested(f, 2, "versions", |f| {
                self.versions
                    .iter()
                    .try_for_each(|version| text(f, 3, "version", version))
            })?;
            text(f, 2, "lastUpdated", Stamp::updated(self.updated))
        })?;
        f.write_str("\n</metadata>")
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Snapshot {
    Remote { build: u32 },
    Local,
}

pub struct SnapshotMetadata<'a> {
    pub group: &'a str,
    pub artifact: &'a str,
    pub version: &'a str,
    pub value: &'a str,
    pub snapshot: Snapshot,
    pub extensions: Vec<&'a str>,
    pub updated: SystemTime,
}

impl Display for SnapshotMetadata<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{XML_DECLARATION}\n<metadata modelVersion=\"{METADATA_MODEL_VERSION}\">"
        )?;
        text(f, 1, "groupId", self.group)?;
        text(f, 1, "artifactId", self.artifact)?;
        text(f, 1, "version", self.version)?;
        nested(f, 1, "versioning", |f| {
            nested(f, 2, "snapshot", |f| match self.snapshot {
                Snapshot::Remote { build } => {
                    text(f, 3, "timestamp", Stamp::snapshot(self.updated))?;
                    text(f, 3, "buildNumber", build)
                }
                Snapshot::Local => text(f, 3, "localCopy", true),
            })?;
            text(f, 2, "lastUpdated", Stamp::updated(self.updated))?;
            nested(f, 2, "snapshotVersions", |f| {
                self.extensions.iter().try_for_each(|extension| {
                    nested(f, 3, "snapshotVersion", |f| {
                        text(f, 4, "extension", extension)?;
                        text(f, 4, "value", self.value)?;
                        text(f, 4, "updated", Stamp::updated(self.updated))
                    })
                })
            })
        })?;
        f.write_str("\n</metadata>")
    }
}
