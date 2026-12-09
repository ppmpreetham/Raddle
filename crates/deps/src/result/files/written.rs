use std::{
    collections::BTreeMap,
    fmt::{self, Write as _},
    fs,
    path::Path,
};

use roxmltree::{Document, Node, NodeType};

use super::{
    VERIFICATION_DECLARATION, VERIFICATION_ORIGIN, VERIFICATION_PGP, VERIFICATION_ROOT, VERIFICATION_UNSUPPORTED,
    VerificationError,
    verification::{self, Digest, Kind},
    xml::{Escaped, Indent, children, flag},
};

pub type Entry<'w> = ((&'w str, &'w str, &'w str), &'w str, &'w Path, bool);

#[derive(Clone, Copy)]
enum Value<'w> {
    Text(&'w str),
    Digest(Digest),
}

impl Value<'_> {
    fn is(&self, digest: &Digest) -> bool {
        match self {
            Self::Text(text) => digest.matches(text),
            Self::Digest(known) => known == digest,
        }
    }
}

impl fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => Escaped(text).fmt(f),
            Self::Digest(digest) => digest.fmt(f),
        }
    }
}

#[derive(Default)]
struct Checksum<'w> {
    value: Option<Value<'w>>,
    origin: Option<&'w str>,
    reason: Option<&'w str>,
    also: Vec<Value<'w>>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Trust<'w> {
    regex: bool,
    group: Option<&'w str>,
    name: Option<&'w str>,
    version: Option<&'w str>,
    file: Option<&'w str>,
    reason: Option<&'w str>,
}

type Artifacts<'w> = BTreeMap<&'w str, BTreeMap<Kind, Checksum<'w>>>;

struct Written<'w> {
    verify_metadata: bool,
    verify_signatures: bool,
    comments: Vec<&'w str>,
    trusted: Vec<Trust<'w>>,
    components: BTreeMap<(&'w str, &'w str, &'w str), Artifacts<'w>>,
}

fn artifacts<'w>(component: Node<'w, '_>) -> Artifacts<'w> {
    children(component, "artifact")
        .map(|artifact| {
            let checksums = artifact
                .children()
                .filter_map(|checksum| Kind::parse(checksum.tag_name().name()).map(|kind| (kind, checksum)))
                .map(|(kind, checksum)| {
                    let entry = Checksum {
                        value: checksum.attribute("value").map(Value::Text),
                        origin: checksum.attribute("origin"),
                        reason: checksum.attribute("reason"),
                        also: children(checksum, "also-trust")
                            .filter_map(|also| also.attribute("value").map(Value::Text))
                            .collect(),
                    };
                    (kind, entry)
                })
                .collect();
            (artifact.attribute("name").unwrap_or_default(), checksums)
        })
        .collect()
}

fn read<'w>(document: Option<&'w Document<'w>>) -> Result<Written<'w>, VerificationError> {
    let Some(document) = document else {
        return Ok(Written {
            verify_metadata: true,
            verify_signatures: false,
            comments: Vec::new(),
            trusted: Vec::new(),
            components: BTreeMap::new(),
        });
    };
    let root = document.root_element();
    if root
        .descendants()
        .any(|node| VERIFICATION_UNSUPPORTED.contains(&node.tag_name().name()))
    {
        return Err(VerificationError::Keys);
    }
    let configuration = children(root, "configuration").next();
    let mut trusted = configuration
        .into_iter()
        .flat_map(|configuration| children(configuration, "trusted-artifacts"))
        .flat_map(|artifacts| children(artifacts, "trust"))
        .map(|trust| Trust {
            regex: trust
                .attribute("regex")
                .is_some_and(|regex| regex.eq_ignore_ascii_case("true")),
            group: trust.attribute("group"),
            name: trust.attribute("name"),
            version: trust.attribute("version"),
            file: trust.attribute("file"),
            reason: trust.attribute("reason"),
        })
        .collect::<Vec<_>>();
    trusted.sort();
    Ok(Written {
        verify_metadata: flag(configuration, "verify-metadata", true),
        verify_signatures: flag(configuration, "verify-signatures", false),
        comments: document
            .root()
            .children()
            .take_while(|node| *node != root)
            .filter(|node| node.node_type() == NodeType::Comment)
            .filter_map(|node| node.text())
            .collect(),
        trusted,
        components: children(root, "components")
            .flat_map(|components| children(components, "component"))
            .map(|component| {
                let attribute = |name: &str| component.attribute(name).unwrap_or_default();
                (
                    (attribute("group"), attribute("name"), attribute("version")),
                    artifacts(component),
                )
            })
            .collect(),
    })
}

fn render(written: &Written<'_>, out: &mut String) -> fmt::Result {
    writeln!(out, "{VERIFICATION_DECLARATION}")?;
    written.comments.iter().try_for_each(|comment| {
        let open = if comment.starts_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let close = if comment.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        writeln!(out, "<!--{open}{}{close}-->", Escaped(comment))
    })?;
    writeln!(out, "{VERIFICATION_ROOT}")?;
    writeln!(out, "{}<configuration>", Indent(1))?;
    writeln!(
        out,
        "{}<verify-metadata>{}</verify-metadata>",
        Indent(2),
        written.verify_metadata
    )?;
    writeln!(
        out,
        "{}<verify-signatures>{}</verify-signatures>",
        Indent(2),
        written.verify_signatures
    )?;
    if !written.trusted.is_empty() {
        writeln!(out, "{}<trusted-artifacts>", Indent(2))?;
        written.trusted.iter().try_for_each(|trust| {
            write!(out, "{}<trust", Indent(3))?;
            [
                ("group", trust.group),
                ("name", trust.name),
                ("version", trust.version),
                ("file", trust.file),
                ("regex", trust.regex.then_some("true")),
                ("reason", trust.reason),
            ]
            .iter()
            .filter_map(|(name, value)| value.map(|value| (name, value)))
            .try_for_each(|(name, value)| write!(out, " {name}=\"{}\"", Escaped(value)))?;
            writeln!(out, "/>")
        })?;
        writeln!(out, "{}</trusted-artifacts>", Indent(2))?;
    }
    writeln!(out, "{}</configuration>", Indent(1))?;
    if written.components.is_empty() {
        writeln!(out, "{}<components/>", Indent(1))?;
    } else {
        writeln!(out, "{}<components>", Indent(1))?;
        written
            .components
            .iter()
            .try_for_each(|(coordinates, artifacts)| component(out, *coordinates, artifacts))?;
        writeln!(out, "{}</components>", Indent(1))?;
    }
    writeln!(out, "</verification-metadata>")
}

fn component(out: &mut String, (group, name, version): (&str, &str, &str), artifacts: &Artifacts<'_>) -> fmt::Result {
    writeln!(
        out,
        "{}<component group=\"{}\" name=\"{}\" version=\"{}\">",
        Indent(2),
        Escaped(group),
        Escaped(name),
        Escaped(version)
    )?;
    artifacts.iter().try_for_each(|(artifact, checksums)| {
        writeln!(out, "{}<artifact name=\"{}\">", Indent(3), Escaped(artifact))?;
        checksums.iter().try_for_each(|(kind, checksum)| {
            write!(out, "{}<{}", Indent(4), kind.name())?;
            if let Some(value) = checksum.value {
                write!(out, " value=\"{value}\"")?;
            }
            [("origin", checksum.origin), ("reason", checksum.reason)]
                .iter()
                .filter_map(|(name, value)| value.map(|value| (name, value)))
                .try_for_each(|(name, value)| write!(out, " {name}=\"{}\"", Escaped(value)))?;
            if checksum.also.is_empty() {
                return writeln!(out, "/>");
            }
            writeln!(out, ">")?;
            checksum
                .also
                .iter()
                .try_for_each(|also| writeln!(out, "{}<also-trust value=\"{also}\"/>", Indent(5)))?;
            writeln!(out, "{}</{}>", Indent(4), kind.name())
        })?;
        writeln!(out, "{}</artifact>", Indent(3))
    })?;
    writeln!(out, "{}</component>", Indent(2))
}

fn kinds(requested: &[String]) -> Result<impl Iterator<Item = Kind> + Clone, VerificationError> {
    let pgp = requested.iter().any(|kind| kind == VERIFICATION_PGP);
    match (pgp, requested.len()) {
        (true, 1) => Err(VerificationError::PgpFallback),
        (true, _) => Err(VerificationError::Pgp),
        (false, _) => Ok(requested.iter().filter_map(|kind| Kind::parse(kind))),
    }
}

fn add<'w>(written: &mut Written<'w>, kinds: impl Iterator<Item = Kind>, (coordinates, file, path, _): Entry<'w>) {
    let checksums = written
        .components
        .entry(coordinates)
        .or_default()
        .entry(file)
        .or_default();
    kinds.for_each(|kind| {
        let Some(actual) = kind.digest(path) else {
            return;
        };
        let checksum = checksums.entry(kind).or_default();
        match checksum.value {
            None => checksum.value = Some(Value::Digest(actual)),
            Some(known) if known.is(&actual) || checksum.also.iter().any(|also| also.is(&actual)) => {}
            Some(_) => checksum.also.push(Value::Digest(actual)),
        }
        checksum.origin.get_or_insert(VERIFICATION_ORIGIN);
    });
}

pub fn write<'w>(
    root: &Path,
    requested: &[String],
    existing: Option<&'w Document<'w>>,
    entries: impl Iterator<Item = Entry<'w>>,
) -> Result<(), VerificationError> {
    let kinds = kinds(requested)?;
    let mut written = read(existing)?;
    let metadata = written.verify_metadata;
    entries
        .filter(|&(.., descriptor)| metadata || !descriptor)
        .for_each(|entry| add(&mut written, kinds.clone(), entry));
    let mut out = String::new();
    render(&written, &mut out).map_err(|_| VerificationError::Unwritable)?;
    let path = verification::path(root);
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, out))
        .map_err(|_| VerificationError::Unwritable)
}
