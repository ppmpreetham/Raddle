mod config;
mod cycle;
mod error;
mod execution;
mod finalizer;
mod graph;
mod invocation;
mod matcher;
mod order;
mod ordinal;
mod request;
mod selection;
mod waits;

use std::iter;

use itertools::Either;
use raddle_model::{Build, Builtin, ProjectId};

pub use error::{PlanError, Purpose};
pub use execution::{ExecutionPlan, Progress};
use graph::Graph;
pub use invocation::{Invocation, TaskHelp};
pub use matcher::{Mismatch, NameMatcher};
use request::{Requested, Selection};
use selection::{Selector, select_all};
pub use waits::{NodeId, Wait};

pub fn plan<'a>(
    build: &'a Build,
    current: ProjectId,
    requested: &'a [impl AsRef<str>],
    excluded: &[impl AsRef<str>],
) -> Result<ExecutionPlan<'a>, PlanError> {
    let selector = Selector::new(build, current);
    let defaults = build.projects().default_tasks(current);
    let tokens = match (requested.is_empty(), defaults.is_empty()) {
        (false, _) => Either::Left(requested.iter().map(AsRef::as_ref)),
        (true, false) => Either::Right(Either::Left(defaults.iter().map(String::as_str))),
        (true, true) => Either::Right(Either::Right(iter::once(Builtin::Help.name()))),
    };
    let excluded = select_all(&selector, excluded.iter().map(AsRef::as_ref), Purpose::Exclude)?;
    let Selection { entries, requested } = Requested::select(&selector, build.tasks(), tokens)?;
    let graph = Graph::discover(build, entries, &excluded);
    order::order(&graph, requested)
}
