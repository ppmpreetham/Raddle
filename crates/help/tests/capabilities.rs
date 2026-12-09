use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const CAPABILITIES: &str = indoc! {r#"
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
      "component": { "group": "g", "module": "a", "version": "1" },
      "variants": [
        {
          "name": "runtime",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [{ "group": "g", "name": "a", "version": "1" }, { "group": "g", "name": "logging", "version": "1" }],
          "files": [{ "name": "a-1.jar", "url": "a-1.jar" }]
        }
      ]
    }
    --- repo/g/a/1/a-1.jar
    a
    --- repo/g/b/2/b-2.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>b</artifactId><version>2</version>
    </project>
    --- repo/g/b/2/b-2.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "b", "version": "2" },
      "variants": [
        {
          "name": "runtime",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [{ "group": "g", "name": "b", "version": "2" }, { "group": "g", "name": "logging", "version": "2" }],
          "files": [{ "name": "b-2.jar", "url": "b-2.jar" }]
        }
      ]
    }
    --- repo/g/b/2/b-2.jar
    b
    --- repo/g/c/1/c-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>c</artifactId><version>1</version>
    </project>
    --- repo/g/c/1/c-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "c", "version": "1" },
      "variants": [
        {
          "name": "runtime",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [
            { "group": "g", "name": "c", "version": "1" },
            { "group": "g", "name": "d", "version": "1" }
          ],
          "files": [{ "name": "c-1.jar", "url": "c-1.jar" }]
        }
      ]
    }
    --- repo/g/c/1/c-1.jar
    c
    --- repo/g/d/1/d-1.pom
    <project><groupId>g</groupId><artifactId>d</artifactId><version>1</version></project>
    --- repo/g/d/1/d-1.jar
    d
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.plain]
    [configurations.highest.resolution-strategy]
    capabilities = [{ capability = "g:logging", select-highest-version = true }]
    [configurations.chosen.resolution-strategy]
    capabilities = [{ select = "g:a:1", because = "prefers a" }]
    [configurations.variant.resolution-strategy]
    capabilities = [{ capability = "g:logging", select = "g:b:2", variant = "runtime" }]
    [configurations.implicit]
    [configurations.implicit-chosen.resolution-strategy]
    capabilities = [{ capability = "g:d", select = "g:d:1" }]
    [configurations.invalid.resolution-strategy]
    capabilities = [{ select = "g:z:1" }]
    [dependencies]
    plain = ["g:a:1", "g:b:2"]
    highest = ["g:a:1", "g:b:2"]
    chosen = ["g:a:1", "g:b:2"]
    variant = ["g:a:1", "g:b:2"]
    implicit = ["g:c:1", "g:d:1"]
    implicit-chosen = ["g:c:1", "g:d:1"]
    invalid = ["g:a:1", "g:b:2"]
"#};

#[test]
fn capability_conflicts_resolve_like_gradle() {
    let dir = unpack(CAPABILITIES).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let files = configurations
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
    assert_fixture_snapshot!(CAPABILITIES, format!("{report}\n{files}\n"));
}

const REQUESTED: &str = indoc! {r#"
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
          "name": "runtimeElements",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "files": [{ "name": "lib-1.jar", "url": "lib-1.jar" }]
        },
        {
          "name": "testFixturesRuntimeElements",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [{ "group": "g", "name": "lib-test-fixtures", "version": "1" }],
          "dependencies": [
            {
              "group": "g",
              "module": "lib",
              "version": { "requires": "1" },
              "requestedCapabilities": [{ "group": "g", "name": "lib-extras" }]
            }
          ],
          "files": [{ "name": "lib-1-test-fixtures.jar", "url": "lib-1-test-fixtures.jar" }]
        },
        {
          "name": "extrasRuntimeElements",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [{ "group": "g", "name": "lib-extras", "version": "1" }],
          "files": [{ "name": "lib-1-extras.jar", "url": "lib-1-extras.jar" }]
        }
      ]
    }
    --- repo/g/lib/1/lib-1.jar
    lib
    --- repo/g/lib/1/lib-1-test-fixtures.jar
    fixtures
    --- repo/g/lib/1/lib-1-extras.jar
    extras
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.plain]
    [configurations.feature]
    [configurations.specific]
    [configurations.missing]
    [dependencies]
    plain = ["g:lib:1"]
    feature = [{ module = "g:lib:1", features = ["test-fixtures"] }]
    specific = [{ module = "g:lib:1", capabilities = ["g:lib-extras:1"] }]
    missing = [{ module = "g:lib:1", capabilities = ["g:lib-docs", "g:lib-sources"] }]
"#};

#[test]
fn requested_capabilities_select_variants_like_gradle() {
    let dir = unpack(REQUESTED).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let files = configurations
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
            Err(error) => std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}")),
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_fixture_snapshot!(REQUESTED, format!("{files}\n"));
}

const SUBSTITUTED: &str = indoc! {r#"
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
          "name": "runtimeElements",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "files": [{ "name": "lib-1.jar", "url": "lib-1.jar" }]
        },
        {
          "name": "testFixturesRuntimeElements",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [{ "group": "g", "name": "lib-test-fixtures", "version": "1" }],
          "dependencies": [
            {
              "group": "g",
              "module": "lib",
              "version": { "requires": "1" },
              "requestedCapabilities": [{ "group": "g", "name": "lib-extras" }]
            }
          ],
          "files": [{ "name": "lib-1-test-fixtures.jar", "url": "lib-1-test-fixtures.jar" }]
        },
        {
          "name": "extrasRuntimeElements",
          "attributes": { "org.gradle.usage": "java-runtime" },
          "capabilities": [{ "group": "g", "name": "lib-extras", "version": "1" }],
          "files": [{ "name": "lib-1-extras.jar", "url": "lib-1-extras.jar" }]
        }
      ]
    }
    --- repo/g/lib/1/lib-1.jar
    lib
    --- repo/g/lib/1/lib-1-test-fixtures.jar
    fixtures
    --- repo/g/lib/1/lib-1-extras.jar
    extras
    --- repo/g/plain/1/plain-1.pom
    <project><groupId>g</groupId><artifactId>plain</artifactId><version>1</version></project>
    --- repo/g/plain/1/plain-1.jar
    plain
    --- repo/g/plain/1/plain-1-extras.jar
    extras
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.featured.resolution-strategy]
    substitute = [{ module = "g:lib", using = "g:lib:1", features = ["test-fixtures"] }]
    [configurations.classified.resolution-strategy]
    substitute = [{ module = "g:plain:1", using = "g:plain:1", classifier = "extras" }]
    [configurations.unselected.resolution-strategy]
    substitute = [{ module = "g:plain", using = "g:plain:1", artifacts = "without-selectors" }]
    [configurations.cleared.resolution-strategy]
    substitute = [{ module = "g:lib", using = "g:lib:1" }]
    [dependencies]
    featured = ["g:lib:1"]
    classified = ["g:plain:1"]
    unselected = ["g:plain:1:extras"]
    cleared = [{ module = "g:lib:1", features = ["test-fixtures"] }]
"#};

#[test]
fn substitutions_select_variants_and_artifacts_like_gradle() {
    let dir = unpack(SUBSTITUTED).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let files = configurations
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
            Err(error) => std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}")),
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_fixture_snapshot!(SUBSTITUTED, format!("{files}\n"));
}
