mod args;
mod report;
mod split;

use std::{process::ExitCode, time::Instant};

use args::Args;

fn main() -> ExitCode {
    let started = Instant::now();
    Args::from_env().execute(started)
}
