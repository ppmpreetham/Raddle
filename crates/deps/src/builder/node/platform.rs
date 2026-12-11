use super::{
    config::{CATEGORY_ATTRIBUTE, REGULAR_PLATFORM},
    declared::declared,
    descriptor::{AttributeValue, Dependency, Options, Pin, PlatformId, Target},
    entities::{
        ComponentId, ComponentKey, EdgeId, EdgeState, ModuleId, ModuleKey, NodeId, ROOT, Resolved, StrictVersions,
        Variant,
    },
    exclude::ExcludeSpec,
    state::ResolveState,
    version::{Requested, compare},
};

const PLATFORM_CATEGORY: &[(&str, AttributeValue<'static>)] =
    &[(CATEGORY_ATTRIBUTE, AttributeValue::Text(REGULAR_PLATFORM))];

impl<'a> ResolveState<'a> {
    pub fn dependencies(&mut self, node: NodeId) -> &'a [Dependency<'a>] {
        match self.nodes[node].variant {
            Variant::Configuration(_) if node == ROOT => self.root_dependencies,
            Variant::Configuration(configuration) => {
                let index = usize::from(configuration);
                if let Some(Some(cached)) = self.declared.get(index) {
                    return cached;
                }
                let converted = declared(self.arena, self.build, configuration);
                if self.declared.len() <= index {
                    self.declared.resize(index + 1, None);
                }
                self.declared[index] = Some(converted);
                converted
            }
            Variant::Module(index) => match self.components[self.nodes[node].component].resolved {
                Resolved::Module(metadata) => {
                    self.with_real_owners(self.nodes[node].component, metadata.variants[index].dependencies)
                }
                Resolved::Pending | Resolved::Project | Resolved::Virtual | Resolved::Failed(_) => &[],
            },
            Variant::Runtime => match self.components[self.nodes[node].component].resolved {
                Resolved::Module(metadata) => self.with_real_owners(self.nodes[node].component, metadata.dependencies),
                Resolved::Pending | Resolved::Project | Resolved::Virtual | Resolved::Failed(_) => &[],
            },
            Variant::Platform => &[],
        }
    }

    fn with_real_owners(&self, component: ComponentId, dependencies: &'a [Dependency<'a>]) -> &'a [Dependency<'a>] {
        let mut owners = self.platform_owners(component, false).peekable();
        if owners.peek().is_none() {
            return dependencies;
        }
        let added = owners.map(|owner| Dependency {
            target: Target::Module {
                module: owner.module,
                version: Requested::Required(owner.version),
            },
            configuration: None,
            artifact: None,
            transitive: true,
            constraint: false,
            options: Options::default(),
            excludes: &[],
            attributes: PLATFORM_CATEGORY,
            capabilities: &[],
        });
        bumpalo::collections::Vec::from_iter_in(dependencies.iter().copied().chain(added), self.arena).into_bump_slice()
    }

    pub fn visit_owners(
        &mut self,
        node: NodeId,
        (filter, ancestors): (ExcludeSpec<'a>, StrictVersions<'a>),
        discovered: &mut Vec<EdgeId>,
    ) {
        let component = self.nodes[node].component;
        let owners = self.platform_owners(component, true).collect::<Vec<_>>();
        for owner in owners {
            let platform = self.platform_module(owner);
            self.participate(platform, self.components[component].module);
            let strong = self.node_strong_opinion(node);
            let dependency = self.arena.alloc(aligned(owner, owner, strong, false));
            let (_, substituted, rule) = self.substitute(dependency);
            let attributes = self.merged_attributes(dependency);
            let edge = self.edges.push_and_get_key(EdgeState {
                from: node,
                requested: dependency.target,
                forced: strong || substituted,
                rule,
                dependency,
                attributes,
                transitive: self.nodes[node].transitive,
                selector: None,
                targets: Vec::new(),
                unattached: false,
                transitive_exclusions: None,
                exclusions: None,
                failure: None,
            });
            self.register_outgoing_edge(node, edge, (filter, ancestors), discovered);
        }
    }

    fn participate(&mut self, platform: ModuleId, module: ModuleId) {
        if !self.modules[module].owners.contains(&platform) {
            self.modules[module].owners.push(platform);
        }
        if self.modules[platform].platform.participants.contains(&module) {
            return;
        }
        self.modules[platform].platform.participants.push(module);
        if let Some(selected) = self.modules[platform].selected {
            (0..self.components[selected].nodes.len()).for_each(|index| {
                let node = self.components[selected].nodes[index];
                self.nodes[node].refresh = true;
                self.on_fewer_selected(node);
            });
        }
        (0..self.modules[platform].versions.len()).for_each(|index| {
            let version = self.modules[platform].versions[index];
            if matches!(self.components[version].resolved, Resolved::Failed(_)) {
                self.components[version].resolved = Resolved::Virtual;
            }
        });
        let forced = self.modules[module]
            .selected
            .is_some_and(|selected| self.component_strong_opinion(selected));
        self.modules[platform].platform.forced_participant |= forced;
        self.forced_platforms |= forced;
    }

    pub fn platform_dependencies(&mut self, node: NodeId) -> &'a [Dependency<'a>] {
        let component = self.nodes[node].component;
        let platform = self.components[component].module;
        let ModuleKey::Module(coordinates) = self.modules[platform].key else {
            return &[];
        };
        let id = PlatformId {
            module: coordinates,
            version: self.components[component].key.version(),
        };
        let candidates = self.candidate_versions(platform);
        let selected_forced = self.modules[platform]
            .selected
            .is_some_and(|selected| self.component_strong_opinion(selected));
        self.forced_platforms |= selected_forced;
        let forced = self.modules[platform].platform.forced_participant || selected_forced;
        let mut dependencies = Vec::new();
        for index in 0..self.modules[platform].platform.participants.len() {
            let participant = self.modules[platform].platform.participants[index];
            let (Some(selected), ModuleKey::Module(member)) =
                (self.modules[participant].selected, self.modules[participant].key)
            else {
                continue;
            };
            let current = self.components[selected].key.version();
            let target = candidates
                .iter()
                .copied()
                .find(|&target| target == current || self.version_exists(participant, member, target));
            if let Some(target) = target {
                let version = PlatformId {
                    module: member,
                    version: target,
                };
                dependencies.push(aligned(version, id, forced, true));
            }
            self.attach_orphans(platform);
        }
        bumpalo::collections::Vec::from_iter_in(dependencies, self.arena).into_bump_slice()
    }

    fn candidate_versions(&self, platform: ModuleId) -> Vec<&'a str> {
        let selected = self.modules[platform]
            .selected
            .map(|selected| self.components[selected].key.version());
        let mut versions = selected
            .into_iter()
            .chain(
                self.modules[platform]
                    .platform
                    .participants
                    .iter()
                    .filter_map(|&participant| {
                        self.modules[participant]
                            .selected
                            .map(|selected| self.components[selected].key.version())
                    }),
            )
            .collect::<Vec<_>>();
        versions.sort_by(|left, right| compare(right, left));
        if let Some(forced) = self.forced_platform_version(platform) {
            let start = versions
                .iter()
                .position(|&version| version == forced)
                .unwrap_or_default();
            versions.drain(..start);
        }
        versions
    }

    fn version_exists(
        &mut self,
        module: ModuleId,
        coordinates: super::descriptor::Coordinates<'a>,
        version: &'a str,
    ) -> bool {
        let component = self.version(
            module,
            ComponentKey::Module {
                module: coordinates,
                version,
            },
        );
        matches!(self.resolve_component(component), Resolved::Module(_))
    }

    fn attach_orphans(&mut self, platform: ModuleId) {
        let orphans = std::mem::take(&mut self.modules[platform].platform.orphans);
        orphans.into_iter().for_each(|edge| {
            let from = self.edges[edge].from;
            if !self.nodes[from].recompute.contains(&edge) {
                self.nodes[from].recompute.push(edge);
            }
            if self.nodes[from].ancestors_strict.is_some() {
                self.on_more_selected(from);
            }
        });
    }

    pub fn node_excludes(&self, node: NodeId) -> &'a [super::descriptor::Exclude<'a>] {
        match (
            self.nodes[node].variant,
            self.components[self.nodes[node].component].resolved,
        ) {
            (Variant::Module(index), Resolved::Module(metadata)) => {
                metadata.variants[index].ivy.map_or(&[][..], |ivy| ivy.excludes)
            }
            (Variant::Configuration(configuration), _) => self.excludes[usize::from(configuration)],
            _ => &[],
        }
    }

    pub fn node_strong_opinion(&self, node: NodeId) -> bool {
        self.nodes[node]
            .incoming
            .iter()
            .filter_map(|&edge| self.edges[edge].selector)
            .any(|selector| self.has_strong_opinion(selector))
    }

    pub fn has_only_owner_edges(&self, node: NodeId, forced: bool) -> bool {
        let owners = self.platform_owners(self.nodes[node].component, true).count();
        let outgoing = &self.nodes[node].outgoing;
        outgoing.len() == owners && outgoing.iter().all(|&edge| {
            let dependency = self.edges[edge].dependency;
            !dependency.constraint
                && matches!(dependency.options.pin, Pin::Aligned { forced: edge_forced, .. } if edge_forced == forced)
        })
    }
}

fn aligned<'a>(target: PlatformId<'a>, platform: PlatformId<'a>, forced: bool, constraint: bool) -> Dependency<'a> {
    Dependency {
        target: Target::Module {
            module: target.module,
            version: Requested::Required(target.version),
        },
        configuration: None,
        artifact: None,
        transitive: !constraint,
        constraint,
        options: Options {
            pin: Pin::Aligned { platform, forced },
            ..Options::default()
        },
        excludes: &[],
        attributes: &[],
        capabilities: &[],
    }
}
