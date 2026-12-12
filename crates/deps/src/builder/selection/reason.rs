use super::{
    descriptor::{Capability, SelectionCause},
    entities::{Cause, ComponentId, ROOT, Rule, SelectorId},
    state::ResolveState,
};

impl ResolveState<'_> {
    pub fn selection_reasons(&self, component: ComponentId) -> Vec<(SelectionCause, Option<String>)> {
        if component == self.nodes[ROOT].component {
            return vec![(SelectionCause::Root, None)];
        }
        let mut reasons: Vec<(SelectionCause, Option<String>)> = Vec::new();
        let mut add = |reason: (SelectionCause, Option<String>)| {
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        };
        let module = self.components[component].module;
        let choice = |selector: SelectorId| {
            let state = &self.selectors[selector];
            state.prefer.or(state.result).and_then(Result::ok)
        };
        for &selector in &self.modules[module].selectors.list {
            choice(selector)
                .map_or(&[][..], |choice| choice.by_rule)
                .iter()
                .for_each(|&(version, reason)| {
                    let because = reason.map_or_else(String::new, |reason| format!(" because {reason}"));
                    add((SelectionCause::Rejection, Some(format!("{version} by rule{because}"))));
                });
        }
        let incoming = self.modules[module]
            .selected
            .into_iter()
            .flat_map(|selected| &self.components[selected].nodes)
            .flat_map(|&node| &self.nodes[node].incoming)
            .chain(&self.modules[module].unattached);
        for &edge in incoming {
            let state = &self.edges[edge];
            let by_ancestor = state
                .selector
                .is_some_and(|selector| self.selectors[selector].by_ancestor);
            let because = self.dependency_reason(edge);
            let unmatched = state
                .selector
                .and_then(choice)
                .filter(|_| !by_ancestor)
                .map_or(&[][..], |choice| choice.unmatched);
            let because = match unmatched {
                [] => because,
                unmatched => Some(versions("didn't match", unmatched, because.as_deref())),
            };
            add(match (by_ancestor, state.dependency.constraint) {
                (true, _) => (SelectionCause::ByAncestor, because),
                (false, true) => (SelectionCause::Constraint, because),
                (false, false) => (SelectionCause::Requested, because),
            });
            if let Rule::Selected(becauses) = state.rule {
                becauses
                    .iter()
                    .for_each(|because| add((SelectionCause::SelectedByRule, because.map(str::to_owned))));
            }
            if state.forced {
                add((SelectionCause::Forced, None));
            }
        }
        for &cause in &self.components[component].causes {
            add(self.cause_reason(component, cause));
        }
        reasons
    }

    fn cause_reason(&self, component: ComponentId, cause: Cause<'_>) -> (SelectionCause, Option<String>) {
        let capability =
            |capability: Capability<'_>| format!("{}:{}{}", capability.group, capability.name, capability.appendix);
        match cause {
            Cause::VersionConflict => (
                SelectionCause::ConflictResolution,
                Some(self.conflict_versions(component).to_string()),
            ),
            Cause::Replaced { from, to } => (
                SelectionCause::SelectedByRule,
                Some(format!("{} replaced with {to}", self.module_display(from))),
            ),
            Cause::LatestCapability(found) => (
                SelectionCause::ConflictResolution,
                Some(format!("latest version of capability {}", capability(found))),
            ),
            Cause::ExplicitCapability(node) => (
                SelectionCause::ConflictResolution,
                Some(format!(
                    "Explicit selection of {} variant {}",
                    self.component_display(self.nodes[node].component),
                    self.variant_name(node)
                )),
            ),
            Cause::CapabilityBecause(found, reason) => (
                SelectionCause::ConflictResolution,
                Some(format!("On capability {} {reason}", capability(found))),
            ),
        }
    }
}

fn versions(verb: &str, listed: &[&str], because: Option<&str>) -> String {
    let plural = if listed.len() > 1 { "s" } else { "" };
    let because = because.map_or_else(String::new, |because| format!(" because {because}"));
    format!("{verb} version{plural} {}{because}", listed.join(", "))
}
