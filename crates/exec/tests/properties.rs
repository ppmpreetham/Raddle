use std::{fmt::Write, num::NonZeroUsize};

use proptest::{prelude::*, sample::Index};
use raddle_exec::{Options, Verbosity, execute};
use raddle_model::{StartParameter, load};
use raddle_plan::{ExecutionPlan, PlanError, plan};
use raddle_testing::unpack;

const NOTHING: &[&str] = &[];

#[derive(Debug, Clone)]
struct Task {
    role: Option<bool>,
    enabled: bool,
    depends_on: Vec<Index>,
    must_run_after: Vec<Index>,
    should_run_after: Vec<Index>,
    finalized_by: Vec<Index>,
}

fn task() -> impl Strategy<Value = Task> {
    let related = || prop::collection::vec(any::<Index>(), 0..3);
    (
        any::<Option<bool>>(),
        prop::bool::weighted(0.9),
        related(),
        related(),
        related(),
        related(),
    )
        .prop_map(
            |(role, enabled, depends_on, must_run_after, should_run_after, finalized_by)| Task {
                role,
                enabled,
                depends_on,
                must_run_after,
                should_run_after,
                finalized_by,
            },
        )
}

fn fixture(tasks: &[Task]) -> String {
    let names = |out: &mut String, key: &str, indices: &[Index], limit: usize, own: usize| {
        let names = indices
            .iter()
            .filter(|_| limit > 0)
            .map(|index| index.index(limit))
            .filter(|&other| other != own)
            .map(|other| format!("\"t{other}\""))
            .collect::<Vec<_>>();
        if !names.is_empty() {
            writeln!(out, "{key} = [{}]", names.join(", ")).expect("writing to a string succeeds");
        }
    };
    tasks
        .iter()
        .enumerate()
        .fold(String::from("--- build.toml\n"), |mut out, (own, task)| {
            writeln!(out, "[tasks.t{own}]").expect("writing to a string succeeds");
            match task.role {
                Some(true) => out.push_str("destroys = [\"out\"]\n"),
                Some(false) => writeln!(out, "outputs = [\"out/t{own}\"]").expect("writing to a string succeeds"),
                None => {}
            }
            if !task.enabled {
                out.push_str("enabled = false\n");
            }
            names(&mut out, "depends-on", &task.depends_on, own, own);
            names(&mut out, "must-run-after", &task.must_run_after, tasks.len(), own);
            names(&mut out, "should-run-after", &task.should_run_after, tasks.len(), own);
            names(&mut out, "finalized-by", &task.finalized_by, tasks.len(), own);
            out
        })
}

fn waits_are_acyclic(plan: &ExecutionPlan) -> bool {
    let mut pending = plan.nodes().map(|node| plan.waits(node).len()).collect::<Vec<_>>();
    let mut ready = plan
        .nodes()
        .filter(|&node| pending[usize::from(node)] == 0)
        .collect::<Vec<_>>();
    let mut settled = 0;
    while let Some(node) = ready.pop() {
        settled += 1;
        plan.waiters(node).iter().for_each(|wait| {
            let waiter = usize::from(wait.node());
            pending[waiter] -= 1;
            if pending[waiter] == 0 {
                ready.push(wait.node());
            }
        });
    }
    settled == pending.len()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn execution_never_stalls(
        tasks in prop::collection::vec(task(), 1..7),
        requested in prop::collection::vec(any::<Index>(), 1..4),
        workers in 1..4_usize,
        keep_going in any::<bool>(),
    ) {
        let dir = unpack(&fixture(&tasks)).expect("fixture unpacks");
        let (build, current) = load(dir.path(), StartParameter::default()).expect("build loads");
        let requested = requested
            .iter()
            .map(|index| format!("t{}", index.index(tasks.len())))
            .collect::<Vec<_>>();
        match plan(&build, current, &requested, NOTHING) {
            Err(error) => prop_assert!(matches!(error, PlanError::Cycle(_)), "{error}"),
            Ok(plan) if waits_are_acyclic(&plan) => {
                let options = Options {
                    workers: NonZeroUsize::new(workers).unwrap_or(NonZeroUsize::MIN),
                    keep_going,
                    rerun: false,
                    verbosity: Verbosity::Quiet,
                    build_cache: None,
                };
                let summary = execute(&build, &plan, options).expect("history is writable");
                prop_assert!(summary.is_success(), "{summary}");
            }
            Ok(_) => {}
        }
    }
}
