use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const PLATFORMS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/core/1/core-1.pom
    <project><groupId>g</groupId><artifactId>core</artifactId><version>1</version></project>
    --- repo/g/core/1/core-1.jar
    core1
    --- repo/g/core/2/core-2.pom
    <project><groupId>g</groupId><artifactId>core</artifactId><version>2</version></project>
    --- repo/g/core/2/core-2.jar
    core2
    --- repo/g/databind/1/databind-1.pom
    <project><groupId>g</groupId><artifactId>databind</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>core</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/databind/1/databind-1.jar
    databind1
    --- repo/g/databind/2/databind-2.pom
    <project><groupId>g</groupId><artifactId>databind</artifactId><version>2</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>core</artifactId><version>2</version></dependency></dependencies>
    </project>
    --- repo/g/databind/2/databind-2.jar
    databind2
    --- repo/g/annotations/1/annotations-1.pom
    <project><groupId>g</groupId><artifactId>annotations</artifactId><version>1</version></project>
    --- repo/g/annotations/1/annotations-1.jar
    annotations1
    --- repo/x/wrapper/1/wrapper-1.pom
    <project><groupId>x</groupId><artifactId>wrapper</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>databind</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/x/wrapper/1/wrapper-1.jar
    wrapper1
    --- repo/h/lib/1/lib-1.pom
    <project><groupId>h</groupId><artifactId>lib</artifactId><version>1</version></project>
    --- repo/h/lib/1/lib-1.jar
    lib1
    --- repo/h/bom/1/bom-1.pom
    <project><groupId>h</groupId><artifactId>bom</artifactId><version>1</version><packaging>pom</packaging></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [components."g:*"]
    belongs-to = [{ platform = "g:platform" }]
    [components."h:lib"]
    belongs-to = [{ platform = "h:bom:1", virtual = false }]
    [configurations.aligned]
    [configurations.missing]
    [configurations.forced.resolution-strategy]
    force = ["g:core:1"]
    [configurations.conflict.resolution-strategy]
    force = ["g:core:1", "g:databind:2"]
    [configurations.real]
    [configurations.late]
    [configurations.pinned.resolution-strategy]
    force = ["g:platform:1"]
    [dependencies]
    aligned = ["g:core:2", "g:databind:1"]
    missing = ["g:core:2", "g:annotations:1"]
    forced = ["g:databind:2"]
    conflict = ["g:core:2", "g:databind:1"]
    real = ["h:lib:1"]
    late = ["g:core:2", "x:wrapper:1"]
    pinned = ["g:core:2", "g:databind:2"]
"#};

#[test]
fn virtual_platforms_align_modules_like_gradle() {
    let dir = unpack(PLATFORMS).expect("fixture unpacks");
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
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    let insight = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::DependencyInsight {
            configuration: Some("aligned"),
            dependency: Some("databind"),
            single_path: false,
            all_variants: false,
        },
    );
    assert_fixture_snapshot!(PLATFORMS, format!("{report}\n{files}\n\n{insight}"));
}

const ENDORSE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/bom/1/bom-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>bom</artifactId><version>1</version>
    </project>
    --- repo/g/bom/1/bom-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "bom", "version": "1" },
      "variants": [
        {
          "name": "apiElements",
          "attributes": { "org.gradle.category": "platform" },
          "dependencyConstraints": [{ "group": "g", "module": "lib", "version": { "strictly": "1" } }]
        }
      ]
    }
    --- repo/g/app/1/app-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>app</artifactId><version>1</version>
    </project>
    --- repo/g/app/1/app-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "app", "version": "1" },
      "variants": [
        {
          "name": "runtime",
          "dependencies": [
            { "group": "g", "module": "bom", "version": { "requires": "1" }, "endorseStrictVersions": true },
            { "group": "g", "module": "other", "version": { "requires": "1" } }
          ],
          "files": [{ "name": "app-1.jar", "url": "app-1.jar" }]
        }
      ]
    }
    --- repo/g/app/1/app-1.jar
    app
    --- repo/g/other/1/other-1.pom
    <project><groupId>g</groupId><artifactId>other</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>lib</artifactId><version>2</version></dependency></dependencies>
    </project>
    --- repo/g/other/1/other-1.jar
    other
    --- repo/g/lib/1/lib-1.pom
    <project><groupId>g</groupId><artifactId>lib</artifactId><version>1</version></project>
    --- repo/g/lib/1/lib-1.jar
    lib1
    --- repo/g/lib/2/lib-2.pom
    <project><groupId>g</groupId><artifactId>lib</artifactId><version>2</version></project>
    --- repo/g/lib/2/lib-2.jar
    lib2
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
          "dependencies": [
            { "group": "g", "module": "bom", "version": { "requires": "1" }, "attributes": { "org.gradle.category": "platform" } }
          ],
          "files": [{ "name": "x-1.jar", "url": "x-1.jar" }]
        }
      ]
    }
    --- repo/g/x/1/x-1.jar
    x
    --- repo/g/y/1/y-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>y</artifactId><version>1</version>
    </project>
    --- repo/g/y/1/y-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "y", "version": "1" },
      "variants": [
        {
          "name": "runtime",
          "dependencies": [
            { "group": "g", "module": "bom", "version": { "requires": "1" }, "attributes": { "org.gradle.category": "enforced-platform" } }
          ],
          "files": [{ "name": "y-1.jar", "url": "y-1.jar" }]
        }
      ]
    }
    --- repo/g/y/1/y-1.jar
    y
    --- build.toml
    repositories = [{ maven = "repo" }]
    [configurations.endorsed]
    attributes = { "org.gradle.category" = "platform" }
    [configurations.plain]
    attributes = { "org.gradle.category" = "platform" }
    [configurations.transitive]
    attributes = { "org.gradle.category" = "platform" }
    [configurations.both]
    [configurations.unqualified]
    [dependencies]
    unqualified = ["g:bom:1"]
    both = ["g:x:1", "g:y:1"]
    endorsed = [{ module = "g:bom:1", endorse-strict-versions = true }, "g:other:1"]
    plain = ["g:bom:1", "g:other:1"]
    transitive = ["g:app:1"]
"#};

#[test]
fn endorsed_strict_versions_resolve_like_gradle() {
    let dir = unpack(ENDORSE).expect("fixture unpacks");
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
    assert_fixture_snapshot!(ENDORSE, format!("{report}\n{files}\n"));
}
