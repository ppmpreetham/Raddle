use std::fmt;

use derive_more::Display;
use raddle_plan::Progress;

use super::{BuildFailure, Warning};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum Outcome {
    #[display("")]
    Executed,
    #[display("FROM-CACHE")]
    FromCache,
    #[display("UP-TO-DATE")]
    UpToDate,
    #[display("SKIPPED")]
    Skipped,
    #[display("NO-SOURCE")]
    NoSource,
    #[display("FAILED")]
    Failed,
}

impl From<Outcome> for Progress {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Executed => Self::Executed,
            Outcome::FromCache | Outcome::UpToDate | Outcome::Skipped | Outcome::NoSource => Self::Skipped,
            Outcome::Failed => Self::Failed,
        }
    }
}

impl Outcome {
    #[must_use]
    pub const fn did_work(self) -> bool {
        matches!(self, Self::Executed)
    }
}

#[derive(Debug, Default)]
pub struct Summary<'a> {
    executed: usize,
    from_cache: usize,
    up_to_date: usize,
    failures: Vec<BuildFailure<'a>>,
    warnings: Vec<Warning>,
}

impl<'a> Summary<'a> {
    pub(crate) const fn count(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Executed => self.executed += 1,
            Outcome::FromCache => self.from_cache += 1,
            Outcome::UpToDate => self.up_to_date += 1,
            Outcome::Skipped | Outcome::NoSource | Outcome::Failed => {}
        }
    }

    pub(crate) fn fail(&mut self, failure: impl Into<BuildFailure<'a>>) {
        self.failures.push(failure.into());
    }

    #[must_use]
    pub(crate) fn with_warnings(mut self, warnings: impl IntoIterator<Item = Warning>) -> Self {
        self.warnings.extend(warnings);
        self
    }

    #[must_use]
    pub fn warnings(&self) -> impl fmt::Display {
        fmt::from_fn(|f| self.warnings.iter().try_for_each(|warning| writeln!(f, "{warning}")))
    }

    #[must_use]
    pub const fn is_success(&self) -> bool {
        self.failures.is_empty()
    }

    #[must_use]
    pub fn into_failures(self) -> Vec<BuildFailure<'a>> {
        self.failures
    }
}

impl fmt::Display for Summary<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let failed = self
            .failures
            .iter()
            .filter(|failure| matches!(
                    failure,
                    BuildFailure::Task(_) | BuildFailure::Predicate(_) | BuildFailure::Invalid(_)
                ))
            .count();
        let total = self.executed + self.from_cache + self.up_to_date + failed;
        if total == 0 {
            return Ok(());
        }
        let noun = if total > 1 { "tasks" } else { "task" };
        write!(f, "{total} actionable {noun}:")?;
        let details = [
            (self.executed + failed, "executed"),
            (self.from_cache, "from cache"),
            (self.up_to_date, "up-to-date"),
        ];
        details
            .iter()
            .filter(|(count, _)| *count > 0)
            .enumerate()
            .try_for_each(|(index, (count, title))| {
                let separator = if index > 0 { "," } else { "" };
                write!(f, "{separator} {count} {title}")
            })
    }
}
