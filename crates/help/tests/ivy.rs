use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const IVY: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- ivy-repo/org/lib/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="lib" revision="1.0" status="release"/>
      <configurations>
        <conf name="compile"/>
        <conf name="runtime" extends="compile"/>
        <conf name="default" extends="runtime"/>
        <conf name="test" visibility="private" extends="runtime"/>
      </configurations>
      <publications>
        <artifact name="lib" type="jar" conf="compile"/>
        <artifact name="lib" type="jar" e:classifier="tests" xmlns:e="http://ant.apache.org/ivy/extra" conf="test"/>
      </publications>
      <dependencies>
        <dependency org="org" name="util" rev="2.+" conf="compile->default"/>
        <dependency org="org" name="helper" rev="1.0" conf="runtime->@"/>
        <dependency org="org" name="tools" rev="1.0" conf="test->default"/>
        <dependency org="org" name="extras" rev="1.0" conf="runtime->optional(default)"/>
        <exclude org="org" module="unwanted"/>
      </dependencies>
    </ivy-module>
    --- ivy-repo/org/lib/1.0/lib-1.0.jar
    lib
    --- ivy-repo/org/util/2.0/ivy-2.0.xml
    <ivy-module version="2.0"><info organisation="org" module="util" revision="2.0"/></ivy-module>
    --- ivy-repo/org/util/2.0/util-2.0.jar
    util20
    --- ivy-repo/org/util/2.1/ivy-2.1.xml
    <ivy-module version="2.0">
      <info organisation="org" module="util" revision="2.1"/>
      <dependencies><dependency org="org" name="unwanted" rev="1.0"/></dependencies>
    </ivy-module>
    --- ivy-repo/org/util/2.1/util-2.1.jar
    util21
    --- ivy-repo/org/helper/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="helper" revision="1.0"/>
      <configurations><conf name="runtime"/><conf name="default" extends="runtime"/></configurations>
      <publications><artifact name="helper" conf="runtime"/><artifact name="helper-extra" conf="default"/></publications>
    </ivy-module>
    --- ivy-repo/org/helper/1.0/helper-1.0.jar
    helper
    --- ivy-repo/org/helper/1.0/helper-extra-1.0.jar
    helperextra
    --- ivy-repo/org/extras/1.0/ivy-1.0.xml
    <ivy-module version="2.0"><info organisation="org" module="extras" revision="1.0"/></ivy-module>
    --- ivy-repo/org/extras/1.0/extras-1.0.jar
    extras
    --- ivy-repo/org/unwanted/1.0/ivy-1.0.xml
    <ivy-module version="2.0"><info organisation="org" module="unwanted" revision="1.0"/></ivy-module>
    --- ivy-repo/org/unwanted/1.0/unwanted-1.0.jar
    unwanted
    --- ivy-repo/org/broken/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="broken" revision="1.0"/>
      <dependencies><dependency org="org" name="helper" rev="1.0" conf="default->missing"/></dependencies>
    </ivy-module>
    --- ivy-repo/org/guess/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="guess" revision="1.0"/>
      <configurations defaultconfmapping="*->default;test->test">
        <conf name="compile"/>
        <conf name="default" extends="compile"/>
        <conf name="test"/>
      </configurations>
      <dependencies>
        <dependency org="org" name="helper" rev="1.0" conf="compile"/>
        <dependency org="org" name="extras" rev="1.0" conf="compile->[revision=1.0]runtime(default)"/>
        <dependency org="org" name="unwanted" rev="1.0" conf="compile->[revision=9]default"/>
        <dependency org="org" name="util" rev="2.0" conf="compile->"/>
      </dependencies>
    </ivy-module>
    --- ivy-repo/org/guess/1.0/guess-1.0.jar
    guess
    --- ivy-repo/org/invalid/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="invalid" revision="1.0"/>
      <dependencies><dependency org="org" name="helper" rev="1.0" conf="a->b->c"/></dependencies>
    </ivy-module>
    --- ivy-repo/org/parent/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="parent" revision="1.0"/>
      <configurations><conf name="runtime"/><conf name="default" extends="runtime"/></configurations>
      <dependencies><dependency org="org" name="util" rev="2.0" conf="runtime->default"/></dependencies>
    </ivy-module>
    --- ivy-repo/org/child/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info module="child" revision="1.0"><extends organisation="org" module="parent" revision="1.0"/></info>
      <dependencies><dependency org="org" name="extras" rev="1.0" conf="runtime->default"/></dependencies>
    </ivy-module>
    --- ivy-repo/org/child/1.0/child-1.0.jar
    child
    --- ivy-repo/org/configs/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="configs" revision="1.0">
        <extends organisation="org" module="parent" revision="1.0" location="../../parent/1.0/ivy-1.0.xml" extendType="configurations"/>
      </info>
      <dependencies><dependency org="org" name="extras" rev="1.0" conf="runtime->default"/></dependencies>
    </ivy-module>
    --- ivy-repo/org/configs/1.0/configs-1.0.jar
    configs
    --- ivy-repo/org/orphan/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="orphan" revision="1.0"><extends organisation="org" module="nothere" revision="1.0"/></info>
    </ivy-module>
    --- ivy-repo/org/lazy/ivy.xml
    <ivy-module version="2.0">
      <info module="base" revision="1.0"/>
      <dependencies><dependency org="org" name="helper" rev="1.0"/></dependencies>
    </ivy-module>
    --- ivy-repo/org/lazy/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="lazy" revision="1.0"><extends organisation="org" module="base" revision="1.0"/></info>
    </ivy-module>
    --- ivy-repo/org/base/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="base" revision="1.0"/>
      <dependencies><dependency org="org" name="extras" rev="1.0"/></dependencies>
    </ivy-module>
    --- pattern-repo/com/acme/thing/3/thing-3.ivy
    <ivy-module version="2.0"><info organisation="com.acme" module="thing" revision="3"/></ivy-module>
    --- pattern-repo/com/acme/thing/3/thing-3.jar
    thing
    --- build.toml
    repositories = [
        { ivy = "ivy-repo" },
        { ivy = { url = "pattern-repo", layout = "pattern", m2compatible = true, artifact-patterns = ["[organisation]/[module]/[revision]/[artifact]-[revision].[ext]"], ivy-patterns = ["[organisation]/[module]/[revision]/[module]-[revision].ivy"] } },
    ]
    [configurations.runtime]
    [configurations.broken]
    [configurations.pattern]
    [configurations.guess]
    [configurations.inherit]
    [configurations.configs]
    [configurations.orphan]
    [configurations.lazy]
    [configurations.invalid]
    [dependencies]
    runtime = ["org:lib:1.0"]
    broken = ["org:broken:1.0"]
    pattern = ["com.acme:thing:3"]
    guess = ["org:guess:1.0"]
    inherit = ["org:child:1.0"]
    configs = ["org:configs:1.0"]
    orphan = ["org:orphan:1.0"]
    lazy = ["org:lazy:1.0"]
    invalid = ["org:invalid:1.0"]
"#};

#[test]
fn ivy_repositories_resolve_like_gradle() {
    let dir = unpack(IVY).expect("fixture unpacks");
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
    assert_fixture_snapshot!(IVY, format!("{report}\n{files}\n"));
}

const STATUS_CONFLICT: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- ivy-repo/org/lib/1.0-rc1/ivy-1.0-rc1.xml
    <ivy-module version="2.0"><info organisation="org" module="lib" revision="1.0-rc1" status="integration"/></ivy-module>
    --- ivy-repo/org/lib/1.0-alpha/ivy-1.0-alpha.xml
    <ivy-module version="2.0"><info organisation="org" module="lib" revision="1.0-alpha" status="release"/></ivy-module>
    --- build.toml
    repositories = [{ ivy = "ivy-repo" }]
    [configurations.runtime]
    [dependencies]
    runtime = ["org:lib:1.0-rc1", "org:lib:1.0-alpha"]
"#};

#[test]
fn conflicts_prefer_release_status_like_gradle() {
    let dir = unpack(STATUS_CONFLICT).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let report = raddle_help::render(
        &build,
        Projects::ROOT,
        &Invocation::Dependencies { configuration: None },
    );
    assert_fixture_snapshot!(STATUS_CONFLICT, report);
}

const DEPENDENCY_ARTIFACTS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- ivy-repo/org/app/1.0/ivy-1.0.xml
    <ivy-module version="2.0" xmlns:e="http://ant.apache.org/ivy/extra">
      <info organisation="org" module="app" revision="1.0"/>
      <configurations><conf name="default"/></configurations>
      <dependencies>
        <dependency org="org" name="tools" rev="1.0" conf="default->default">
          <artifact name="tools" type="jar" e:classifier="api"/>
          <artifact name="tools-extra" type="jar"/>
        </dependency>
      </dependencies>
    </ivy-module>
    --- ivy-repo/org/app/1.0/app-1.0.jar
    app
    --- ivy-repo/org/tools/1.0/ivy-1.0.xml
    <ivy-module version="2.0"><info organisation="org" module="tools" revision="1.0"/></ivy-module>
    --- ivy-repo/org/tools/1.0/tools-1.0-api.jar
    api
    --- ivy-repo/org/tools/1.0/tools-extra-1.0.jar
    extra
    --- ivy-repo/org/tools/1.0/tools-1.0.jar
    tools
    --- build.toml
    repositories = [{ ivy = "ivy-repo" }]
    [configurations.runtime]
    [dependencies]
    runtime = ["org:app:1.0", "org:tools:1.0"]
"#};

#[test]
fn ivy_dependencies_keep_every_artifact_like_gradle() {
    let dir = unpack(DEPENDENCY_ARTIFACTS).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let id = build
        .configurations()
        .of(Projects::ROOT)
        .next()
        .expect("runtime exists");
    let names = match raddle_deps::files(&build, id) {
        Ok(files) => files
            .iter()
            .filter_map(|file| match file {
                raddle_deps::File::Path(path) => path.file_name().map(|name| name.to_string_lossy().into_owned()),
                raddle_deps::File::Pattern(..) => None,
            })
            .collect::<Vec<_>>()
            .join(" "),
        Err(error) => error.to_string(),
    };
    assert_fixture_snapshot!(DEPENDENCY_ARTIFACTS, format!("{names}\n"));
}

const IVY_REDIRECT: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- ivy-repo/org/lib/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <!-- do-not-remove: published-with-gradle-metadata -->
      <info organisation="org" module="lib" revision="1.0"/>
    </ivy-module>
    --- ivy-repo/org/lib/1.0/lib-1.0.module
    {
      "formatVersion": "1.1",
      "component": { "group": "org", "module": "lib", "version": "1.0" },
      "variants": [{ "name": "runtime", "files": [{ "name": "lib-from-module.jar", "url": "lib-from-module.jar" }] }]
    }
    --- ivy-repo/org/lib/1.0/lib-from-module.jar
    module
    --- ivy-repo/org/lib/1.0/lib-1.0.jar
    ivy
    --- build.toml
    repositories = [
      { ivy = "ivy-repo" },
      { ivy = { url = "ivy-repo", metadata-sources = ["ivy-descriptor", "ignore-gradle-metadata-redirection"] } },
    ]
    [configurations.runtime]
    [dependencies]
    runtime = ["org:lib:1.0"]
"#};

#[test]
fn ivy_repositories_follow_gradle_metadata_like_gradle() {
    let dir = unpack(IVY_REDIRECT).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let id = build
        .configurations()
        .of(Projects::ROOT)
        .next()
        .expect("runtime exists");
    let names = match raddle_deps::files(&build, id) {
        Ok(files) => files
            .iter()
            .filter_map(|file| match file {
                raddle_deps::File::Path(path) => path.file_name().map(|name| name.to_string_lossy().into_owned()),
                raddle_deps::File::Pattern(..) => None,
            })
            .collect::<Vec<_>>()
            .join(" "),
        Err(error) => error.to_string(),
    };
    assert_fixture_snapshot!(IVY_REDIRECT, format!("{names}\n"));
}

const IVY_INCLUDE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- ivy-repo/org/lib/1.0/ivy-1.0.xml
    <ivy-module version="2.0">
      <info organisation="org" module="lib" revision="1.0"/>
      <configurations><include file="confs.xml"/></configurations>
      <publications><artifact name="lib" conf="runtime"/></publications>
      <dependencies><dependency org="org" name="helper" rev="1.0" conf="runtime"/></dependencies>
    </ivy-module>
    --- ivy-repo/org/lib/1.0/confs.xml
    <configurations defaultconfmapping="runtime->default">
      <conf name="runtime"/>
      <conf name="default" extends="runtime"/>
    </configurations>
    --- ivy-repo/org/lib/1.0/lib-1.0.jar
    lib
    --- ivy-repo/org/helper/1.0/ivy-1.0.xml
    <ivy-module version="2.0"><info organisation="org" module="helper" revision="1.0"/></ivy-module>
    --- ivy-repo/org/helper/1.0/helper-1.0.jar
    helper
    --- build.toml
    repositories = [{ ivy = "ivy-repo" }]
    [configurations.runtime]
    [dependencies]
    runtime = ["org:lib:1.0"]
"#};

#[test]
fn ivy_include_files_add_configurations_like_gradle() {
    let dir = unpack(IVY_INCLUDE).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let id = build
        .configurations()
        .of(Projects::ROOT)
        .next()
        .expect("runtime exists");
    let names = match raddle_deps::files(&build, id) {
        Ok(files) => files
            .iter()
            .filter_map(|file| match file {
                raddle_deps::File::Path(path) => path.file_name().map(|name| name.to_string_lossy().into_owned()),
                raddle_deps::File::Pattern(..) => None,
            })
            .collect::<Vec<_>>()
            .join(" "),
        Err(error) => error.to_string(),
    };
    assert_fixture_snapshot!(IVY_INCLUDE, format!("{names}\n"));
}
