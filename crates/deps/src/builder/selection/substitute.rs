use raddle_model::{ArtifactSelection, ComponentRequest, Substitute};

use super::{
    config::{DEFAULT_CONFIGURATION, JAR_EXTENSION},
    declared::selectors,
    descriptor::{Artifact, Dependency, Target, declared_attribute},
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
                    version: Requested::Required(forced.parts().0),
                }),
                ComponentRequest::Module {
                    group: module.group,
                    name: module.name,
                },
                Some(version),
            ),
            Target::Project(project) => (None, ComponentRequest::Project(project), None),
        };
        let plain = dependency.attributes.is_empty() && dependency.capabilities.is_empty();
        let substituted = strategy.substitute(request, |constraint| {
            plain && version.is_some_and(|version| version.matches(constraint))
        });
        let (target, force) = match substituted {
            Some((substitution, same_module)) => (Some(target(&substitution.target)), forced.is_some() || same_module),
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
        let (attributes, capabilities, artifact) = match substituted.map(|(substitution, _)| substitution) {
            None => (dependency.attributes, dependency.capabilities, dependency.artifact),
            Some(substitution) => {
                let (attributes, capabilities) = match &substitution.target {
                    Substitute::Module {
                        attributes,
                        capabilities,
                        ..
                    } => (
                        &*self
                            .arena
                            .alloc_slice_fill_iter(attributes.iter().map(declared_attribute)),
                        selectors(self.arena, capabilities),
                    ),
                    Substitute::Project(_) => (&[][..], &[][..]),
                };
                let artifact = match &substitution.artifacts {
                    ArtifactSelection::Kept => dependency.artifact,
                    ArtifactSelection::Jar(classifier) => Some(Artifact {
                        classifier: classifier.as_deref(),
                        extension: Some(JAR_EXTENSION),
                    }),
                    ArtifactSelection::Without => None,
                };
                (attributes, capabilities, artifact)
            }
        };
        let substituted = self.arena.alloc(Dependency {
            target,
            configuration,
            artifact,
            attributes,
            capabilities,
            ..*dependency
        });
        (substituted, force)
    }
}

fn target(selector: &Substitute) -> Target<'_> {
    match selector {
        Substitute::Module { module, version, .. } => Target::Module {
            module: module.into(),
            version: Requested::Declared(version),
        },
        Substitute::Project(project) => Target::Project(*project),
    }
}
