use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const RULES: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/old/1/old-1.pom
    <project>
      <groupId>g</groupId><artifactId>old</artifactId><version>1</version>
    </project>
    --- repo/g/old/1/old-1.jar
    old1
    --- repo/g/keep/1/keep-1.pom
    <project>
      <groupId>g</groupId><artifactId>keep</artifactId><version>1</version>
    </project>
    --- repo/g/keep/1/keep-1.jar
    keep1
    --- repo/g/keep/2/keep-2.pom
    <project>
      <groupId>g</groupId><artifactId>keep</artifactId><version>2</version>
    </project>
    --- repo/g/keep/2/keep-2.jar
    keep2
    --- repo/g/extra/1/extra-1.pom
    <project>
      <groupId>g</groupId><artifactId>extra</artifactId><version>1</version>
    </project>
    --- repo/g/extra/1/extra-1.jar
    extra1
    --- repo/g/lib/1/lib-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>lib</artifactId><version>1</version>
    </project>
    --- repo/g/lib/1/lib-1.jar
    lib1
    --- repo/g/lib/1/lib-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "lib", "version": "1" },
      "variants": [
        { "name": "runtime", "attributes": { "org.gradle.usage": "java-runtime", "flavor": "plain" }, "dependencies": [{ "group": "g", "module": "old", "version": { "requires": "1" } },{ "group": "g", "module": "keep", "version": { "requires": "2" } }], "dependencyConstraints": [], "files": [{ "name": "lib-1.jar", "url": "lib-1.jar" }] }
      ]
    }
    --- repo/g/lib/1/lib-extra-1.jar
    libextra
    --- repo/g/multi/1/multi-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>multi</artifactId><version>1</version>
    </project>
    --- repo/g/multi/1/multi-1.jar
    multi1
    --- repo/g/multi/1/multi-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "multi", "version": "1" },
      "variants": [
        { "name": "runtime", "attributes": { "org.gradle.usage": "java-runtime", "flavor": "plain" }, "dependencies": [{ "group": "g", "module": "extra", "version": { "requires": "1" } }], "dependencyConstraints": [], "files": [{ "name": "multi-1.jar", "url": "multi-1.jar" }] }
      ]
    }
    --- repo/g/multi/1/multi-special.jar
    special
    --- repo/g/plain/1/plain-1.pom
    <project>
      <groupId>g</groupId><artifactId>plain</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>old</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/plain/1/plain-1.jar
    plain1
    --- repo/g/legacyadd/1/legacyadd-1.pom
    <project>
      <groupId>g</groupId><artifactId>legacyadd</artifactId><version>1</version>
      <dependencies><dependency><groupId>g</groupId><artifactId>keep</artifactId><version>1</version></dependency></dependencies>
    </project>
    --- repo/g/legacyadd/1/legacyadd-1.jar
    legacyadd1
    --- repo/g/nobase/1/nobase-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>nobase</artifactId><version>1</version>
    </project>
    --- repo/g/nobase/1/nobase-1.jar
    nobase1
    --- repo/g/nobase/1/nobase-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "nobase", "version": "1" },
      "variants": [
        { "name": "runtime", "attributes": { "org.gradle.usage": "java-runtime", "flavor": "plain" }, "dependencies": [], "dependencyConstraints": [], "files": [{ "name": "nobase-1.jar", "url": "nobase-1.jar" }] }
      ]
    }
    --- repo/g/lenient/1/lenient-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>lenient</artifactId><version>1</version>
    </project>
    --- repo/g/lenient/1/lenient-1.jar
    lenient1
    --- repo/g/lenient/1/lenient-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "lenient", "version": "1" },
      "variants": [
        { "name": "runtime", "attributes": { "org.gradle.usage": "java-runtime", "flavor": "plain" }, "dependencies": [], "dependencyConstraints": [], "files": [{ "name": "lenient-1.jar", "url": "lenient-1.jar" }] }
      ]
    }
    --- repo/g/badfile/1/badfile-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>badfile</artifactId><version>1</version>
    </project>
    --- repo/g/badfile/1/badfile-1.jar
    badfile1
    --- repo/g/badfile/1/badfile-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "badfile", "version": "1" },
      "variants": [
        { "name": "runtime", "attributes": { "org.gradle.usage": "java-runtime", "flavor": "plain" }, "dependencies": [], "dependencyConstraints": [], "files": [{ "name": "badfile-1.jar", "url": "badfile-1.jar" }] }
      ]
    }
    --- repo/g/cap/1/cap-1.pom
    <project>
      <!-- do_not_remove: published-with-gradle-metadata -->
      <groupId>g</groupId><artifactId>cap</artifactId><version>1</version>
    </project>
    --- repo/g/cap/1/cap-1.jar
    cap1
    --- repo/g/cap/1/cap-1.module
    {
      "formatVersion": "1.1",
      "component": { "group": "g", "module": "cap", "version": "1" },
      "variants": [
        { "name": "runtime", "attributes": { "org.gradle.usage": "java-runtime", "flavor": "plain" }, "dependencies": [], "dependencyConstraints": [], "files": [{ "name": "cap-1.jar", "url": "cap-1.jar" }] }
      ]
    }
    --- ivy-repo/org/ivylib/1.0/ivy-1.0.xml
    <ivy-module version="2.0"><info organisation="org" module="ivylib" revision="1.0"/></ivy-module>
    --- ivy-repo/org/ivylib/1.0/ivylib-1.0.jar
    ivylib
    --- ivy-repo/org/ivylib/1.0/ivylib-extra-1.0.jar
    ivylibextra
    --- repo/g/log4j/1/log4j-1.pom
    <project><groupId>g</groupId><artifactId>log4j</artifactId><version>1</version></project>
    --- repo/g/log4j/1/log4j-1.jar
    log4j
    --- repo/g/bridge/1/bridge-1.pom
    <project><groupId>g</groupId><artifactId>bridge</artifactId><version>1</version></project>
    --- repo/g/bridge/1/bridge-1.jar
    bridge
    --- repo/g/plainfiles/1/plainfiles-1.pom
    <project><groupId>g</groupId><artifactId>plainfiles</artifactId><version>1</version></project>
    --- repo/g/plainfiles/1/plainfiles-1.jar
    plainfiles
    --- repo/g/plainfiles/1/plainfiles-extra-1.jar
    extra
    --- ivy-repo/org/ivybase/1.0/ivy-1.0.xml
    <ivy-module version="2.0"><info organisation="org" module="ivybase" revision="1.0"/></ivy-module>
    --- build.toml
    repositories = [{ maven = "repo" }, { ivy = "ivy-repo" }]
    [components."g:lib"]
    changing = true
    [[components."g:lib".variants]]
    name = "runtime"
    dependencies = { remove = ["g:old"], modify = [{ module = "g:keep", version = { strictly = "1" } }], add = ["g:extra:1"] }
    constraints = { add = [{ module = "g:keep:1", version = { reject = ["2"] } }] }
    files = { add = [{ name = "lib-extra.jar", url = "lib-extra-1.jar" }] }
    capabilities = { add = ["g:lib-feature:1"] }
    [[components."g:multi".variants]]
    name = "special"
    add = true
    base = "runtime"
    attributes = { flavor = "special" }
    files = { remove-all = true, add = ["multi-special.jar"] }
    [[components."g:plain".variants]]
    dependencies = { remove = ["g:*"], add = ["g:extra:1"] }
    [[components."g:legacyadd".variants]]
    name = "fat"
    add = true
    base = "default"
    attributes = { flavor = "fat" }
    [[components."g:nobase".variants]]
    name = "derived"
    add = true
    base = "nope"
    [[components."g:lenient".variants]]
    name = "derived"
    add = true
    base = "nope"
    lenient = true
    [[components."g:badfile".variants]]
    files = { add = [{ name = "bad.jar", url = 'a\bad.jar' }] }
    [[components."g:cap".variants]]
    capabilities = { add = ["g:cap:2"] }
    [[components."org:ivylib".variants]]
    name = "default"
    dependencies = { add = ["g:extra:1"] }
    files = { add = ["ivylib-extra-1.0.jar"] }
    [[components."g:bridge".variants]]
    capabilities = { add = ["g:log4j:9"] }
    [[components."g:plainfiles".variants]]
    name = "default"
    files = { add = ["plainfiles-extra-1.jar"] }
    [[components."org:ivybase".variants]]
    name = "derived"
    add = true
    base = "nope"
    [configurations.deps]
    attributes = { "org.gradle.usage" = "java-runtime", flavor = "plain" }
    [configurations.special]
    attributes = { flavor = "special" }
    [configurations.legacy]
    [configurations.fat]
    attributes = { flavor = "fat" }
    [configurations.nobase]
    [configurations.lenient]
    attributes = { flavor = "plain" }
    [configurations.badfile]
    attributes = { flavor = "plain" }
    [configurations.cap]
    attributes = { flavor = "plain" }
    [configurations.ivy]
    [configurations.pomcaps]
    [configurations.pomfiles]
    [configurations.ivybase]
    [dependencies]
    pomcaps = ["g:log4j:1", "g:bridge:1"]
    pomfiles = ["g:plainfiles:1"]
    ivybase = ["org:ivybase:1.0"]
    deps = ["g:lib:1"]
    special = ["g:multi:1"]
    legacy = ["g:plain:1"]
    fat = ["g:legacyadd:1"]
    nobase = ["g:nobase:1"]
    lenient = ["g:lenient:1"]
    badfile = ["g:badfile:1"]
    cap = ["g:cap:1"]
    ivy = ["org:ivylib:1.0"]
"#};

#[test]
fn component_metadata_rules_apply_like_gradle() {
    let dir = unpack(RULES).expect("fixture unpacks");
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
    assert_fixture_snapshot!(RULES, format!("{report}\n{files}\n"));
}
