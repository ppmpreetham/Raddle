use std::fmt::Write;

use bumpalo::collections::Vec as ArenaVec;

mod matching;
mod schema;

use matching::{is_matching, matches};
use schema::Schema;

use super::{
    config,
    descriptor::{self, Attribute, Coordinates, Metadata, Variant},
    entities::{ComponentId, ComponentKey, EdgeId},
    state::ResolveState,
};

struct Tree(String);

impl Tree {
    fn node(&mut self, depth: usize, text: impl std::fmt::Display) {
        if depth == 0 {
            write!(self.0, "{text}").ok();
        } else {
            write!(self.0, "\n{}  - {text}", "    ".repeat(depth - 1)).ok();
        }
    }
}

fn describe(attributes: &mut Vec<Attribute<'_>>) -> String {
    attributes.sort_by(|left, right| left.0.cmp(right.0));
    attributes
        .iter()
        .map(|(name, value)| format!("attribute '{name}' with value '{value}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn capabilities(variant: &Variant<'_>, module: Coordinates<'_>, version: &str) -> String {
    let mut names = variant
        .capabilities
        .iter()
        .map(|capability| match capability.version {
            Some(version) => format!(
                "'{}:{}{}:{version}'",
                capability.group, capability.name, capability.appendix
            ),
            None => format!("'{}:{}{}'", capability.group, capability.name, capability.appendix),
        })
        .collect::<Vec<_>>();
    if names.is_empty() {
        names.push(format!("'{module}:{version}'"));
    }
    names.sort();
    let title = if names.len() > 1 { "capabilities" } else { "capability" };
    format!("{title} {}", names.join(" and "))
}

impl<'a> ResolveState<'a> {
    pub fn requested_attributes(&self, edge: EdgeId) -> &'a [Attribute<'a>] {
        let own = self.edges[edge].dependency.attributes;
        if own.is_empty() {
            return self.consumer;
        }
        let merged = self
            .consumer
            .iter()
            .filter(|(name, _)| !own.iter().any(|(known, _)| known == name))
            .chain(own)
            .copied();
        ArenaVec::from_iter_in(merged, self.arena).into_bump_slice()
    }

    fn schema(&self) -> Schema<'a> {
        let project = self.build.configurations().get(self.root).project();
        let strategies = self.build.strategies();
        Schema::new(strategies.has_jvm_ecosystem(project), strategies.schema(project))
    }

    pub fn select_variant(
        &self,
        edge: EdgeId,
        target: ComponentId,
        metadata: &'a Metadata<'a>,
    ) -> Result<usize, String> {
        let ComponentKey::Module { module, version } = self.components[target].key else {
            return Err(String::new());
        };
        let requested = self.requested_attributes(edge);
        let implicit = |variant: &Variant<'_>, lenient: bool| {
            variant.capabilities.is_empty()
                || matches!(variant.capabilities, [only] if only.is_shadowed())
                || variant.capabilities.iter().any(|capability| {
                    capability.group == module.group
                        && capability.name == module.name
                        && (lenient || variant.capabilities.len() == 1)
                })
        };
        let providing = (0..metadata.variants.len())
            .filter(|&index| implicit(&metadata.variants[index], true))
            .collect::<Vec<_>>();
        let attributes = providing
            .iter()
            .map(|&index| metadata.variants[index].attributes)
            .collect::<Vec<_>>();
        let schema = self.schema();
        let mut found = matches(schema, &attributes, requested)
            .into_iter()
            .map(|index| providing[index])
            .collect::<Vec<_>>();
        if found.len() > 1 {
            found.retain(|&index| implicit(&metadata.variants[index], false));
            if found.len() > 1 {
                let attributes = found
                    .iter()
                    .map(|&index| metadata.variants[index].attributes)
                    .collect::<Vec<_>>();
                found = matches(schema, &attributes, requested)
                    .into_iter()
                    .map(|index| found[index])
                    .collect();
            }
        }
        match found.as_slice() {
            &[single] => Ok(single),
            [] => Err(self.no_matching_variant(metadata, requested, module, version)),
            ambiguous => Err(self.ambiguous_variants(metadata, ambiguous, requested, module, version)),
        }
    }

    fn no_matching_variant(
        &self,
        metadata: &Metadata<'_>,
        requested: &[Attribute<'_>],
        module: Coordinates<'_>,
        version: &str,
    ) -> String {
        let attributes = metadata.variants.iter().map(|variant| variant.attributes);
        if let Some((wanted, minimum)) = self.schema().jvm_too_new(attributes, requested) {
            return format!(
                "Dependency resolution is looking for a library compatible with JVM runtime version {wanted}, but '{module}:{version}' is only compatible with JVM runtime version {minimum} or newer."
            );
        }
        let mut tree = Tree(String::new());
        if requested.is_empty() {
            tree.node(
                0,
                format_args!("Unable to find a matching variant of {module}:{version}"),
            );
        } else {
            tree.node(
                0,
                format_args!(
                    "No matching variant of {module}:{version} was found. The consumer was configured to find {} but:",
                    describe(&mut requested.to_owned())
                ),
            );
        }
        let mut variants = metadata.variants.iter().collect::<Vec<_>>();
        variants.sort_by(|left, right| left.name.cmp(right.name));
        variants.into_iter().for_each(|variant| {
            let mut compatible = Vec::new();
            let mut provided = Vec::new();
            let mut needed = Vec::new();
            let mut missing = Vec::new();
            requested.iter().for_each(|&(name, value)| {
                match variant.attributes.iter().find(|(candidate, _)| *candidate == name) {
                    Some(&(_, candidate)) if self.schema().match_value(name, value, candidate) => {
                        compatible.push((name, candidate));
                    }
                    Some(&(_, candidate)) => {
                        provided.push((name, candidate));
                        needed.push((name, value));
                    }
                    None => missing.push(format!("Doesn't say anything about {name} (required '{value}')")),
                }
            });
            let declares = if compatible.is_empty() {
                String::new()
            } else {
                format!(" declares {}", describe(&mut compatible))
            };
            missing.sort();
            let colon = if provided.is_empty() && missing.is_empty() {
                ""
            } else {
                ":"
            };
            tree.node(1, format_args!("Variant '{}'{declares}{colon}", variant.name));
            if !provided.is_empty() {
                tree.node(
                    2,
                    format_args!(
                        "Incompatible because this component declares {} and the consumer needed {}",
                        describe(&mut provided),
                        describe(&mut needed)
                    ),
                );
            }
            section(&mut tree, "Other compatible attribute", missing);
        });
        tree.0
    }

    fn ambiguous_variants(
        &self,
        metadata: &Metadata<'_>,
        ambiguous: &[usize],
        requested: &[Attribute<'_>],
        module: Coordinates<'_>,
        version: &str,
    ) -> String {
        let mut tree = Tree(String::new());
        let mut names = ambiguous
            .iter()
            .map(|&index| &metadata.variants[index])
            .collect::<Vec<_>>();
        names.sort_by(|left, right| left.name.cmp(right.name));
        if requested.is_empty() {
            tree.node(
                0,
                format_args!("Cannot choose between the available variants of {module}:{version}:"),
            );
        } else {
            tree.node(
                0,
                format_args!(
                    "The consumer was configured to find {}. However we cannot choose between the following variants of {module}:{version}:",
                    describe(&mut requested.to_owned())
                ),
            );
        }
        names.iter().for_each(|variant| tree.node(1, variant.name));
        tree.node(0, "\nAll of them match the consumer attributes:");
        names.iter().for_each(|variant| {
            let mut compatible = variant
                .attributes
                .iter()
                .filter(|(name, _)| requested.iter().any(|(known, _)| known == name))
                .copied()
                .collect::<Vec<_>>();
            let declares = if compatible.is_empty() {
                String::new()
            } else {
                format!(" declares {}", describe(&mut compatible))
            };
            let mut other = variant
                .attributes
                .iter()
                .filter(|(name, _)| !requested.iter().any(|(known, _)| known == name))
                .map(|(name, value)| format!("Provides {name} '{value}' but the consumer didn't ask for it"))
                .chain(
                    requested
                        .iter()
                        .filter(|(name, _)| !variant.attributes.iter().any(|(known, _)| known == name))
                        .map(|(name, value)| format!("Doesn't say anything about {name} (required '{value}')")),
                )
                .collect::<Vec<_>>();
            other.sort();
            let colon = if other.is_empty() { "" } else { ":" };
            tree.node(
                1,
                format_args!(
                    "Variant '{}' {}{declares}{colon}",
                    variant.name,
                    capabilities(variant, module, version)
                ),
            );
            section(&mut tree, "Unmatched attribute", other);
        });
        debug_assert!(
            names
                .iter()
                .all(|variant| is_matching(self.schema(), variant.attributes, requested))
        );
        tree.0
    }
}

fn section(tree: &mut Tree, title: &str, values: Vec<String>) {
    if values.is_empty() {
        return;
    }
    let plural = if values.len() > 1 { "s" } else { "" };
    tree.node(2, format_args!("{title}{plural}:"));
    values.into_iter().for_each(|value| tree.node(3, value));
}
