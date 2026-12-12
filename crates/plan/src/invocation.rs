use raddle_model::{Argument, Builtin, TaskId, TaskOption};

use super::{
    PlanError, Purpose,
    selection::{Request, Selector},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation<'a> {
    Dependencies {
        configuration: Option<&'a str>,
    },
    DependencyInsight {
        configuration: Option<&'a str>,
        dependency: Option<&'a str>,
        single_path: bool,
        all_variants: bool,
    },
    Help(Option<TaskHelp<'a>>),
    Projects,
    Properties {
        property: Option<&'a str>,
    },
    Tasks {
        all: bool,
    },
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
            Builtin::Dependencies => Self::Dependencies { configuration: None },
            Builtin::DependencyInsight => Self::DependencyInsight {
                configuration: None,
                dependency: None,
                single_path: false,
                all_variants: false,
            },
            Builtin::Help => Self::Help(None),
            Builtin::Projects => Self::Projects,
            Builtin::Properties => Self::Properties { property: None },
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
        Builtin::Dependencies => Ok(Invocation::Dependencies {
            configuration: value(TaskOption::Configuration).flatten(),
        }),
        Builtin::DependencyInsight => Ok(Invocation::DependencyInsight {
            configuration: value(TaskOption::InsightConfiguration).flatten(),
            dependency: value(TaskOption::Dependency).flatten(),
            single_path: value(TaskOption::SinglePath).is_some(),
            all_variants: value(TaskOption::AllVariants).is_some(),
        }),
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
        Builtin::Properties => Ok(Invocation::Properties {
            property: value(TaskOption::Property).flatten(),
        }),
        Builtin::Tasks => Ok(Invocation::Tasks {
            all: value(TaskOption::All).is_some(),
        }),
    }
}
