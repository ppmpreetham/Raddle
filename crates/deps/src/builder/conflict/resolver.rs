use std::cmp::Ordering;

use raddle_model::{Build, CapabilityRule};

use super::{
    descriptor::{Capability, Coordinates},
    entities::{Cause, ComponentKey, NodeId},
    error::Failure,
    state::ResolveState,
    version::compare,
};

type Candidate<'a> = (NodeId, Capability<'a>);

pub type CapabilityId<'s> = (&'s str, &'s str, &'s str);

impl<'a> ResolveState<'a> {
    pub fn resolve_capability(&mut self, id: CapabilityId<'_>, nodes: &[NodeId]) -> Result<(), Failure> {
        if let [only] = *nodes {
            self.resolve_capability_conflict(only, only);
            return Ok(());
        }
        let candidates = nodes
            .iter()
            .map(|&node| {
                let capability = self
                    .find_capability(node, id)
                    .expect("a node in a capability conflict provides the capability");
                (node, capability)
            })
            .collect::<Vec<Candidate<'a>>>();
        match self.find_selected_candidate(id, &candidates)? {
            Some((winner, cause)) => {
                self.resolve_capability_conflict(winner, winner);
                let component = self.nodes[winner].component;
                self.components[component].causes.push(cause);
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
        id: CapabilityId<'_>,
        initial: &[Candidate<'a>],
    ) -> Result<Option<(NodeId, Cause<'a>)>, Failure> {
        let build: &'a Build = self.build;
        let rules = build.strategies().strategy(self.root).capability_rules();
        let mut candidates = initial.to_vec();
        for rule in rules.iter().filter(|rule| rule.applies_to(id.0, id.1, id.2)) {
            let because = |capability: Capability<'a>, otherwise: Cause<'a>| {
                rule.because
                    .as_deref()
                    .map_or(otherwise, |reason| Cause::CapabilityBecause(capability, reason))
            };
            if rule.highest {
                let highest = highest_versions(&candidates);
                if let [(winner, capability)] = *highest {
                    return Ok(Some((winner, because(capability, Cause::LatestCapability(capability)))));
                }
                candidates = highest;
            } else if let Some(winner) = self.selected_by(rule, id, &candidates)? {
                let capability = candidates
                    .iter()
                    .find(|&&(node, _)| node == winner)
                    .map(|&(_, capability)| capability)
                    .expect("the selected node is a candidate");
                return Ok(Some((winner, because(capability, Cause::ExplicitCapability(winner)))));
            }
        }
        Ok(None)
    }

    fn selected_by(
        &self,
        rule: &CapabilityRule,
        (group, name, appendix): CapabilityId<'_>,
        candidates: &[Candidate<'a>],
    ) -> Result<Option<NodeId>, Failure> {
        let Some(select) = &rule.selected else {
            return Ok(None);
        };
        let module = Coordinates {
            group: select.module.group(),
            name: select.module.name(),
        };
        let component = |node: NodeId| match self.components[self.nodes[node].component].key {
            ComponentKey::Module {
                module: candidate,
                version,
            } => Some((candidate, version)),
            ComponentKey::Project { .. } => None,
        };
        let nodes = candidates.iter().map(|&(node, _)| node);
        if let Some(variant) = select.variant.as_deref() {
            return Ok(nodes
                .filter(|&node| component(node) == Some((module, select.version.as_str())))
                .find(|&node| self.variant_name(node) == variant));
        }
        let mut nodes = nodes;
        let found = nodes.find(|&node| component(node).is_some_and(|(candidate, _)| candidate == module));
        found.map(Some).ok_or_else(|| {
            let mut names = candidates
                .iter()
                .map(|&(node, _)| self.node_display(node).to_string())
                .collect::<Vec<_>>();
            names.sort();
            Failure::Local(format!(
                "{module}:{} is not a valid candidate for conflict resolution on capability '{group}:{name}{appendix}': candidates are [{}]",
                select.version,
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
