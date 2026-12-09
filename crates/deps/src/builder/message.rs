use std::fmt::{self, Write};

use super::{
    config::{
        CONSTRAINT_PATH, DEPENDENCY_PATH, MODULE_SEPARATOR, NULL_VERSION, PATH_ARROW, PLATFORM_VARIANT, RUNTIME_VARIANT,
    },
    descriptor::{Capability, Pin, SelectionCause, Target},
    entities::{Cause, ComponentId, ComponentKey, EdgeId, ModuleId, ModuleKey, NodeId, ROOT, Resolved, Rule, Variant},
    error::{Failure, Reason},
    state::ResolveState,
    version::Constraint,
};

impl ResolveState<'_> {
    pub fn rejection(&self, module: ModuleId) -> String {
        let reject_all = self.modules[module].selectors.list.iter().any(|&selector| {
            self.selectors[selector]
                .constraint
                .is_some_and(Constraint::is_reject_all)
        });
        let id = self.module_display(module);
        let mut message = if reject_all {
            format!("Module '{id}' has been rejected:\n")
        } else {
            format!("Cannot find a version of '{id}' that satisfies the version constraints:\n")
        };
        let selected = self.modules[module].selected;
        selected
            .into_iter()
            .flat_map(|component| &self.components[component].nodes)
            .flat_map(|&node| &self.nodes[node].incoming)
            .chain(&self.modules[module].unattached)
            .for_each(|&edge| {
                self.paths_to(edge, &mut Vec::new(), &mut Vec::new(), &mut |path| {
                    let header = if self.edges[edge].dependency.constraint {
                        CONSTRAINT_PATH
                    } else {
                        DEPENDENCY_PATH
                    };
                    let names = fmt::from_fn(|f| {
                        path.iter().rev().enumerate().try_for_each(|(index, &node)| {
                            if index > 0 {
                                f.write_str(PATH_ARROW)?;
                            }
                            write!(f, "{}", self.node_display(node))
                        })
                    });
                    writeln!(
                        message,
                        "   {header}: {names}{PATH_ARROW}'{}'{}",
                        self.selector_display(edge),
                        self.edge_reasons(edge)
                    )
                    .ok();
                });
            });
        message
    }

    fn paths_to(
        &self,
        edge: EdgeId,
        path: &mut Vec<NodeId>,
        seen: &mut Vec<NodeId>,
        visit: &mut impl FnMut(&[NodeId]),
    ) {
        let from = self.edges[edge].from;
        if seen.contains(&from) {
            return;
        }
        seen.push(from);
        path.push(from);
        match self.nodes[from].incoming.as_slice() {
            [] => visit(path),
            incoming => incoming.iter().for_each(|&dependent| {
                let depth = path.len();
                self.paths_to(dependent, path, seen, visit);
                path.truncate(depth);
            }),
        }
    }

    pub fn module_display(&self, module: ModuleId) -> impl fmt::Display {
        fmt::from_fn(move |f| match self.modules[module].key {
            ModuleKey::Module(coordinates) => write!(f, "{coordinates}"),
            ModuleKey::Project(project) => write!(f, "{}", self.build.projects().path(project)),
        })
    }

    pub fn node_display(&self, node: NodeId) -> impl fmt::Display {
        fmt::from_fn(move |f| {
            write!(f, "{}", self.component_display(self.nodes[node].component))?;
            match self.variant_name(node) {
                "" => Ok(()),
                name => write!(f, " ({name})"),
            }
        })
    }

    pub fn variant_name(&self, node: NodeId) -> &str {
        let state = &self.nodes[node];
        match state.variant {
            Variant::Configuration(configuration) => self.build.configurations().get(configuration).name(),
            Variant::Runtime => RUNTIME_VARIANT,
            Variant::Platform => PLATFORM_VARIANT,
            Variant::Module(index) => match self.components[state.component].resolved {
                Resolved::Module(metadata) => metadata.variants[index].name,
                Resolved::Pending | Resolved::Project | Resolved::Virtual | Resolved::Failed(_) => "",
            },
        }
    }

    pub fn capability_rejection(&self, node: NodeId) -> String {
        let Some((capability, conflicted)) = &self.nodes[node].capability_reject else {
            return String::new();
        };
        let module = self.components[self.nodes[node].component].module;
        let (noun, providers, group) = match conflicted.as_slice() {
            [single] => ("conflict", self.node_display(*single).to_string(), "Both"),
            many => {
                let mut names = many
                    .iter()
                    .map(|&other| self.node_display(other).to_string())
                    .collect::<Vec<_>>();
                names.sort();
                ("conflicts", format!("[{}]", names.join(", ")), "All")
            }
        };
        format!(
            "Module '{}' has been rejected:
   Cannot select module because of {noun} with {providers}. {group} provide capability '{}:{}{}:{}'.",
            self.module_display(module),
            capability.group,
            capability.name,
            capability.appendix,
            capability.version.unwrap_or(NULL_VERSION)
        )
    }

    pub fn component_display(&self, component: ComponentId) -> impl fmt::Display {
        fmt::from_fn(move |f| match self.components[component].key {
            ComponentKey::Module { module, version } => write!(f, "{module}{MODULE_SEPARATOR}{version}"),
            ComponentKey::Project { project, .. } => write!(f, "{}", self.build.projects().display(project)),
        })
    }

    pub fn attempted_display(&self, edge: EdgeId) -> impl fmt::Display {
        self.target_display(self.edges[edge].dependency.target)
    }

    pub fn version_conflict(&self, module: ModuleId, selected: ComponentId) -> impl fmt::Display {
        fmt::from_fn(move |f| {
            write!(
                f,
                "Conflict found for module '{}': {}",
                self.module_display(module),
                self.conflict_versions(selected)
            )
        })
    }

    fn conflict_versions(&self, selected: ComponentId) -> impl fmt::Display {
        fmt::from_fn(move |f| {
            f.write_str("between versions ")?;
            let candidates = &self.components[selected].conflict;
            candidates.iter().enumerate().try_for_each(|(index, &candidate)| {
                match index {
                    0 => {}
                    index if index + 1 == candidates.len() => f.write_str(" and ")?,
                    _ => f.write_str(", ")?,
                }
                f.write_str(self.components[candidate].key.version())
            })
        })
    }

    pub fn selector_display(&self, edge: EdgeId) -> impl fmt::Display {
        self.target_display(self.edges[edge].requested)
    }

    fn target_display(&self, target: Target<'_>) -> impl fmt::Display {
        fmt::from_fn(move |f| match target {
            Target::Project(project) => write!(f, "project {}", self.build.projects().path(project)),
            Target::Module { module, version } if version.is_empty() => write!(f, "{module}"),
            Target::Module { module, version } => write!(f, "{module}{MODULE_SEPARATOR}{version}"),
        })
    }

    pub fn fail_edge(&mut self, edge: EdgeId, reason: String) {
        let requested = self.selector_display(edge).to_string();
        let attempted = self.attempted_display(edge).to_string();
        let failure = self.fail(Failure::Unresolved {
            requested: (attempted != requested).then_some(requested),
            selector: attempted,
            reason: Reason(reason),
        });
        self.edges[edge].failure = Some(failure);
    }

    pub fn selection_reasons(&self, component: ComponentId) -> Vec<(SelectionCause, Option<String>)> {
        if component == self.nodes[ROOT].component {
            return vec![(SelectionCause::Root, None)];
        }
        let mut reasons: Vec<(SelectionCause, Option<String>)> = Vec::new();
        let mut add = |reason: (SelectionCause, Option<String>)| {
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        };
        let module = self.components[component].module;
        let incoming = self.modules[module]
            .selected
            .into_iter()
            .flat_map(|selected| &self.components[selected].nodes)
            .flat_map(|&node| &self.nodes[node].incoming)
            .chain(&self.modules[module].unattached);
        for &edge in incoming {
            let state = &self.edges[edge];
            let by_ancestor = state
                .selector
                .is_some_and(|selector| self.selectors[selector].by_ancestor);
            let because = self.dependency_reason(edge);
            add(match (by_ancestor, state.dependency.constraint) {
                (true, _) => (SelectionCause::ByAncestor, because),
                (false, true) => (SelectionCause::Constraint, because),
                (false, false) => (SelectionCause::Requested, because),
            });
            if let Rule::Selected(becauses) = state.rule {
                becauses
                    .iter()
                    .for_each(|because| add((SelectionCause::SelectedByRule, because.map(str::to_owned))));
            }
            if state.forced {
                add((SelectionCause::Forced, None));
            }
        }
        for &cause in &self.components[component].causes {
            add(self.cause_reason(component, cause));
        }
        reasons
    }

    fn dependency_reason(&self, edge: EdgeId) -> Option<String> {
        let dependency = self.edges[edge].dependency;
        match dependency.options.pin {
            Pin::Aligned { platform, .. } => Some(format!(
                "belongs to platform {}{MODULE_SEPARATOR}{}",
                platform.module, platform.version
            )),
            Pin::Free | Pin::Forced | Pin::Locked => dependency.options.reason.map(str::to_owned),
        }
    }

    fn edge_reasons(&self, edge: EdgeId) -> impl fmt::Display {
        let rules = match self.edges[edge].rule {
            Rule::Selected(becauses) => becauses,
            Rule::Unruled => &[],
        };
        let main = self.dependency_reason(edge);
        fmt::from_fn(move |f| {
            let custom = || main.as_deref().into_iter().chain(rules.iter().flatten().copied());
            match custom().count() {
                0 => return Ok(()),
                1 => f.write_str(" because of the following reason: ")?,
                _ => f.write_str(" because of the following reasons: ")?,
            }
            custom().enumerate().try_for_each(|(index, reason)| {
                if index > 0 {
                    f.write_str(", ")?;
                }
                f.write_str(reason)
            })
        })
    }

    fn cause_reason(&self, component: ComponentId, cause: Cause<'_>) -> (SelectionCause, Option<String>) {
        let capability =
            |capability: Capability<'_>| format!("{}:{}{}", capability.group, capability.name, capability.appendix);
        match cause {
            Cause::VersionConflict => (
                SelectionCause::ConflictResolution,
                Some(self.conflict_versions(component).to_string()),
            ),
            Cause::Replaced { from, to } => (
                SelectionCause::SelectedByRule,
                Some(format!("{} replaced with {to}", self.module_display(from))),
            ),
            Cause::LatestCapability(found) => (
                SelectionCause::ConflictResolution,
                Some(format!("latest version of capability {}", capability(found))),
            ),
            Cause::ExplicitCapability(node) => (
                SelectionCause::ConflictResolution,
                Some(format!(
                    "Explicit selection of {} variant {}",
                    self.component_display(self.nodes[node].component),
                    self.variant_name(node)
                )),
            ),
            Cause::CapabilityBecause(found, reason) => (
                SelectionCause::ConflictResolution,
                Some(format!("On capability {} {reason}", capability(found))),
            ),
        }
    }
}
