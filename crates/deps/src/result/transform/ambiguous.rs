use std::fmt::{self, Write as _};

use super::{Attribute, Attributes, Chain, Registration};

struct Tree(String);

impl Tree {
    fn node(&mut self, depth: usize, text: impl fmt::Display, children: bool) {
        if !self.0.is_empty() {
            self.0.push('\n');
        }
        (1..depth).for_each(|_| self.0.push_str("    "));
        if depth > 0 {
            self.0.push_str("  - ");
        }
        write!(self.0, "{text}").ok();
        if children {
            self.0.push(':');
        }
    }

    fn attributes(&mut self, depth: usize, attributes: &[Attribute<'_>]) {
        let mut sorted = attributes.iter().collect::<Vec<_>>();
        sorted.sort_by_key(|(name, _)| *name);
        sorted
            .into_iter()
            .for_each(|(name, value)| self.node(depth, format_args!("{name} '{value}'"), false));
    }
}

struct Summary<'s>(&'s [Registration<'s>], Chain<'s>);

impl fmt::Display for Summary<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.1.steps.iter().enumerate().try_for_each(|(index, step)| {
            let arrow = if index == 0 { "" } else { " -> " };
            write!(f, "{arrow}'{}'", self.0[step.registration].name())
        })
    }
}

pub fn message<'a>(
    registrations: &'a [Registration<'a>],
    (component, source, attributes): (&dyn fmt::Display, &dyn fmt::Display, &[Attribute<'_>]),
    requested: &[Attribute<'_>],
    chains: &mut [Chain<'a>],
) -> String {
    let key = |chain: &Chain<'a>| {
        (
            Summary(registrations, *chain).to_string(),
            Attributes(chain.attributes()).to_string(),
        )
    };
    chains.sort_by_cached_key(key);
    let mut tree = Tree(String::new());
    tree.node(
        0,
        format_args!(
            "Found multiple transformation chains that produce a variant of '{component}' with requested attributes"
        ),
        true,
    );
    tree.attributes(1, requested);
    tree.node(0, "Found the following transformation chains", true);
    tree.node(1, format_args!("From {source}"), true);
    tree.node(2, "With source attributes", !attributes.is_empty());
    tree.attributes(3, attributes);
    tree.node(2, "Candidate transformation chains", true);
    chains.iter().for_each(|&chain| {
        tree.node(
            3,
            format_args!("Transformation chain: {}", Summary(registrations, chain)),
            true,
        );
        chain.steps.iter().for_each(|step| {
            let registration = registrations[step.registration];
            tree.node(4, format_args!("'{}'", registration.name()), true);
            tree.node(5, "Converts from attributes", !registration.from.is_empty());
            tree.attributes(6, registration.from);
            tree.node(5, "To attributes", !registration.to.is_empty());
            tree.attributes(6, registration.to);
        });
    });
    tree.0
}
