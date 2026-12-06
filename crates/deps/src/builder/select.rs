use super::{
    descriptor::Target,
    entities::{Choice, ComponentId, IdResult, ModuleId, SelectorId},
    state::ResolveState,
    version::{Selector, compare, latest},
};

#[derive(Debug, Clone, Copy)]
struct Registration {
    selector: SelectorId,
    source: SelectorId,
}

impl<'a> ResolveState<'a> {
    pub fn select_best(&mut self, module: ModuleId) -> Result<ComponentId, usize> {
        let mut candidates = Vec::new();
        self.resolve_selectors(module, &mut candidates)?;
        match candidates.as_slice() {
            &[single] => Ok(single),
            _ => Ok(self.resolve_conflicts(&candidates)),
        }
    }

    fn resolve_selectors(&mut self, module: ModuleId, candidates: &mut Vec<ComponentId>) -> Result<(), usize> {
        let selectors = &self.modules[module].selectors.list;
        let first = selectors[0];
        if selectors.len() > 1 {
            self.build_resolve_results(module, candidates)?;
            if !candidates.is_empty() {
                return Ok(());
            }
        }
        let resolved = self.resolve_selector(first)?;
        candidates.push(self.component_for(module, resolved));
        Ok(())
    }

    fn build_resolve_results(&mut self, module: ModuleId, candidates: &mut Vec<ComponentId>) -> Result<(), usize> {
        let mut results: Vec<Registration> = Vec::with_capacity(self.modules[module].selectors.list.len());
        (0..self.modules[module].selectors.list.len()).for_each(|index| {
            let selector = self.modules[module].selectors.list[index];
            self.resolve_require_constraint(&mut results, selector);
        });
        let mut failure = None;
        results.iter().enumerate().for_each(|(index, registration)| {
            if results[..index].iter().any(|seen| seen.source == registration.source) {
                return;
            }
            match self.selectors[registration.source].result {
                Some(Ok(choice)) => candidates.push(self.component_for(module, choice)),
                Some(Err(error)) => failure = failure.or(Some(error)),
                None => {}
            }
        });
        match failure {
            Some(error) if candidates.is_empty() => Err(error),
            _ => Ok(()),
        }
    }

    fn resolve_require_constraint(&mut self, results: &mut Vec<Registration>, selector: SelectorId) {
        let found = results
            .iter()
            .find(|registration| self.accepts(selector, self.selectors[registration.source].result))
            .map(|registration| registration.source);
        if let Some(source) = found {
            self.selectors[selector].requires_selection = false;
            results.push(Registration { selector, source });
            return;
        }
        if self.resolve_selector(selector).is_ok() {
            self.replace_with_better(results, selector);
        }
        results.push(Registration {
            selector,
            source: selector,
        });
    }

    fn replace_with_better(&self, results: &mut [Registration], candidate: SelectorId) {
        let version = |source: SelectorId| match self.selectors[source].result {
            Some(Ok(choice)) => Some(choice.component),
            Some(Err(_)) | None => None,
        };
        let Some(chosen) = version(candidate) else {
            return;
        };
        results.iter_mut().for_each(|registration| {
            let replaces = version(registration.source).is_some_and(|previous| {
                previous.version().is_empty()
                    || previous == chosen
                    || (self.accepts(registration.selector, self.selectors[candidate].result)
                        && compare(chosen.version(), previous.version()).is_lt())
            });
            if replaces {
                registration.source = candidate;
            }
        });
    }

    fn accepts(&self, selector: SelectorId, candidate: Option<IdResult<'a>>) -> bool {
        let Some(Ok(candidate)) = candidate else {
            return false;
        };
        match self.selectors[selector].target {
            Target::Project(project) => candidate.component.module() == Target::Project(project).module(),
            Target::Module { version, .. } => {
                let selector = Selector::parse(version);
                selector.can_short_circuit()
                    && !candidate.component.version().is_empty()
                    && selector.accepts(candidate.component.version())
            }
        }
    }

    fn component_for(&mut self, module: ModuleId, choice: Choice<'a>) -> ComponentId {
        let component = self.version(module, choice.component);
        self.components[component].rejected |= choice.rejected;
        component
    }

    fn resolve_conflicts(&mut self, candidates: &[ComponentId]) -> ComponentId {
        let best = latest(
            candidates
                .iter()
                .map(|&candidate| self.components[candidate].key.version()),
        );
        let selected = candidates
            .iter()
            .copied()
            .find(|&candidate| Some(self.components[candidate].key.version()) == best)
            .unwrap_or(candidates[0]);
        self.components[selected].conflict = true;
        selected
    }
}
