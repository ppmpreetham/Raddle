use std::{collections::BTreeMap, fmt::Write as _, fs, io::ErrorKind, path::Path};

use roxmltree::{Document, Node};

use super::{
    VERIFICATION_FILE, VERIFICATION_HEADER, VERIFICATION_INDENT, VERIFICATION_ORIGIN, VERIFICATION_UNSUPPORTED,
    verification::Kind,
};

#[derive(Default)]
struct Checksum {
    value: String,
    origin: Option<String>,
    reason: Option<String>,
    also: Vec<String>,
}

type Artifacts = BTreeMap<String, BTreeMap<Kind, Checksum>>;

struct Written {
    verify_metadata: bool,
    verify_signatures: bool,
    trusted: Vec<Vec<(String, String)>>,
    components: BTreeMap<(String, String, String), Artifacts>,
}

fn children<'d, 'i>(node: Node<'d, 'i>, name: &'static str) -> impl Iterator<Item = Node<'d, 'i>> {
    node.children()
        .filter(move |child| child.is_element() && child.tag_name().name() == name)
}

fn owned(node: Node<'_, '_>, name: &str) -> Option<String> {
    node.attribute(name).map(str::to_owned)
}

fn flag(configuration: Option<Node<'_, '_>>, name: &'static str, default: bool) -> bool {
    configuration
        .and_then(|configuration| children(configuration, name).next())
        .and_then(|node| node.text())
        .map_or(default, |value| value.trim().eq_ignore_ascii_case("true"))
}

fn artifacts(component: Node<'_, '_>) -> Artifacts {
    children(component, "artifact")
        .map(|artifact| {
            let checksums = artifact
                .children()
                .filter_map(|checksum| Kind::parse(checksum.tag_name().name()).map(|kind| (kind, checksum)))
                .map(|(kind, checksum)| {
                    let also = children(checksum, "also-trust").filter_map(|also| owned(also, "value"));
                    let entry = Checksum {
                        value: owned(checksum, "value").unwrap_or_default(),
                        origin: owned(checksum, "origin"),
                        reason: owned(checksum, "reason"),
                        also: also.collect(),
                    };
                    (kind, entry)
                })
                .collect();
            (owned(artifact, "name").unwrap_or_default(), checksums)
        })
        .collect()
}

fn read(path: &Path) -> Result<Written, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(_) => return Err("Unable to read dependency verification metadata".to_owned()),
    };
    if text.is_empty() {
        return Ok(Written {
            verify_metadata: true,
            verify_signatures: false,
            trusted: Vec::new(),
            components: BTreeMap::new(),
        });
    }
    let document = Document::parse(&text).map_err(|_| "Unable to read dependency verification metadata".to_owned())?;
    let root = document.root_element();
    if root
        .descendants()
        .any(|node| VERIFICATION_UNSUPPORTED.contains(&node.tag_name().name()))
    {
        return Err(
            "Writing dependency verification metadata with pgp keys or key servers is not supported".to_owned(),
        );
    }
    let configuration = children(root, "configuration").next();
    let trusted = configuration
        .into_iter()
        .flat_map(|configuration| children(configuration, "trusted-artifacts"))
        .flat_map(|artifacts| children(artifacts, "trust"))
        .map(|trust| {
            ["group", "name", "version", "file", "regex", "reason"]
                .iter()
                .filter_map(|name| owned(trust, name).map(|value| ((*name).to_owned(), value)))
                .collect()
        })
        .collect();
    let components = children(root, "components")
        .flat_map(|components| children(components, "component"))
        .map(|component| {
            let coordinates = ["group", "name", "version"].map(|name| owned(component, name).unwrap_or_default());
            let [group, name, version] = coordinates;
            ((group, name, version), artifacts(component))
        })
        .collect();
    Ok(Written {
        verify_metadata: flag(configuration, "verify-metadata", true),
        verify_signatures: flag(configuration, "verify-signatures", false),
        trusted,
        components,
    })
}

fn escaped(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render(metadata: &Written) -> String {
    let indent = |depth: usize| VERIFICATION_INDENT.repeat(depth);
    let mut out = String::from(VERIFICATION_HEADER);
    out.push('\n');
    writeln!(out, "{}<configuration>", indent(1)).ok();
    writeln!(
        out,
        "{}<verify-metadata>{}</verify-metadata>",
        indent(2),
        metadata.verify_metadata
    )
    .ok();
    writeln!(
        out,
        "{}<verify-signatures>{}</verify-signatures>",
        indent(2),
        metadata.verify_signatures
    )
    .ok();
    if !metadata.trusted.is_empty() {
        writeln!(out, "{}<trusted-artifacts>", indent(2)).ok();
        metadata.trusted.iter().for_each(|trust| {
            let attributes = trust.iter().fold(String::new(), |line, (name, value)| {
                format!("{line} {name}=\"{}\"", escaped(value))
            });
            writeln!(out, "{}<trust{attributes}/>", indent(3)).ok();
        });
        writeln!(out, "{}</trusted-artifacts>", indent(2)).ok();
    }
    writeln!(out, "{}</configuration>", indent(1)).ok();
    writeln!(out, "{}<components>", indent(1)).ok();
    metadata
        .components
        .iter()
        .for_each(|((group, name, version), artifacts)| {
            let (group, name, version) = (escaped(group), escaped(name), escaped(version));
            writeln!(
                out,
                "{}<component group=\"{group}\" name=\"{name}\" version=\"{version}\">",
                indent(2)
            )
            .ok();
            artifacts.iter().for_each(|(artifact, checksums)| {
                writeln!(out, "{}<artifact name=\"{}\">", indent(3), escaped(artifact)).ok();
                checksums.iter().for_each(|(kind, checksum)| {
                    let mut line = format!("{}<{} value=\"{}\"", indent(4), kind.name(), escaped(&checksum.value));
                    [("origin", &checksum.origin), ("reason", &checksum.reason)]
                        .iter()
                        .filter_map(|(name, value)| value.as_deref().map(|value| (name, value)))
                        .for_each(|(name, value)| write!(line, " {name}=\"{}\"", escaped(value)).unwrap_or(()));
                    if checksum.also.is_empty() {
                        writeln!(out, "{line}/>").ok();
                    } else {
                        writeln!(out, "{line}>").ok();
                        checksum.also.iter().for_each(|also| {
                            writeln!(out, "{}<also-trust value=\"{}\"/>", indent(5), escaped(also)).ok();
                        });
                        writeln!(out, "{}</{}>", indent(4), kind.name()).ok();
                    }
                });
                writeln!(out, "{}</artifact>", indent(3)).ok();
            });
            writeln!(out, "{}</component>", indent(2)).ok();
        });
    writeln!(out, "{}</components>", indent(1)).ok();
    out.push_str("</verification-metadata>\n");
    out
}

pub fn write<'e>(
    root: &Path,
    kinds: &[String],
    entries: impl Iterator<Item = ((&'e str, &'e str, &'e str), &'e str, &'e Path)>,
) -> Result<(), String> {
    let kinds = kinds
        .iter()
        .map(|name| {
            if name == "pgp" {
                return Err("Generating pgp verification metadata is not supported".to_owned());
            }
            Kind::parse(name).ok_or_else(|| {
                format!(
                    "Invalid checksum type: '{name}'. You must choose one or more in [md5, sha1, sha256, sha512, pgp]"
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let path = VERIFICATION_FILE
        .iter()
        .fold(root.to_path_buf(), |path, part| path.join(part));
    let mut metadata = read(&path)?;
    for ((group, name, version), file, artifact) in entries {
        let Ok(bytes) = fs::read(artifact) else {
            continue;
        };
        let key = (group.to_owned(), name.to_owned(), version.to_owned());
        let checksums = metadata
            .components
            .entry(key)
            .or_default()
            .entry(file.to_owned())
            .or_default();
        kinds.iter().for_each(|&kind| {
            let actual = kind.digest(&bytes);
            let checksum = checksums.entry(kind).or_default();
            if checksum.value.is_empty() {
                checksum.value = actual;
            } else if checksum.value != actual && !checksum.also.contains(&actual) {
                checksum.also.push(actual);
            }
            checksum.origin.get_or_insert_with(|| VERIFICATION_ORIGIN.to_owned());
        });
    }
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .map_err(|error| error.to_string())?;
    fs::write(&path, render(&metadata)).map_err(|error| error.to_string())
}
