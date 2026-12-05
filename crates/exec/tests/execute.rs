use std::{error::Error, fmt::Write, fs, iter, num::NonZeroUsize, path::Path};

use raddle_exec::{Options, execute};
use raddle_model::{StartParameter, load};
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
        .map(|&options| summary(dir.path(), requested, options))
        .collect::<Vec<_>>()
        .join("\n")
}

fn summary(dir: &Path, requested: &[&str], options: Options) -> String {
    let (build, current) = load(dir, StartParameter::default()).expect("build loads");
    let plan = plan(&build, current, requested, NOTHING).expect("plan builds");
    let summary = execute(&build, &plan, options).expect("history is writable");
    let statistics = summary.to_string();
    summary.into_failures().iter().fold(statistics, |mut out, failure| {
        let mut causes = iter::successors(failure.source(), |&cause| cause.source());
        let written = write!(out, "\n{failure}").and_then(|()| causes.try_for_each(|cause| write!(out, "\n> {cause}")));
        written.map_or_else(|_| String::new(), |()| out)
    })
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
fn rewritten_inputs_are_rehashed_only_when_changed() {
    let dir = unpack(COMPILE).expect("fixture unpacks");
    let source = dir.path().join("src/main.rs");
    let first = summary(dir.path(), &["build"], OPTIONS);
    let original = fs::read(&source).expect("source is readable");
    fs::write(&source, original).expect("source is writable");
    let rewritten = summary(dir.path(), &["build"], OPTIONS);
    fs::write(&source, "fn main() { let _ = 1; }\n").expect("source is writable");
    let changed = summary(dir.path(), &["build"], OPTIONS);
    assert_fixture_snapshot!(COMPILE, [first, rewritten, changed].join("\n"));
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

const ORDERED_FINALIZER_MEMBER: &str = indoc! {r#"
    --- build.toml
    [tasks.a]
    must-run-after = ["d"]
    finalized-by = ["f"]
    [tasks.f]
    finalized-by = ["g"]
    [tasks.g]
    depends-on = ["d"]
    [tasks.d]
"#};

#[test]
fn finalizer_members_reachable_by_ordering_start_at_any_time() {
    assert_fixture_snapshot!(
        ORDERED_FINALIZER_MEMBER,
        summaries(ORDERED_FINALIZER_MEMBER, &["a"], &[OPTIONS])
    );
}

const TIMEOUT: &str = indoc! {r#"
    --- build.toml
    [tasks.slow]
    command = ["rustc", "--version"]
    timeout = "1ns"
"#};

#[test]
fn timeouts_fail_the_task_like_gradle() {
    assert_fixture_snapshot!(TIMEOUT, summaries(TIMEOUT, &["slow"], &[OPTIONS]));
}

const SOURCES: &str = indoc! {r#"
    --- src/main.rs
    fn main() {}
    --- build.toml
    [tasks.compile]
    command = ["rustc", "--crate-name", "demo", "--out-dir", "out", "src/main.rs"]
    sources = ["src/**/*.rs"]
    outputs = ["out"]
"#};

#[test]
fn empty_sources_clean_previous_outputs_then_skip() {
    let dir = unpack(SOURCES).expect("fixture unpacks");
    let compiled = summary(dir.path(), &["compile"], OPTIONS);
    fs::write(dir.path().join("out/notes.txt"), "kept").expect("out is writable");
    fs::remove_file(dir.path().join("src/main.rs")).expect("source is removable");
    let cleaned = summary(dir.path(), &["compile"], OPTIONS);
    let skipped = summary(dir.path(), &["compile"], OPTIONS);
    let outputs = fs::read_dir(dir.path().join("out")).map_or(0, Iterator::count);
    assert_fixture_snapshot!(
        SOURCES,
        format!("{compiled}\n{cleaned}\noutputs left: {outputs}\n{skipped}")
    );
}

const ORDERED_UNREACHABLE_FINALIZER: &str = indoc! {r#"
    --- build.toml
    [tasks.t0]
    finalized-by = ["t5"]
    [tasks.t5]
    must-run-after = ["t2"]
    finalized-by = ["t3"]
    [tasks.t3]
    depends-on = ["t2"]
    [tasks.t2]
"#};

#[test]
fn ordering_against_an_unreachable_finalizer_cannot_progress_like_gradle() {
    assert_fixture_snapshot!(
        ORDERED_UNREACHABLE_FINALIZER,
        summaries(ORDERED_UNREACHABLE_FINALIZER, &["t0"], &[OPTIONS])
    );
}
