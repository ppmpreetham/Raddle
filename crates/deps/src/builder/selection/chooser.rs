use super::{
    config::MODULE_SEPARATOR,
    descriptor::{Coordinates, Target},
    entities::{Choice, ComponentKey, IdResult, ModuleId, SelectorId},
    error::Failure,
    state::ResolveState,
    version::{Constraint, Requested, Selector, compare},
};

impl<'a> ResolveState<'a> {
    pub fn has_rejects(&self, module: ModuleId) -> bool {
        self.modules[module]
            .selectors
            .list
            .iter()
            .any(|&selector| self.selectors[selector].constraint.is_some_and(Constraint::has_rejects))
    }

    pub fn all_rejects(&self, module: ModuleId, version: &str) -> bool {
        self.modules[module].selectors.list.iter().any(|&selector| {
            self.selectors[selector]
                .constraint
                .is_some_and(|constraint| constraint.rejects(version))
        })
    }

    fn requires_resolve(&self, module: ModuleId, previous: Option<IdResult<'a>>) -> bool {
        match previous {
            None => true,
            Some(Err(_)) => false,
            Some(Ok(choice)) => {
                !choice.rejected && self.has_rejects(module) && self.all_rejects(module, choice.component.version())
            }
        }
    }

    pub fn resolve_selector(&mut self, selector: SelectorId) -> IdResult<'a> {
        let state = &self.selectors[selector];
        let (module, previous) = (state.module, state.result);
        let required = state.constraint.map_or(Selector::Exact(""), Constraint::required);
        let requires = self.requires_resolve(module, previous);
        let state = &mut self.selectors[selector];
        state.reuse.consume();
        state.requires_selection = false;
        match previous {
            Some(previous) if !requires => previous,
            _ => {
                let result = self.resolve_id(module, self.selectors[selector].target, required);
                self.selectors[selector].result = Some(result);
                result
            }
        }
    }

    pub fn resolve_prefer(&mut self, selector: SelectorId) -> Option<IdResult<'a>> {
        let state = &self.selectors[selector];
        let preferred = state.constraint?.preferred()?;
        let (module, previous) = (state.module, state.prefer);
        let requires = self.requires_resolve(module, previous);
        let state = &mut self.selectors[selector];
        state.reuse.consume();
        state.requires_selection = false;
        match previous {
            Some(previous) if !requires => Some(previous),
            _ => {
                let result = self.resolve_id(module, self.selectors[selector].target, preferred);
                self.selectors[selector].prefer = Some(result);
                Some(result)
            }
        }
    }

    fn resolve_id(&mut self, module: ModuleId, target: Target<'a>, selector: Selector<'a>) -> IdResult<'a> {
        let (coordinates, requested) = match target {
            Target::Project(project) => {
                return Ok(Choice {
                    component: ComponentKey::Project(project),
                    rejected: false,
                });
            }
            Target::Module { module, version } => (module, version),
        };
        let choice = |version: &'a str, rejected: bool| Choice {
            component: ComponentKey::Module {
                module: coordinates,
                version,
            },
            rejected,
        };
        match selector {
            Selector::Exact(version) => Ok(choice(version, self.all_rejects(module, version))),
            dynamic => self
                .choose(module, coordinates, requested, dynamic)
                .map(|(version, rejected)| choice(version, rejected))
                .map_err(|failure| self.fail(failure)),
        }
    }

    fn choose(
        &self,
        module: ModuleId,
        coordinates: Coordinates<'a>,
        requested: Requested<'_>,
        selector: Selector<'_>,
    ) -> Result<(&'a str, bool), Failure> {
        let notation = || format!("{coordinates}{MODULE_SEPARATOR}{requested}");
        let mut versions: Vec<String> = Vec::new();
        let mut locations = Vec::new();
        for (index, root) in self.repositories.roots() {
            let Ok(root) = root else {
                continue;
            };
            locations.extend(
                self.repositories
                    .versions(index, root, (coordinates.group, coordinates.name), &mut versions)
                    .map_err(|failure| failure.offline_listing(notation))?,
            );
        }
        if versions.is_empty() {
            return Err(Failure::NoVersions {
                notation: notation(),
                module: coordinates.to_string(),
                locations,
            });
        }
        versions.sort_by(|left, right| compare(right, left));
        versions.dedup();
        let matching = || versions.iter().filter(|candidate| selector.accepts(candidate));
        if let Some(best) = matching().find(|candidate| !self.all_rejects(module, candidate)) {
            return Ok((self.arena.alloc_str(best), false));
        }
        if let Some(rejected) = matching().next() {
            return Ok((self.arena.alloc_str(rejected), true));
        }
        Err(Failure::NoMatch {
            notation: notation(),
            unmatched: versions,
            locations,
        })
    }
}
