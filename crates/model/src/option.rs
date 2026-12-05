use std::{
    fmt,
    iter::{self, Peekable},
};

use miette::Diagnostic;
use strum::{EnumIter, IntoEnumIterator};
use thiserror::Error;

const PREFIX: &str = "--";
const SHORT: char = '-';
const VALUE: char = '=';

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, EnumIter)]
pub enum TaskOption {
    All,
    Rerun,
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
            Self::Rerun => "rerun",
            Self::Task => "task",
        }
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::All => "Show additional tasks and detail.",
            Self::Rerun => "Causes the task to be re-run even if up-to-date.",
            Self::Task => "The task to show help for.",
        }
    }

    const fn takes_value(self) -> bool {
        matches!(self, Self::Task)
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
}

impl OptionError {
    #[must_use]
    pub fn unknown(token: &str) -> Self {
        let display = if token.starts_with(PREFIX) {
            token.split_once(VALUE).map_or(token, |(name, _)| name)
        } else {
            token.char_indices().nth(2).map_or(token, |(end, _)| &token[..end])
        };
        Self::Unknown(display.to_owned())
    }
}

#[must_use]
pub fn is_option(token: &str) -> bool {
    token.strip_prefix(SHORT).is_some_and(|rest| !rest.is_empty())
}

pub fn parse<'t>(
    accepted: impl Fn(TaskOption) -> bool,
    tokens: &mut Peekable<impl Iterator<Item = &'t str>>,
) -> Result<Vec<Argument<'t>>, OptionError> {
    let arguments = iter::from_fn(|| {
        let token = tokens.next_if(|token| is_option(token))?;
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
    token: &'t str,
    tokens: &mut Peekable<impl Iterator<Item = &'t str>>,
    accepted: impl Fn(TaskOption) -> bool,
) -> Result<Argument<'t>, OptionError> {
    let (name, inline) = match token.strip_prefix(PREFIX) {
        Some(long) => long
            .split_once(VALUE)
            .map_or((long, None), |(name, value)| (name, Some(value))),
        None => (token.strip_prefix(SHORT).unwrap_or(token), None),
    };
    let option = TaskOption::iter()
        .find(|option| option.name() == name && accepted(*option))
        .ok_or_else(|| OptionError::unknown(token))?;
    let value = match (option.takes_value(), inline) {
        (false, Some(_)) => return Err(OptionError::Unexpected(option.name())),
        (false, None) => return Ok((option, None)),
        (true, Some(value)) => value,
        (true, None) => tokens
            .next_if(|value| !is_option(value))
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
