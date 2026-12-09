use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const INSIGHT: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>a</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/c/1/c-1.pom
    <project><groupId>g</groupId><artifactId>c</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>b</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/x/1/x-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>x</artifactId><version>1</version>
    </project>
    --- repo/g/x/1/x-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "x", "version": "1" },
      "variants": [
        {
          "name": "runtime",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [{ "group": "g", "name": "x", "version": "1" }, { "group": "g", "name": "log", "version": "1" }]
        }
      ]
    }
    --- repo/g/y/2/y-2.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>y</artifactId><version>2</version>
    </project>
    --- repo/g/y/2/y-2.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "y", "version": "2" },
      "variants": [
        {
          "name": "runtime",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [{ "group": "g", "name": "y", "version": "2" }, { "group": "g", "name": "log", "version": "2" }]
        }
      ]
    }
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtime]
    attributes = { "org.gradle.usage" = "java-runtime" }
    [configurations.forced.resolution-strategy]
    force = ["g:a:1"]
    [configurations.capability.resolution-strategy]
    capabilities = [{ capability = "g:log", select-highest-version = true }]
    [configurations.clash]
    [dependencies]
    runtime = ["g:a:2", "g:c:1", "g:missing:1"]
    forced = ["g:a:2", "g:b:1"]
    capability = ["g:x:1", "g:y:2"]
    clash = ["g:x:1", "g:y:2"]
    [constraints]
    runtime = ["g:b:1"]
"#};

fn insight(
    build: &raddle_model::Build,
    configuration: Option<&str>,
    dependency: Option<&str>,
    single_path: bool,
) -> String {
    raddle_help::render(
        build,
        Projects::ROOT,
        &Invocation::DependencyInsight {
            configuration,
            dependency,
            single_path,
        },
    )
}

#[test]
fn dependency_insight_reports_like_gradle() {
    let dir = unpack(INSIGHT).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let out = [
        ("conflict", insight(&build, Some("runtime"), Some("g:a"), false)),
        ("constraint", insight(&build, Some("runtime"), Some("g:b"), false)),
        ("single path", insight(&build, Some("runtime"), Some("g:a"), true)),
        ("failed", insight(&build, Some("runtime"), Some("missing"), false)),
        ("forced", insight(&build, Some("forced"), Some("g:a"), false)),
        ("capability", insight(&build, Some("capability"), Some("g:"), false)),
        ("nothing", insight(&build, Some("runtime"), Some("zzz"), false)),
        ("blank", insight(&build, Some("runtime"), Some("  "), false)),
        ("rejected", insight(&build, Some("clash"), Some("g:x"), false)),
        ("no configuration", insight(&build, None, Some("g:a"), false)),
        ("no dependency", insight(&build, Some("runtime"), None, false)),
    ]
    .into_iter()
    .map(|(title, text)| format!("## {title}\n{text}"))
    .collect::<Vec<_>>()
    .join("\n");
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    assert_fixture_snapshot!(
        INSIGHT,
        out.replace(&*root.to_string_lossy(), "<dir>")
            .replace(&*dir.path().to_string_lossy(), "<dir>")
            .lines()
            .map(|line| if line.contains("<dir>") {
                line.replace(std::path::MAIN_SEPARATOR, "/")
            } else {
                line.to_owned()
            })
            .collect::<Vec<_>>()
            .join(
                "
"
            )
    );
}

const EACH_DEPENDENCY: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/3/a-3.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>3</version></project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>a</artifactId><version>2</version></dependency></dependencies>
    </project>
    --- repo/n/a/5/a-5.pom
    <project><groupId>n</groupId><artifactId>a</artifactId><version>5</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.versions.resolution-strategy]
    each-dependency = [{ module = "g:a", use-version = "3", because = "security" }]
    [configurations.targets.resolution-strategy]
    substitute = [{ module = "g:a", using = "g:a:1", because = "pinned" }]
    each-dependency = [
        { module = "g:*", because = "ignored" },
        { module = "g:a", use-target = "n:a:5" },
    ]
    [configurations.substituted.resolution-strategy]
    substitute = [{ module = "g:a", using = "g:a:3", because = "pinned" }]
    [dependencies]
    versions = ["g:a:1", "g:b:1"]
    targets = ["g:a:1"]
    substituted = ["g:a:1"]
"#};

#[test]
fn each_dependency_rules_select_like_gradle() {
    let dir = unpack(EACH_DEPENDENCY).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    let out = [
        report,
        insight(&build, Some("versions"), Some("g:a"), false),
        insight(&build, Some("targets"), Some("n:a"), false),
        insight(&build, Some("substituted"), Some("g:a"), false),
    ];
    assert_fixture_snapshot!(EACH_DEPENDENCY, out.join("\n"));
}

const BECAUSE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.requested]
    [configurations.rejected]
    [dependencies]
    requested = [{ module = "g:a:1", because = "tested" }, "g:b:1"]
    rejected = [
        { module = "g:a", version = { strictly = "1" }, because = "pinned" },
        { module = "g:a", version = { strictly = "2" }, because = "newer" },
    ]
    [constraints]
    requested = [{ module = "g:b:1", because = "aligned" }]
"#};

#[test]
fn dependency_reasons_explain_selection_like_gradle() {
    let dir = unpack(BECAUSE).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let out = [
        insight(&build, Some("requested"), Some("g:"), false),
        insight(&build, Some("rejected"), Some("g:a"), false),
    ];
    assert_fixture_snapshot!(BECAUSE, out.join("\n"));
}
