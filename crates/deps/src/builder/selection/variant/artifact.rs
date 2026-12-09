use std::fmt;

use super::{Attribute, ResolveState, Tree, describe, is_matching, matches, section};

impl ResolveState<'_> {
    pub fn matching(&self, candidates: &[&[Attribute<'_>]], requested: &[Attribute<'_>]) -> Vec<usize> {
        matches(self.schema(), candidates, requested)
    }

    pub fn is_compatible(&self, candidate: &[Attribute<'_>], requested: &[Attribute<'_>]) -> bool {
        is_matching(self.schema(), candidate, requested)
    }

    pub fn no_compatible_artifact(
        &self,
        target: impl fmt::Display,
        (candidate, attributes): (impl fmt::Display, &[Attribute<'_>]),
        requested: &[Attribute<'_>],
    ) -> String {
        let mut tree = Tree(String::new());
        tree.node(
            0,
            format_args!("No variants of {target} match the consumer attributes:"),
        );
        self.assess(&mut tree, candidate, attributes, requested);
        tree.0
    }

    pub(super) fn assess(
        &self,
        tree: &mut Tree,
        label: impl fmt::Display,
        attributes: &[Attribute<'_>],
        requested: &[Attribute<'_>],
    ) {
        let mut compatible = Vec::new();
        let mut provided = Vec::new();
        let mut needed = Vec::new();
        let mut missing = Vec::new();
        requested.iter().for_each(
            |&(name, value)| match attributes.iter().find(|(candidate, _)| *candidate == name) {
                Some(&(_, candidate)) if self.schema().match_value(name, value, candidate) => {
                    compatible.push((name, candidate));
                }
                Some(&(_, candidate)) => {
                    provided.push((name, candidate));
                    needed.push((name, value));
                }
                None => missing.push(format!("Doesn't say anything about {name} (required '{value}')")),
            },
        );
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
        tree.node(1, format_args!("{label}{declares}{colon}"));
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
        section(tree, "Other compatible attribute", missing);
    }
}
