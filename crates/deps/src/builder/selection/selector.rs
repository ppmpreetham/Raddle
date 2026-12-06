use std::cmp::Ordering;

use super::{
    descriptor::{Pin, Target},
    entities::{ComponentId, EdgeId, ModuleId, Replacement, Reuse, SelectorId, StrictVersions},
    state::ResolveState,
    version::{Constraint, Selector, compare},
};

const fn exact(selector: Option<Selector<'_>>) -> &str {
    match selector {
        Some(Selector::Exact(version)) => version,
        Some(Selector::Prefix(_) | Selector::Range { .. } | Selector::Latest(_)) | None => "",
    }
}

type Ranking<'a> = (bool, bool, bool, bool, &'a str, &'a str);

fn ranking(constraint: Option<Constraint<'_>>, locked: bool) -> Ranking<'_> {
    constraint.map_or((true, locked, false, false, "", ""), |constraint| {
        (
            false,
            locked,
            matches!(constraint.required(), Selector::Latest(_)),
            constraint.is_dynamic(),
            exact(Some(constraint.required())),
            exact(constraint.preferred()),
        )
    })
}

fn compare_selectors(left: Ranking<'_>, right: Ranking<'_>) -> Ordering {
    let (left_project, left_locked, left_latest, left_dynamic, left_required, left_preferred) = left;
    let (right_project, right_locked, right_latest, right_dynamic, right_required, right_preferred) = right;
    right_project
        .cmp(&left_project)
        .then_with(|| right_locked.cmp(&left_locked))
        .then_with(|| right_latest.cmp(&left_latest))
        .then_with(|| left_dynamic.cmp(&right_dynamic))
        .then_with(|| compare(right_required, left_required))
        .then_with(|| compare(right_preferred, left_preferred))
}

#[derive(Debug, Clone, Copy)]
struct Pins {
    hard: bool,
    soft: bool,
    locked: bool,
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
        let pins = self.pins(edge);
        self.use_selector(selector, pins, defer);
        self.edges[edge].selector = Some(selector);
        true
    }

    pub fn clear_selector(&mut self, edge: EdgeId) -> bool {
        self.edges[edge].selector.take().is_some_and(|selector| {
            let pins = self.pins(edge);
            self.release_selector(selector, pins)
        })
    }

    fn pins(&self, edge: EdgeId) -> Pins {
        let pin = self.edges[edge].dependency.options.pin;
        let forced = self.edges[edge].forced;
        Pins {
            hard: forced && !pin.is_aligned(),
            soft: forced && pin.is_aligned(),
            locked: pin == Pin::Locked,
        }
    }

    fn use_selector(&mut self, selector: SelectorId, Pins { hard, soft, locked }: Pins, defer: bool) {
        let state = &mut self.selectors[selector];
        if hard {
            state.forcing += 1;
            state.requires_selection |= state.forcing == 1;
        }
        if soft {
            state.soft_forcing += 1;
            state.requires_selection |= state.soft_forcing == 1;
        }
        self.forced_platforms |= soft;
        let state = &mut self.selectors[selector];
        if locked {
            state.locking += 1;
            state.requires_selection |= state.locking == 1;
        }
        self.selectors[selector].edges += 1;
        if self.selectors[selector].edges == 1 {
            self.add_selector(self.selectors[selector].module, selector, defer);
        }
    }

    fn release_selector(&mut self, selector: SelectorId, Pins { hard, soft, locked }: Pins) -> bool {
        let state = &mut self.selectors[selector];
        let no_longer_forced = hard && {
            state.forcing -= 1;
            state.forcing == 0
        };
        let no_longer_soft = soft && {
            state.soft_forcing -= 1;
            state.soft_forcing == 0
        };
        let no_longer_forced = no_longer_forced || no_longer_soft;
        let no_longer_locked = locked && {
            state.locking -= 1;
            state.locking == 0
        };
        let no_longer_forced = no_longer_forced || no_longer_locked;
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

    pub fn is_forced_selector(&self, selector: SelectorId) -> bool {
        let state = &self.selectors[selector];
        state.forcing > 0 || state.soft_forcing > 0
    }

    pub fn is_soft_forced_selector(&self, selector: SelectorId) -> bool {
        let state = &self.selectors[selector];
        state.soft_forcing > 0 && state.forcing == 0
    }

    pub fn has_strong_opinion(&self, selector: SelectorId) -> bool {
        self.is_forced_selector(selector) || self.selectors[selector].constraint.is_some_and(Constraint::is_strict)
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
        let selectors = &self.selectors;
        let target = ranking(selectors[selector].constraint, selectors[selector].locking > 0);
        let state = &mut self.modules[module].selectors;
        state.defer = defer;
        let rank = |known: &SelectorId| {
            compare_selectors(
                ranking(selectors[*known].constraint, selectors[*known].locking > 0),
                target,
            )
        };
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
        state.forced |= selectors[selector].forcing > 0 || selectors[selector].soft_forcing > 0;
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
