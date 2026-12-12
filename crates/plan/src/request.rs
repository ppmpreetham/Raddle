use std::iter;

use fixedbitset::FixedBitSet;
use itertools::Itertools;
use raddle_model::{OptionError, TaskId, TaskOption, Tasks, Token};
use rustc_hash::FxHashMap;

use super::{
    Invocation, PlanError, Purpose,
    graph::{Entries, Graph, builtin},
    invocation::invocation,
    selection::{Request, Selector},
};

#[derive(Debug, Default)]
pub struct Requested<'t> {
    invocations: FxHashMap<TaskId, Invocation<'t>>,
    reruns: FixedBitSet,
}

#[derive(Debug, Default)]
pub struct Selection<'t> {
    pub entries: Entries,
    pub requested: Requested<'t>,
}

impl<'t> Requested<'t> {
    pub fn select(
        selector: &Selector,
        tasks: &Tasks,
        tokens: impl Iterator<Item = &'t str>,
    ) -> Result<Selection<'t>, PlanError> {
        let mut tokens = tokens.peekable();
        let mut selection = Selection::default();
        let requested = &mut selection.requested;
        let mut ordinal = 0;
        while let Some(token) = tokens.next() {
            if let Some(option) = Token::parse(token) {
                return Err(OptionError::unknown(option).into());
            }
            let selected = selector.select(Request::new(token, Purpose::Run))?;
            let arguments = selected.first().map_or(Ok(Vec::new()), |&task| {
                tasks
                    .spec(task)
                    .arguments(&mut tokens)
                    .map_err(|cause| PlanError::Configuration {
                        task: tasks.path(task).to_string(),
                        cause,
                    })
            })?;
            if arguments.iter().any(|(option, _)| *option == TaskOption::Rerun) {
                selected.iter().for_each(|&task| {
                    requested.reruns.grow(usize::from(task) + 1);
                    requested.reruns.insert(task.into());
                });
            }
            let builtin = selected
                .iter()
                .map(|&task| builtin(tasks.spec(task)))
                .all_equal_value()
                .ok()
                .flatten();
            if let Some(builtin) = builtin {
                let invocation = invocation(builtin, &arguments, selector)?;
                if let Invocation::Dependencies {
                    configuration: Some(name),
                }
                | Invocation::DependencyInsight {
                    configuration: Some(name),
                    ..
                } = invocation
                {
                    selected.iter().try_for_each(|&task| {
                        selector
                            .configuration(tasks.project(task), name)
                            .map_err(|cause| PlanError::Configuration {
                                task: tasks.path(task).to_string(),
                                cause,
                            })
                    })?;
                }
                if let Invocation::DependencyInsight {
                    dependency: Some(notation),
                    ..
                } = invocation
                    && notation.trim_matches(|c: char| c <= ' ').is_empty()
                    && let Some(&task) = selected.first()
                {
                    return Err(PlanError::Configuration {
                        task: tasks.path(task).to_string(),
                        cause: OptionError::dependency(notation),
                    });
                }
                requested
                    .invocations
                    .extend(selected.iter().copied().zip(iter::repeat_n(invocation, selected.len())));
            }
            selected.iter().for_each(|&task| {
                selection.entries.entry(task).or_insert(ordinal);
            });
            ordinal += 1;
        }
        Ok(selection)
    }

    pub fn complete(&mut self, graph: &Graph, tasks: impl Iterator<Item = TaskId>) {
        tasks.for_each(|task| {
            if let Some(builtin) = graph.builtin(task) {
                self.invocations
                    .entry(task)
                    .or_insert_with(|| Invocation::default_for(builtin));
            }
        });
    }

    pub fn invocation(&self, task: TaskId) -> Option<&Invocation<'t>> {
        self.invocations.get(&task)
    }

    pub fn reruns(&self, task: TaskId) -> bool {
        self.reruns.contains(task.into())
    }
}
