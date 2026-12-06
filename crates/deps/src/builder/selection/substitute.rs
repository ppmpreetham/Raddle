use raddle_model::{ComponentRequest, Substitute};

use super::{
    config::DEFAULT_CONFIGURATION,
    descriptor::{Dependency, Target},
    state::ResolveState,
    version::Requested,
};

impl<'a> ResolveState<'a> {
    pub fn substitute(&self, dependency: &'a Dependency<'a>) -> (&'a Dependency<'a>, bool) {
        let strategy = self.build.strategies().strategy(self.root);
        let requested = dependency.target;
        let (forced, request, version) = match requested {
            Target::Module { module, version } => (
                strategy.forced(module.group, module.name).map(|forced| Target::Module {
                    module,
                    version: Requested::Required(forced.required()),
                }),
                ComponentRequest::Module {
                    group: module.group,
                    name: module.name,
                },
                Some(version),
            ),
            Target::Project(project) => (None, ComponentRequest::Project(project), None),
        };
        let substituted = strategy.substitute(request, |constraint| {
            version.is_some_and(|version| version.matches(constraint))
        });
        let (target, force) = match substituted {
            Some((substitute, same_module)) => (Some(target(substitute)), forced.is_some() || same_module),
            None => (forced, forced.is_some()),
        };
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

fn target(selector: &Substitute) -> Target<'_> {
    match selector {
        Substitute::Module { module, version } => Target::Module {
            module: module.into(),
            version: Requested::Declared(version),
        },
        Substitute::Project(project) => Target::Project(*project),
    }
}
