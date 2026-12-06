use std::cmp::Ordering;

use super::{
    config::MODULE_SEPARATOR,
    descriptor::{Coordinates, Target},
    entities::{Choice, ComponentId, ComponentKey, EdgeId, IdResult, ModuleId, SelectorId},
    error::Failure,
    repository,
    state::ResolveState,
    version::{Selector, compare},
};

struct Ranking<'a> {
    project: bool,
    latest: bool,
    dynamic: bool,
    required: &'a str,
}

fn ranking(target: Target<'_>) -> Ranking<'_> {
    match target {
        Target::Project(_) => Ranking {
            project: true,
            latest: false,
            dynamic: false,
            required: "",
        },
        Target::Module { version, .. } => {
            let selector = Selector::parse(version);
            Ranking {
                project: false,
                latest: matches!(selector, Selector::Latest(_)),
                dynamic: selector.is_dynamic(),
                required: match selector {
                    Selector::Exact(version) => version,
                    Selector::Prefix(_) | Selector::Range { .. } | Selector::Latest(_) => "",
                },
            }
        }
    }
}

fn compare_selectors(left: Target<'_>, right: Target<'_>) -> Ordering {
    let (left, right) = (ranking(left), ranking(right));
    right
        .project
        .cmp(&left.project)
        .then_with(|| right.latest.cmp(&left.latest))
        .then_with(|| left.dynamic.cmp(&right.dynamic))
        .then_with(|| compare(right.required, left.required))
}

impl<'a> ResolveState<'a> {
    pub fn compute_selector(&mut self, edge: EdgeId) -> bool {
        let selector = self.selector(self.edges[edge].dependency.target);
        if self.edges[edge].selector == Some(selector) {
            return false;
        }
        self.clear_selector(edge);
        self.use_selector(selector);
        self.edges[edge].selector = Some(selector);
        true
    }

    pub fn clear_selector(&mut self, edge: EdgeId) -> bool {
        self.edges[edge]
            .selector
            .take()
            .is_some_and(|selector| self.release_selector(selector))
    }

    fn use_selector(&mut self, selector: SelectorId) {
        self.selectors[selector].edges += 1;
        if self.selectors[selector].edges == 1 {
            self.add_selector(self.selectors[selector].module, selector, false);
        }
    }

    fn release_selector(&mut self, selector: SelectorId) -> bool {
        let state = &mut self.selectors[selector];
        state.edges -= 1;
        if state.edges > 0 {
            return false;
        }
        let module = state.module;
        let needs_selection = !state.requires_selection && {
            state.reusable = true;
            !std::mem::replace(&mut state.marked_reusable, true)
        };
        state.requires_selection = true;
        self.remove_selector(module, selector);
        needs_selection
    }

    pub fn can_affect_selection(&self, selector: SelectorId) -> bool {
        let state = &self.selectors[selector];
        state.reusable || state.requires_selection
    }

    pub fn override_selection(&mut self, selector: SelectorId, selected: ComponentId) {
        let state = &mut self.selectors[selector];
        state.requires_selection = false;
        state.reusable = false;
        state.module = self.components[selected].module;
    }

    pub fn resolve_selector(&mut self, selector: SelectorId) -> IdResult<'a> {
        let state = &mut self.selectors[selector];
        state.reusable = false;
        state.requires_selection = false;
        if let Some(previous) = state.result {
            return previous;
        }
        let target = state.target;
        let result = self.resolve_id(target);
        self.selectors[selector].result = Some(result);
        result
    }

    fn resolve_id(&mut self, target: Target<'a>) -> IdResult<'a> {
        let (module, version) = match target {
            Target::Project(project) => {
                return Ok(Choice {
                    component: ComponentKey::Project(project),
                    rejected: false,
                });
            }
            Target::Module { module, version } => (module, version),
        };
        let chosen = match Selector::parse(version) {
            Selector::Exact("") => Err(Failure::NotFound {
                notation: format!("{module}{MODULE_SEPARATOR}{version}"),
                locations: Vec::new(),
            }),
            Selector::Exact(exact) => Ok(exact),
            dynamic => self.list(module, version, dynamic),
        };
        chosen
            .map(|version| Choice {
                component: ComponentKey::Module { module, version },
                rejected: false,
            })
            .map_err(|failure| self.fail(failure))
    }

    fn list(&self, module: Coordinates<'a>, version: &str, selector: Selector<'_>) -> Result<&'a str, Failure> {
        let mut versions = Vec::new();
        let locations = self
            .repositories
            .roots()
            .filter_map(|(_, root)| repository::versions(root.ok()?, module.group, module.name, &mut versions))
            .collect::<Vec<_>>();
        if versions.is_empty() {
            return Err(Failure::NoVersions {
                notation: format!("{module}{MODULE_SEPARATOR}{version}"),
                module: module.to_string(),
                locations,
            });
        }
        versions
            .iter()
            .filter(|candidate| selector.accepts(candidate))
            .max_by(|left, right| compare(left, right))
            .map(|best| &*self.arena.alloc_str(best))
            .ok_or_else(|| Failure::NoMatch {
                notation: format!("{module}{MODULE_SEPARATOR}{version}"),
            })
    }

    pub fn add_selector(&mut self, module: ModuleId, selector: SelectorId, defer: bool) {
        let target = self.selectors[selector].target;
        let selectors = &self.selectors;
        let state = &mut self.modules[module].selectors;
        state.defer = defer;
        let rank = |known: &SelectorId| compare_selectors(selectors[*known].target, target);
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
    }

    pub fn remove_selector(&mut self, module: ModuleId, selector: SelectorId) {
        let list = &mut self.modules[module].selectors.list;
        if let Some(index) = list.iter().position(|&known| known == selector) {
            list.remove(index);
        }
    }
}
