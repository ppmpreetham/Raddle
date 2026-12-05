mod cycle;
mod error;
mod execution;
mod finalizer;
mod graph;
mod invocation;
mod matcher;
mod order;
mod ordinal;
mod selection;

use std::iter;

use itertools::Either;
use raddle_model::{Build, Builtin, ProjectId};

pub use error::{PlanError, Purpose};
pub use execution::{ExecutionPlan, NodeId, Wait};
use graph::Graph;
pub use invocation::{Invocation, TaskHelp};
use selection::{Selector, select_all};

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
    let requested = invocation::select_requested(&selector, build.tasks(), tokens)?;
    let graph = Graph::discover(build, requested.0.keys().copied(), &excluded);
    order::order(&graph, requested)
}
