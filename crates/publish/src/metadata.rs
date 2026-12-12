use std::{
    fmt::{self, Display, Formatter, Write},
    time::SystemTime,
};

use raddle_deps::xml_children;
use roxmltree::{Document, Node};

use super::{
    component::Artifact,
    config::{
        ARTIFACT_ID, GROUP_ID, METADATA_MODEL_VERSION, STAMP_SEPARATOR, TIME_DESIGNATOR, VERSION_FIELD, XML_DECLARATION,
    },
    xml::{nested, text, value},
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
        text.chars()
            .try_for_each(|character| match (character, self.separator) {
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
    xml_children(document.root_element(), "versioning").next()
}

fn child<'a>(node: Node<'a, '_>, name: &'static str) -> Option<&'a str> {
    xml_children(node, name).next().and_then(|child| child.text())
}

fn nodes<'a, 'i>(node: Option<Node<'a, 'i>>, path: [&'static str; 2]) -> impl Iterator<Item = Node<'a, 'i>> {
    node.into_iter()
        .flat_map(move |node| xml_children(node, path[0]))
        .flat_map(move |node| xml_children(node, path[1]))
}

pub fn build_number(versioning: Node<'_, '_>) -> Option<u32> {
    xml_children(versioning, "snapshot")
        .next()
        .and_then(|snapshot| child(snapshot, "buildNumber"))
        .and_then(|number| number.trim().parse().ok())
}

#[derive(Debug, Clone, Copy)]
pub enum Snapshot {
    Remote { build: u32 },
    Local,
}

pub struct Published<'a> {
    pub snapshot: Snapshot,
    pub value: &'a str,
    pub artifacts: &'a [Artifact<'a>],
}

pub struct Metadata<'a, 'd, 'i> {
    pub group: &'a str,
    pub artifact: &'a str,
    pub version: &'a str,
    pub updated: SystemTime,
    pub existing: Option<Node<'d, 'i>>,
    pub release: bool,
    pub published: Option<Published<'a>>,
}

impl Metadata<'_, '_, '_> {
    fn module(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let existing = |name| self.existing.and_then(|node| child(node, name));
        text(f, 2, "latest", self.version)?;
        if let Some(release) = self.release.then_some(self.version).or_else(|| existing("release")) {
            text(f, 2, "release", release)?;
        }
        if let Some(snapshot) = self.existing.and_then(|node| xml_children(node, "snapshot").next()) {
            nested(f, 2, "snapshot", |f| {
                ["timestamp", "buildNumber", "localCopy"]
                    .into_iter()
                    .try_for_each(|name| child(snapshot, name).map_or(Ok(()), |found| text(f, 3, name, found)))
            })?;
        }
        let versions = || nodes(self.existing, ["versions", "version"]).filter_map(|node| node.text());
        let added = !versions().any(|known| known == self.version);
        nested(f, 2, "versions", |f| {
            versions()
                .chain(added.then_some(self.version))
                .try_for_each(|version| text(f, 3, VERSION_FIELD, version))
        })?;
        value(f, 2, "lastUpdated", Stamp::updated(self.updated))?;
        let mut kept = nodes(self.existing, ["snapshotVersions", "snapshotVersion"]).peekable();
        if kept.peek().is_none() {
            return Ok(());
        }
        nested(f, 2, "snapshotVersions", |f| {
            kept.try_for_each(|node| {
                nested(f, 3, "snapshotVersion", |f| {
                    ["classifier", "extension", "value", "updated"]
                        .into_iter()
                        .try_for_each(|name| child(node, name).map_or(Ok(()), |found| text(f, 4, name, found)))
                })
            })
        })
    }

    fn snapshot(&self, f: &mut Formatter<'_>, published: &Published<'_>) -> fmt::Result {
        nested(f, 2, "snapshot", |f| match published.snapshot {
            Snapshot::Remote { build } => {
                value(f, 3, "timestamp", Stamp::snapshot(self.updated))?;
                value(f, 3, "buildNumber", build)
            }
            Snapshot::Local => value(f, 3, "localCopy", true),
        })?;
        value(f, 2, "lastUpdated", Stamp::updated(self.updated))?;
        nested(f, 2, "snapshotVersions", |f| {
            published.artifacts.iter().try_for_each(|artifact| {
                nested(f, 3, "snapshotVersion", |f| {
                    if let Some(classifier) = artifact.classifier.filter(|classifier| !classifier.is_empty()) {
                        text(f, 4, "classifier", classifier)?;
                    }
                    text(f, 4, "extension", artifact.extension)?;
                    text(f, 4, "value", published.value)?;
                    value(f, 4, "updated", Stamp::updated(self.updated))
                })
            })
        })
    }
}

impl Display for Metadata<'_, '_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(XML_DECLARATION)?;
        match &self.published {
            Some(_) => write!(f, "\n<metadata modelVersion=\"{METADATA_MODEL_VERSION}\">")?,
            None => f.write_str("\n<metadata>")?,
        }
        text(f, 1, GROUP_ID, self.group)?;
        text(f, 1, ARTIFACT_ID, self.artifact)?;
        if self.published.is_some() {
            text(f, 1, VERSION_FIELD, self.version)?;
        }
        nested(f, 1, "versioning", |f| match &self.published {
            Some(published) => self.snapshot(f, published),
            None => self.module(f),
        })?;
        f.write_str("\n</metadata>\n")
    }
}
