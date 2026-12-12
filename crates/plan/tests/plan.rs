use std::{error::Error, iter};

use itertools::Itertools;
use raddle_model::{StartParameter, load};
use raddle_plan::{Wait, plan};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

fn render(fixture: &str, start: &str, requested: &[&str], excluded: &[&str]) -> String {
    let dir = unpack(fixture).expect("fixture unpacks");
    let (build, current) = load(&dir.path().join(start), StartParameter::default()).expect("build loads");
    let header = format!("requested: {requested:?} excluded: {excluded:?}\n");
    match plan(&build, current, requested, excluded) {
        Err(error) => {
            let causes = iter::successors(error.source(), |&cause| cause.source()).map(|cause| format!(" > {cause}"));
            format!("{header}error: {error}{}", causes.collect::<String>())
        }
        Ok(plan) => plan.nodes().fold(header, |out, node| {
            let waits = plan.waits(node).iter().map(|wait| match *wait {
                Wait::Dependency(other) => format!("dep {}", usize::from(other)),
                Wait::Finalizes(other) => format!("finalizes {}", usize::from(other)),
                Wait::Order(other) => format!("after {}", usize::from(other)),
                Wait::Group { node: other, .. } => format!("group {}", usize::from(other)),
                Wait::Active(other) => format!("active {}", usize::from(other)),
            });
            let invocation = plan
                .invocation(node)
                .map_or_else(String::new, |invocation| format!(" {invocation:?}"));
            let rerun = if plan.reruns(node) { " rerun" } else { "" };
            let label = plan
                .task(node)
                .map_or_else(|| "<barrier>".to_owned(), |task| build.tasks().path(task).to_string());
            format!(
                "{out}{}: {label} [{}]{invocation}{rerun}\n",
                usize::from(node),
                waits.format(", ")
            )
        }),
    }
}

const JAVA_LIKE: &str = indoc! {r#"
    --- settings.toml
    name = "app"
    include = ["core", "web"]
    --- build.toml
    default-tasks = ["build"]
    [tasks.build]
    --- core/build.toml
    [tasks.compileJava]
    [tasks.processResources]
    [tasks.classes]
    depends-on = ["compileJava", "processResources"]
    [tasks.jar]
    depends-on = ["classes"]
    [tasks.test]
    depends-on = ["classes"]
    [tasks.check]
    depends-on = ["test"]
    [tasks.build]
    depends-on = ["jar", "check"]
    [tasks.clean]
    --- web/build.toml
    [tasks.compileJava]
    depends-on = [":core:jar"]
    [tasks.build]
    depends-on = ["compileJava"]
    [tasks.clean]
"#};

#[test]
fn name_selects_tasks_in_project_and_subprojects() {
    assert_fixture_snapshot!(JAVA_LIKE, render(JAVA_LIKE, "", &["build"], &[]));
}

#[test]
fn excluded_tasks_and_their_only_dependencies_are_skipped() {
    assert_fixture_snapshot!(JAVA_LIKE, render(JAVA_LIKE, "", &["build"], &["test"]));
}

#[test]
fn abbreviated_paths_select_projects_and_tasks() {
    assert_fixture_snapshot!(JAVA_LIKE, render(JAVA_LIKE, "", &[":c:cJ", "w:b"], &[]));
}

#[test]
fn groups_keep_command_line_order() {
    assert_fixture_snapshot!(JAVA_LIKE, render(JAVA_LIKE, "", &["clean", "build"], &[]));
}

#[test]
fn default_tasks_run_when_none_are_requested() {
    assert_fixture_snapshot!(JAVA_LIKE, render(JAVA_LIKE, "", &[], &[]));
}

#[test]
fn selection_errors_match_gradle() {
    let cases = [
        vec!["c"],
        vec!["nothing"],
        vec![":x:build"],
        vec!["core:bild"],
        vec!["a::b"],
        vec![":"],
        vec![" "],
        vec!["dependencyInsight", "--dependency", " "],
        vec!["dependencyInsight", "--configuration"],
    ];
    let out = cases
        .iter()
        .map(|requested| render(JAVA_LIKE, "", requested, &[]))
        .join("\n");
    assert_fixture_snapshot!(JAVA_LIKE, out);
}

#[test]
fn finalizers_run_after_the_tasks_they_finalize() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.a]
        finalized-by = ["cleanup"]
        [tasks.b]
        depends-on = ["a"]
        [tasks.cleanup]
        depends-on = ["prepare"]
        [tasks.prepare]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "", &["b"], &[]));
}

#[test]
fn ordering_rules_only_apply_between_scheduled_tasks() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.a]
        must-run-after = ["b"]
        [tasks.b]
        [tasks.c]
        should-run-after = ["a"]
    "#};
    let out = [
        render(fixture, "", &["a"], &[]),
        render(fixture, "", &["a", "b", "c"], &[]),
    ]
    .join("\n");
    assert_fixture_snapshot!(fixture, out);
}

#[test]
fn should_run_after_is_dropped_when_it_makes_a_cycle() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.a]
        depends-on = ["b"]
        [tasks.b]
        should-run-after = ["a"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "", &["a"], &[]));
}

#[test]
fn cycles_are_reported_like_gradle() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.a]
        depends-on = ["b"]
        [tasks.b]
        depends-on = ["c"]
        [tasks.c]
        depends-on = ["a", "b"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "", &["a"], &[]));
}

#[test]
fn cycle_report_follows_gradle_walk_order() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.a]
        depends-on = ["b", "p", "x"]
        [tasks.b]
        depends-on = ["a"]
        [tasks.p]
        depends-on = ["q"]
        [tasks.q]
        depends-on = ["p"]
        [tasks.x]
        depends-on = ["y"]
        [tasks.y]
        depends-on = ["x"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "", &["a"], &[]));
}

#[test]
fn help_runs_when_nothing_is_requested() {
    let fixture = indoc! {r#"
        --- settings.toml
        name = "demo"
        include = ["lib"]
        --- lib/build.toml
        [tasks.compile]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "", &[], &[]));
}

#[test]
fn builtin_tasks_imply_subprojects_and_take_options() {
    let cases: [&[&str]; 4] = [
        &["tasks", "--all"],
        &["help", "--task", "comp"],
        &["lib:tasks", "help", "--task=:lib:compile"],
        &["projects"],
    ];
    let out = cases
        .iter()
        .map(|requested| render(JAVA_LIKE_LIB, "", requested, &[]))
        .join(
            "
",
        );
    assert_fixture_snapshot!(JAVA_LIKE_LIB, out);
}

#[test]
fn task_option_errors_match_gradle() {
    let cases: [&[&str]; 9] = [
        &["tasks", "--bogus"],
        &["help", "--task"],
        &["tasks", "--all=yes"],
        &["help", "--task", "a", "--task", "b"],
        &["--all"],
        &["lib:compile", "--all"],
        &["help", "--task="],
        &["tasks", "--all", "--all", "--rerun"],
        &["lib:compile", "--rerun", "tasks", "--rerun"],
    ];
    let out = cases
        .iter()
        .map(|requested| render(JAVA_LIKE_LIB, "", requested, &[]))
        .join(
            "
",
        );
    assert_fixture_snapshot!(JAVA_LIKE_LIB, out);
}

#[test]
fn finalizer_dependencies_wait_for_the_finalized_task() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.build]
        depends-on = ["compile"]
        finalized-by = ["report"]
        [tasks.compile]
        [tasks.report]
        depends-on = ["collect"]
        [tasks.collect]
        depends-on = ["compile", "scan"]
        [tasks.scan]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "", &["build"], &[]));
}

const JAVA_LIKE_LIB: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- lib/build.toml
    [tasks.compile]
    description = "Compiles the library."
    group = "build"
"#};

const CLEAN_BUILD: &str = indoc! {r#"
    --- build.toml
    [tasks.clean]
    destroys = ["out"]
    [tasks.compile]
    outputs = ["out/classes"]
    [tasks.jar]
    outputs = ["out/app.jar"]
    depends-on = ["compile"]
    [tasks.build]
    depends-on = ["jar"]
"#};

#[test]
fn ordinal_groups_order_destroyers_and_producers() {
    let cases: [&[&str]; 4] = [
        &["clean", "build"],
        &["build", "clean"],
        &["clean", "compile", "clean"],
        &["build"],
    ];
    let out = cases
        .iter()
        .map(|requested| render(CLEAN_BUILD, "", requested, &[]))
        .join("\n");
    assert_fixture_snapshot!(CLEAN_BUILD, out);
}

const ORDINAL_CYCLE: &str = indoc! {r#"
    --- build.toml
    [tasks.a]
    depends-on = ["q", "r"]
    [tasks.q]
    [tasks.r]
    outputs = ["out/r"]
    [tasks.x]
    depends-on = ["d"]
    finalized-by = ["f"]
    [tasks.d]
    destroys = ["out"]
    [tasks.f]
    depends-on = ["p"]
    [tasks.p]
    depends-on = ["q"]
    outputs = ["out/p"]
    [tasks.clean2]
    destroys = ["out"]
"#};

#[test]
fn ordinal_cycles_fall_back_to_member_waits() {
    assert_fixture_snapshot!(ORDINAL_CYCLE, render(ORDINAL_CYCLE, "", &["a", "x", "clean2"], &[]));
}

#[test]
fn hard_cycles_left_by_should_run_after_restores_are_reported() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.t0]
        should-run-after = ["t1"]
        [tasks.t1]
        must-run-after = ["t0"]
        should-run-after = ["t3"]
        finalized-by = ["t2"]
        [tasks.t2]
        [tasks.t3]
        depends-on = ["t2"]
        finalized-by = ["t2"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "", &["t0", "t3", "t1"], &[]));
}

const BASE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- build.toml
    plugins = ["base"]
    [tasks.jar]
    type = "Copy"
    from = ["src"]
    into = "build/libs"
    [tasks.assemble]
    depends-on = ["jar"]
"#};

#[test]
fn base_plugin_tasks_and_clean_rules_select_like_gradle() {
    let out = [&["build"][..], &["cleanJar"], &["cleanJ"], &["clean", "assemble"]]
        .map(|requested| render(BASE, "", requested, &[]))
        .join("\n");
    assert_fixture_snapshot!(BASE, out);
}

const RULES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["a", "b"]
    --- a/build.toml
    plugins = ["base"]
    [tasks.jar]
    type = "Copy"
    from = ["src"]
    into = "build/libs"
    --- b/build.toml
    [tasks.cleanJar]
"#};

#[test]
fn clean_rules_order_by_project_and_destroy_before_producers() {
    let out = [&["cleanJar"][..], &["jar", "cleanJar"]]
        .map(|requested| render(RULES, "", requested, &[]))
        .join("\n");
    assert_fixture_snapshot!(RULES, out);
}

const WIRED: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["core"]
    --- core/build.toml
    [tasks.gen]
    outputs = ["build/gen"]
    --- build.toml
    [tasks.pack]
    type = "Copy"
    from = [{ outputs = ":core:gen" }]
    into = "build/pack"
"#};

#[test]
fn wired_outputs_schedule_their_producer_first_like_gradle() {
    assert_fixture_snapshot!(WIRED, render(WIRED, "", &["pack"], &[]));
}
