use std::{
    fmt::{self, Write as _},
    iter,
};

use super::{Capability, CapabilitySelector, Coordinates, Variant};

fn named(capability: &Capability<'_>) -> impl Iterator<Item = u8> + Clone {
    capability.name.bytes().chain(capability.appendix.bytes())
}

impl CapabilitySelector<'_> {
    fn matches(self, capability: &Capability<'_>, (group, name): (&str, &str)) -> bool {
        match self {
            Self::Specific {
                group: wanted,
                name: wanted_name,
            } => capability.group == wanted && named(capability).eq(wanted_name.bytes()),
            Self::Feature(feature) => {
                capability.group == group && named(capability).eq(name.bytes().chain(*b"-").chain(feature.bytes()))
            }
        }
    }
}

pub fn provides(
    capabilities: &[Capability<'_>],
    selectors: &[CapabilitySelector<'_>],
    (group, name): (&str, &str),
    lenient: bool,
) -> bool {
    if selectors.is_empty() {
        return capabilities.is_empty()
            || matches!(capabilities, [only] if only.is_shadowed())
            || capabilities.iter().any(|capability| {
                capability.group == group && capability.name == name && (lenient || capabilities.len() == 1)
            });
    }
    let implicit = [Capability {
        group,
        name,
        version: None,
        appendix: "",
    }];
    let capabilities = if capabilities.is_empty() {
        &implicit[..]
    } else {
        capabilities
    };
    selectors.iter().all(|selector| {
        capabilities
            .iter()
            .any(|capability| selector.matches(capability, (group, name)))
    }) && (lenient
        || capabilities.iter().all(|capability| {
            selectors
                .iter()
                .any(|selector| selector.matches(capability, (group, name)))
        }))
}

fn quoted<'c>(capability: &Capability<'c>) -> impl Iterator<Item = u8> + 'c {
    let version = capability.version.map_or(&[][..], str::as_bytes);
    let separator = if version.is_empty() { &[][..] } else { b":" };
    iter::once(b'\'')
        .chain(capability.group.bytes())
        .chain(*b":")
        .chain(capability.name.bytes())
        .chain(capability.appendix.bytes())
        .chain(separator.iter().copied())
        .chain(version.iter().copied())
        .chain(iter::once(b'\''))
}

pub struct Described<'c> {
    pub capabilities: &'c [Capability<'c>],
    pub implicit: Capability<'c>,
}

impl fmt::Display for Described<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let implicit = [self.implicit];
        let listed = if self.capabilities.is_empty() {
            &implicit[..]
        } else {
            self.capabilities
        };
        let mut sorted = listed.iter().collect::<Vec<_>>();
        sorted.sort_by(|left, right| quoted(left).cmp(quoted(right)));
        sorted.iter().enumerate().try_for_each(|(index, capability)| {
            let separator = if index == 0 { "" } else { " and " };
            write!(
                f,
                "{separator}'{}:{}{}",
                capability.group, capability.name, capability.appendix
            )?;
            if let Some(version) = capability.version {
                write!(f, ":{version}")?;
            }
            f.write_str("'")
        })
    }
}

pub fn no_variant_with_capabilities(
    variants: &[Variant<'_>],
    selectors: &[CapabilitySelector<'_>],
    (module, version): (Coordinates<'_>, &str),
    target: impl fmt::Display,
) -> String {
    let mut out = format!("Unable to find a variant of '{target}' with the requested ");
    if let [only] = selectors {
        write!(out, "capability: {only}").ok();
    } else {
        out.push_str("capabilities: [");
        selectors.iter().enumerate().for_each(|(index, selector)| {
            let separator = if index == 0 { "" } else { ", " };
            write!(out, "{separator}{selector}").ok();
        });
        out.push(']');
    }
    out.push(':');
    let implicit = Capability {
        group: module.group,
        name: module.name,
        version: Some(version),
        appendix: "",
    };
    let mut variants = variants.iter().collect::<Vec<_>>();
    variants.sort_by_key(|variant| variant.name);
    variants.iter().for_each(|variant| {
        let described = Described {
            capabilities: variant.capabilities,
            implicit,
        };
        write!(out, "\n   - Variant '{}' provides {described}", variant.name).ok();
    });
    out
}
