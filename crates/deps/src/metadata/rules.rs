use std::iter;

mod list;
mod parts;

use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{AttributeValue as DeclaredValue, ComponentDetails, VariantRule};

use list::Actions;
use parts::merged;

use super::{
    config::{self, LEGACY_CONFIGURATIONS, STATUS_ATTRIBUTE},
    derive,
    descriptor::{
        self, Attribute, AttributeValue, Capability, IvyConfiguration, Metadata, Variant,
        declared_attribute as attribute,
    },
    error::{self, RuleError},
    version,
};

#[derive(Clone, Copy)]
struct Component<'r, 'a> {
    arena: &'a Bump,
    details: &'r [&'a ComponentDetails],
    coordinates: (&'a str, &'a str, &'a str),
    attributes: &'a [Attribute<'a>],
    actions: Actions,
    capabilities: bool,
    ivy: bool,
    module_artifacts: bool,
}

impl<'r, 'a> Component<'r, 'a> {
    fn rules(self) -> impl Iterator<Item = &'a VariantRule> + Clone + use<'r, 'a> {
        self.details.iter().flat_map(|details| &details.variants)
    }

    fn matching(self, name: &'r str) -> impl Iterator<Item = &'a VariantRule> + Clone + use<'r, 'a> {
        self.rules()
            .filter(move |rule| rule.name.as_deref().is_none_or(|known| known == name))
    }

    const fn implicit(self) -> Capability<'a> {
        let (group, name, version) = self.coordinates;
        Capability {
            group,
            name,
            version: Some(version),
            appendix: "",
        }
    }

    fn variant(
        self,
        base: &Variant<'a>,
        name: &'a str,
        attributes: &'a [Attribute<'a>],
    ) -> Result<Variant<'a>, RuleError<'a>> {
        let rules = self.matching(name);
        let capabilities = if self.capabilities {
            parts::capabilities(
                self.arena,
                base.capabilities,
                self.implicit(),
                rules.clone().map(|rule| &rule.capabilities),
            )?
        } else {
            base.capabilities
        };
        Ok(Variant {
            name,
            attributes: merged(
                self.arena,
                attributes,
                rules.clone().flat_map(|rule| &rule.attributes).map(attribute),
            ),
            dependencies: list::dependencies(self.arena, base.dependencies, &rules, self.actions),
            files: parts::files(
                self.arena,
                base.files,
                rules.map(|rule| &rule.files),
                self.module_artifacts,
            )?,
            capabilities,
            ivy: base.ivy,
        })
    }

    fn added(self, rule: &'a VariantRule, base: Option<&Variant<'a>>) -> Result<Variant<'a>, RuleError<'a>> {
        let name = rule.name.as_deref().unwrap_or_default();
        let empty = Variant {
            name,
            attributes: &[],
            dependencies: &[],
            files: &[],
            capabilities: &[],
            ivy: None,
        };
        let base = base.unwrap_or(&empty);
        let attributes = merged(self.arena, base.attributes, self.attributes.iter().copied());
        let ivy = self.ivy.then(|| {
            &*self.arena.alloc(IvyConfiguration {
                hierarchy: self.arena.alloc_slice_copy(&[name]),
                visible: true,
                transitive: true,
                excludes: base.ivy.map_or(&[][..], |ivy| ivy.excludes),
            })
        });
        self.variant(&Variant { ivy, ..*base }, name, attributes)
    }

    fn additions(
        self,
        variants: &mut ArenaVec<'a, Variant<'a>>,
        legacy: Option<&Variant<'a>>,
    ) -> Result<(), RuleError<'a>> {
        let existing = variants.len();
        for rule in self.rules() {
            let Some(addition) = &rule.addition else {
                continue;
            };
            let Some(base) = addition.base.as_deref() else {
                variants.push(self.added(rule, None)?);
                continue;
            };
            let found = match legacy {
                Some(legacy) => LEGACY_CONFIGURATIONS.contains(&base).then_some(*legacy),
                None => variants[..existing]
                    .iter()
                    .find(|variant| variant.name == base)
                    .copied(),
            };
            match found {
                Some(found) => variants.push(self.added(rule, Some(&found))?),
                None if addition.lenient => {}
                None => {
                    return Err(RuleError::Base {
                        kind: if self.module_artifacts {
                            "Configuration"
                        } else {
                            "Variant"
                        },
                        base,
                        coordinates: self.coordinates,
                    });
                }
            }
        }
        Ok(())
    }
}

fn statuses<'a>(
    arena: &'a Bump,
    metadata: &Metadata<'a>,
    details: &[&'a ComponentDetails],
) -> (&'a str, &'a [&'a str]) {
    let status = details.iter().fold(metadata.status, |status, details| {
        let attributed = details.attributes.iter().rev().find_map(|(name, value)| match value {
            DeclaredValue::Text(text) if name == STATUS_ATTRIBUTE => Some(text.as_str()),
            DeclaredValue::Text(_) | DeclaredValue::Flag(_) | DeclaredValue::Number(_) => None,
        });
        details.status.as_deref().or(attributed).unwrap_or(status)
    });
    let scheme = details
        .iter()
        .rev()
        .find_map(|details| details.status_scheme.as_deref())
        .map_or(metadata.status_scheme, |scheme| {
            ArenaVec::from_iter_in(scheme.iter().map(String::as_str), arena).into_bump_slice()
        });
    (status, scheme)
}

pub fn apply<'a>(
    arena: &'a Bump,
    metadata: &'a Metadata<'a>,
    details: &[&'a ComponentDetails],
    coordinates: (&'a str, &'a str, &'a str),
) -> Result<&'a Metadata<'a>, RuleError<'a>> {
    let processed = if details.is_empty() {
        metadata
    } else {
        rewrite(arena, metadata, details, coordinates)?
    };
    if processed.status_scheme.contains(&processed.status) {
        return Ok(attributed(arena, processed));
    }
    Err(RuleError::Status {
        status: processed.status,
        scheme: processed.status_scheme,
        coordinates,
    })
}

fn attributed<'a>(arena: &'a Bump, metadata: &'a Metadata<'a>) -> &'a Metadata<'a> {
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

fn rewrite<'a>(
    arena: &'a Bump,
    metadata: &'a Metadata<'a>,
    details: &[&'a ComponentDetails],
    coordinates: (&'a str, &'a str, &'a str),
) -> Result<&'a Metadata<'a>, RuleError<'a>> {
    let component = Component {
        arena,
        details,
        coordinates,
        attributes: merged(
            arena,
            &[],
            details.iter().flat_map(|details| &details.attributes).map(attribute),
        ),
        actions: Actions::of(details.iter().flat_map(|details| &details.variants)),
        capabilities: details
            .iter()
            .flat_map(|details| &details.variants)
            .any(|rule| !rule.capabilities.remove.is_empty() || !rule.capabilities.add.is_empty()),
        ivy: metadata.variants.iter().any(|variant| variant.ivy.is_some()),
        module_artifacts: metadata.variants.is_empty() || metadata.variants.iter().any(|variant| variant.ivy.is_some()),
    };
    let changing = details
        .iter()
        .rev()
        .find_map(|details| details.changing)
        .unwrap_or(metadata.changing);
    let (dependencies, capabilities, files, variants) = if metadata.variants.is_empty() {
        let declared = derive::main_files(arena, metadata, (coordinates.1, coordinates.2));
        let legacy = Variant {
            name: LEGACY_CONFIGURATIONS[0],
            attributes: &[],
            dependencies: metadata.dependencies,
            files: declared,
            capabilities: &[],
            ivy: None,
        };
        let legacy = component.variant(&legacy, legacy.name, &[])?;
        let mut added = ArenaVec::new_in(arena);
        component.additions(&mut added, Some(&legacy))?;
        let files = (!std::ptr::eq(legacy.files, declared)).then_some(legacy.files);
        (legacy.dependencies, legacy.capabilities, files, added.into_bump_slice())
    } else {
        let mut variants = ArenaVec::new_in(arena);
        for variant in metadata.variants {
            let attributes = merged(arena, component.attributes, variant.attributes.iter().copied());
            variants.push(component.variant(variant, variant.name, attributes)?);
        }
        component.additions(&mut variants, None)?;
        (
            metadata.dependencies,
            metadata.capabilities,
            metadata.files,
            variants.into_bump_slice(),
        )
    };
    let (status, status_scheme) = statuses(arena, metadata, details);
    Ok(arena.alloc(Metadata {
        repository: metadata.repository,
        changing,
        status,
        status_scheme,
        packaging: metadata.packaging,
        dependencies,
        capabilities,
        files,
        maven: metadata.maven,
        relocated: metadata.relocated,
        descriptors: metadata.descriptors,
        attributes: metadata.attributes,
        variants,
    }))
}
