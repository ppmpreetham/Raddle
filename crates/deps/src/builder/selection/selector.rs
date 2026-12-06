use std::cmp::Ordering;

use super::{
    descriptor::Target,
    entities::{ComponentId, EdgeId, ModuleId, Replacement, Reuse, SelectorId, StrictVersions},
    state::ResolveState,
    version::{Constraint, Selector, compare},
};

struct Ranking<'a> {
    project: bool,
    latest: bool,
    dynamic: bool,
    required: &'a str,
    preferred: &'a str,
}

const fn exact(selector: Option<Selector<'_>>) -> &str {
    match selector {
        Some(Selector::Exact(version)) => version,
        Some(Selector::Prefix(_) | Selector::Range { .. } | Selector::Latest(_)) | None => "",
    }
}

fn ranking(constraint: Option<Constraint<'_>>) -> Ranking<'_> {
    constraint.map_or(
        Ranking {
            project: true,
            latest: false,
            dynamic: false,
            required: "",
            preferred: "",
        },
        |constraint| Ranking {
            project: false,
            latest: matches!(constraint.required(), Selector::Latest(_)),
            dynamic: constraint.is_dynamic(),
            required: exact(Some(constraint.required())),
            preferred: exact(constraint.preferred()),
        },
    )
}

fn compare_selectors(left: Option<Constraint<'_>>, right: Option<Constraint<'_>>) -> Ordering {
    let (left, right) = (ranking(left), ranking(right));
    right
        .project
        .cmp(&left.project)
        .then_with(|| right.latest.cmp(&left.latest))
        .then_with(|| left.dynamic.cmp(&right.dynamic))
        .then_with(|| compare(right.required, left.required))
        .then_with(|| compare(right.preferred, left.preferred))
}

impl<'a> ResolveState<'a> {
    pub fn compute_selector(&mut self, edge: EdgeId, ancestors: StrictVersions<'a>, defer: bool) -> bool {
        let target = self.edges[edge].dependency.target;
        let by_ancestor = match target {
            Target::Module { module, .. } => !self.edges[edge].forced && ancestors.contains(module),
            Target::Project(_) => false,
        };
        let selector = self.selector(target, by_ancestor);
        if self.edges[edge].selector == Some(selector) {
            return false;
        }
        self.clear_selector(edge);
        self.use_selector(selector, self.edges[edge].forced, defer);
        self.edges[edge].selector = Some(selector);
        true
    }

    pub fn clear_selector(&mut self, edge: EdgeId) -> bool {
        self.edges[edge]
            .selector
            .take()
            .is_some_and(|selector| self.release_selector(selector, self.edges[edge].forced))
    }

    fn use_selector(&mut self, selector: SelectorId, forced: bool, defer: bool) {
        let state = &mut self.selectors[selector];
        if forced {
            state.forcing += 1;
            state.requires_selection |= state.forcing == 1;
        }
        self.selectors[selector].edges += 1;
        if self.selectors[selector].edges == 1 {
            self.add_selector(self.selectors[selector].module, selector, defer);
        }
    }

    fn release_selector(&mut self, selector: SelectorId, forced: bool) -> bool {
        let state = &mut self.selectors[selector];
        let no_longer_forced = forced && {
            state.forcing -= 1;
            state.forcing == 0
        };
        state.edges -= 1;
        if state.edges > 0 {
            state.requires_selection |= no_longer_forced;
            return no_longer_forced;
        }
        let module = state.module;
        let needs_selection = !state.requires_selection && state.reuse.mark();
        state.requires_selection = true;
        self.remove_selector(module, selector);
        needs_selection
    }

    pub fn can_affect_selection(&self, selector: SelectorId) -> bool {
        let state = &self.selectors[selector];
        state.reuse == Reuse::Reusable || state.requires_selection
    }

    pub fn override_selection(&mut self, selector: SelectorId, selected: ComponentId) {
        let state = &mut self.selectors[selector];
        state.requires_selection = false;
        state.reuse.consume();
        state.module = self.components[selected].module;
    }

    pub fn add_selector(&mut self, module: ModuleId, selector: SelectorId, defer: bool) {
        let target = self.selectors[selector].constraint;
        let selectors = &self.selectors;
        let state = &mut self.modules[module].selectors;
        state.defer = defer;
        let rank = |known: &SelectorId| compare_selectors(selectors[*known].constraint, target);
        let index = match state.list.as_slice() {
            [] => 0,
            _ if state.forced => state.list.len(),
            [first] => usize::from(rank(first).is_le()),
            list => match list.binary_search_by(rank) {
                Ok(0) => 0,
                Ok(found) => found + list[found..].iter().take_while(|known| rank(known).is_eq()).count(),
                Err(insertion) => insertion,
            },
        };
        state.list.insert(index, selector);
        state.forced |= selectors[selector].forcing > 0;
        if let (Replacement::Replaced | Replacement::Overridden, Some(selected)) =
            (self.modules[module].replacement, self.modules[module].selected)
        {
            self.override_selection(selector, selected);
        }
    }

    pub fn remove_selector(&mut self, module: ModuleId, selector: SelectorId) {
        let list = &mut self.modules[module].selectors.list;
        if let Some(index) = list.iter().position(|&known| known == selector) {
            list.remove(index);
        }
    }
}
