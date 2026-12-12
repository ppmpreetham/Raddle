use std::fmt::{self, Write};

use raddle_model::project_property;
use smallvec::SmallVec;

use super::{
    config::{RELEASE_STATUS, SNAPSHOT_SUFFIX, STATUS_PROPERTY},
    descriptor::Target,
    entities::{Cause, Choice, ComponentId, ComponentKey, IdResult, ModuleId, Resolved, SelectorId},
    state::ResolveState,
    version::{Selector, Status, compare, latest},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Source {
    selector: SelectorId,
    prefer: bool,
}

#[derive(Debug, Clone, Copy)]
struct Registration {
    selector: SelectorId,
    source: Source,
}

impl<'a> ResolveState<'a> {
    pub fn resolve_component(&mut self, component: ComponentId) -> Resolved<'a> {
        if let Resolved::Pending = self.components[component].resolved {
            let resolved = match self.components[component].key {
                ComponentKey::Project { .. } => Resolved::Project,
                ComponentKey::Module { .. } if self.is_virtual_platform(self.components[component].module) => {
                    Resolved::Virtual
                }
                ComponentKey::Module { module, version } => self
                    .component_metadata(module, version)
                    .map_or_else(|failure| Resolved::Failed(self.fail(failure)), Resolved::Module),
            };
            self.components[component].resolved = resolved;
        }
        self.components[component].resolved
    }

    pub fn select_best(&mut self, module: ModuleId) -> Result<ComponentId, usize> {
        let mut candidates = Vec::new();
        self.resolve_selectors(module, &mut candidates)?;
        if let [single] = *candidates {
            return Ok(single);
        }
        if !self.forced_platforms {
            return Ok(self.resolve_conflicts(&candidates));
        }
        let allowed = candidates
            .iter()
            .copied()
            .filter(|&candidate| self.is_version_allowed_by_platform(candidate))
            .collect::<Vec<_>>();
        match allowed.as_slice() {
            [] => Ok(self.resolve_conflicts(&candidates)),
            &[single] => Ok(single),
            _ => Ok(self.resolve_conflicts(&allowed)),
        }
    }

    fn result(&self, source: Source) -> Option<IdResult<'a>> {
        let state = &self.selectors[source.selector];
        if source.prefer { state.prefer } else { state.result }
    }

    fn resolve_selectors(&mut self, module: ModuleId, candidates: &mut Vec<ComponentId>) -> Result<(), usize> {
        let selectors = &self.modules[module].selectors.list;
        let first = selectors[0];
        let single = selectors.len() == 1
            && self.selectors[first]
                .constraint
                .is_none_or(|constraint| constraint.preferred().is_none());
        if !single {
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
        let count = self.modules[module].selectors.list.len();
        let mut results: Vec<Registration> = Vec::with_capacity(count);
        let mut preferred: Vec<Source> = Vec::new();
        (0..count).for_each(|index| {
            let selector = self.modules[module].selectors.list[index];
            self.resolve_require_constraint(&mut results, selector);
            if let Some(Ok(choice)) = self.resolve_prefer(selector) {
                let version = choice.component.version();
                let position = preferred.binary_search_by(|known| {
                    self.version_of(*known)
                        .map_or(std::cmp::Ordering::Less, |known| compare(version, known))
                });
                if let Err(position) = position {
                    preferred.insert(position, Source { selector, prefer: true });
                }
            }
        });
        if let Some(&highest) = preferred.first() {
            if results.is_empty() {
                results.push(Registration {
                    selector: self.modules[module].selectors.list[0],
                    source: highest,
                });
            } else {
                preferred
                    .iter()
                    .any(|&source| self.replace_with_better(&mut results, source));
            }
        }
        let soft = results
            .iter()
            .any(|registration| self.is_soft_forced_selector(registration.selector));
        if let Some(forced) = results
            .iter()
            .find(|registration| self.is_forced_selector(registration.selector) && !soft)
        {
            let choice = self.result(forced.source).expect("registered selectors are resolved")?;
            candidates.push(self.component_for(module, choice));
            return Ok(());
        }
        let mut failure = None;
        results.iter().enumerate().for_each(|(index, registration)| {
            if results[..index].iter().any(|seen| seen.source == registration.source) {
                return;
            }
            match self.result(registration.source) {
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

    fn version_of(&self, source: Source) -> Option<&'a str> {
        match self.result(source) {
            Some(Ok(choice)) => Some(choice.component.version()),
            Some(Err(_)) | None => None,
        }
    }

    fn resolve_require_constraint(&mut self, results: &mut Vec<Registration>, selector: SelectorId) {
        let found = results
            .iter()
            .find(|registration| {
                let locked = self.selectors[registration.selector].locking > 0;
                self.accepts(selector, self.result(registration.source), locked)
            })
            .map(|registration| registration.source);
        if let Some(source) = found {
            self.selectors[selector].requires_selection = false;
            results.push(Registration { selector, source });
            return;
        }
        let source = Source {
            selector,
            prefer: false,
        };
        if self.resolve_selector(selector).is_ok() {
            self.replace_with_better(results, source);
        }
        results.push(Registration { selector, source });
    }

    fn replace_with_better(&self, results: &mut [Registration], candidate: Source) -> bool {
        let component = |source: Source| match self.result(source) {
            Some(Ok(choice)) => Some(choice.component),
            Some(Err(_)) | None => None,
        };
        let Some(chosen) = component(candidate) else {
            return false;
        };
        let locked = self.selectors[candidate.selector].locking > 0;
        let mut replaces = false;
        results.iter_mut().for_each(|registration| {
            let better = component(registration.source).is_some_and(|previous| {
                previous.version().is_empty()
                    || previous == chosen
                    || (self.accepts(registration.selector, self.result(candidate), locked)
                        && compare(chosen.version(), previous.version()).is_lt())
            });
            if better {
                registration.source = candidate;
                replaces = true;
            }
        });
        replaces
    }

    fn accepts(&self, selector: SelectorId, candidate: Option<IdResult<'a>>, locked: bool) -> bool {
        let Some(Ok(candidate)) = candidate else {
            return false;
        };
        let state = &self.selectors[selector];
        match state.constraint {
            None => match (state.target, candidate.component) {
                (Target::Project(project), ComponentKey::Project { project: actual, .. }) => project == actual,
                (Target::Project(_), ComponentKey::Module { .. }) => false,
                (Target::Module { .. }, _) => candidate.component.module() == state.target.module(),
            },
            Some(constraint) => {
                let required = constraint.required();
                if !locked && !required.can_short_circuit() {
                    return false;
                }
                if locked && matches!(required, Selector::Latest(_)) {
                    return true;
                }
                let version = candidate.component.version();
                !version.is_empty() && required.accepts(version)
            }
        }
    }

    fn component_for(&mut self, module: ModuleId, choice: Choice<'a>) -> ComponentId {
        let component = self.version(module, choice.component);
        self.components[component].rejected |= choice.rejected;
        component
    }

    fn status(&mut self, candidate: ComponentId) -> Status {
        let version = self.components[candidate].key.version();
        match (self.resolve_component(candidate), self.components[candidate].key) {
            (Resolved::Module(metadata), _) if metadata.status == RELEASE_STATUS => Status::Release,
            (Resolved::Module(metadata), _)
                if (metadata.snapshot.is_some() || version.ends_with(SNAPSHOT_SUFFIX))
                    && self.repositories.is_maven(metadata.repository) =>
            {
                Status::Snapshot
            }
            (Resolved::Project, ComponentKey::Project { project, .. }) => {
                let mut status = Equals(RELEASE_STATUS);
                let release = write!(status, "{}", project_property(self.build, project, STATUS_PROPERTY)).is_ok()
                    && status.0.is_empty();
                if release { Status::Release } else { Status::Other }
            }
            (
                Resolved::Module(_) | Resolved::Pending | Resolved::Project | Resolved::Virtual | Resolved::Failed(_),
                _,
            ) => Status::Other,
        }
    }

    fn resolve_conflicts(&mut self, candidates: &[ComponentId]) -> ComponentId {
        let project = |candidate: ComponentId| matches!(self.components[candidate].key, ComponentKey::Project { .. });
        let preferred = self.build.strategies().strategy(self.root).prefer_project_modules
            && candidates.iter().any(|&candidate| project(candidate));
        let eligible = || {
            candidates
                .iter()
                .copied()
                .filter(move |&candidate| !preferred || project(candidate))
        };
        let versions = eligible()
            .map(|candidate| (self.components[candidate].key.version(), candidate))
            .collect::<SmallVec<[_; 4]>>();
        let selected = latest(versions, |candidate| self.status(candidate)).unwrap_or(candidates[0]);
        if !self.components[selected].causes.contains(&Cause::VersionConflict) {
            self.components[selected].causes.push(Cause::VersionConflict);
        }
        let conflict = &mut self.components[selected].conflict;
        if conflict.is_empty() {
            conflict.extend_from_slice(candidates);
        } else {
            candidates.iter().for_each(|&candidate| {
                if !conflict.contains(&candidate) {
                    conflict.push(candidate);
                }
            });
        }
        selected
    }
}

struct Equals<'t>(&'t str);

impl fmt::Write for Equals<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 = self.0.strip_prefix(text).ok_or(fmt::Error)?;
        Ok(())
    }
}
