mod args;
mod config;
mod logging;
mod options;
mod report;
mod split;
mod start;

use std::{process::ExitCode, time::Instant};

use args::Cli;

fn main() -> ExitCode {
    let started = Instant::now();
    Cli::from_env().execute(started)
}
