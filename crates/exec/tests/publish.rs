use std::{error::Error, fmt::Write, fs, iter, num::NonZeroUsize, path::Path};

use raddle_exec::{LogLevel, Options, execute};
use raddle_model::{StartParameter, load};
use raddle_plan::plan;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};
use walkdir::WalkDir;

const NOTHING: &[&str] = &[];

const OPTIONS: Options = Options {
    workers: NonZeroUsize::MIN,
    keep_going: false,
    rerun: false,
    log_level: LogLevel::Quiet,
    build_cache: None,
};

fn summary(dir: &Path, requested: &[&str]) -> String {
    let (build, current) = load(dir, StartParameter::default()).expect("build loads");
    let plan = plan(&build, current, requested, NOTHING).expect("plan builds");
    let summary = execute(&build, &plan, OPTIONS).expect("history is writable");
    let statistics = summary.to_string();
    summary.into_failures().iter().fold(statistics, |mut out, failure| {
        let mut causes = iter::successors(failure.source(), |&cause| cause.source());
        let written = write!(out, "\n{failure}").and_then(|()| causes.try_for_each(|cause| write!(out, "\n> {cause}")));
        written.map_or_else(|_| String::new(), |()| out)
    })
}

fn listing(root: &Path) -> String {
    WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| {
            let relative = entry.path().strip_prefix(root).unwrap_or_else(|_| entry.path());
            masked(&relative.to_string_lossy().replace('\\', "/"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn read(path: &Path) -> String {
    masked(&fs::read_to_string(path).expect("published file is readable"))
}

fn masked(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(|character: char| character.is_ascii_digit()) {
        let end = rest[start..]
            .find(|character: char| !character.is_ascii_digit() && character != '.')
            .map_or(rest.len(), |end| start + end);
        let digits = &rest[start..end];
        let stamp = (digits.len() == 14 && !digits.contains('.'))
            || (digits.len() == 15 && digits.find('.') == Some(8) && digits.matches('.').count() == 1);
        out.push_str(&rest[..start]);
        out.push_str(if stamp { "<stamp>" } else { digits });
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn with_maven_local(fixture: &str) -> tempfile::TempDir {
    let dir = unpack(fixture).expect("fixture unpacks");
    let repository = dir.path().join("m2").to_string_lossy().replace('\\', "/");
    let properties = dir.path().join("gradle.properties");
    let declared = fs::read_to_string(&properties).unwrap_or_default();
    fs::write(
        &properties,
        format!("{declared}\nsystemProp.maven.repo.local={repository}\n"),
    )
    .expect("properties are writable");
    dir
}

const RELEASE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- gradle.properties
    group=org.example
    version=1.0
    --- build.toml
    plugins = ["java", "maven-publish"]
    [dependencies]
    implementation = [
        "org.slf4j:slf4j-api:2.0.9",
        { module = "org.example:excluded:1.0", exclude = [{ group = "org.unwanted" }, { module = "noise" }] },
        { module = "org.example:direct:1.0", transitive = false },
        "org.example:range:]1.0,2.0[",
        { module = "org.example:strict", version = { strictly = "1.5", reject = ["1.4"] }, because = "fixes a leak" },
        "org.example:classified:1.0:tests",
        "org.example:zipped:1.0@zip",
        { module = "org.example:bom:1.0", attributes = { "org.gradle.category" = "platform" } },
        { module = "org.example:featured:1.0", features = ["extra"] },
        "org.example:demo:0.9",
        { project = ":lib" },
    ]
    runtimeOnly = ["org.example:runtime:latest.release"]
    compileOnly = ["org.example:provided:1.0"]
    [constraints]
    implementation = ["org.example:constrained:2.0", "org.example:slf4j-api:2.0.9"]
    [publishing]
    repositories = [{ maven = { name = "internal", url = "build/repo" } }]
    [publishing.publications.maven]
    from = "java"
    --- src/main/resources/demo.properties
    name=demo
    --- lib/build.toml
    plugins = ["java", "maven-publish"]
    [publishing.publications.library]
    from = "java"
    artifact-id = "core"
    version = "2.0"
    --- lib/src/main/resources/lib.properties
    name=lib
"#};

#[test]
fn publishing_writes_poms_module_metadata_and_repositories_like_gradle() {
    let dir = with_maven_local(RELEASE);
    let published = summary(dir.path(), &["publish", "publishToMavenLocal"]);
    let again = summary(dir.path(), &["publish"]);
    let repository = dir.path().join("build/repo");
    let module = repository.join("org/example/demo");
    let out = [
        published,
        again,
        read(&dir.path().join("build/publications/maven/pom-default.xml")),
        read(&dir.path().join("build/publications/maven/module.json")),
        listing(&repository),
        read(&module.join("maven-metadata.xml")),
        read(&module.join("1.0/demo-1.0.pom.sha1")),
        listing(&dir.path().join("m2")),
        read(&dir.path().join("m2/org/example/demo/maven-metadata-local.xml")),
    ];
    assert_fixture_snapshot!(RELEASE, out.join("\n---\n"));
}

const SNAPSHOT: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- gradle.properties
    group=org.example
    version=1.0-SNAPSHOT
    --- build.toml
    plugins = ["java", "maven-publish"]
    [publishing]
    repositories = [{ maven = "build/repo" }, "maven-local"]
    [publishing.publications.maven]
    from = "java"
    [publishing.publications.pomOnly]
    artifact-id = "bare"
    --- src/main/resources/demo.properties
    name=demo
"#};

#[test]
fn snapshots_are_timestamped_remotely_and_kept_locally_like_gradle() {
    let dir = with_maven_local(SNAPSHOT);
    let first = summary(dir.path(), &["publish"]);
    let second = summary(
        dir.path(),
        &["publishMavenPublicationToMavenRepository", "publishToMavenLocal"],
    );
    let version = dir.path().join("build/repo/org/example/demo/1.0-SNAPSHOT");
    let out = [
        first,
        second,
        read(&dir.path().join("build/publications/pomOnly/pom-default.xml")),
        listing(&dir.path().join("build/repo")),
        read(&version.join("maven-metadata.xml")),
        read(&dir.path().join("build/repo/org/example/demo/maven-metadata.xml")),
        listing(&dir.path().join("m2")),
        read(
            &dir.path()
                .join("m2/org/example/demo/1.0-SNAPSHOT/maven-metadata-local.xml"),
        ),
    ];
    assert_fixture_snapshot!(SNAPSHOT, out.join("\n---\n"));
}

const INVALID: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- gradle.properties
    version=1/0
    --- build.toml
    plugins = ["java", "maven-publish"]
    [publishing]
    repositories = [{ maven = "build/repo" }]
    [publishing.publications.grouped]
    from = "java"
    group-id = "org.example"
    [publishing.publications.ungrouped]
    from = "java"
    [publishing.publications.spaced]
    group-id = "org.example"
    artifact-id = "has space"
"#};

#[test]
fn invalid_coordinates_fail_like_gradle() {
    let dir = unpack(INVALID).expect("fixture unpacks");
    let out = [
        "publishUngroupedPublicationToMavenRepository",
        "publishGroupedPublicationToMavenRepository",
        "publishSpacedPublicationToMavenRepository",
    ]
    .map(|task| summary(dir.path(), &[task]));
    assert_fixture_snapshot!(INVALID, out.join("\n---\n"));
}
