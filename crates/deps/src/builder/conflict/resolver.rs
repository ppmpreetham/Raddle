use std::cmp::Ordering;

use raddle_model::CapabilityRule;

use super::{
    descriptor::{Capability, Coordinates},
    entities::{ComponentKey, NodeId},
    error::Failure,
    state::ResolveState,
    version::compare,
};

type Candidate<'a> = (NodeId, Capability<'a>);

impl<'a> ResolveState<'a> {
    pub fn resolve_capability(&mut self, group: &str, name: &str, nodes: &[NodeId]) -> Result<(), Failure> {
        if let [only] = *nodes {
            self.resolve_capability_conflict(only, only);
            return Ok(());
        }
        let candidates = nodes
            .iter()
            .map(|&node| {
                let capability = self
                    .find_capability(node, group, name)
                    .expect("a node in a capability conflict provides the capability");
                (node, capability)
            })
            .collect::<Vec<Candidate<'a>>>();
        match self.find_selected_candidate(group, name, &candidates)? {
            Some(winner) => {
                self.resolve_capability_conflict(winner, winner);
                candidates
                    .iter()
                    .filter(|&&(node, _)| node != winner)
                    .for_each(|&(node, _)| self.resolve_capability_conflict(node, winner));
            }
            None => candidates.iter().for_each(|&(node, capability)| {
                let others = candidates
                    .iter()
                    .map(|&(other, _)| other)
                    .filter(|&other| other != node);
                self.reject_for_capability_conflict(node, capability, others);
            }),
        }
        Ok(())
    }

    fn find_selected_candidate(
        &self,
        group: &str,
        name: &str,
        initial: &[Candidate<'a>],
    ) -> Result<Option<NodeId>, Failure> {
        let rules = self.build.strategies().strategy(self.root).capability_rules();
        let mut candidates = initial.to_vec();
        for rule in rules.iter().filter(|rule| rule.applies_to(group, name)) {
            if rule.selects_highest_version() {
                let highest = highest_versions(&candidates);
                if let [(winner, _)] = *highest {
                    return Ok(Some(winner));
                }
                candidates = highest;
            } else if let Some(winner) = self.selected_by(rule, (group, name), &candidates)? {
                return Ok(Some(winner));
            }
        }
        Ok(None)
    }

    fn selected_by(
        &self,
        rule: &CapabilityRule,
        (group, name): (&str, &str),
        candidates: &[Candidate<'a>],
    ) -> Result<Option<NodeId>, Failure> {
        let Some(select) = rule.selected() else {
            return Ok(None);
        };
        let module = Coordinates {
            group: select.module().group(),
            name: select.module().name(),
        };
        let matches = |node: NodeId| match self.components[self.nodes[node].component].key {
            ComponentKey::Module {
                module: candidate,
                version,
            } => candidate == module && select.version().is_none_or(|selected| selected == version),
            ComponentKey::Project(_) => false,
        };
        if let Some(variant) = select.variant() {
            return Ok(candidates
                .iter()
                .map(|&(node, _)| node)
                .find(|&node| matches(node) && self.variant_name(node) == variant));
        }
        let lenient = |node: NodeId| match self.components[self.nodes[node].component].key {
            ComponentKey::Module { module: candidate, .. } => candidate == module,
            ComponentKey::Project(_) => false,
        };
        let found = candidates
            .iter()
            .map(|&(node, _)| node)
            .find(|&node| matches(node))
            .or_else(|| candidates.iter().map(|&(node, _)| node).find(|&node| lenient(node)));
        found.map(Some).ok_or_else(|| {
            let mut names = candidates
                .iter()
                .map(|&(node, _)| self.node_display(node).to_string())
                .collect::<Vec<_>>();
            names.sort();
            let selected = select
                .version()
                .map_or_else(|| module.to_string(), |version| format!("{module}:{version}"));
            Failure::Local(format!(
                "{selected} is not a valid candidate for conflict resolution on capability '{group}:{name}': candidates are [{}]",
                names.join(", ")
            ))
        })
    }

    fn resolve_capability_conflict(&mut self, node: NodeId, winner: NodeId) {
        self.nodes[node].capability_conflicts -= 1;
        if winner == node {
            self.on_more_selected(node);
        } else {
            self.nodes[node].capability_replacement = Some(winner);
            self.restart_incoming_edges(node);
        }
    }

    fn reject_for_capability_conflict(
        &mut self,
        node: NodeId,
        capability: Capability<'a>,
        others: impl Iterator<Item = NodeId>,
    ) {
        let state = &mut self.nodes[node];
        match &mut state.capability_reject {
            Some((rejected, conflicted)) if *rejected == capability => others.for_each(|other| {
                if !conflicted.contains(&other) {
                    conflicted.push(other);
                }
            }),
            reject => *reject = Some((capability, others.collect())),
        }
        state.capability_conflicts -= 1;
        self.on_more_selected(node);
    }
}

fn highest_versions<'a>(candidates: &[Candidate<'a>]) -> Vec<Candidate<'a>> {
    let order = |left: Option<&str>, right: Option<&str>| match (left, right) {
        (Some(left), Some(right)) => compare(left, right),
        (left, right) => left.is_some().cmp(&right.is_some()),
    };
    candidates
        .iter()
        .fold(Vec::new(), |mut highest: Vec<Candidate<'a>>, &candidate| {
            match highest
                .first()
                .map(|&(_, best)| order(candidate.1.version, best.version))
            {
                None | Some(Ordering::Equal) => highest.push(candidate),
                Some(Ordering::Greater) => {
                    highest.clear();
                    highest.push(candidate);
                }
                Some(Ordering::Less) => {}
            }
            highest
        })
}
