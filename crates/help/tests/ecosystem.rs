use raddle_model::{Projects, StartParameter, load};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const ECOSYSTEM: &str = indoc! {r#"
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
          "attributes": {
            "org.gradle.category": "library",
            "org.gradle.usage": "java-api",
            "org.gradle.libraryelements": "jar",
            "org.gradle.dependency.bundling": "external",
            "org.gradle.jvm.version": 8
          },
          "files": [{ "name": "lib-1-api.jar", "url": "lib-1-api.jar" }]
        },
        {
          "name": "runtimeElements",
          "attributes": {
            "org.gradle.category": "library",
            "org.gradle.usage": "java-runtime",
            "org.gradle.libraryelements": "jar",
            "org.gradle.dependency.bundling": "external",
            "org.gradle.jvm.version": 8
          },
          "files": [{ "name": "lib-1.jar", "url": "lib-1.jar" }]
        },
        {
          "name": "jdk17RuntimeElements",
          "attributes": {
            "org.gradle.category": "library",
            "org.gradle.usage": "java-runtime",
            "org.gradle.libraryelements": "jar",
            "org.gradle.dependency.bundling": "external",
            "org.gradle.jvm.version": 17
          },
          "files": [{ "name": "lib-1-jdk17.jar", "url": "lib-1-jdk17.jar" }]
        }
      ]
    }
    --- repo/g/lib/1/lib-1-api.jar
    api
    --- repo/g/lib/1/lib-1.jar
    runtime
    --- repo/g/lib/1/lib-1-jdk17.jar
    jdk17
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
          "name": "runtimeElements",
          "attributes": { "org.gradle.category": "platform", "org.gradle.usage": "java-runtime" },
          "dependencyConstraints": [{ "group": "g", "module": "lib", "version": { "requires": "1" } }]
        }
      ]
    }
    --- build.toml
    plugins = ["jvm-ecosystem"]
    repositories = [{ maven = "repo" }]
    [configurations.compile]
    attributes = { "org.gradle.usage" = "java-api", "org.gradle.category" = "library", "org.gradle.jvm.version" = 11 }
    [configurations.runtime]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.jvm.version" = 11 }
    [configurations.modern]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.jvm.version" = 21 }
    [configurations.classes]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.libraryelements" = "classes", "org.gradle.jvm.version" = 8 }
    [configurations.old]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.jvm.version" = 6 }
    [configurations.plain]
    [configurations.platform]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.jvm.version" = 11 }
    [dependencies]
    platform = ["g:bom:1", "g:lib:1"]
    compile = ["g:lib:1"]
    runtime = ["g:lib:1"]
    modern = ["g:lib:1"]
    classes = ["g:lib:1"]
    old = ["g:lib:1"]
    plain = ["g:lib:1"]
"#};

#[test]
fn jvm_ecosystem_rules_select_variants_like_gradle() {
    let dir = unpack(ECOSYSTEM).expect("fixture unpacks");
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
    assert_fixture_snapshot!(ECOSYSTEM, format!("{files}\n"));
}
