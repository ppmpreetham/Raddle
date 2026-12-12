use std::{
    borrow::Cow,
    error::Error,
    fmt::Write,
    fs, iter,
    num::NonZeroUsize,
    path::{MAIN_SEPARATOR, Path},
};

use raddle_exec::{LogLevel, Options, execute};
use raddle_model::{StartParameter, load};
use raddle_plan::plan;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};
use walkdir::WalkDir;
use zip::ZipArchive;

const NOTHING: &[&str] = &[];

const OPTIONS: Options = Options {
    workers: NonZeroUsize::MIN,
    keep_going: false,
    rerun: false,
    log_level: LogLevel::Quiet,
    build_cache: None,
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

const CACHEABLE: &str = indoc! {r#"
    --- src/main.rs
    fn main() {}
    --- build.toml
    [tasks.compile]
    command = ["rustc", "--crate-name", "demo", "--out-dir", "out", "src/main.rs"]
    inputs = ["src/**/*.rs"]
    outputs = ["out"]
    cacheable = true
"#};

#[test]
fn build_cache_restores_outputs_like_gradle() {
    let dir = unpack(CACHEABLE).expect("fixture unpacks");
    let cache = unpack("--- .keep\n").expect("cache dir exists");
    let cached = Options {
        build_cache: Some(cache.path()),
        ..OPTIONS
    };
    let source = dir.path().join("src/main.rs");
    let original = fs::read(&source).expect("source is readable");
    let run = |options| summary(dir.path(), &["compile"], options);
    let stored = run(cached);
    fs::remove_dir_all(dir.path().join("out")).expect("outputs are removable");
    let loaded = run(cached);
    let restored = dir.path().join("out").read_dir().map_or(0, Iterator::count);
    let unchanged = run(cached);
    fs::write(&source, "fn main() { let _ = 1; }\n").expect("source is writable");
    let changed = run(cached);
    fs::write(&source, original).expect("source is writable");
    let reverted = run(cached);
    let rerun = run(Options { rerun: true, ..cached });
    let out = [
        stored,
        loaded,
        format!("restored {restored}"),
        unchanged,
        changed,
        reverted,
        rerun,
    ];
    assert_fixture_snapshot!(CACHEABLE, out.join("\n"));
}

fn redact_keys(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            if word.len() == 64 && word.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                "<key>"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn corrupt_cache_entries_fail_without_touching_outputs() {
    let dir = unpack(CACHEABLE).expect("fixture unpacks");
    let cache = unpack("--- .keep\n").expect("cache dir exists");
    let cached = Options {
        build_cache: Some(cache.path()),
        ..OPTIONS
    };
    let stored = summary(dir.path(), &["compile"], cached);
    fs::read_dir(cache.path())
        .expect("cache dir is readable")
        .flatten()
        .filter(|entry| entry.file_name() != ".keep")
        .for_each(|entry| fs::write(entry.path(), "not an archive").expect("entry is writable"));
    let output = fs::read_dir(dir.path().join("out"))
        .expect("outputs exist")
        .flatten()
        .next()
        .expect("an output exists")
        .path();
    fs::write(&output, "changed").expect("output is writable");
    let failed = summary(dir.path(), &["compile"], cached);
    let kept = fs::read_to_string(&output).unwrap_or_default();
    assert_fixture_snapshot!(CACHEABLE, redact_keys(&format!("{stored}\n{failed}\noutput: {kept}")));
}

const OUTSIDE: &str = indoc! {r#"
    --- project/src/main.rs
    fn main() {}
    --- project/build.toml
    [tasks.compile]
    command = ["rustc", "--crate-name", "demo", "--out-dir", "../shared", "src/main.rs"]
    inputs = ["src/**/*.rs"]
    outputs = ["../shared"]
    cacheable = true
"#};

#[test]
fn outputs_outside_the_project_are_never_cached() {
    let dir = unpack(OUTSIDE).expect("fixture unpacks");
    let cache = unpack("--- .keep\n").expect("cache dir exists");
    let cached = Options {
        build_cache: Some(cache.path()),
        ..OPTIONS
    };
    let project = dir.path().join("project");
    let first = summary(&project, &["compile"], cached);
    fs::remove_dir_all(dir.path().join("shared")).expect("outputs are removable");
    let second = summary(&project, &["compile"], cached);
    assert_fixture_snapshot!(OUTSIDE, format!("{first}\n{second}"));
}

#[test]
fn per_task_rerun_skips_the_cache() {
    let dir = unpack(CACHEABLE).expect("fixture unpacks");
    let cache = unpack("--- .keep\n").expect("cache dir exists");
    let cached = Options {
        build_cache: Some(cache.path()),
        ..OPTIONS
    };
    let stored = summary(dir.path(), &["compile"], cached);
    fs::remove_dir_all(dir.path().join("out")).expect("outputs are removable");
    let rerun = summary(dir.path(), &["compile", "--rerun"], cached);
    assert_fixture_snapshot!(CACHEABLE, format!("{stored}\n{rerun}"));
}

const TWINS: &str = indoc! {r#"
    --- settings.toml
    include = ["a", "b"]
    --- a/src/main.rs
    fn main() {}
    --- a/build.toml
    [tasks.compile]
    command = ["rustc", "--crate-name", "demo", "--out-dir", "out", "src/main.rs"]
    inputs = ["src/**/*.rs"]
    outputs = ["out"]
    cacheable = true
    --- b/src/main.rs
    fn main() {}
    --- b/build.toml
    [tasks.compile]
    command = ["rustc", "--crate-name", "demo", "--out-dir", "out", "src/main.rs"]
    inputs = ["src/**/*.rs"]
    outputs = ["out"]
    cacheable = true
"#};

#[test]
fn parallel_tasks_with_the_same_key_share_one_entry() {
    let dir = unpack(TWINS).expect("fixture unpacks");
    let cache = unpack("--- .keep\n").expect("cache dir exists");
    let parallel = Options {
        workers: NonZeroUsize::new(2).unwrap_or(NonZeroUsize::MIN),
        build_cache: Some(cache.path()),
        ..OPTIONS
    };
    let stored = summary(dir.path(), &["compile"], parallel);
    ["a/out", "b/out"]
        .iter()
        .for_each(|out| fs::remove_dir_all(dir.path().join(out)).expect("outputs are removable"));
    let loaded = summary(dir.path(), &["compile"], parallel);
    assert_fixture_snapshot!(TWINS, format!("{stored}\n{loaded}"));
}

const TYPED: &str = indoc! {r#"
    --- src/a.txt
    a
    --- src/nested/b.txt
    b
    --- extra.txt
    x
    --- build.toml
    [tasks.copy]
    type = "Copy"
    from = ["src", "extra.txt"]
    into = "out/copy"
    [tasks.dist]
    type = "Zip"
    from = ["out/copy"]
    archive = "out/dist.zip"
    depends-on = ["copy"]
    [tasks.clean]
    type = "Delete"
    delete = ["out"]
    [tasks.empty]
    type = "Copy"
    from = ["missing"]
    into = "out/none"
"#};

#[test]
fn task_types_copy_zip_and_delete_like_gradle() {
    let dir = unpack(TYPED).expect("fixture unpacks");
    let run = |tasks: &[&str]| summary(dir.path(), tasks, OPTIONS);
    let archive = dir.path().join("out/dist.zip");
    let built = run(&["dist"]);
    let copied = WalkDir::new(dir.path().join("out/copy"))
        .sort_by_file_name()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            Some(
                entry
                    .path()
                    .strip_prefix(dir.path())
                    .ok()?
                    .to_string_lossy()
                    .replace(MAIN_SEPARATOR, "/"),
            )
        })
        .collect::<Vec<_>>();
    let bytes = fs::read(&archive).expect("archive exists");
    let entries = ZipArchive::new(fs::File::open(&archive).expect("archive opens"))
        .and_then(|zip| {
            zip.file_names()
                .map(|name| name.map(Cow::into_owned))
                .collect::<Result<Vec<_>, _>>()
        })
        .expect("archive reads");
    let unchanged = run(&["dist"]);
    let cleaned = run(&["clean"]);
    let nothing = run(&["clean"]);
    let rebuilt = run(&["dist"]);
    let reproducible = fs::read(&archive).is_ok_and(|again| again == bytes);
    let empty = run(&["empty"]);
    let out = [
        built,
        format!("copied {copied:?}"),
        format!("entries {entries:?}"),
        unchanged,
        cleaned,
        nothing,
        rebuilt,
        format!("reproducible {reproducible}"),
        format!("empty [{empty}]"),
    ];
    assert_fixture_snapshot!(TYPED, out.join("\n"));
}

const DUPLICATES: &str = indoc! {r#"
    --- a/pkg/one.txt
    1
    --- b/pkg/two.txt
    2
    --- c/pkg/one.txt
    3
    --- build.toml
    [tasks.merge]
    type = "Copy"
    from = ["a", "b"]
    into = "out/merged"
    [tasks.pack]
    type = "Zip"
    from = ["a", "b"]
    archive = "out/pack.zip"
    [tasks.clash]
    type = "Copy"
    from = ["a", "c"]
    into = "out/clash"
"#};

#[test]
fn shared_directories_merge_and_duplicate_files_fail_like_gradle() {
    let out = ["merge", "pack", "clash"]
        .map(|task| summaries(DUPLICATES, &[task], &[OPTIONS]))
        .join("\n");
    assert_fixture_snapshot!(DUPLICATES, out);
}

const INCOMPLETE: &str = indoc! {r#"
    --- build.toml
    [tasks.dist]
    type = "Zip"
    from = ["src"]
"#};

#[test]
fn missing_task_values_fail_only_when_the_task_runs() {
    let out = [&["tasks"][..], &["dist"]]
        .map(|tasks| summaries(INCOMPLETE, tasks, &[OPTIONS]))
        .join("\n---\n");
    assert_fixture_snapshot!(INCOMPLETE, out);
}

const BASE: &str = indoc! {r#"
    --- src/app.txt
    app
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
fn base_plugin_lifecycle_and_clean_rule_like_gradle() {
    let dir = unpack(BASE).expect("fixture unpacks");
    let run = |tasks: &[&str]| summary(dir.path(), tasks, OPTIONS);
    let libs = dir.path().join("build/libs");
    let built = run(&["build"]);
    let cleaned_jar = run(&["cleanJar"]);
    let jar_gone = !libs.exists();
    let rebuilt = run(&["build"]);
    let cleaned = run(&["clean"]);
    let build_gone = !dir.path().join("build").exists();
    let again = run(&["clean"]);
    let out = [
        built,
        cleaned_jar,
        format!("jar outputs removed {jar_gone}"),
        rebuilt,
        cleaned,
        format!("build dir removed {build_gone}"),
        again,
    ];
    assert_fixture_snapshot!(BASE, out.join("\n"));
}

const GLOB_CLEAN: &str = indoc! {r#"
    --- out/a.o
    a
    --- out/keep.txt
    keep
    --- build.toml
    plugins = ["base"]
    [tasks.objects]
    outputs = ["out/*.o"]
"#};

#[test]
fn clean_rule_deletes_glob_outputs_like_gradle() {
    let dir = unpack(GLOB_CLEAN).expect("fixture unpacks");
    let cleaned = summary(dir.path(), &["cleanObjects"], OPTIONS);
    let out = [
        cleaned,
        format!("object removed {}", !dir.path().join("out/a.o").exists()),
        format!("other kept {}", dir.path().join("out/keep.txt").exists()),
    ];
    assert_fixture_snapshot!(GLOB_CLEAN, out.join("\n"));
}

const WIRED: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["core"]
    --- core/src/lib.txt
    lib
    --- core/build.toml
    [tasks.jar]
    type = "Copy"
    from = ["src"]
    into = "build/libs"
    --- build.toml
    [tasks.dist]
    type = "Copy"
    from = [{ outputs = ":core:jar" }]
    into = "build/dist"
"#};

#[test]
fn task_outputs_feed_inputs_across_projects_like_gradle() {
    let dir = unpack(WIRED).expect("fixture unpacks");
    let run = || summary(dir.path(), &["dist"], OPTIONS);
    let copied = |dir: &Path| fs::read_to_string(dir.join("build/dist/lib.txt")).unwrap_or_default();
    let first = run();
    let delivered = copied(dir.path());
    let second = run();
    fs::write(dir.path().join("core/src/lib.txt"), "changed\n").expect("source is writable");
    let third = run();
    let out = [first, delivered, second, third, copied(dir.path())];
    assert_fixture_snapshot!(WIRED, out.join("\n"));
}

const WIRED_GLOB: &str = indoc! {r#"
    --- gen/a.txt
    a
    --- gen/skip.log
    skip
    --- build.toml
    [tasks.gen]
    outputs = ["gen/*.txt"]
    [tasks.dist]
    type = "Copy"
    from = [{ outputs = "gen" }]
    into = "dist"
"#};

#[test]
fn wired_glob_outputs_are_copied_like_gradle() {
    let dir = unpack(WIRED_GLOB).expect("fixture unpacks");
    let ran = summary(dir.path(), &["dist"], OPTIONS);
    let out = [
        ran,
        format!("copied {}", dir.path().join("dist/a.txt").exists()),
        format!("skipped {}", !dir.path().join("dist/skip.log").exists()),
    ];
    assert_fixture_snapshot!(WIRED_GLOB, out.join("\n"));
}

const CLASSPATH: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["core"]
    --- repo/org/example/parent/1/parent-1.pom
    <project>
      <groupId>org.example</groupId>
      <artifactId>parent</artifactId>
      <version>1</version>
      <properties><c.version>1.0</c.version></properties>
      <dependencyManagement><dependencies>
        <dependency><groupId>org.example</groupId><artifactId>c</artifactId><version>${c.version}</version></dependency>
      </dependencies></dependencyManagement>
    </project>
    --- repo/org/example/a/1.0/a-1.0.pom
    <project>
      <parent><groupId>org.example</groupId><artifactId>parent</artifactId><version>1</version></parent>
      <artifactId>a</artifactId>
      <dependencies>
        <dependency><groupId>${project.groupId}</groupId><artifactId>b</artifactId><version>1.0</version></dependency>
        <dependency><groupId>org.example</groupId><artifactId>c</artifactId></dependency>
        <dependency><groupId>org.example</groupId><artifactId>junit</artifactId><version>4</version><scope>test</scope></dependency>
        <dependency><groupId>org.example</groupId><artifactId>extra</artifactId><version>1</version><optional>true</optional></dependency>
      </dependencies>
    </project>
    --- repo/org/example/a/1.0/a-1.0.jar
    a
    --- repo/org/example/b/1.0/b-1.0.pom
    <project><groupId>org.example</groupId><artifactId>b</artifactId><version>1.0</version></project>
    --- repo/org/example/b/2.0/b-2.0.pom
    <project>
      <groupId>org.example</groupId><artifactId>b</artifactId><version>2.0</version>
      <dependencies><dependency><groupId>org.example</groupId><artifactId>c</artifactId><version>1.0</version></dependency></dependencies>
    </project>
    --- repo/org/example/b/1.0/b-1.0.jar
    b1
    --- repo/org/example/b/2.0/b-2.0.jar
    b2
    --- repo/org/example/c/1.0/c-1.0.pom
    <project><groupId>org.example</groupId><artifactId>c</artifactId><version>1.0</version></project>
    --- repo/org/example/c/1.0/c-1.0.jar
    c1
    --- repo/org/example/c/1.1/c-1.1.pom
    <project><groupId>org.example</groupId><artifactId>c</artifactId><version>1.1</version></project>
    --- repo/org/example/c/1.1/c-1.1.jar
    c11
    --- repo/org/example/c/2.0/c-2.0.pom
    <project><groupId>org.example</groupId><artifactId>c</artifactId><version>2.0</version></project>
    --- core/src/core.txt
    core
    --- core/build.toml
    [configurations.default]
    artifacts = ["jar"]
    [tasks.jar]
    type = "Copy"
    from = ["src"]
    into = "build/libs"
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtimeClasspath]
    [configurations.broken]
    [dependencies]
    runtimeClasspath = ["org.example:a:1.0", "org.example:b:2.0", { project = ":core" }]
    broken = ["org.example:missing:1.0"]
    [tasks.dist]
    type = "Copy"
    from = [{ configuration = "runtimeClasspath" }]
    into = "build/dist"
    [tasks.fails]
    type = "Copy"
    from = [{ configuration = "broken" }]
    into = "build/broken"
"#};

#[test]
fn configurations_feed_inputs_and_build_project_artifacts_like_gradle() {
    let dir = unpack(CLASSPATH).expect("fixture unpacks");
    let dist = summary(dir.path(), &["dist"], OPTIONS);
    let mut copied = fs::read_dir(dir.path().join("build/dist")).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        },
    );
    copied.sort();
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    let fails = summary(dir.path(), &["fails"], OPTIONS)
        .replace(&*root.to_string_lossy(), "<dir>")
        .replace('\\', "/");
    let out = [dist, copied.join(" "), fails];
    assert_fixture_snapshot!(CLASSPATH, out.join("\n"));
}

const REPORTS: &str = indoc! {r"
    --- build.toml
    [configurations.runtime]
"};

#[test]
fn report_tasks_fail_on_invalid_input_like_gradle() {
    let dir = unpack(REPORTS).expect("fixture unpacks");
    let (build, current) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configuring = plan(&build, current, &["dependencies", "--configuration", "nope"], NOTHING).map_or_else(
        |error| {
            iter::successors(Some(&error as &dyn Error), |&cause| cause.source())
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n> ")
        },
        |_| String::new(),
    );
    let out = [
        configuring,
        summaries(REPORTS, &["dependencyInsight", "--dependency", "g"], &[OPTIONS]),
    ];
    assert_fixture_snapshot!(REPORTS, out.join("\n"));
}

const BASE_ARCHIVES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["plain", "named"]
    --- plain/build.toml
    plugins = ["base"]
    [tasks.dist]
    type = "Zip"
    from = ["src"]
    [tasks.bundle]
    type = "Jar"
    from = ["src"]
    --- plain/src/a.txt
    a
    --- named/build.toml
    plugins = ["base"]
    version = "1.0"
    [base]
    archives-name = "custom"
    dists-directory = "out/dists"
    [tasks.dist]
    type = "Zip"
    from = ["src"]
    --- named/src/a.txt
    a
"#};

#[test]
fn base_plugin_archive_conventions_like_gradle() {
    let dir = unpack(BASE_ARCHIVES).expect("fixture unpacks");
    let built = summary(dir.path(), &["dist", "bundle"], OPTIONS);
    let archives = WalkDir::new(dir.path())
        .sort_by_file_name()
        .into_iter()
        .flatten()
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "zip" || extension == "jar")
        })
        .filter_map(|entry| {
            Some(
                entry
                    .path()
                    .strip_prefix(dir.path())
                    .ok()?
                    .to_string_lossy()
                    .replace(MAIN_SEPARATOR, "/"),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let missing = indoc! {r#"
        --- settings.toml
        name = "demo"
        --- build.toml
        [base]
        archives-name = "x"
    "#};
    let missing = unpack(missing).expect("fixture unpacks");
    let error =
        load(missing.path(), StartParameter::default()).map_or_else(|error| error.to_string(), |_| String::new());
    assert_fixture_snapshot!(BASE_ARCHIVES, format!("{built}\n{archives}\n{error}\n"));
}

const ONLY_IF: &str = indoc! {r#"
    --- src/app.txt
    app
    --- gradle.properties
    release=true
    env=dev
    --- build.toml
    [tasks.released]
    type = "Copy"
    from = ["src"]
    into = "out/released"
    only-if = [{ property = "release" }, { exists = "src/app.txt" }]
    [tasks.production]
    type = "Copy"
    from = ["src"]
    into = "out/production"
    only-if = [{ property = "env", equals = "prod", because = "Deploying to production" }]
    [tasks.marked]
    type = "Copy"
    from = ["src"]
    into = "out/marked"
    only-if = [{ exists = "missing.txt" }]
    [tasks.disabled]
    type = "Copy"
    from = ["src"]
    into = "out/disabled"
    enabled = false
    [tasks.skipped]
    depends-on = ["production", "marked", "disabled"]
    [tasks.all]
    depends-on = ["released", "skipped"]
    [tasks.broken]
    type = "Copy"
    from = ["src"]
    into = "out/broken"
    only-if = [{ exists = "a\u0000b" }]
"#};

#[test]
fn only_if_skips_tasks_and_fails_on_unreadable_files() {
    let dir = unpack(ONLY_IF).expect("fixture unpacks");
    let all = summary(dir.path(), &["all"], OPTIONS);
    let copied = fs::read_dir(dir.path().join("out"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(", ");
    let broken = summary(dir.path(), &["broken"], OPTIONS)
        .lines()
        .take(2)
        .collect::<Vec<_>>()
        .join("\n");
    assert_fixture_snapshot!(ONLY_IF, format!("{all}\ncopied: {copied}\n{broken}"));
}
