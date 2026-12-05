use std::path::MAIN_SEPARATOR;

use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const LIBRARIES: &str = indoc! {r"
    --- settings.toml
    name = 'demo'
    include = ['a', 'zz']
    --- gradle.properties
    version=2.0
    extra=value
    --- a/build.toml
    --- zz/build.toml
"};

#[test]
fn property_report_renders_values_like_gradle() {
    let dir = unpack(LIBRARIES).expect("fixture unpacks");
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let out = [None, Some("version"), Some("missing")]
        .map(|property| raddle_help::render(&build, Projects::ROOT, &Invocation::Properties { property }))
        .concat();
    assert_fixture_snapshot!(
        LIBRARIES,
        out.replace(&*root.to_string_lossy(), "<dir>")
            .replace(MAIN_SEPARATOR, "/")
    );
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
    group = "build"
"#};

#[test]
fn tasks_report_lists_base_tasks_and_rules_like_gradle() {
    let dir = unpack(BASE).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(
        BASE,
        raddle_help::render(&build, Projects::ROOT, &Invocation::Tasks { all: false })
    );
}

#[test]
fn base_plugin_sets_integration_status_like_gradle() {
    let dir = unpack(BASE).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(
        BASE,
        raddle_help::render(
            &build,
            Projects::ROOT,
            &Invocation::Properties {
                property: Some("status")
            }
        )
    );
}
