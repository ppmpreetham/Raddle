use std::fmt::{self, Write};

use super::{
    config::{CONSTRAINT_PATH, DEPENDENCY_PATH, MODULE_SEPARATOR, PATH_ARROW, RUNTIME_VARIANT},
    descriptor::Target,
    entities::{ComponentKey, EdgeId, ModuleId, ModuleKey, NodeId, Variant},
    error::{Failure, Reason},
    state::ResolveState,
    version::Constraint,
};

impl ResolveState<'_> {
    pub fn validate(&mut self) {
        (0..self.modules.len()).map(ModuleId::from).for_each(|module| {
            let Some(selected) = self.modules[module]
                .selected
                .filter(|&selected| self.components[selected].rejected)
            else {
                return;
            };
            (0..self.components[selected].nodes.len()).for_each(|index| {
                let node = self.components[selected].nodes[index];
                (0..self.nodes[node].incoming.len()).for_each(|edge| {
                    self.reject(module, self.nodes[node].incoming[edge]);
                });
            });
            (0..self.modules[module].unattached.len()).for_each(|edge| {
                self.reject(module, self.modules[module].unattached[edge]);
            });
        });
    }

    fn reject(&mut self, module: ModuleId, edge: EdgeId) {
        let failure = Failure::Rejected {
            selector: self.selector_display(edge).to_string(),
            reason: Reason(self.rejection(module)),
        };
        let failure = self.fail(failure);
        self.edges[edge].failure = Some(failure);
    }

    fn rejection(&self, module: ModuleId) -> String {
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
                        "   {header}: {names}{PATH_ARROW}'{}'",
                        self.selector_display(edge)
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

    fn module_display(&self, module: ModuleId) -> impl fmt::Display {
        fmt::from_fn(move |f| match self.modules[module].key {
            ModuleKey::Module(coordinates) => write!(f, "{coordinates}"),
            ModuleKey::Project(project) => write!(f, "{}", self.build.projects().path(project)),
        })
    }

    fn node_display(&self, node: NodeId) -> impl fmt::Display {
        fmt::from_fn(move |f| {
            let state = &self.nodes[node];
            match self.components[state.component].key {
                ComponentKey::Module { module, version } => write!(f, "{module}{MODULE_SEPARATOR}{version}")?,
                ComponentKey::Project(project) => write!(f, "{}", self.build.projects().display(project))?,
            }
            match state.variant {
                Variant::Configuration(configuration) => {
                    write!(f, " ({})", self.build.configurations().get(configuration).name())
                }
                Variant::Runtime => write!(f, " ({RUNTIME_VARIANT})"),
            }
        })
    }

    pub fn selector_display(&self, edge: EdgeId) -> impl fmt::Display {
        fmt::from_fn(move |f| match self.edges[edge].dependency.target {
            Target::Project(project) => write!(f, "project {}", self.build.projects().path(project)),
            Target::Module { module, version } if version.is_empty() => write!(f, "{module}"),
            Target::Module { module, version } => write!(f, "{module}{MODULE_SEPARATOR}{version}"),
        })
    }
}
