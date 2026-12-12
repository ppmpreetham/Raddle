use std::{
    borrow::Cow,
    fmt,
    iter::{self, Peekable},
};

use miette::Diagnostic;
use strum::{EnumIter, IntoEnumIterator};
use thiserror::Error;

mod config;

use config::{PREFIX, SHORT, VALUE};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, EnumIter)]
pub enum TaskOption {
    All,
    AllVariants,
    Configuration,
    InsightConfiguration,
    Dependency,
    Property,
    Rerun,
    SinglePath,
    Task,
}

impl fmt::Display for TaskOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl TaskOption {
    const fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::AllVariants => "all-variants",
            Self::Configuration | Self::InsightConfiguration => "configuration",
            Self::Dependency => "dependency",
            Self::Property => "property",
            Self::Rerun => "rerun",
            Self::SinglePath => "single-path",
            Self::Task => "task",
        }
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::All => "Show additional tasks and detail.",
            Self::AllVariants => "Show all variants of each dependency",
            Self::Configuration => "The configuration to generate the report for.",
            Self::Dependency => "Shows the details of given dependency.",
            Self::InsightConfiguration => "Looks for the dependency in given configuration.",
            Self::Property => "A specific property to output",
            Self::Rerun => "Causes the task to be re-run even if up-to-date.",
            Self::SinglePath => "Show at most one path to each dependency",
            Self::Task => "The task to show help for.",
        }
    }

    const fn takes_value(self) -> bool {
        matches!(
            self,
            Self::Configuration | Self::Dependency | Self::InsightConfiguration | Self::Property | Self::Task
        )
    }
}

pub type Argument<'t> = (TaskOption, Option<&'t str>);

#[derive(Debug, Error, Diagnostic)]
pub enum OptionError {
    #[error("Unknown command-line option '{0}'.")]
    #[diagnostic(code(raddle::unknown_option))]
    Unknown(String),
    #[error("No argument was provided for command-line option '--{name}' with description: '{description}'")]
    #[diagnostic(code(raddle::missing_argument))]
    Missing {
        name: &'static str,
        description: &'static str,
    },
    #[error("An empty argument was provided for command-line option '--{0}'.")]
    #[diagnostic(code(raddle::empty_argument))]
    Empty(&'static str),
    #[error("Command-line option '--{0}' does not take an argument.")]
    #[diagnostic(code(raddle::unexpected_argument))]
    Unexpected(&'static str),
    #[error("Multiple arguments were provided for command-line option '--{0}'.")]
    #[diagnostic(code(raddle::multiple_arguments))]
    Multiple(&'static str),
    #[error("{0}")]
    #[diagnostic(code(raddle::invalid_argument))]
    Invalid(String),
}

impl OptionError {
    #[must_use]
    pub fn dependency(notation: &str) -> Self {
        Self::Invalid(format!(
            "Cannot convert the provided notation to an object of type Spec: {notation}.\nThe following types/formats are supported:\n  - Instances of Spec.\n  - Closure that returns boolean and takes a single DependencyResult as a parameter.\n  - Non-empty String or CharSequence value, for example 'some-lib' or 'org.libs:some-lib'.\n\nPlease check the input for the DependencyInsight.dependency element."
        ))
    }

    #[must_use]
    pub fn unknown(token: Token) -> Self {
        Self::Unknown(match token {
            Token::Long { name, .. } => format!("{PREFIX}{name}"),
            Token::Short(text) => format!("{SHORT}{}", text.chars().next().unwrap_or_default()),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token<'t> {
    Long { name: &'t str, value: Option<&'t str> },
    Short(&'t str),
}

impl<'t> Token<'t> {
    #[must_use]
    pub fn parse(text: &'t str) -> Option<Self> {
        if let Some(long) = text.strip_prefix(PREFIX) {
            let (name, value) = long
                .split_once(VALUE)
                .map_or((long, None), |(name, value)| (name, Some(value)));
            return Some(Self::Long { name, value });
        }
        text.strip_prefix(SHORT)
            .filter(|rest| !rest.is_empty())
            .map(Self::Short)
    }
}

pub fn parse<'t>(
    accepted: impl Fn(TaskOption) -> bool,
    tokens: &mut Peekable<impl Iterator<Item = &'t str>>,
) -> Result<Vec<Argument<'t>>, OptionError> {
    let arguments = iter::from_fn(|| {
        let token = tokens.peek().copied().and_then(Token::parse)?;
        tokens.next();
        Some(argument(token, tokens, &accepted))
    })
    .collect::<Result<Vec<_>, _>>()?;
    let values = |option: TaskOption| {
        arguments
            .iter()
            .filter(|(seen, value)| *seen == option && value.is_some())
            .count()
    };
    let repeated = TaskOption::iter().find(|&option| values(option) > 1);
    repeated.map_or(Ok(arguments), |option| Err(OptionError::Multiple(option.name())))
}

fn argument<'t>(
    token: Token<'t>,
    tokens: &mut Peekable<impl Iterator<Item = &'t str>>,
    accepted: impl Fn(TaskOption) -> bool,
) -> Result<Argument<'t>, OptionError> {
    let (name, inline) = match token {
        Token::Long { name, value } => (name, value),
        Token::Short(name) => (name, None),
    };
    let option = TaskOption::iter()
        .find(|option| option.name() == name && accepted(*option))
        .ok_or_else(|| OptionError::unknown(token))?;
    let value = match (option.takes_value(), inline) {
        (false, Some(_)) => return Err(OptionError::Unexpected(option.name())),
        (false, None) => return Ok((option, None)),
        (true, Some(value)) => value,
        (true, None) => tokens
            .next_if(|value| Token::parse(value).is_none())
            .ok_or_else(|| OptionError::Missing {
                name: option.name(),
                description: option.description(),
            })?,
    };
    if value.is_empty() {
        return Err(OptionError::Empty(option.name()));
    }
    Ok((option, Some(value)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, EnumIter)]
pub enum Builtin {
    Dependencies,
    DependencyInsight,
    Help,
    Projects,
    Properties,
    Tasks,
}

impl Builtin {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dependencies => "dependencies",
            Self::DependencyInsight => "dependencyInsight",
            Self::Help => "help",
            Self::Projects => "projects",
            Self::Properties => "properties",
            Self::Tasks => "tasks",
        }
    }

    #[must_use]
    pub const fn options(self) -> &'static [TaskOption] {
        match self {
            Self::Dependencies => &[TaskOption::Configuration, TaskOption::Rerun],
            Self::DependencyInsight => &[
                TaskOption::AllVariants,
                TaskOption::InsightConfiguration,
                TaskOption::Dependency,
                TaskOption::Rerun,
                TaskOption::SinglePath,
            ],
            Self::Help => &[TaskOption::Task, TaskOption::Rerun],
            Self::Projects => &[TaskOption::Rerun],
            Self::Properties => &[TaskOption::Property, TaskOption::Rerun],
            Self::Tasks => &[TaskOption::All, TaskOption::Rerun],
        }
    }

    #[must_use]
    pub const fn type_name(self) -> (&'static str, &'static str) {
        match self {
            Self::Dependencies => ("DependencyReportTask", "raddle.DependencyReportTask"),
            Self::DependencyInsight => ("DependencyInsightReportTask", "raddle.DependencyInsightReportTask"),
            Self::Help => ("Help", "raddle.Help"),
            Self::Projects => ("ProjectReportTask", "raddle.ProjectReportTask"),
            Self::Properties => ("PropertyReportTask", "raddle.PropertyReportTask"),
            Self::Tasks => ("TaskReportTask", "raddle.TaskReportTask"),
        }
    }

    #[must_use]
    pub fn description(self, project: impl fmt::Display, has_children: bool) -> Cow<'static, str> {
        match (self, has_children) {
            (Self::Dependencies, _) => Cow::Owned(format!("Displays all dependencies declared in {project}.")),
            (Self::DependencyInsight, _) => {
                Cow::Owned(format!("Displays the insight into a specific dependency in {project}."))
            }
            (Self::Help, _) => Cow::Borrowed("Displays a help message."),
            (Self::Projects, _) => Cow::Owned(format!("Displays the sub-projects of {project}.")),
            (Self::Properties, _) => Cow::Owned(format!("Displays the properties of {project}.")),
            (Self::Tasks, false) => Cow::Owned(format!("Displays the tasks runnable from {project}.")),
            (Self::Tasks, true) => Cow::Owned(format!(
                "Displays the tasks runnable from {project} (some of the displayed tasks may belong to subprojects)."
            )),
        }
    }
}
