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

const APPLICATION: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- build.toml
    plugins = ["application"]
"#};

#[test]
fn tasks_report_lists_application_tasks_like_gradle() {
    let dir = unpack(APPLICATION).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(
        APPLICATION,
        raddle_help::render(&build, Projects::ROOT, &Invocation::Tasks { all: true })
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

const DEPENDENCIES: &str = indoc! {r#"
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
    --- repo/org/example/c/maven-metadata.xml
    <metadata><versioning><versions><version>1.0</version><version>1.1</version><version>2.0</version></versions></versioning></metadata>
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
    --- gradle/libs.versions.toml
    [versions]
    b = "2.0"
    [libraries]
    lib-b = { module = "org.example:b", version.ref = "b" }
    lib_c = "org.example:c:1.0"
    [bundles]
    all = ["lib-b", "lib.c"]
    --- core/build.toml
    [configurations.default]
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.catalogued]
    [configurations.api]
    can-be-resolved = false
    [configurations.implementation]
    description = "Implementation only dependencies."
    [configurations.runtimeClasspath]
    extends-from = ["implementation"]
    [configurations.empty]
    [dependencies]
    api = ["org.example:a:1.0", { project = ":core" }]
    catalogued = [{ library = "lib.b" }, { bundle = "all", exclude = [{ module = "c" }] }]
    implementation = [
        "org.example:a:1.0",
        "org.example:b:2.0",
        "org.example:c:1.+",
        "org.example:missing:1.0",
        { module = "org.example:b:1.0", exclude = [{ module = "c" }] },
        { project = ":core" },
    ]
"#};

#[test]
fn dependencies_report_resolves_like_gradle() {
    let dir = unpack(DEPENDENCIES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let out = [None, Some("api"), Some("rC"), Some("nope")]
        .map(|configuration| raddle_help::render(&build, Projects::ROOT, &Invocation::Dependencies { configuration }))
        .concat();
    assert_fixture_snapshot!(DEPENDENCIES, out);
}

const GRAPH_RULES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/parent/1/parent-1.pom
    <project><groupId>g</groupId><artifactId>parent</artifactId><version>1</version></project>
    --- repo/g/r/1/r-1.pom
    <project>
      <parent><groupId>g</groupId><artifactId>parent</artifactId><version>${revision}</version></parent>
      <artifactId>r</artifactId><version>1</version>
      <properties><revision>1</revision></properties>
    </project>
    --- repo/g/x/1/x-1.pom
    <project><groupId>g</groupId><artifactId>x</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>y</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/w/1/w-1.pom
    <project><groupId>g</groupId><artifactId>w</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>x</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/y/1/y-1.pom
    <project><groupId>g</groupId><artifactId>y</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>z</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/z/1/z-1.pom
    <project><groupId>g</groupId><artifactId>z</artifactId><version>1</version></project>
    --- repo/g/p/1/p-1.pom
    <project><groupId>g</groupId><artifactId>p</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>y</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/q/1/q-1.pom
    <project><groupId>g</groupId><artifactId>q</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>y</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/s/1/s-1.pom
    <project><groupId>g</groupId><artifactId>s</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>z</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/s/2/s-2.pom
    <project><groupId>g</groupId><artifactId>s</artifactId><version>2</version></project>
    --- repo/g/t/1/t-1.pom
    <project><groupId>g</groupId><artifactId>t</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>s</artifactId><version>2</version></dependency></dependencies>
    </project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.evicted]
    [configurations.excluded]
    [configurations.intransitive]
    [configurations.parented]
    [dependencies]
    evicted = ["g:s:1", "g:t:1"]
    intransitive = [{ module = "g:x:1", transitive = false }, "g:w:1"]
    excluded = [{ module = "g:p:1", exclude = [{ module = "z" }] }, "g:q:1"]
    parented = ["g:r:1"]
"#};

#[test]
fn dependency_graphs_follow_gradle_rules() {
    let dir = unpack(GRAPH_RULES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(
        GRAPH_RULES,
        raddle_help::render(
            &build,
            Projects::ROOT,
            &Invocation::Dependencies { configuration: None }
        )
    );
}

const MAVEN_LOCAL: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- m2/g/local/1/local-1.pom
    <project><groupId>g</groupId><artifactId>local</artifactId><version>1</version></project>
    --- build.toml
    repositories = ["maven-local"]
    [configurations.runtime]
    [dependencies]
    runtime = ["g:local:1", "g:absent:1"]
"#};

#[test]
fn maven_local_follows_maven_repo_local_like_gradle() {
    let dir = unpack(MAVEN_LOCAL).expect("fixture unpacks");
    let repository = dir.path().join("m2").to_string_lossy().replace('\\', "/");
    std::fs::write(
        dir.path().join("gradle.properties"),
        format!("systemProp.maven.repo.local={repository}\n"),
    )
    .expect("properties are writable");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(
        MAVEN_LOCAL,
        raddle_help::render(
            &build,
            Projects::ROOT,
            &Invocation::Dependencies { configuration: None }
        )
    );
}

const RICH_VERSIONS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/maven-metadata.xml
    <metadata><versioning><versions><version>1</version><version>2</version><version>3</version></versions></versioning></metadata>
    --- repo/g/a/2/a-2.jar
    a2
    --- repo/g/a/3/a-3.jar
    a3
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- repo/g/a/3/a-3.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>3</version></project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>a</artifactId><version>3</version></dependency></dependencies>
    </project>
    --- repo/g/c/1/c-1.pom
    <project><groupId>g</groupId><artifactId>c</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>a</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.bang]
    [configurations.constrained]
    [configurations.dynamic]
    [configurations.preferred]
    [configurations.rejected]
    [configurations.strict]
    [dependencies]
    bang = ["g:a:2!!", "g:b:1"]
    constrained = ["g:b:1"]
    dynamic = [{ module = "g:a:+", version = { reject = ["3"] } }]
    preferred = [{ module = "g:a", version = { prefer = "1" } }, "g:c:1"]
    rejected = [{ module = "g:a:3", version = { reject = ["3"] } }]
    strict = [{ module = "g:a", version = { strictly = "[1,3[", prefer = "2" } }, "g:b:1"]
    [constraints]
    constrained = ["g:a:2", "g:z:1"]
"#};

#[test]
fn rich_versions_and_constraints_resolve_like_gradle() {
    let dir = unpack(RICH_VERSIONS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(
        RICH_VERSIONS,
        raddle_help::render(
            &build,
            Projects::ROOT,
            &Invocation::Dependencies { configuration: None }
        )
    );
}

const STRATEGIES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- repo/g/a/maven-metadata.xml
    <metadata><versioning><versions><version>1</version><version>2</version></versions></versioning></metadata>
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>a</artifactId><version>2</version></dependency></dependencies>
    </project>
    --- repo/g/c/1/c-1.pom
    <project><groupId>g</groupId><artifactId>c</artifactId><version>1</version></project>
    --- repo/g/a/1/a-1.jar
    a1
    --- repo/g/c/1/c-1.jar
    c1
    --- repo/g/b/1/b-1.jar
    b1
    --- lib/build.toml
    [configurations.default]
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.forced.resolution-strategy]
    force = ["g:a:1"]
    [configurations.substituted.resolution-strategy]
    substitute = [
        { module = "g:a", using = "g:c:1" },
        { module = "g:b:1", using-project = ":lib", because = "local" },
    ]
    [configurations.strict.resolution-strategy]
    fail-on = ["version-conflict"]
    [configurations.dynamic.resolution-strategy]
    fail-on = ["dynamic-versions"]
    [configurations.changing.resolution-strategy]
    fail-on = ["changing-versions"]
    [dependencies]
    forced = ["g:a:2", "g:b:1"]
    substituted = ["g:a:1", "g:b:1"]
    strict = ["g:a:1", "g:b:1"]
    dynamic = ["g:a:+"]
    changing = [{ module = "g:a:1", changing = true }]
"#};

#[test]
fn resolution_strategies_apply_like_gradle() {
    let dir = unpack(STRATEGIES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let failures = configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(_) => format!("{}: ok", configurations.get(id).name()),
            Err(error) => std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}")),
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    assert_fixture_snapshot!(STRATEGIES, format!("{report}\n{failures}\n"));
}

const REPLACEMENTS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/old/1/old-1.pom
    <project><groupId>g</groupId><artifactId>old</artifactId><version>1</version></project>
    --- repo/g/new/2/new-2.pom
    <project><groupId>g</groupId><artifactId>new</artifactId><version>2</version></project>
    --- repo/g/uses/1/uses-1.pom
    <project><groupId>g</groupId><artifactId>uses</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>old</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/older/1/older-1.pom
    <project><groupId>g</groupId><artifactId>older</artifactId><version>1</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [modules."g:old"]
    replaced-by = "g:new"
    because = "renamed"
    [modules."g:older"]
    replaced-by = "g:new"
    [configurations.both]
    [configurations.alone]
    [configurations.later]
    [configurations.shared]
    [dependencies]
    both = ["g:uses:1", "g:new:2"]
    alone = ["g:old:1"]
    later = ["g:old:1", "g:new:2"]
    shared = ["g:old:1", "g:older:1", "g:new:2"]
"#};

#[test]
fn module_replacements_resolve_like_gradle() {
    let dir = unpack(REPLACEMENTS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(
        REPLACEMENTS,
        raddle_help::render(
            &build,
            Projects::ROOT,
            &Invocation::Dependencies { configuration: None }
        )
    );
}

const MODULE_METADATA: &str = indoc! {r#"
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
        {
          "name": "apiElements",
          "attributes": { "org.gradle.category": "library", "org.gradle.usage": "java-api" },
          "files": [{ "name": "lib-1.jar", "url": "lib-1.jar" }]
        },
        {
          "name": "runtimeElements",
          "attributes": { "org.gradle.category": "library", "org.gradle.usage": "java-runtime-jars" },
          "dependencies": [{ "group": "g", "module": "dep", "version": { "requires": "1" } }],
          "dependencyConstraints": [{ "group": "g", "module": "dep", "version": { "strictly": "1" } }],
          "files": [{ "name": "lib-1.jar", "url": "lib-1.jar" }]
        }
      ]
    }
    --- repo/g/lib/1/lib-1.jar
    lib
    --- repo/g/dep/1/dep-1.pom
    <project><groupId>g</groupId><artifactId>dep</artifactId><version>1</version></project>
    --- repo/g/dep/1/dep-1.jar
    dep
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.api]
    attributes = { "org.gradle.usage" = "java-api" }
    [configurations.runtime]
    attributes = { "org.gradle.usage" = "java-runtime" }
    [configurations.plain]
    [configurations.wrong]
    attributes = { "org.gradle.usage" = "native-link" }
    [dependencies]
    api = ["g:lib:1"]
    runtime = ["g:lib:1"]
    plain = ["g:lib:1"]
    wrong = ["g:lib:1"]
"#};

#[test]
fn module_metadata_variants_resolve_like_gradle() {
    let dir = unpack(MODULE_METADATA).expect("fixture unpacks");
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let files = configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(files) => format!("{}: {} files", configurations.get(id).name(), files.len()),
            Err(error) => std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}")),
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    assert_fixture_snapshot!(
        MODULE_METADATA,
        format!("{report}\n{files}\n")
            .replace(&*root.to_string_lossy(), "<dir>")
            .replace(MAIN_SEPARATOR, "/")
    );
}

const SELECTION_RULES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- repo/g/a/3/a-3.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>3</version></project>
    --- repo/g/a/maven-metadata.xml
    <metadata><versioning><versions><version>1</version><version>2</version><version>3</version></versions></versioning></metadata>
    --- repo/g/a/2/a-2.jar
    a2
    --- repo/g/a/3/a-3.jar
    a3
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.dynamic.resolution-strategy]
    component-selection = [{ module = "g:*", reject = ["3"], because = "broken" }]
    [configurations.fixed.resolution-strategy]
    component-selection = [{ module = "g:a", reject = ["[3,4)"] }]
    [configurations.ranged.resolution-strategy]
    component-selection = [{ module = "g:a", reject = ["3"] }]
    [configurations.other.resolution-strategy]
    component-selection = [{ module = "g:b", reject = ["3"] }]
    [configurations.latest.resolution-strategy]
    component-selection = [{ module = "g:a", reject = ["3"] }]
    [dependencies]
    dynamic = ["g:a:+"]
    fixed = ["g:a:3"]
    ranged = ["g:a:[3,4)"]
    other = ["g:a:3"]
    latest = ["g:a:latest.release"]
"#};

#[test]
fn component_selection_rules_reject_like_gradle() {
    let dir = unpack(SELECTION_RULES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let root = dir.path().to_string_lossy().replace('\\', "/");
    let out = configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(_) => format!("{}: ok", configurations.get(id).name()),
            Err(error) => std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}")),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
        .replace('\\', "/")
        .replace(&root, "<dir>");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    assert_fixture_snapshot!(SELECTION_RULES, format!("{report}\n{out}\n"));
}

const PUBLISHING: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- build.toml
    plugins = ["java", "maven-publish"]
    [publishing]
    repositories = [{ maven = { name = "internal", url = "build/repo" } }]
    [publishing.publications.mavenJava]
    from = "java"
"#};

#[test]
fn tasks_report_lists_publishing_tasks_like_gradle() {
    let dir = unpack(PUBLISHING).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(
        PUBLISHING,
        raddle_help::render(&build, Projects::ROOT, &Invocation::Tasks { all: false })
    );
}

const COORDINATES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["a"]
    --- gradle.properties
    version=2.0
    --- build.toml
    group = "org.demo"
    version = "3.0"
    description = "The demo."
    --- a/build.toml
"#};

#[test]
fn assigned_coordinates_override_properties_like_gradle() {
    let dir = unpack(COORDINATES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let out = build
        .projects()
        .ids()
        .flat_map(|project| {
            ["group", "version", "description"].map(|property| {
                raddle_help::render(
                    &build,
                    project,
                    &Invocation::Properties {
                        property: Some(property),
                    },
                )
            })
        })
        .collect::<Vec<_>>()
        .concat();
    assert_fixture_snapshot!(COORDINATES, out);
}

const PROJECT_MODULES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- repo/org/demo/lib/1.0/lib-1.0.pom
    <project><groupId>org.demo</groupId><artifactId>lib</artifactId><version>1.0</version></project>
    --- repo/org/demo/lib/3.0/lib-3.0.jar
    lib3
    --- repo/g/old/1/old-1.jar
    old
    --- repo/g/new/1/new-1.jar
    new
    --- repo/org/demo/lib/3.0/lib-3.0.pom
    <project><groupId>org.demo</groupId><artifactId>lib</artifactId><version>3.0</version></project>
    --- repo/g/old/1/old-1.pom
    <project><groupId>g</groupId><artifactId>old</artifactId><version>1</version>
      <dependencies><dependency><groupId>org.demo</groupId><artifactId>lib</artifactId><version>1.0</version></dependency></dependencies>
    </project>
    --- repo/g/new/1/new-1.pom
    <project><groupId>g</groupId><artifactId>new</artifactId><version>1</version>
      <dependencies><dependency><groupId>org.demo</groupId><artifactId>lib</artifactId><version>3.0</version></dependency></dependencies>
    </project>
    --- lib/build.toml
    group = "org.demo"
    version = "2.0"
    [configurations.default]
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.older]
    [configurations.newer]
    [configurations.preferred.resolution-strategy]
    prefer-project-modules = true
    [dependencies]
    older = [{ project = ":lib" }, "g:old:1"]
    newer = [{ project = ":lib" }, "g:new:1"]
    preferred = [{ project = ":lib" }, "g:new:1"]
"#};

#[test]
fn projects_conflict_with_modules_by_coordinates_like_gradle() {
    let dir = unpack(PROJECT_MODULES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    let configurations = build.configurations();
    let failures = configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(_) => format!("{}: ok", configurations.get(id).name()),
            Err(error) => error.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let insight = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::DependencyInsight {
            configuration: Some("preferred"),
            dependency: Some("org.demo:lib:2.0"),
            single_path: false,
            all_variants: false,
        },
    );
    assert_fixture_snapshot!(PROJECT_MODULES, format!("{report}\n{failures}\n{insight}"));
}

const ROLES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["app", "lib"]
    --- app/build.toml
    plugins = ["base"]
    --- lib/build.toml
    plugins = ["java"]
    [configurations.outgoing]
    role = "consumable"
    [configurations.legacy]
    can-be-consumed = false
"#};

const LOCKED: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- build.toml
    plugins = ["java"]
    [configurations.compileClasspath]
    can-be-declared = true
"#};

const UNDECLARABLE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- build.toml
    plugins = ["java"]
    [dependencies]
    compileClasspath = ["g:a:1"]
"#};

const UNCONSUMABLE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- lib/build.toml
    plugins = ["java"]
    --- build.toml
    [configurations.compile]
    [dependencies]
    compile = [{ project = ":lib", configuration = "implementation" }]
"#};

#[test]
fn configuration_roles_follow_gradle() {
    let report = |fixture: &str, project: &str| {
        let dir = unpack(fixture).expect("fixture unpacks");
        match load(dir.path(), StartParameter::default()) {
            Ok((build, _)) => {
                let projects = build.projects();
                let id = projects
                    .ids()
                    .find(|&id| projects.path(id).to_string() == project)
                    .expect("project exists");
                raddle_help::render(&build, id, &Invocation::Dependencies { configuration: None })
            }
            Err(error) => format!("error: {error}\n"),
        }
    };
    let out = [
        report(ROLES, ":app"),
        report(ROLES, ":lib"),
        report(LOCKED, ":"),
        report(UNDECLARABLE, ":"),
        report(UNCONSUMABLE, ":"),
    ]
    .join("\n");
    assert_fixture_snapshot!(ROLES, out);
}

const CONFIGURATION_EXCLUDES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version>
      <dependencies>
        <dependency><groupId>g</groupId><artifactId>b</artifactId><version>1</version></dependency>
        <dependency><groupId>g</groupId><artifactId>c</artifactId><version>1</version></dependency>
      </dependencies>
    </project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version></project>
    --- repo/g/c/1/c-1.pom
    <project><groupId>g</groupId><artifactId>c</artifactId><version>1</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.base]
    exclude = [{ group = "g", module = "b" }]
    [configurations.child]
    extends-from = ["base"]
    exclude = [{ module = "c" }]
    [dependencies]
    base = ["g:a:1"]
"#};

#[test]
fn configuration_excludes_apply_to_the_whole_graph_like_gradle() {
    let dir = unpack(CONFIGURATION_EXCLUDES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    assert_fixture_snapshot!(CONFIGURATION_EXCLUDES, report);
}

const CATALOG_VERSIONS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- gradle/libs.versions.toml
    [libraries]
    a = "g:a:1"
    b = "g:b:1"
    c = "g:c:1"
    [bundles]
    pair = ["b", "c"]
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version></project>
    --- repo/g/c/1/c-1.pom
    <project><groupId>g</groupId><artifactId>c</artifactId><version>1</version></project>
    --- repo/g/d/1/d-1.pom
    <project><groupId>g</groupId><artifactId>d</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>a</artifactId><version>2</version></dependency></dependencies>
    </project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtime]
    [configurations.constrained]
    [dependencies]
    runtime = [{ library = "a", version = { strictly = "2" } }, { bundle = "pair", version = { prefer = "1" } }]
    constrained = ["g:d:1"]
    [constraints]
    constrained = [{ library = "a", version = { strictly = "1" } }]
"#};

#[test]
fn catalog_dependencies_take_rich_versions_like_gradle() {
    let dir = unpack(CATALOG_VERSIONS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    assert_fixture_snapshot!(CATALOG_VERSIONS, report);
}

const ROOT_VARIANT: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- lib/build.toml
    [configurations.default]
    [dependencies]
    default = [{ project = ":" }]
    --- build.toml
    [configurations.default]
    [dependencies]
    default = [{ project = ":lib" }]
"#};

#[test]
fn root_configuration_is_never_selected_as_a_variant_like_gradle() {
    let dir = unpack(ROOT_VARIANT).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let id = build
        .configurations()
        .of(Projects::ROOT)
        .next()
        .expect("default exists");
    let error = raddle_deps::files(&build, id).map_or_else(|error| error.to_string(), |_| String::new());
    assert_fixture_snapshot!(ROOT_VARIANT, format!("{error}\n"));
}

const PROJECT_CONSTRAINT: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- lib/build.toml
    group = "org.demo"
    version = "2.0"
    [configurations.default]
    --- repo/org/demo/lib/1.0/lib-1.0.pom
    <project><groupId>org.demo</groupId><artifactId>lib</artifactId><version>1.0</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtime]
    [dependencies]
    runtime = ["org.demo:lib:1.0"]
    [constraints]
    runtime = [{ project = ":lib", because = "use the local build" }]
"#};

#[test]
fn project_constraints_select_the_project_like_gradle() {
    let dir = unpack(PROJECT_CONSTRAINT).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    assert_fixture_snapshot!(PROJECT_CONSTRAINT, report);
}

const FLAT_VERSIONS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- libs/lib-1.0.jar
    a
    --- libs/lib-1.2.jar
    b
    --- libs/other-2.0.jar
    c
    --- build.toml
    repositories = [{ flat-dir = ["libs"] }]
    [configurations.runtime]
    [dependencies]
    runtime = ["g:lib:1.+", "g:lib:latest.integration", "g:missing:1.+"]
"#};

#[test]
fn flat_dir_repositories_list_versions_like_gradle() {
    let dir = unpack(FLAT_VERSIONS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    assert_fixture_snapshot!(FLAT_VERSIONS, report);
}

const UNIQUE_SNAPSHOTS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/lib/1.0-SNAPSHOT/maven-metadata.xml
    <metadata>
      <groupId>g</groupId><artifactId>lib</artifactId><version>1.0-SNAPSHOT</version>
      <versioning><snapshot><timestamp>20240101.120000</timestamp><buildNumber>3</buildNumber></snapshot></versioning>
    </metadata>
    --- repo/g/lib/1.0-SNAPSHOT/lib-1.0-20240101.120000-3.pom
    <project><groupId>g</groupId><artifactId>lib</artifactId><version>1.0-SNAPSHOT</version></project>
    --- repo/g/lib/1.0-SNAPSHOT/lib-1.0-20240101.120000-3.jar
    jar
    --- repo/g/mod/2.0-SNAPSHOT/maven-metadata.xml
    <metadata>
      <versioning><snapshot><timestamp>20240202.010101</timestamp><buildNumber>7</buildNumber></snapshot></versioning>
    </metadata>
    --- repo/g/mod/2.0-SNAPSHOT/mod-2.0-20240202.010101-7.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>mod</artifactId><version>2.0-SNAPSHOT</version>
    </project>
    --- repo/g/mod/2.0-SNAPSHOT/mod-2.0-20240202.010101-7.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "mod", "version": "2.0-SNAPSHOT" },
      "variants": [{ "name": "runtime", "files": [{ "name": "mod-module.jar", "url": "mod-module.jar" }] }]
    }
    --- repo/g/mod/2.0-SNAPSHOT/mod-module.jar
    jar
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.floating]
    [configurations.pinned]
    [configurations.redirected]
    [dependencies]
    floating = ["g:lib:1.0-SNAPSHOT"]
    pinned = ["g:lib:1.0-20240101.120000-3"]
    redirected = ["g:mod:2.0-SNAPSHOT"]
"#};

#[test]
fn unique_maven_snapshots_resolve_like_gradle() {
    let dir = unpack(UNIQUE_SNAPSHOTS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let out = configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(files) => {
                let names = files
                    .iter()
                    .filter_map(|file| match file {
                        raddle_deps::File::Path(path) => {
                            path.file_name().map(|name| name.to_string_lossy().into_owned())
                        }
                        raddle_deps::File::Pattern(..) => None,
                    })
                    .collect::<Vec<_>>();
                format!("{}: {}", configurations.get(id).name(), names.join(" "))
            }
            Err(error) => error.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_fixture_snapshot!(UNIQUE_SNAPSHOTS, format!("{out}\n"));
}

const BROKEN_CANDIDATE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/maven-metadata.xml
    <metadata><versioning><versions><version>1.0</version><version>2.0</version></versions></versioning></metadata>
    --- repo/g/a/1.0/a-1.0.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1.0</version></project>
    --- repo/g/a/2.0/a-2.0.pom
    <project><groupId>g</groupId>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.runtime]
    [dependencies]
    runtime = ["g:a:latest.release"]
"#};

#[test]
fn dynamic_candidate_failures_name_the_selector_like_gradle() {
    let dir = unpack(BROKEN_CANDIDATE).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let id = build
        .configurations()
        .of(Projects::ROOT)
        .next()
        .expect("runtime exists");
    let error = raddle_deps::files(&build, id).map_or_else(
        |error| {
            std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}"))
        },
        |_| String::new(),
    );
    let root = dir.path().to_string_lossy();
    assert_fixture_snapshot!(
        BROKEN_CANDIDATE,
        format!("{}\n", error.replace(root.as_ref(), "<dir>").replace('\\', "/"))
    );
}
