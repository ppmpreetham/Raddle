use derive_more::Display;
use miette::Diagnostic;
use raddle_model::OptionError;
use thiserror::Error;

const EXAMPLE_PATHS: &str = "':help' or 'help'";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum Purpose {
    #[display("tasks")]
    Run,
    #[display("excluded tasks")]
    Exclude,
}

#[derive(Debug, Error, Diagnostic)]
pub enum PlanError {
    #[error(
        "Cannot locate matching {purpose} for an empty path. The path should include a task name (for example {EXAMPLE_PATHS})."
    )]
    #[diagnostic(code(raddle::empty_path))]
    EmptyPath { purpose: Purpose },
    #[error(
        "Cannot locate {purpose} that match '{request}'. The path should include a task name (for example {EXAMPLE_PATHS})."
    )]
    #[diagnostic(code(raddle::missing_task_name))]
    MissingTaskName { purpose: Purpose, request: String },
    #[error(
        "Cannot locate {purpose} that match '{request}'. The path should not include an empty segment (try '{normalized}' instead)."
    )]
    #[diagnostic(code(raddle::empty_segment))]
    EmptySegment {
        purpose: Purpose,
        request: String,
        normalized: String,
    },
    #[error("{0}")]
    #[diagnostic(code(raddle::selection))]
    Selection(String),
    #[error("Cannot match '{0}': the name is too long.")]
    #[diagnostic(code(raddle::pattern))]
    Pattern(String),
    #[error("Circular dependency between the following tasks:\n{0}")]
    #[diagnostic(code(raddle::cycle))]
    Cycle(String),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Option(#[from] OptionError),
    #[error("Problem configuring task {task} from command line.")]
    #[diagnostic(code(raddle::task_configuration))]
    Configuration {
        task: String,
        #[source]
        cause: OptionError,
    },
}
