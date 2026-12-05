use std::{error::Error, fmt::Write, iter, num::NonZeroUsize};

use raddle_exec::{Options, execute};
use raddle_model::load;
use raddle_plan::plan;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const NOTHING: &[&str] = &[];

const OPTIONS: Options = Options {
    workers: NonZeroUsize::MIN,
    keep_going: false,
    rerun: false,
    quiet: true,
};

fn summaries(fixture: &str, requested: &[&str], options: &[Options]) -> String {
    let dir = unpack(fixture).expect("fixture unpacks");
    options
        .iter()
        .map(|&options| {
            let (build, current) = load(dir.path()).expect("build loads");
            let plan = plan(&build, current, requested, NOTHING).expect("plan builds");
            let summary = execute(&build, &plan, options).expect("history is writable");
            let statistics = summary.to_string();
            summary.into_failures().iter().fold(statistics, |mut out, failure| {
                let mut causes = iter::successors(failure.source(), |&cause| cause.source());
                let written =
                    write!(out, "\n{failure}").and_then(|()| causes.try_for_each(|cause| write!(out, "\n> {cause}")));
                written.map_or_else(|_| String::new(), |()| out)
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const COMPILE: &str = indoc! {r#"
    --- src/main.rs
    fn main() {}
    --- build.toml
    [tasks.compile]
    command = ["rustc", "--crate-name", "demo", "--out-dir", "out", "src/main.rs"]
    inputs = ["src/**/*.rs"]
    outputs = ["out"]
    [tasks.build]
    depends-on = ["compile"]
"#};

#[test]
fn second_run_is_up_to_date() {
    assert_fixture_snapshot!(COMPILE, summaries(COMPILE, &["build"], &[OPTIONS, OPTIONS]));
}

#[test]
fn rerun_ignores_history() {
    let rerun = Options { rerun: true, ..OPTIONS };
    assert_fixture_snapshot!(COMPILE, summaries(COMPILE, &["build"], &[OPTIONS, rerun]));
}

const FAILING: &str = indoc! {r#"
    --- build.toml
    [tasks.broken]
    command = ["rustc", "--no-such-flag"]
    finalized-by = ["cleanup"]
    [tasks.cleanup]
    command = ["rustc", "--version"]
    [tasks.other]
    command = ["rustc", "--version"]
    [tasks.after]
    depends-on = ["broken"]
    [tasks.missing]
    command = ["no-such-program-raddle"]
"#};

#[test]
fn failure_stops_the_build_but_runs_finalizers() {
    assert_fixture_snapshot!(FAILING, summaries(FAILING, &["after", "other"], &[OPTIONS]));
}

#[test]
fn continue_runs_independent_tasks() {
    let keep_going = Options {
        keep_going: true,
        ..OPTIONS
    };
    assert_fixture_snapshot!(
        FAILING,
        summaries(FAILING, &["after", "other", "missing"], &[keep_going])
    );
}

#[test]
fn failures_describe_the_process() {
    let keep_going = Options {
        keep_going: true,
        ..OPTIONS
    };
    assert_fixture_snapshot!(FAILING, summaries(FAILING, &["broken", "missing"], &[keep_going]));
}

#[test]
fn parallel_workers_run_the_same_plan() {
    let parallel = Options {
        workers: NonZeroUsize::new(4).expect("non zero"),
        ..OPTIONS
    };
    assert_fixture_snapshot!(COMPILE, summaries(COMPILE, &["build"], &[parallel, parallel]));
}

const FINALIZED_FAILURE: &str = indoc! {r#"
    --- build.toml
    [tasks.broken]
    command = ["rustc", "--no-such-flag"]
    finalized-by = ["report"]
    [tasks.report]
    command = ["rustc", "--version"]
    depends-on = ["prepare"]
    [tasks.prepare]
    command = ["rustc", "--version"]
"#};

#[test]
fn finalizer_dependencies_run_after_a_failure() {
    assert_fixture_snapshot!(FINALIZED_FAILURE, summaries(FINALIZED_FAILURE, &["broken"], &[OPTIONS]));
}

const SELF_FINALIZED_MEMBER: &str = indoc! {r#"
    --- build.toml
    [tasks.a]
    command = ["rustc", "--version"]
    finalized-by = ["f"]
    [tasks.b]
    command = ["rustc", "--version"]
    finalized-by = ["f"]
    [tasks.f]
    command = ["rustc", "--version"]
    depends-on = ["b"]
"#};

#[test]
fn finalized_group_member_does_not_wait_on_itself() {
    assert_fixture_snapshot!(
        SELF_FINALIZED_MEMBER,
        summaries(SELF_FINALIZED_MEMBER, &["a"], &[OPTIONS])
    );
}

const CROSSED_GROUPS: &str = indoc! {r#"
    --- build.toml
    [tasks.a]
    command = ["rustc", "--version"]
    finalized-by = ["f1"]
    [tasks.f1]
    command = ["rustc", "--version"]
    depends-on = ["m"]
    [tasks.m]
    command = ["rustc", "--version"]
    finalized-by = ["f2"]
    [tasks.x]
    command = ["rustc", "--version"]
    finalized-by = ["f1"]
    [tasks.f2]
    command = ["rustc", "--version"]
    depends-on = ["x"]
"#};

#[test]
fn crossed_finalizer_groups_do_not_stall() {
    assert_fixture_snapshot!(CROSSED_GROUPS, summaries(CROSSED_GROUPS, &["a"], &[OPTIONS]));
}

const FINALIZED_FINALIZER: &str = indoc! {r#"
    --- build.toml
    [tasks.a]
    command = ["rustc", "--version"]
    finalized-by = ["f1"]
    [tasks.f1]
    command = ["rustc", "--version"]
    depends-on = ["m"]
    [tasks.m]
    command = ["rustc", "--version"]
    finalized-by = ["f2"]
    [tasks.f2]
    command = ["rustc", "--version"]
    finalized-by = ["f1"]
"#};

#[test]
fn finalized_finalizer_does_not_stall() {
    assert_fixture_snapshot!(FINALIZED_FINALIZER, summaries(FINALIZED_FINALIZER, &["a"], &[OPTIONS]));
}

const SHARED_MEMBER: &str = indoc! {r#"
    --- build.toml
    [tasks.a]
    command = ["rustc", "--version"]
    finalized-by = ["f1"]
    [tasks.b]
    command = ["rustc", "--version"]
    finalized-by = ["f2"]
    [tasks.f1]
    command = ["rustc", "--version"]
    depends-on = ["d"]
    [tasks.f2]
    command = ["rustc", "--version"]
    depends-on = ["d"]
    [tasks.d]
    command = ["rustc", "--version"]
"#};

#[test]
fn shared_member_runs_for_the_requested_group() {
    let out = [&["a"][..], &["a", "b"][..]]
        .map(|requested| summaries(SHARED_MEMBER, requested, &[OPTIONS]))
        .join("\n");
    assert_fixture_snapshot!(SHARED_MEMBER, out);
}

const ORDINAL_FINALIZER: &str = indoc! {r#"
    --- build.toml
    [tasks.a]
    command = ["rustc", "--version"]
    depends-on = ["q"]
    [tasks.q]
    command = ["rustc", "--version"]
    [tasks.x]
    command = ["rustc", "--version"]
    depends-on = ["d"]
    finalized-by = ["f"]
    [tasks.d]
    command = ["rustc", "--version"]
    destroys = ["out"]
    [tasks.f]
    command = ["rustc", "--version"]
    depends-on = ["p"]
    [tasks.p]
    command = ["rustc", "--version"]
    depends-on = ["q"]
    outputs = ["out"]
"#};

#[test]
fn ordinal_waits_never_close_a_cycle() {
    assert_fixture_snapshot!(ORDINAL_FINALIZER, summaries(ORDINAL_FINALIZER, &["a", "x"], &[OPTIONS]));
}
