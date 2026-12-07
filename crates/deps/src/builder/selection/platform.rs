use std::cmp::Ordering;

use super::{
    descriptor::{Coordinates, PlatformId, Target},
    entities::{ComponentId, ComponentKey, ModuleId, ModuleKey, Resolved},
    state::ResolveState,
    version::compare,
};

impl<'a> ResolveState<'a> {
    pub fn is_virtual_platform(&self, module: ModuleId) -> bool {
        !self.modules[module].platform.participants.is_empty()
    }

    pub fn platform_owners(
        &self,
        component: ComponentId,
        virtual_owners: bool,
    ) -> impl Iterator<Item = PlatformId<'a>> {
        let build: &'a raddle_model::Build = self.build;
        let project = build.configurations().get(self.root).project();
        let key = self.components[component].key;
        let (module, version) = match (key, self.components[component].resolved) {
            (ComponentKey::Module { module, version }, Resolved::Module(_)) => (Some(module), version),
            _ => (None, ""),
        };
        module
            .into_iter()
            .flat_map(move |module| build.strategies().owners(project, module.group, module.name))
            .filter(move |owner| owner.is_virtual == virtual_owners)
            .map(move |owner| PlatformId {
                module: Coordinates::from(&owner.platform),
                version: owner.version.as_deref().unwrap_or(version),
            })
    }

    pub fn component_strong_opinion(&self, component: ComponentId) -> bool {
        let module = self.components[component].module;
        self.modules[module]
            .selectors
            .list
            .iter()
            .filter(|&&selector| !matches!(self.selectors[selector].result, Some(Err(_))))
            .any(|&selector| self.has_strong_opinion(selector))
    }

    pub fn forced_platform_version(&self, platform: ModuleId) -> Option<&'a str> {
        self.modules[platform]
            .selectors
            .list
            .iter()
            .filter(|&&selector| self.has_strong_opinion(selector))
            .filter_map(|&selector| match self.selectors[selector].target {
                Target::Module { version, .. } => {
                    let view = version.view();
                    Some(if view.strict.is_empty() {
                        view.required
                    } else {
                        view.strict
                    })
                }
                Target::Project(_) => None,
            })
            .fold(None, |highest: Option<&'a str>, version| match highest {
                Some(known) if compare(version, known) != Ordering::Greater => Some(known),
                Some(_) | None => Some(version),
            })
    }

    fn is_greater_than_forced_version(&self, platform: ModuleId, version: &str) -> bool {
        self.forced_platform_version(platform)
            .is_some_and(|forced| compare(version, forced) == Ordering::Greater)
    }

    pub fn is_version_allowed_by_platform(&self, component: ComponentId) -> bool {
        let module = self.components[component].module;
        let version = self.components[component].key.version();
        let owners = &self.modules[module].owners;
        if owners.is_empty() {
            return !self.is_greater_than_forced_version(module, version);
        }
        owners
            .iter()
            .all(|&owner| !self.is_greater_than_forced_version(owner, version))
    }

    pub fn platform_module(&mut self, platform: PlatformId<'a>) -> ModuleId {
        self.module(ModuleKey::Module(platform.module))
    }
}
