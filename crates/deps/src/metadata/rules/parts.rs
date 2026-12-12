use std::{fmt, iter};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{CapabilityRules, FileRules};
use thiserror::Error;

use super::{
    config::{BACKSLASH, JAR_EXTENSION, STATUS_ATTRIBUTE},
    descriptor::{Attribute, AttributeValue, Capability, Metadata, Variant, VariantFile},
};

pub fn merged<'a>(
    arena: &'a Bump,
    fallback: &'a [Attribute<'a>],
    primary: impl IntoIterator<Item = Attribute<'a>>,
) -> &'a [Attribute<'a>] {
    let mut primary = primary.into_iter().peekable();
    if primary.peek().is_none() {
        return fallback;
    }
    let mut merged = ArenaVec::from_iter_in(fallback.iter().copied(), arena);
    primary.for_each(
        |(name, value)| match merged.iter_mut().find(|(known, _)| *known == name) {
            Some(existing) => existing.1 = value,
            None => merged.push((name, value)),
        },
    );
    merged.into_bump_slice()
}

pub fn capabilities<'a>(
    arena: &'a Bump,
    existing: &'a [Capability<'a>],
    implicit: Capability<'a>,
    rules: impl Iterator<Item = &'a CapabilityRules>,
) -> Result<&'a [Capability<'a>], RuleError<'a>> {
    let mut capabilities = if existing.is_empty() {
        ArenaVec::from_iter_in([implicit], arena)
    } else {
        ArenaVec::from_iter_in(existing.iter().copied(), arena)
    };
    for rule in rules {
        rule.remove.iter().for_each(|module| {
            capabilities.retain(|capability| capability.group != module.group() || capability.name != module.name());
        });
        for (module, version) in &rule.add {
            let (group, name) = (module.group(), module.name());
            let known = capabilities
                .iter()
                .find(|capability| capability.group == group && capability.name == name);
            match known {
                Some(Capability {
                    version: Some(defined), ..
                }) if defined != version => {
                    return Err(RuleError::Capability {
                        group,
                        name,
                        version,
                        defined,
                    });
                }
                Some(_) => {}
                None => capabilities.push(Capability {
                    group,
                    name,
                    version: Some(version),
                    appendix: "",
                }),
            }
        }
    }
    Ok(capabilities.into_bump_slice())
}

fn extension<'a>(file: &VariantFile<'a>) -> &'a str {
    file.ivy.map_or_else(
        || file.name.rsplit('.').next().unwrap_or_default(),
        |artifact| artifact.ext,
    )
}

pub fn files<'a>(
    arena: &'a Bump,
    existing: &'a [VariantFile<'a>],
    rules: impl Iterator<Item = &'a FileRules>,
    module_artifacts: bool,
) -> Result<&'a [VariantFile<'a>], RuleError<'a>> {
    let kept = existing
        .iter()
        .filter(|file| !module_artifacts || extension(file) == JAR_EXTENSION);
    let mut clear = false;
    let mut start = None;
    let mut files = ArenaVec::new_in(arena);
    for rule in rules {
        if rule.remove_all {
            clear = true;
            files.clear();
            start = Some(0);
        }
        for (name, url) in &rule.add {
            let url = url.as_deref().unwrap_or(name);
            if url.contains(BACKSLASH) {
                return Err(RuleError::Separator { name, url });
            }
            let first = *start.get_or_insert_with(|| {
                if !clear {
                    files.extend(kept.clone().copied());
                }
                files.len()
            });
            if let Some(defined) = files[first..].iter().find(|file| file.name == name) {
                return Err(RuleError::Defined {
                    name,
                    url,
                    defined: defined.url,
                });
            }
            files.push(VariantFile {
                name,
                url,
                ivy: None,
                optional: false,
                fallback: None,
            });
        }
    }
    match start {
        Some(first) if files.len() > first => Ok(files.into_bump_slice()),
        Some(_) | None => Ok(existing),
    }
}

pub fn attributed<'a>(arena: &'a Bump, metadata: &'a Metadata<'a>) -> &'a Metadata<'a> {
    let status = (STATUS_ATTRIBUTE, AttributeValue::Text(metadata.status));
    let own = metadata
        .attributes
        .iter()
        .copied()
        .filter(|&(name, _)| name != STATUS_ATTRIBUTE);
    let component = ArenaVec::from_iter_in(own.chain(iter::once(status)), arena).into_bump_slice();
    let variants = arena.alloc_slice_fill_iter(metadata.variants.iter().map(|variant| {
        let inherited = component
            .iter()
            .copied()
            .filter(|(name, _)| !variant.attributes.iter().any(|(known, _)| known == name));
        let attributes = ArenaVec::from_iter_in(inherited.chain(variant.attributes.iter().copied()), arena);
        Variant {
            attributes: attributes.into_bump_slice(),
            ..*variant
        }
    }));
    arena.alloc(Metadata {
        attributes: component,
        variants,
        ..*metadata
    })
}

pub struct Listed<'a>(pub &'a [&'a str]);

impl fmt::Display for Listed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().enumerate().try_for_each(|(index, item)| {
            if index > 0 {
                f.write_str(", ")?;
            }
            f.write_str(item)
        })
    }
}

#[derive(Debug, Error)]
pub enum RuleError<'a> {
    #[error("{kind} '{base}' not defined in module {}:{}:{}", .coordinates.0, .coordinates.1, .coordinates.2)]
    Base {
        kind: &'static str,
        base: &'a str,
        coordinates: (&'a str, &'a str, &'a str),
    },
    #[error(
        "Unexpected status '{status}' specified for {}:{}:{}. Expected one of: [{}]",
        .coordinates.0, .coordinates.1, .coordinates.2, Listed(.scheme)
    )]
    Status {
        status: &'a str,
        scheme: &'a [&'a str],
        coordinates: (&'a str, &'a str, &'a str),
    },
    #[error(
        "Cannot add capability {group}:{name} with version {version} because it's already defined with version {defined}"
    )]
    Capability {
        group: &'a str,
        name: &'a str,
        version: &'a str,
        defined: &'a str,
    },
    #[error("Cannot add file {name} (url: {url}) because its url must use '/' as separator")]
    Separator { name: &'a str, url: &'a str },
    #[error("Cannot add file {name} (url: {url}) because it is already defined (url: {defined})")]
    Defined {
        name: &'a str,
        url: &'a str,
        defined: &'a str,
    },
}
