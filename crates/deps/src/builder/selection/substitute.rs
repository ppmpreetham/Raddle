use raddle_model::{ArtifactSelection, ComponentRequest, PlatformCategory, Substitute};

use super::{
    config::{CATEGORY_ATTRIBUTE, DEFAULT_CONFIGURATION, ENFORCED_PLATFORM, JAR_EXTENSION, REGULAR_PLATFORM},
    descriptor::{Artifact, Attribute, AttributeValue, Dependency, Target, declared_attribute, selectors},
    state::{Converted, ResolveState},
    version::Requested,
};

impl<'a> ResolveState<'a> {
    pub fn substitute(&mut self, dependency: &'a Dependency<'a>) -> (&'a Dependency<'a>, bool) {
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
            Some((_, substitution, same_module)) => {
                (Some(target(&substitution.target)), forced.is_some() || same_module)
            }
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
        let (attributes, capabilities, artifact) = match substituted {
            None => (dependency.attributes, dependency.capabilities, dependency.artifact),
            Some((_, substitution, _)) if matches!(substitution.target, Substitute::Project(_)) => {
                (dependency.attributes, dependency.capabilities, dependency.artifact)
            }
            Some((index, substitution, _)) => {
                let (attributes, capabilities) = self.converted(index, &substitution.target);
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

const REGULAR: &[Attribute<'static>] = &[(CATEGORY_ATTRIBUTE, AttributeValue::Text(REGULAR_PLATFORM))];
const ENFORCED: &[Attribute<'static>] = &[(CATEGORY_ATTRIBUTE, AttributeValue::Text(ENFORCED_PLATFORM))];

impl<'a> ResolveState<'a> {
    fn converted(&mut self, index: usize, target: &'a Substitute) -> Converted<'a> {
        if let Some(Some(converted)) = self.substitutions.get(index) {
            return *converted;
        }
        let converted = match target {
            Substitute::Module {
                category: Some(PlatformCategory::Regular),
                capabilities,
                ..
            } => (REGULAR, selectors(self.arena, capabilities)),
            Substitute::Module {
                category: Some(PlatformCategory::Enforced),
                capabilities,
                ..
            } => (ENFORCED, selectors(self.arena, capabilities)),
            Substitute::Module {
                attributes,
                capabilities,
                category: None,
                ..
            } => (
                &*self
                    .arena
                    .alloc_slice_fill_iter(attributes.iter().map(declared_attribute)),
                selectors(self.arena, capabilities),
            ),
            Substitute::Project(_) => (&[][..], &[][..]),
        };
        if self.substitutions.len() <= index {
            self.substitutions.resize(index + 1, None);
        }
        self.substitutions[index] = Some(converted);
        converted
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
