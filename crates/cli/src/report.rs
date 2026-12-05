use std::{
    error::Error,
    fmt::{self, Display},
    io::{self, Write},
    iter,
    path::Path,
    process::ExitCode,
    time::Duration,
};

use miette::Result;
use raddle_exec::{BuildFailure, Summary};
use raddle_model::{Builtin, Path as TaskPath};
use raddle_text::prefixed;

const SECOND: u128 = 1000;
const MINUTE: u128 = 60 * SECOND;
const HOUR: u128 = 60 * MINUTE;
const DIVIDER: &str = "==============================================================================";
const CAUSE_INDENT: &str = "  ";

pub fn finish(outcome: Result<Option<Summary<'_>>>, quiet: bool, elapsed: Duration) -> ExitCode {
    let mut stderr = io::stderr().lock();
    let (succeeded, statistics) = match outcome {
        Ok(None) => (true, None),
        Ok(Some(summary)) => {
            let statistics = (!quiet).then(|| summary.to_string()).filter(|line| !line.is_empty());
            let reset = summary.is_history_reset() && !quiet;
            let failures = summary.into_failures();
            warn_reset(&mut stderr, reset)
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
    let result = fmt::from_fn(|f| write!(f, "\nBUILD {status} in {}", terse(elapsed.as_millis())));
    let written = match (succeeded, quiet) {
        (false, _) => writeln!(stderr, "{result}"),
        (true, false) => writeln!(io::stdout().lock(), "{result}"),
        (true, true) => Ok(()),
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

pub fn missing_build(dir: &Path, quiet: bool) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if !quiet {
        writeln!(stdout, "> Task {}{}", TaskPath::ROOT, Builtin::Help.name())?;
    }
    write!(stdout, "{}", raddle_help::missing_build(dir))
}

fn warn_reset(out: &mut impl Write, reset: bool) -> io::Result<()> {
    if reset {
        writeln!(out, "The task history could not be read and was reset.")
    } else {
        Ok(())
    }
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

fn terse(millis: u128) -> impl Display {
    fmt::from_fn(move |f| {
        let seconds = if millis >= SECOND {
            Some(((millis % MINUTE) / SECOND, "s")).filter(|&(seconds, _)| seconds > 0)
        } else {
            Some((millis, "ms"))
        };
        let parts = [
            (millis >= HOUR).then_some((millis / HOUR, "h")),
            Some(((millis % HOUR) / MINUTE, "m")).filter(|&(minutes, _)| millis >= MINUTE && minutes > 0),
            seconds,
        ];
        parts
            .into_iter()
            .flatten()
            .enumerate()
            .try_for_each(|(index, (value, unit))| {
                let gap = if index > 0 { " " } else { "" };
                write!(f, "{gap}{value}{unit}")
            })
    })
}
