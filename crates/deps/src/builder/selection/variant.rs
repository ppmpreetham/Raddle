use std::fmt::Write;

use bumpalo::collections::Vec as ArenaVec;
use smallvec::SmallVec;

mod artifact;
mod capable;
mod matching;
mod schema;

use capable::{Described, no_variant_with_capabilities, provides};
use matching::{is_matching, matches};
use schema::Schema;

use super::{
    config,
    descriptor::{self, Attribute, Capability, CapabilitySelector, Coordinates, Dependency, Variant},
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
    let title = if variant.capabilities.len() > 1 {
        "capabilities"
    } else {
        "capability"
    };
    let described = Described {
        capabilities: variant.capabilities,
        implicit: Capability {
            group: module.group,
            name: module.name,
            version: Some(version),
            appendix: "",
        },
    };
    format!("{title} {described}")
}

impl<'a> ResolveState<'a> {
    pub fn requested_attributes(&self, edge: EdgeId) -> &'a [Attribute<'a>] {
        self.edges[edge].attributes
    }

    pub fn merged_attributes(&self, dependency: &Dependency<'a>) -> &'a [Attribute<'a>] {
        let own = dependency.attributes;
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

    fn target_schema(&self, target: ComponentId) -> Schema<'a> {
        let project = self.build.configurations().get(self.root).project();
        let strategies = self.build.strategies();
        let producer = match self.components[target].key {
            ComponentKey::Project { project, .. } => strategies.has_jvm_ecosystem(project),
            ComponentKey::Module { .. } => false,
        };
        Schema::new(
            strategies.has_jvm_ecosystem(project) || producer,
            strategies.schema(project),
        )
    }

    pub fn select_variant(
        &self,
        edge: EdgeId,
        target: ComponentId,
        variants: &'a [Variant<'a>],
    ) -> Result<usize, String> {
        let (ComponentKey::Module { module, version } | ComponentKey::Project { module, version, .. }) =
            self.components[target].key;
        let requested = self.requested_attributes(edge);
        if variants.is_empty() {
            return Err(self.no_matching_variant(variants, requested, target));
        }
        let selectors = self.edges[edge].dependency.capabilities;
        let capable = |index: &usize, lenient| {
            provides(
                variants[*index].capabilities,
                selectors,
                (module.group, module.name),
                lenient,
            )
        };
        let providing = (0..variants.len())
            .filter(|index| capable(index, true))
            .collect::<SmallVec<[usize; 8]>>();
        if providing.is_empty() {
            let display = self.component_display(target);
            return Err(no_variant_with_capabilities(
                variants,
                selectors,
                (module, version),
                display,
            ));
        }
        let attributes = providing
            .iter()
            .map(|&index| variants[index].attributes)
            .collect::<SmallVec<[&[Attribute<'_>]; 8]>>();
        let schema = self.target_schema(target);
        let mut found = matches(schema, &attributes, requested);
        found.iter_mut().for_each(|index| *index = providing[*index]);
        if found.len() > 1 {
            found.retain(|index| capable(index, false));
            if found.len() > 1 {
                let attributes = found
                    .iter()
                    .map(|&index| variants[index].attributes)
                    .collect::<SmallVec<[&[Attribute<'_>]; 8]>>();
                let mut narrowed = matches(schema, &attributes, requested);
                narrowed.iter_mut().for_each(|index| *index = found[*index]);
                found = narrowed;
            }
        }
        match found.as_slice() {
            &[single] => Ok(single),
            [] => Err(self.no_matching_variant(variants, requested, target)),
            ambiguous => Err(self.ambiguous_variants(variants, ambiguous, requested, target)),
        }
    }

    fn no_matching_variant(
        &self,
        variants: &[Variant<'_>],
        requested: &[Attribute<'_>],
        target: ComponentId,
    ) -> String {
        let attributes = variants.iter().map(|variant| variant.attributes);
        let schema = self.target_schema(target);
        let target = self.component_display(target);
        if let Some((wanted, minimum)) = schema.jvm_too_new(attributes, requested) {
            return format!(
                "Dependency resolution is looking for a library compatible with JVM runtime version {wanted}, but '{target}' is only compatible with JVM runtime version {minimum} or newer."
            );
        }
        let mut tree = Tree(String::new());
        if requested.is_empty() {
            tree.node(0, format_args!("Unable to find a matching variant of {target}"));
        } else {
            tree.node(
                0,
                format_args!(
                    "No matching variant of {target} was found. The consumer was configured to find {} but:",
                    describe(&mut requested.to_owned())
                ),
            );
        }
        if variants.is_empty() {
            tree.node(1, "No variants exist.");
        }
        let mut variants = variants.iter().collect::<Vec<_>>();
        variants.sort_by(|left, right| left.name.cmp(right.name));
        variants.into_iter().for_each(|variant| {
            self.assess(
                &mut tree,
                format_args!("Variant '{}'", variant.name),
                variant.attributes,
                requested,
            );
        });
        tree.0
    }

    fn ambiguous_variants(
        &self,
        variants: &[Variant<'_>],
        ambiguous: &[usize],
        requested: &[Attribute<'_>],
        target: ComponentId,
    ) -> String {
        let (ComponentKey::Module { module, version } | ComponentKey::Project { module, version, .. }) =
            self.components[target].key;
        let schema = self.target_schema(target);
        let target = self.component_display(target);
        let mut tree = Tree(String::new());
        let mut names = ambiguous.iter().map(|&index| &variants[index]).collect::<Vec<_>>();
        names.sort_by(|left, right| left.name.cmp(right.name));
        if requested.is_empty() {
            tree.node(
                0,
                format_args!("Cannot choose between the available variants of {target}:"),
            );
        } else {
            tree.node(
                0,
                format_args!(
                    "The consumer was configured to find {}. However we cannot choose between the following variants of {target}:",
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
                .all(|variant| is_matching(schema, variant.attributes, requested))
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
