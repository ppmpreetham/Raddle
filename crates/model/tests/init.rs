use std::{fmt::Write, path::MAIN_SEPARATOR};

use raddle_model::{Build, Scope, StartParameter, load, project_property};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const SCRIPTS: &str = indoc! {r#"
    --- settings.toml
    name = 'demo'
    include = ['lib']
    --- build.toml
    plugins = ["base"]
    repositories = [{ maven = "https://root.example/" }]
    --- gradle.properties
    version=root
    fromBuild=root
    --- lib/notes.txt
    lib
    --- scripts/first.toml
    [allprojects]
    repositories = ["maven-central", { maven = "https://first.example/" }]
    [allprojects.properties]
    version = "first"
    fromFirst = "first"
    --- scripts/unknown.toml
    [allprojects]
    plugins = ["org.example.unknown"]
    --- scripts/invalid.toml
    [settings]
    --- home/init.toml
    [allprojects]
    repositories = [{ maven = "https://home.example/" }]
    [allprojects.properties]
    version = "home"
    --- home/init.d/b.toml
    [allprojects.properties]
    version = "b"
    --- home/init.d/.toml
    [allprojects.properties]
    fromDot = "dot"
    --- home/init.d/a.toml
    [allprojects]
    plugins = ["base"]
    --- home/init.d/ignored.txt
    [allprojects]
    plugins = ["org.example.ignored"]
"#};

fn render(scripts: &[&str]) -> String {
    render_from("", scripts)
}

fn render_from(start_dir: &str, scripts: &[&str]) -> String {
    let dir = unpack(SCRIPTS).expect("fixture unpacks");
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    let home = dir.path().join("home");
    let start = StartParameter::new(Some(&home), [], Vec::new(), Vec::new())
        .init_scripts(scripts.iter().map(Into::into).collect());
    let out = match load(&dir.path().join(start_dir), start) {
        Ok((build, _)) => describe(&build),
        Err(error) => format!("error: {error}\n"),
    };
    format!("-I {scripts:?}\n{}", out.replace(&*root.to_string_lossy(), "<dir>")).replace(MAIN_SEPARATOR, "/")
}

fn describe(build: &Build) -> String {
    let projects = build.projects();
    let configurations = build.configurations();
    let mut out = projects.ids().fold(String::new(), |mut out, project| {
        let described = writeln!(
            out,
            "{}: repositories {:?} {:?}, version {}, fromFirst {}, fromBuild {}, fromDot {}, gradle version {:?}",
            projects.path(project),
            configurations.repository_names(project),
            configurations.repositories(project),
            project_property(build, project, "version"),
            project_property(build, project, "fromFirst"),
            project_property(build, project, "fromBuild"),
            project_property(build, project, "fromDot"),
            build.properties().get(Scope::Gradle(project), "version"),
        );
        described.map_or_else(|_| String::new(), |()| out)
    });
    build
        .tasks()
        .ids()
        .try_for_each(|task| writeln!(out, "{}", build.tasks().path(task)))
        .map_or_else(|_| String::new(), |()| out)
}

#[test]
fn init_scripts_configure_every_project_in_gradle_order() {
    let out = [render(&[]), render(&["scripts/../scripts/first.toml"])].concat();
    assert_fixture_snapshot!(SCRIPTS, out);
}

#[test]
fn init_script_failures_are_reported_like_gradle() {
    let out = [
        render(&["scripts/unknown.toml", "missing/../nope.toml"]),
        render(&["scripts"]),
        render(&["scripts/unknown.toml"]),
        render_from("scripts", &["unknown.toml"]),
        render(&["scripts/invalid.toml"]),
    ]
    .concat();
    assert_fixture_snapshot!(SCRIPTS, out);
}
