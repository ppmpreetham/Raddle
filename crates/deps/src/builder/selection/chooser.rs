use std::path::PathBuf;

use bumpalo::collections::Vec as ArenaVec;
use raddle_model::SelectionRule;

use super::{
    config::MODULE_SEPARATOR,
    descriptor::{Coordinates, Metadata, Target},
    entities::{Choice, ComponentId, ComponentKey, IdResult, ModuleId, Resolved, SelectorId},
    error::{Failure, Location, Reason},
    metadata,
    repository::Root,
    state::ResolveState,
    version::{Constraint, Requested, Selector, compare},
};

impl ResolveState<'_> {
    pub fn find(
        &self,
        repository: usize,
        key: (&str, &str, &str),
        locate: impl FnOnce(Root<'_>) -> Vec<Location>,
    ) -> Result<Result<(PathBuf, Location), Vec<Location>>, Failure> {
        self.repositories.find(repository, key, locate)
    }

    pub fn signature(
        &self,
        repository: usize,
        key: (&str, &str, &str),
        locate: impl FnOnce(Root<'_>) -> Vec<Location>,
    ) -> Option<PathBuf> {
        self.repositories.signature(repository, key, locate)
    }

    pub fn key(&self, url: &str, id: &str) -> Result<Option<PathBuf>, Failure> {
        self.repositories.key(url, id)
    }
}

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
                    component: self.project(project),
                    rejected: false,
                    unmatched: &[],
                    by_rule: &[],
                });
            }
            Target::Module { module, version } => (module, version),
        };
        match selector {
            Selector::Exact(version) => Ok(Choice {
                component: ComponentKey::Module {
                    module: coordinates,
                    version,
                },
                rejected: self.all_rejects(module, version),
                unmatched: &[],
                by_rule: &[],
            }),
            dynamic => self
                .choose(module, coordinates, requested, dynamic)
                .map_err(|failure| self.fail(failure)),
        }
    }

    fn rule_rejects(&self, module: Coordinates<'a>, version: &str) -> bool {
        self.rule_rejection(module, version).is_some()
    }

    fn rule_rejection(&self, module: Coordinates<'a>, version: &str) -> Option<&'a SelectionRule> {
        self.build
            .strategies()
            .strategy(self.root)
            .component_selection(module.group, module.name)
            .find(|rule| {
                rule.reject
                    .iter()
                    .any(|rejected| Selector::parse(rejected).accepts(version))
            })
    }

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

    pub fn component_metadata(&self, module: Coordinates<'a>, version: &'a str) -> Result<&'a Metadata<'a>, Failure> {
        self.metadata(module, version, self.rule_rejects(module, version))
    }

    fn metadata(&self, module: Coordinates<'a>, version: &'a str, rejected: bool) -> Result<&'a Metadata<'a>, Failure> {
        let project = self.build.configurations().get(self.root).project();
        let details = self
            .build
            .strategies()
            .details(project, module.group, module.name)
            .collect::<Vec<_>>();
        let located = metadata::located(&self.repositories, self.arena, module, (version, rejected))?;
        let located = if self.build.strategies().has_jvm_ecosystem(project) {
            metadata::derived(self.arena, located, (module.group, module.name, version))
        } else {
            located
        };
        metadata::ruled(self.arena, located, &details, (module.group, module.name, version)).map_err(|message| {
            Failure::Unresolved {
                selector: format!("{module}{MODULE_SEPARATOR}{version}"),
                requested: None,
                reason: Reason(message.to_string()),
            }
        })
    }

    fn status_accepts(
        &self,
        coordinates: Coordinates<'a>,
        candidate: &str,
        selector: Selector<'_>,
    ) -> Result<Option<bool>, Failure> {
        let Selector::Latest(wanted) = selector else {
            return Ok(Some(true));
        };
        let metadata = match self.metadata(coordinates, self.arena.alloc_str(candidate), false) {
            Ok(metadata) => metadata,
            Err(Failure::NotFound { .. }) => return Ok(None),
            Err(failure) => return Err(failure),
        };
        let index = |status: &str| metadata.status_scheme.iter().position(|known| *known == status);
        Ok(Some(index(wanted).is_some_and(|wanted| {
            index(metadata.status).is_some_and(|actual| wanted <= actual)
        })))
    }

    fn choose(
        &self,
        module: ModuleId,
        coordinates: Coordinates<'a>,
        requested: Requested<'_>,
        selector: Selector<'_>,
    ) -> Result<Choice<'a>, Failure> {
        let notation = || format!("{coordinates}{MODULE_SEPARATOR}{requested}");
        let mut versions = ArenaVec::new_in(self.arena);
        let mut locations = Vec::new();
        for (index, root) in self.repositories.roots_for((coordinates.group, coordinates.name), None) {
            let Ok(root) = root else {
                continue;
            };
            locations.extend(
                self.repositories
                    .versions(index, root, (coordinates.group, coordinates.name), &mut versions)
                    .map_err(|failure| {
                        failure
                            .offline_listing(notation)
                            .listing(|| coordinates.to_string())
                            .resolving(notation)
                    })?,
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
        let mut rejected = None;
        let mut missing = false;
        let (mut unmatched, mut by_rule) = (ArenaVec::new_in(self.arena), ArenaVec::new_in(self.arena));
        for &candidate in &versions {
            if !selector.accepts(candidate) {
                unmatched.push(candidate);
                continue;
            }
            match self.status_accepts(coordinates, candidate, selector)? {
                None => {
                    missing = true;
                    break;
                }
                Some(false) => unmatched.push(candidate),
                Some(true) if self.all_rejects(module, candidate) => {
                    rejected = rejected.or(Some(candidate));
                }
                Some(true) => match self.rule_rejection(coordinates, candidate) {
                    Some(rule) => {
                        by_rule.push((candidate, rule.because.as_deref()));
                        if matches!(selector, Selector::Latest(_)) {
                            break;
                        }
                    }
                    None => return Ok(chosen((coordinates, candidate), false, unmatched, by_rule)),
                },
            }
        }
        if !missing && let Some(candidate) = rejected {
            return Ok(chosen((coordinates, candidate), true, unmatched, by_rule));
        }
        if unmatched.is_empty() && by_rule.is_empty() {
            return Err(Failure::NoVersions {
                notation: notation(),
                module: coordinates.to_string(),
                locations,
            });
        }
        Err(Failure::NoMatch {
            notation: notation(),
            unmatched: unmatched.iter().map(|&version| version.to_owned()).collect(),
            rejected: by_rule.iter().map(|&(version, _)| version.to_owned()).collect(),
            locations,
        })
    }
}

fn chosen<'a>(
    (module, version): (Coordinates<'a>, &'a str),
    rejected: bool,
    unmatched: ArenaVec<'a, &'a str>,
    by_rule: ArenaVec<'a, (&'a str, Option<&'a str>)>,
) -> Choice<'a> {
    Choice {
        component: ComponentKey::Module { module, version },
        rejected,
        unmatched: unmatched.into_bump_slice(),
        by_rule: by_rule.into_bump_slice(),
    }
}
