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
        },
    );
    assert_fixture_snapshot!(PLATFORMS, format!("{report}\n{files}\n\n{insight}"));
}
