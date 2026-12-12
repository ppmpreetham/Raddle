use std::{
    error::Error,
    fmt,
    io::{self, Write},
    iter,
    path::Path,
    process::ExitCode,
    time::Duration,
};

use miette::Result;
use raddle_exec::{BuildFailure, LogLevel, Summary};
use raddle_model::{Builtin, Path as TaskPath};
use raddle_text::{prefixed, terse};

use super::config::{CAUSE_INDENT, DIVIDER};

pub fn finish(outcome: Result<Option<Summary<'_>>>, level: LogLevel, elapsed: Duration) -> ExitCode {
    let mut stderr = io::stderr().lock();
    let (succeeded, statistics) = match outcome {
        Ok(None) => (true, None),
        Ok(Some(summary)) => {
            let statistics = level
                .shows(LogLevel::Lifecycle)
                .then(|| summary.to_string())
                .filter(|line| !line.is_empty());
            let warned = if level.shows(LogLevel::Warn) {
                write!(stderr, "{}", summary.warnings())
            } else {
                Ok(())
            };
            let failures = summary.into_failures();
            warned
                .and_then(|()| failures_report(&mut stderr, &failures))
                .unwrap_or(());
            (failures.is_empty(), statistics)
        }
        Err(error) => {
            write!(stderr, "\nFAILURE: Build failed with an exception.\n")
                .and_then(|()| match error.source_code() {
                    Some(_) => write!(stderr, "\n* What went wrong:\n{error:?}"),
                    None => details(&mut stderr, error.as_ref()),
                })
                .unwrap_or(());
            (false, None)
        }
    };
    let status = if succeeded { "SUCCESSFUL" } else { "FAILED" };
    let result = fmt::from_fn(|f| write!(f, "\nBUILD {status} in {}", terse(elapsed)));
    let written = match (succeeded, level.shows(LogLevel::Lifecycle)) {
        (false, _) => writeln!(stderr, "{result}"),
        (true, true) => writeln!(io::stdout().lock(), "{result}"),
        (true, false) => Ok(()),
    };
    written
        .and_then(|()| statistics.map_or(Ok(()), |line| writeln!(io::stdout().lock(), "{line}")))
        .unwrap_or(());
    if succeeded {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub fn missing_build(dir: &Path, level: LogLevel) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if level.shows(LogLevel::Lifecycle) {
        writeln!(stdout, "> Task {}{}", TaskPath::ROOT, Builtin::Help.name())?;
    }
    write!(stdout, "{}", raddle_help::missing_build(dir))
}

fn failures_report(out: &mut impl Write, failures: &[BuildFailure]) -> io::Result<()> {
    match failures.len() {
        0 => Ok(()),
        1 => failures.iter().try_for_each(|failure| {
            write!(out, "\nFAILURE: Build failed with an exception.\n")?;
            details(out, failure)
        }),
        count => {
            write!(out, "\nFAILURE: Build completed with {count} failures.\n")?;
            failures.iter().enumerate().try_for_each(|(index, failure)| {
                write!(out, "\n{}: Task failed with an exception.\n-----------", index + 1)?;
                details(out, failure)?;
                writeln!(out, "{DIVIDER}")
            })
        }
    }
}

fn details(out: &mut impl Write, failure: &dyn Error) -> io::Result<()> {
    writeln!(out, "\n* What went wrong:\n{failure}")?;
    iter::successors(failure.source(), |&cause| cause.source())
        .try_for_each(|cause| writeln!(out, "> {}", prefixed(cause, CAUSE_INDENT)))
}
