mod list;
mod parts;

use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{AttributeValue as DeclaredValue, ComponentDetails, VariantRule};

use list::Actions;
use parts::{attribute, merged};

use super::{
    config::{self, JAR_EXTENSION, JAR_TYPES, LEGACY_CONFIGURATIONS, POM_EXTENSION, STATUS_ATTRIBUTE},
    descriptor::{self, Attribute, Capability, IvyConfiguration, Metadata, Variant, VariantFile},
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
    ) -> Result<Variant<'a>, String> {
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

    fn added(self, rule: &'a VariantRule, base: Option<&Variant<'a>>) -> Result<Variant<'a>, String> {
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

    fn additions(self, variants: &[Variant<'a>], legacy: Option<&Variant<'a>>) -> Result<Vec<Variant<'a>>, String> {
        let (group, module, version) = self.coordinates;
        let mut added = Vec::new();
        for rule in self.rules() {
            let Some(addition) = &rule.addition else {
                continue;
            };
            let Some(base_name) = addition.base.as_deref() else {
                added.push(self.added(rule, None)?);
                continue;
            };
            let base = match legacy {
                Some(legacy) => LEGACY_CONFIGURATIONS.contains(&base_name).then_some(legacy),
                None => variants.iter().find(|variant| variant.name == base_name),
            };
            match base {
                Some(base) => added.push(self.added(rule, Some(base))?),
                None if addition.lenient => {}
                None => {
                    let kind = if self.module_artifacts {
                        "Configuration"
                    } else {
                        "Variant"
                    };
                    return Err(format!(
                        "{kind} '{base_name}' not defined in module {group}:{module}:{version}"
                    ));
                }
            }
        }
        Ok(added)
    }
}

fn legacy_files<'a>(
    arena: &'a Bump,
    metadata: &Metadata<'a>,
    (_, name, version): (&str, &str, &str),
) -> &'a [VariantFile<'a>] {
    let extension = if metadata.packaging == POM_EXTENSION || JAR_TYPES.contains(&metadata.packaging) {
        JAR_EXTENSION
    } else {
        metadata.packaging
    };
    let file = bumpalo::format!(in arena, "{}-{}.{}", name, version, extension).into_bump_str();
    arena.alloc_slice_copy(&[VariantFile {
        name: file,
        url: file,
        ivy: None,
    }])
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
) -> Result<&'a Metadata<'a>, String> {
    let processed = if details.is_empty() {
        metadata
    } else {
        rewrite(arena, metadata, details, coordinates)?
    };
    if processed.status_scheme.contains(&processed.status) {
        return Ok(processed);
    }
    let (group, name, version) = coordinates;
    Err(format!(
        "Unexpected status '{}' specified for {group}:{name}:{version}. Expected one of: [{}]",
        processed.status,
        processed.status_scheme.join(", ")
    ))
}

fn rewrite<'a>(
    arena: &'a Bump,
    metadata: &'a Metadata<'a>,
    details: &[&'a ComponentDetails],
    coordinates: (&'a str, &'a str, &'a str),
) -> Result<&'a Metadata<'a>, String> {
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
        let declared = legacy_files(arena, metadata, coordinates);
        let legacy = Variant {
            name: LEGACY_CONFIGURATIONS[0],
            attributes: &[],
            dependencies: metadata.dependencies,
            files: declared,
            capabilities: &[],
            ivy: None,
        };
        let legacy = component.variant(&legacy, legacy.name, &[])?;
        let added = component.additions(&[], Some(&legacy))?;
        let files = (!std::ptr::eq(legacy.files, declared)).then_some(legacy.files);
        (
            legacy.dependencies,
            legacy.capabilities,
            files,
            ArenaVec::from_iter_in(added, arena).into_bump_slice(),
        )
    } else {
        let mut variants = ArenaVec::new_in(arena);
        for variant in metadata.variants {
            let attributes = merged(arena, component.attributes, variant.attributes.iter().copied());
            variants.push(component.variant(variant, variant.name, attributes)?);
        }
        let added = component.additions(&variants, None)?;
        variants.extend(added);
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
        variants,
    }))
}
