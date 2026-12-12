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
            all_variants: false,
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

const SOURCES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["defaults", "ignored"]
    --- repo/g/plain/1/plain-1.pom
    <project><groupId>g</groupId><artifactId>plain</artifactId><version>1</version></project>
    --- repo/g/plain/1/plain-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "plain", "version": "1" },
      "variants": [{ "name": "fromModule", "attributes": {}, "files": [] }]
    }
    --- repo/g/marked/1/marked-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>marked</artifactId><version>1</version>
    </project>
    --- repo/g/marked/1/marked-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "marked", "version": "1" },
      "variants": [{ "name": "redirected", "attributes": {}, "files": [] }]
    }
    --- repo/g/bare/1/bare-1.jar
    bare
    --- build.toml
    repositories = [{ maven = { url = "repo", metadata-sources = ["gradle-metadata", "maven-pom", "artifact"] } }]
    [configurations.runtime]
    [dependencies]
    runtime = ["g:plain:1", "g:bare:1"]
    --- defaults/build.toml
    repositories = [{ maven = "../repo" }]
    [configurations.runtime]
    [dependencies]
    runtime = ["g:plain:1", "g:marked:1", "g:bare:1"]
    --- ignored/build.toml
    repositories = [{ maven = { url = "../repo", metadata-sources = ["maven-pom", "ignore-gradle-metadata-redirection"] } }]
    [configurations.runtime]
    [dependencies]
    runtime = ["g:marked:1"]
"#};

#[test]
fn metadata_sources_choose_descriptors_like_gradle() {
    let dir = unpack(SOURCES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let root = dir.path().to_string_lossy();
    let out = build
        .projects()
        .ids()
        .map(|project| {
            raddle_help::render(
                &build,
                project,
                &Invocation::DependencyInsight {
                    configuration: Some("runtime"),
                    dependency: Some("g:"),
                    single_path: false,
                    all_variants: false,
                },
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
        .lines()
        .map(|line| {
            if line.contains(root.as_ref()) {
                line.replace(root.as_ref(), "<dir>").replace('\\', "/")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_fixture_snapshot!(SOURCES, out);
}

const CONSISTENT: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>a</artifactId><version>2</version></dependency></dependencies>
    </project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.compile]
    [configurations.runtime]
    resolve-consistently-with = "compile"
    [configurations.scope]
    can-be-resolved = false
    [configurations.unresolvable]
    resolve-consistently-with = "scope"
    [configurations.left]
    resolve-consistently-with = "right"
    [configurations.right]
    resolve-consistently-with = "left"
    [dependencies]
    compile = ["g:a:1"]
    runtime = ["g:b:1"]
    unresolvable = ["g:a:1"]
    left = ["g:a:1"]
"#};

#[test]
fn consistent_resolution_aligns_versions_like_gradle() {
    let dir = unpack(CONSISTENT).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let failures = ["unresolvable", "left"]
        .into_iter()
        .filter_map(|name| {
            configurations
                .of(Projects::ROOT)
                .find(|&id| configurations.get(id).name() == name)
        })
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(_) => "ok".to_owned(),
            Err(error) => std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}")),
        })
        .collect::<Vec<_>>();
    let out = [
        insight(&build, Some("runtime"), Some("g:a"), false),
        failures.join("\n\n"),
    ];
    assert_fixture_snapshot!(CONSISTENT, out.join("\n"));
}

const ALL_VARIANTS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/lib/1/lib-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>lib</artifactId><version>1</version>
    </project>
    --- repo/g/lib/1/lib-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "lib", "version": "1" },
      "variants": [
        { "name": "runtimeElements", "attributes": { "org.gradle.usage": "java-runtime" } },
        { "name": "apiElements", "attributes": { "org.gradle.usage": "java-api" } },
        { "name": "sourcesElements", "attributes": { "org.gradle.docstype": "sources", "org.gradle.usage": "java-runtime" } }
      ]
    }
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtime]
    attributes = { "org.gradle.usage" = "java-runtime" }
    [dependencies]
    runtime = ["g:lib:1"]
"#};

#[test]
fn all_variants_list_unselected_variants_like_gradle() {
    let dir = unpack(ALL_VARIANTS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::DependencyInsight {
            configuration: Some("runtime"),
            dependency: Some("g:lib"),
            single_path: false,
            all_variants: true,
        },
    );
    assert_fixture_snapshot!(ALL_VARIANTS, report);
}

const PROJECT_VARIANTS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["app", "lib"]
    --- lib/build.toml
    plugins = ["java"]
    [configurations.docs]
    role = "consumable"
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.category" = "documentation" }
    --- app/build.toml
    plugins = ["java"]
    [configurations.native]
    attributes = { "org.gradle.usage" = "native-link" }
    [configurations.anything]
    [dependencies]
    implementation = [{ project = ":lib" }]
    native = [{ project = ":lib" }]
    anything = [{ project = ":lib" }]
"#};

#[test]
fn project_variants_are_selected_by_attributes_like_gradle() {
    let dir = unpack(PROJECT_VARIANTS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let app = build
        .projects()
        .ids()
        .find(|&id| build.projects().path(id).to_string() == ":app")
        .expect("app exists");
    let fallback = raddle_help::render(
        &build,
        app,
        &Invocation::DependencyInsight {
            configuration: None,
            dependency: Some(":lib"),
            single_path: false,
            all_variants: false,
        },
    );
    let out = ["compileClasspath", "runtimeClasspath", "native", "anything"]
        .map(|configuration| {
            let text = raddle_help::render(
                &build,
                app,
                &Invocation::DependencyInsight {
                    configuration: Some(configuration),
                    dependency: Some(":lib"),
                    single_path: false,
                    all_variants: false,
                },
            );
            format!("## {configuration}\n{text}")
        })
        .join("\n");
    let all = raddle_help::render(
        &build,
        app,
        &Invocation::DependencyInsight {
            configuration: Some("compileClasspath"),
            dependency: Some(":lib"),
            single_path: false,
            all_variants: true,
        },
    );
    assert_fixture_snapshot!(
        PROJECT_VARIANTS,
        format!("{out}\n## all variants\n{all}\n## default\n{fallback}")
    );
}

const JAVA_CONSISTENCY: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- build.toml
    plugins = ["java"]
    repositories = [{ maven = "repo" }]
    [java]
    consistent-resolution = "use-compile-classpath-versions"
    [dependencies]
    implementation = ["g:a:1"]
    runtimeOnly = ["g:a:2"]
    testImplementation = ["g:a:2"]
"#};

const JAVA_MISSING: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- build.toml
    plugins = ["base"]
    [java]
    consistent-resolution = "use-runtime-classpath-versions"
"#};

#[test]
fn java_consistent_resolution_uses_compile_classpath_versions_like_gradle() {
    let dir = unpack(JAVA_CONSISTENCY).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let out = ["runtimeClasspath", "testCompileClasspath", "testRuntimeClasspath"]
        .map(|configuration| {
            format!(
                "## {configuration}\n{}",
                insight(&build, Some(configuration), Some("g:a"), false)
            )
        })
        .join("\n");
    let missing = unpack(JAVA_MISSING).expect("fixture unpacks");
    let error =
        load(missing.path(), StartParameter::default()).map_or_else(|error| error.to_string(), |_| String::new());
    assert_fixture_snapshot!(JAVA_CONSISTENCY, format!("{out}\n## without java\n{error}\n"));
}

const REASONS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- gradle/libs.versions.toml
    [libraries]
    a = "g:a:1"
    b = "g:b:1"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version></project>
    --- lib/build.toml
    [configurations.default]
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtime]
    [dependencies]
    runtime = [
      { library = "a", because = "the catalog pins it" },
      { project = ":lib", because = "shared code" },
      { files = ["a.jar"], because = "local" },
    ]
    [constraints]
    runtime = [{ library = "b", because = "aligned with a" }]
"#};

#[test]
fn because_applies_to_library_project_and_constraint_dependencies_like_gradle() {
    let dir = unpack(REASONS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let out = [("g:a"), (":lib")]
        .map(|dependency| insight(&build, Some("runtime"), Some(dependency), false))
        .join("\n");
    assert_fixture_snapshot!(REASONS, out);
}

const PROJECT_FALLBACKS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["java", "legacy", "bare"]
    --- java/build.toml
    plugins = ["java"]
    --- legacy/build.toml
    plugins = ["base"]
    --- bare/build.toml
    [configurations.internal]
    can-be-consumed = false
    --- build.toml
    [configurations.plain]
    [dependencies]
    plain = [{ project = ":java" }, { project = ":legacy" }, { project = ":bare" }]
"#};

#[test]
fn project_variant_fallbacks_follow_gradle() {
    let dir = unpack(PROJECT_FALLBACKS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let render = |dependency, all_variants| {
        raddle_help::render(
            &build,
            Projects::ROOT,
            &Invocation::DependencyInsight {
                configuration: Some("plain"),
                dependency: Some(dependency),
                single_path: false,
                all_variants,
            },
        )
    };
    let out = [render(":java", false), render(":legacy", true), render(":bare", false)].join("\n");
    assert_fixture_snapshot!(PROJECT_FALLBACKS, out);
}

const MODULE_ORDER: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>a</artifactId><version>1</version>
    </project>
    --- repo/g/a/1/a-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "a", "version": "1", "attributes": { "org.gradle.status": "release", "custom": "kept" } },
      "variants": [
        {
          "name": "runtime",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "available-at": { "url": "../../b/1/b-1.module", "group": "g", "module": "b", "version": "1" },
          "dependencies": [{ "group": "g", "module": "c", "version": { "requires": "1" } }]
        }
      ]
    }
    --- repo/g/c/1/c-1.pom
    <project><groupId>g</groupId><artifactId>c</artifactId><version>1</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtime]
    attributes = { "org.gradle.usage" = "java-runtime" }
    [dependencies]
    runtime = ["g:a:1"]
"#};

#[test]
fn module_metadata_keys_follow_gradle_order() {
    let dir = unpack(MODULE_ORDER).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let tree = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies {
            configuration: Some("runtime"),
        },
    );
    let insight = insight(&build, Some("runtime"), Some("g:a"), false);
    let module = dir.path().join("repo/g/a/1/a-1.module");
    let errors = [
        "{}",
        r#"{ "component": {}, "formatVersion": "1.1" }"#,
        r#"{ "formatVersion": 1.1 }"#,
    ]
    .map(|text| {
        std::fs::write(&module, text).expect("module rewrites");
        let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
        let id = build
            .configurations()
            .of(Projects::ROOT)
            .next()
            .expect("runtime exists");
        raddle_deps::files(&build, id).map_or_else(|error| error.to_string(), |_| String::new())
    })
    .join("\n")
    .replace(&*dir.path().to_string_lossy(), "<dir>")
    .replace('\\', "/");
    assert_fixture_snapshot!(MODULE_ORDER, format!("{tree}\n{insight}\n{errors}\n"));
}

const UNMATCHED: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/maven-metadata.xml
    <metadata><versioning><versions><version>1.0</version><version>1.5</version><version>2.0</version></versions></versioning></metadata>
    --- repo/g/a/1.0/a-1.0.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1.0</version></project>
    --- repo/g/a/1.5/a-1.5.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1.5</version></project>
    --- repo/g/a/2.0/a-2.0.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2.0</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtime.resolution-strategy]
    component-selection = [{ module = "g:a", reject = ["1.5"], because = "buggy" }]
    [dependencies]
    runtime = [{ module = "g:a:[1.0,1.9]", because = "known range" }]
"#};

#[test]
fn insight_lists_unmatched_and_rejected_versions_like_gradle() {
    let dir = unpack(UNMATCHED).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(UNMATCHED, insight(&build, Some("runtime"), Some("g:a"), false));
}
