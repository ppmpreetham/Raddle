use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const ATTRIBUTES: &str = indoc! {r#"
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
        { "name": "paid", "attributes": { "flavor": "paid" }, "files": [{ "name": "a-paid.jar", "url": "a-paid.jar" }] },
        { "name": "other", "attributes": { "flavor": "other" }, "files": [{ "name": "a-other.jar", "url": "a-other.jar" }] }
      ]
    }
    --- repo/g/a/1/a-paid.jar
    apaid
    --- repo/g/a/1/a-other.jar
    aother
    --- repo/g/b/1/b-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>b</artifactId><version>1</version>
    </project>
    --- repo/g/b/1/b-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "b", "version": "1" },
      "variants": [
        { "name": "bronze", "attributes": { "tier": "bronze" }, "files": [{ "name": "b-bronze.jar", "url": "b-bronze.jar" }] },
        { "name": "gold", "attributes": { "tier": "gold" }, "files": [{ "name": "b-gold.jar", "url": "b-gold.jar" }] }
      ]
    }
    --- repo/g/b/1/b-bronze.jar
    bbronze
    --- repo/g/b/1/b-gold.jar
    bgold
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
        { "name": "bronze", "attributes": { "tier": "bronze" }, "files": [{ "name": "c-bronze.jar", "url": "c-bronze.jar" }] },
        { "name": "silver", "attributes": { "tier": "silver" }, "files": [{ "name": "c-silver.jar", "url": "c-silver.jar" }] }
      ]
    }
    --- repo/g/c/1/c-bronze.jar
    cbronze
    --- repo/g/c/1/c-silver.jar
    csilver
    --- repo/g/d/1/d-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>d</artifactId><version>1</version>
    </project>
    --- repo/g/d/1/d-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "d", "version": "1" },
      "variants": [
        { "name": "linux", "attributes": { "os": "linux" }, "files": [{ "name": "d-linux.jar", "url": "d-linux.jar" }] },
        { "name": "windows", "attributes": { "os": "windows" }, "files": [{ "name": "d-windows.jar", "url": "d-windows.jar" }] }
      ]
    }
    --- repo/g/d/1/d-linux.jar
    dlinux
    --- repo/g/d/1/d-windows.jar
    dwindows
    --- build.toml
    repositories = [{ maven = "repo" }]
    [attributes-schema.rules.flavor]
    compatible = { free = ["paid"] }
    [attributes-schema.rules.tier]
    order = ["bronze", "silver", "gold"]
    pick = "last"
    [attributes-schema.rules.os]
    prefer = ["windows"]
    [configurations.compatible]
    attributes = { flavor = "free" }
    [configurations.ordered]
    attributes = { tier = "silver" }
    [configurations.picked]
    attributes = { tier = "gold" }
    [configurations.preferred]
    [dependencies]
    compatible = ["g:a:1"]
    ordered = ["g:b:1"]
    picked = ["g:c:1"]
    preferred = ["g:d:1"]
"#};

#[test]
fn attribute_rules_match_like_gradle() {
    let dir = unpack(ATTRIBUTES).expect("fixture unpacks");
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
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    let files = files
        .replace(&*root.to_string_lossy(), "<dir>")
        .replace(&*dir.path().to_string_lossy(), "<dir>")
        .lines()
        .map(|line| {
            if line.contains("<dir>") {
                line.replace(std::path::MAIN_SEPARATOR, "/")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_fixture_snapshot!(ATTRIBUTES, format!("{report}\n{files}\n"));
}
