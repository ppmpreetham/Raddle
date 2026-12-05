use std::{
    collections::{HashMap, HashSet},
    iter,
};

use indexmap::IndexMap;
use itertools::Itertools;
use raddle_model::{Argument, Builtin, OptionError, TaskId, TaskOption, Tasks, is_option};

use super::{
    PlanError, Purpose,
    graph::builtin,
    selection::{Request, Selector},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation<'a> {
    Help(Option<TaskHelp<'a>>),
    Projects,
    Tasks { all: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskHelp<'a> {
    path: &'a str,
    tasks: Vec<TaskId>,
}

impl<'a> TaskHelp<'a> {
    #[must_use]
    pub const fn path(&self) -> &'a str {
        self.path
    }

    #[must_use]
    pub fn tasks(&self) -> &[TaskId] {
        &self.tasks
    }
}

impl Invocation<'_> {
    #[must_use]
    pub const fn default_for(builtin: Builtin) -> Self {
        match builtin {
            Builtin::Help => Self::Help(None),
            Builtin::Projects => Self::Projects,
            Builtin::Tasks => Self::Tasks { all: false },
        }
    }
}

pub fn invocation<'t>(
    builtin: Builtin,
    arguments: &[Argument<'t>],
    selector: &Selector,
) -> Result<Invocation<'t>, PlanError> {
    let value = |wanted: TaskOption| {
        arguments
            .iter()
            .find(|(option, _)| *option == wanted)
            .map(|(_, value)| *value)
    };
    match builtin {
        Builtin::Help => value(TaskOption::Task)
            .flatten()
            .map(|path| {
                selector
                    .select(Request::new(path, Purpose::Run))
                    .map(|tasks| TaskHelp { path, tasks })
            })
            .transpose()
            .map(Invocation::Help),
        Builtin::Projects => Ok(Invocation::Projects),
        Builtin::Tasks => Ok(Invocation::Tasks {
            all: value(TaskOption::All).is_some(),
        }),
    }
}

pub type Requested<'t> = (
    IndexMap<TaskId, usize>,
    HashMap<TaskId, Invocation<'t>>,
    HashSet<TaskId>,
);

pub fn select_requested<'t>(
    selector: &Selector,
    tasks: &Tasks,
    tokens: impl Iterator<Item = &'t str>,
) -> Result<Requested<'t>, PlanError> {
    let mut tokens = tokens.peekable();
    let mut requested = Requested::default();
    let mut ordinal = 0;
    while let Some(token) = tokens.next() {
        if is_option(token) {
            return Err(OptionError::Unknown(token.trim_start_matches('-').to_owned()).into());
        }
        let selected = selector.select(Request::new(token, Purpose::Run))?;
        let builtin = selected
            .iter()
            .map(|&task| builtin(tasks.spec(task)))
            .all_equal_value()
            .ok()
            .flatten();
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
            requested.2.extend(selected.iter().copied());
        }
        if let Some(builtin) = builtin {
            let invocation = invocation(builtin, &arguments, selector)?;
            requested
                .1
                .extend(selected.iter().copied().zip(iter::repeat_n(invocation, selected.len())));
        }
        selected.iter().for_each(|&task| {
            requested.0.entry(task).or_insert(ordinal);
        });
        ordinal += 1;
    }
    Ok(requested)
}
