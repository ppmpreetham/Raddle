use std::{
    fmt::{self, Display, Write},
    path::Path,
};

use super::COMMAND;

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn help(out: &mut impl Write) -> fmt::Result {
    write!(
        out,
        "\nWelcome to Raddle {VERSION}.\n\n\
         To run a build, run {COMMAND} <task> ...\n\n\
         To see a list of available tasks, run {COMMAND} tasks\n\n\
         To see more detail about a task, run {COMMAND} help --task <task>\n\n\
         To see a list of command-line options, run {COMMAND} --help\n"
    )
}

#[must_use]
pub fn missing_build(dir: &Path) -> impl Display {
    fmt::from_fn(move |f| {
        write!(
            f,
            "\nWelcome to Raddle {VERSION}.\n\n\
             Directory '{}' does not contain a Raddle build.\n\n\
             To see a list of command-line options, run {COMMAND} --help\n",
            dir.display()
        )
    })
}
