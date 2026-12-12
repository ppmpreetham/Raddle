#[cfg(unix)]
use std::os::unix::ffi::OsStringExt;
#[cfg(windows)]
use std::os::windows::ffi::OsStringExt;
use std::{ffi::OsString, fmt::Write};

use raddle_model::{Scope, StartParameter, load};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const LAYERED: &str = indoc! {r"
    --- settings.toml
    name = 'demo'
    include = ['lib']
    --- gradle.properties
    fromRoot=root
    fromProject=root
    fromHome=root
    =empty
    org.gradle.parallel=root
    --- lib/gradle.properties
    fromProject=lib
    fromHome=lib
    --- home/gradle.properties
    fromHome=home
    fromEnvironment=home
    org.gradle.workers.max=home
"};

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

fn render(fixture: &str) -> String {
    let dir = unpack(fixture).expect("fixture unpacks");
    let environment = [
        ("ORG_GRADLE_PROJECT_fromEnvironment", "environment"),
        ("ORG_GRADLE_PROJECT_fromSystem", "environment"),
        ("ORG_GRADLE_PROJECT_", "empty"),
        ("UNRELATED", "unrelated"),
    ]
    .map(|(name, value)| (OsString::from(name), OsString::from(value)));
    let system = pairs(&[
        ("org.gradle.project.fromSystem", "system"),
        ("org.gradle.project.fromCommandLine", "system"),
        ("org.gradle.project.", "empty"),
        ("org.gradle.parallel", "system"),
    ]);
    let project = pairs(&[
        ("fromCommandLine", "command line"),
        ("", "empty"),
        ("org.gradle.workers.max", "-P"),
    ]);
    let home = dir.path().join("home");
    let start = StartParameter::new(Some(&home), environment, system, project);
    let (build, _) = load(dir.path(), start).expect("build loads");
    let properties = build.properties();
    let mut out = build.projects().ids().fold(String::new(), |mut out, project| {
        let listed = properties
            .entries(project)
            .try_for_each(|(name, value)| writeln!(out, "{name}={value}"));
        listed
            .and_then(|()| writeln!(out))
            .map_or_else(|_| String::new(), |()| out)
    });
    ["org.gradle.parallel", "org.gradle.workers.max", "fromCommandLine"]
        .iter()
        .try_for_each(|name| writeln!(out, "build option {name}: {:?}", properties.get(Scope::Build, name)))
        .map_or_else(|_| String::new(), |()| out)
}

#[test]
fn properties_follow_gradle_precedence() {
    assert_fixture_snapshot!(LAYERED, render(LAYERED));
}

#[test]
fn environment_that_is_not_unicode_never_panics() {
    #[cfg(unix)]
    let invalid = OsString::from_vec(vec![0xFF]);
    #[cfg(windows)]
    let invalid = OsString::from_wide(&[0xD800]);
    let dir = unpack("--- build.toml\n").expect("fixture unpacks");
    let environment = [
        (OsString::from("ORG_GRADLE_PROJECT_kept"), OsString::from("yes")),
        (OsString::from("ORG_GRADLE_PROJECT_lossy"), invalid.clone()),
        (invalid, OsString::from("dropped")),
    ];
    let home = dir.path().join("home");
    let start = StartParameter::new(Some(&home), environment, Vec::new(), Vec::new());
    let (build, current) = load(dir.path(), start).expect("build loads");
    assert_eq!(
        build.properties().entries(current).collect::<Vec<_>>(),
        [("kept", "yes"), ("lossy", "\u{FFFD}")]
    );
}
