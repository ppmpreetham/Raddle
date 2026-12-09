use std::fmt::Write as _;

use super::{Capability, CapabilitySelector, Coordinates, Metadata, ResolveState};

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

impl ResolveState<'_> {
    pub(super) fn no_variant_with_capabilities(
        &self,
        metadata: &Metadata<'_>,
        selectors: &[CapabilitySelector<'_>],
        module: Coordinates<'_>,
        version: &str,
    ) -> String {
        let mut out = format!("Unable to find a variant of '{module}:{version}' with the requested ");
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
        metadata.variants.iter().for_each(|variant| {
            let mut described = variant
                .capabilities
                .iter()
                .map(|capability| {
                    let version = capability
                        .version
                        .map_or_else(String::new, |version| format!(":{version}"));
                    format!(
                        "'{}:{}{}{version}'",
                        capability.group, capability.name, capability.appendix
                    )
                })
                .collect::<Vec<_>>();
            if described.is_empty() {
                described.push(format!("'{module}:{version}'"));
            }
            described.sort();
            write!(
                out,
                "\n   - Variant '{}' provides {}",
                variant.name,
                described.join(" and ")
            )
            .ok();
        });
        out
    }
}
