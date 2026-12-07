use raddle_model::{Projects, StartParameter, load};
use raddle_plan::Invocation;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const DERIVED: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/api/1/api-1.pom
    <project><groupId>g</groupId><artifactId>api</artifactId><version>1</version></project>
    --- repo/g/api/1/api-1.jar
    api
    --- repo/g/impl/1/impl-1.pom
    <project><groupId>g</groupId><artifactId>impl</artifactId><version>1</version></project>
    --- repo/g/impl/1/impl-1.jar
    impl
    --- repo/g/opt/1/opt-1.pom
    <project><groupId>g</groupId><artifactId>opt</artifactId><version>1</version></project>
    --- repo/g/opt/1/opt-1.jar
    opt
    --- repo/g/test/1/test-1.pom
    <project><groupId>g</groupId><artifactId>test</artifactId><version>1</version></project>
    --- repo/g/test/1/test-1.jar
    test
    --- repo/g/prov/1/prov-1.pom
    <project><groupId>g</groupId><artifactId>prov</artifactId><version>1</version></project>
    --- repo/g/prov/1/prov-1.jar
    prov
    --- repo/g/api/2/api-2.pom
    <project><groupId>g</groupId><artifactId>api</artifactId><version>2</version></project>
    --- repo/g/api/2/api-2.jar
    api2
    --- repo/g/lib/1/lib-1.pom
    <project><groupId>g</groupId><artifactId>lib</artifactId><version>1</version><dependencyManagement><dependencies><dependency><groupId>g</groupId><artifactId>managed</artifactId><version>2</version></dependency></dependencies></dependencyManagement><dependencies><dependency><groupId>g</groupId><artifactId>api</artifactId><version>1</version></dependency><dependency><groupId>g</groupId><artifactId>impl</artifactId><version>1</version><scope>runtime</scope></dependency><dependency><groupId>g</groupId><artifactId>opt</artifactId><version>1</version><optional>true</optional></dependency><dependency><groupId>g</groupId><artifactId>test</artifactId><version>1</version><scope>test</scope></dependency><dependency><groupId>g</groupId><artifactId>prov</artifactId><version>1</version><scope>provided</scope></dependency></dependencies></project>
    --- repo/g/lib/1/lib-1.jar
    lib
    --- repo/g/lib/1/lib-1-sources.jar
    libsources
    --- repo/g/bom/1/bom-1.pom
    <project><groupId>g</groupId><artifactId>bom</artifactId><version>1</version><packaging>pom</packaging><dependencyManagement><dependencies><dependency><groupId>g</groupId><artifactId>api</artifactId><version>2</version></dependency></dependencies></dependencyManagement></project>
    --- repo/g/droid/1/droid-1.pom
    <project><groupId>g</groupId><artifactId>droid</artifactId><version>1</version><packaging>aar</packaging></project>
    --- repo/g/droid/1/droid-1.jar
    droid
    --- build.toml
    plugins = ["jvm-ecosystem"]
    repositories = [{ maven = "repo" }]
    [configurations.compile]
    attributes = { "org.gradle.usage" = "java-api", "org.gradle.category" = "library" }
    [configurations.runtime]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.category" = "library" }
    [configurations.sources]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.category" = "documentation", "org.gradle.docstype" = "sources" }
    [configurations.javadoc]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.category" = "documentation", "org.gradle.docstype" = "javadoc" }
    [configurations.platform]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.category" = "platform" }
    [configurations.enforced]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.category" = "enforced-platform" }
    [configurations.plain]
    [configurations.droid]
    attributes = { "org.gradle.usage" = "java-runtime", "org.gradle.category" = "library" }
    [dependencies]
    compile = ["g:lib:1"]
    runtime = ["g:lib:1"]
    sources = ["g:lib:1"]
    javadoc = ["g:lib:1"]
    platform = ["g:bom:1"]
    enforced = ["g:bom:1"]
    plain = ["g:lib:1"]
    droid = ["g:droid:1"]
"#};

#[test]
fn pom_variants_derive_like_gradle() {
    let dir = unpack(DERIVED).expect("fixture unpacks");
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
    assert_fixture_snapshot!(DERIVED, format!("{report}\n{files}\n"));
}
