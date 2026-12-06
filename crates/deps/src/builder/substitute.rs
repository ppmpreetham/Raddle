use raddle_model::{ComponentSelector, Substitute};

use super::{
    config::DEFAULT_CONFIGURATION,
    descriptor::{Coordinates, Dependency, Target},
    state::ResolveState,
    version::Requested,
};

impl<'a> ResolveState<'a> {
    pub fn substitute(&self, dependency: &'a Dependency<'a>) -> (&'a Dependency<'a>, bool) {
        let strategy = self.build.configurations().get(self.root).strategy();
        let requested = dependency.target;
        let forced = match requested {
            Target::Module { module, .. } => strategy
                .forced()
                .iter()
                .rev()
                .find(|forced| module == Coordinates::from(forced.module()))
                .map(|forced| Target::Module {
                    module,
                    version: Requested::Required(forced.version().required()),
                }),
            Target::Project(_) => None,
        };
        let (target, force) =
            strategy
                .substitutions()
                .iter()
                .fold((forced, forced.is_some()), |(target, force), substitution| {
                    if !matches(requested, substitution.substituted()) {
                        return (target, force);
                    }
                    let substitute = substitute(substitution.target());
                    let same_module = match (substitution.substituted(), substitute) {
                        (ComponentSelector::Module(module), Target::Module { module: chosen, .. }) => {
                            chosen == Coordinates::from(module)
                        }
                        _ => false,
                    };
                    (Some(substitute), force || same_module)
                });
        let Some(target) = target else {
            return (dependency, false);
        };
        let configuration = match target {
            Target::Project(project) => {
                let configurations = self.build.configurations();
                configurations
                    .of(project)
                    .find(|&id| configurations.get(id).name() == DEFAULT_CONFIGURATION)
            }
            Target::Module { .. } => None,
        };
        let substituted = self.arena.alloc(Dependency {
            target,
            configuration,
            ..*dependency
        });
        (substituted, force)
    }
}

fn substitute(selector: &Substitute) -> Target<'_> {
    match selector {
        Substitute::Module { module, version } => Target::Module {
            module: module.into(),
            version: Requested::Declared(version),
        },
        Substitute::Project(project) => Target::Project(*project),
    }
}

fn matches(requested: Target<'_>, substituted: &ComponentSelector) -> bool {
    match (requested, substituted) {
        (Target::Module { module, .. }, ComponentSelector::Module(expected)) => module == Coordinates::from(expected),
        (Target::Module { module, version }, ComponentSelector::Version(expected)) => {
            module == Coordinates::from(expected.module()) && version.matches(expected.version())
        }
        (Target::Project(project), ComponentSelector::Project(expected)) => project == *expected,
        _ => false,
    }
}
