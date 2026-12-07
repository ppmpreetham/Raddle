use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const STATUS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/dyn/maven-metadata.xml
    <metadata><versioning><versions><version>1.0</version><version>1.1-SNAPSHOT</version></versions></versioning></metadata>
    --- repo/g/dyn/1.0/dyn-1.0.pom
    <project><groupId>g</groupId><artifactId>dyn</artifactId><version>1.0</version></project>
    --- repo/g/dyn/1.0/dyn-1.0.jar
    dyn
    --- repo/g/dyn/1.1-SNAPSHOT/dyn-1.1-SNAPSHOT.pom
    <project><groupId>g</groupId><artifactId>dyn</artifactId><version>1.1-SNAPSHOT</version></project>
    --- repo/g/dyn/1.1-SNAPSHOT/dyn-1.1-SNAPSHOT.jar
    dyn
    --- ivy-repo/org/staged/1/ivy-1.xml
    <ivy-module version="2.0"><info organisation="org" module="staged" revision="1" status="release"/></ivy-module>
    --- ivy-repo/org/staged/1/staged-1.jar
    staged
    --- ivy-repo/org/staged/2/ivy-2.xml
    <ivy-module version="2.0"><info organisation="org" module="staged" revision="2" status="milestone"/></ivy-module>
    --- ivy-repo/org/staged/2/staged-2.jar
    staged
    --- ivy-repo/org/staged/3/ivy-3.xml
    <ivy-module version="2.0"><info organisation="org" module="staged" revision="3"/></ivy-module>
    --- ivy-repo/org/staged/3/staged-3.jar
    staged
    --- ivy-repo/org/custom/1/ivy-1.xml
    <ivy-module version="2.0"><info organisation="org" module="custom" revision="1" status="gold"/></ivy-module>
    --- ivy-repo/org/custom/1/custom-1.jar
    custom
    --- ivy-repo/org/custom/2/ivy-2.xml
    <ivy-module version="2.0"><info organisation="org" module="custom" revision="2" status="bronze"/></ivy-module>
    --- ivy-repo/org/custom/2/custom-2.jar
    custom
    --- ivy-repo/org/forced/1/ivy-1.xml
    <ivy-module version="2.0"><info organisation="org" module="forced" revision="1"/></ivy-module>
    --- ivy-repo/org/forced/1/forced-1.jar
    forced
    --- ivy-repo/org/forced/2/ivy-2.xml
    <ivy-module version="2.0"><info organisation="org" module="forced" revision="2"/></ivy-module>
    --- ivy-repo/org/forced/2/forced-2.jar
    forced
    --- ivy-repo/org/weird/1/ivy-1.xml
    <ivy-module version="2.0"><info organisation="org" module="weird" revision="1" status="weird"/></ivy-module>
    --- ivy-repo/org/weird/1/weird-1.jar
    weird
    --- ivy-repo/org/half/1/ivy-1.xml
    <ivy-module version="2.0"><info organisation="org" module="half" revision="1" status="release"/></ivy-module>
    --- ivy-repo/org/half/1/half-1.jar
    half1
    --- ivy-repo/org/half/2/half-2.jar
    half2
    --- build.toml
    repositories = [{ maven = "repo" }, { ivy = "ivy-repo" }]
    [components."org:custom"]
    status-scheme = ["bronze", "silver", "gold"]
    [components."org:forced"]
    status = "release"
    [configurations.release]
    [configurations.integration]
    [configurations.milestone]
    [configurations.custom]
    [configurations.forced]
    [configurations.unknown]
    [configurations.weird]
    [configurations.half]
    [configurations.weird-latest]
    [dependencies]
    half = ["org:half:latest.release"]
    weird-latest = ["org:weird:latest.release"]
    release = ["g:dyn:latest.release"]
    integration = ["g:dyn:latest.integration"]
    milestone = ["org:staged:latest.milestone"]
    custom = ["org:custom:latest.silver"]
    forced = ["org:forced:latest.release"]
    unknown = ["org:staged:latest.nonsense"]
    weird = ["org:weird:1"]
"#};

#[test]
fn component_statuses_select_like_gradle() {
    let dir = unpack(STATUS).expect("fixture unpacks");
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
    assert_fixture_snapshot!(STATUS, format!("{report}\n{files}\n"));
}
