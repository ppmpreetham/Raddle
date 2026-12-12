use std::{borrow::Cow, error::Error, fmt::Write, fs, io::Read, iter, num::NonZeroUsize, path::Path};

use raddle_exec::{LogLevel, Options, execute};
use raddle_model::{JavaTool, StartParameter, load};
use raddle_plan::plan;
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};
use zip::ZipArchive;

const OPTIONS: Options = Options {
    workers: NonZeroUsize::MIN,
    keep_going: false,
    rerun: false,
    log_level: LogLevel::Quiet,
    build_cache: None,
};

fn summary(dir: &Path, requested: &[&str], excluded: &[&str]) -> String {
    let (build, current) = load(dir, StartParameter::default()).expect("build loads");
    let plan = plan(&build, current, requested, excluded).expect("plan builds");
    let summary = execute(&build, &plan, OPTIONS).expect("history is writable");
    let statistics = summary.to_string();
    summary.into_failures().iter().fold(statistics, |mut out, failure| {
        let mut causes = iter::successors(failure.source(), |&cause| cause.source());
        let written = write!(out, "\n{failure}").and_then(|()| causes.try_for_each(|cause| write!(out, "\n> {cause}")));
        written.map_or_else(|_| String::new(), |()| out)
    })
}

fn normalized(dir: &Path, text: &str) -> String {
    let root = dunce::canonicalize(dir).expect("fixture dir resolves");
    let root = root.to_string_lossy();
    let (build, _) = load(dir, StartParameter::default()).expect("build loads");
    let javadoc = build
        .toolchain()
        .map(|toolchain| toolchain.tool(JavaTool::Javadoc).to_string_lossy().into_owned());
    let text = javadoc.map_or_else(|| text.to_owned(), |javadoc| text.replace(&javadoc, "<javadoc>"));
    text.replace("\r\n", "\n")
        .replace(&root.replace('\\', "\\\\"), "<dir>")
        .replace(&*root, "<dir>")
        .replace("\\\\", "/")
        .replace('\\', "/")
        .replace(';', ":")
}

fn entries(archive: &Path) -> String {
    ZipArchive::new(fs::File::open(archive).expect("archive opens"))
        .and_then(|zip| {
            zip.file_names()
                .map(|name| name.map(Cow::into_owned))
                .collect::<Result<Vec<_>, _>>()
        })
        .expect("archive reads")
        .join(" ")
}

const LIBRARY: &str = indoc! {r#"
    --- settings.toml
    name = "app"
    include = ["lib"]
    --- lib/build.toml
    plugins = ["java"]
    version = "1.0"
    --- lib/src/main/java/lib/Greeting.java
    package lib;

    public final class Greeting {
        public static String text() {
            return "hello";
        }
    }
    --- build.toml
    plugins = ["java"]
    [dependencies]
    implementation = [{ project = ":lib" }]
    --- src/main/java/app/Main.java
    package app;

    public final class Main {
        public static void main(String[] args) {
            System.out.println(lib.Greeting.text());
        }
    }
    --- src/main/resources/app.properties
    name=app
    --- src/main/resources/META-INF/MANIFEST.MF
    Ignored: true
"#};

#[test]
fn java_plugin_compiles_and_jars_like_gradle() {
    let dir = unpack(LIBRARY).expect("fixture unpacks");
    let built = summary(dir.path(), &["build"], &[]);
    let arguments = fs::read_to_string(dir.path().join("build/tmp/compileJava/java-compiler-args.txt"))
        .expect("arguments are written");
    let root = dir.path().to_string_lossy().replace('\\', "\\\\");
    let arguments = arguments.replace(&root, "<dir>").replace("\\\\", "/");
    let version = arguments.lines().nth(1).unwrap_or_default().to_owned();
    let arguments = arguments.replace(&format!("\n{version}\n"), "\n<version>\n");
    let mut manifest = String::new();
    ZipArchive::new(fs::File::open(dir.path().join("build/libs/app.jar")).expect("jar opens"))
        .expect("jar reads")
        .by_name("META-INF/MANIFEST.MF")
        .expect("manifest exists")
        .read_to_string(&mut manifest)
        .expect("manifest reads");
    let unchanged = summary(dir.path(), &["build"], &[]);
    let out = [
        built,
        arguments,
        format!("app.jar: {}", entries(&dir.path().join("build/libs/app.jar"))),
        format!(
            "lib-1.0.jar: {}",
            entries(&dir.path().join("lib/build/libs/lib-1.0.jar"))
        ),
        format!("manifest: {manifest:?}"),
        unchanged,
    ];
    assert_fixture_snapshot!(LIBRARY, out.join("\n"));
}

const BROKEN: &str = indoc! {r#"
    --- build.toml
    plugins = ["java"]
    [tasks.compileJava]
    options = { compiler-args = ["-Xlint:all"] }
    [tasks.compileTestJava]
    options = { compiler-args = ["-J-Xmx1g"] }
    --- src/main/java/Broken.java
    class Broken { int x = ; }
    --- src/test/java/Test.java
    class Test {}
"#};

#[test]
fn compiler_failures_and_rejected_arguments_fail_like_gradle() {
    let dir = unpack(BROKEN).expect("fixture unpacks");
    let compile = summary(dir.path(), &["compileJava"], &[]);
    let rejected = summary(dir.path(), &["compileTestJava"], &["compileJava"]);
    let empty = summary(dir.path(), &["processResources"], &[]);
    assert_fixture_snapshot!(
        BROKEN,
        [compile, rejected, format!("processResources [{empty}]")].join("\n")
    );
}

const STALE: &str = indoc! {r#"
    --- build.toml
    plugins = ["java"]
    --- src/main/java/One.java
    class One {}
    --- src/main/java/Two.java
    class Two {}
"#};

#[test]
fn compile_deletes_only_its_previous_outputs_like_gradle() {
    let dir = unpack(STALE).expect("fixture unpacks");
    let classes = dir.path().join("build/classes/java/main");
    let first = summary(dir.path(), &["compileJava"], &[]);
    fs::write(classes.join("Foreign.txt"), "kept").expect("foreign file is written");
    fs::remove_file(dir.path().join("src/main/java/Two.java")).expect("source is removable");
    let second = summary(dir.path(), &["compileJava"], &[]);
    let mut left = fs::read_dir(&classes)
        .expect("classes are listed")
        .map(|entry| entry.expect("entry reads").file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    left.sort_unstable();
    assert_fixture_snapshot!(STALE, format!("{first}\n{second}\n{left:?}"));
}

const COMPATIBILITY: &str = indoc! {r#"
    --- settings.toml
    name = "compat"
    --- build.toml
    plugins = ["java"]
    [java]
    source-compatibility = 10
    target-compatibility = "11"
    [tasks.compileTestJava]
    options = { release = 17 }
    --- src/main/java/Main.java
    public final class Main {}
    --- src/test/java/MainTest.java
    final class MainTest {
        Main main;
    }
"#};

#[test]
fn release_and_compatibility_reach_javac_and_jvm_attributes_like_gradle() {
    let dir = unpack(COMPATIBILITY).expect("fixture unpacks");
    let (build, current) = load(dir.path(), StartParameter::default()).expect("build loads");
    let configurations = build.configurations();
    let attributes = configurations.of(current).filter_map(|id| {
        let configuration = configurations.get(id);
        configuration
            .attributes()
            .iter()
            .find(|(name, _)| name == "org.gradle.jvm.version")
            .map(|(_, value)| format!("{}: {value:?}", configuration.name()))
    });
    let built = summary(dir.path(), &["compileTestJava"], &[]);
    let arguments = ["compileJava", "compileTestJava"].map(|task| {
        let file = dir.path().join("build/tmp").join(task).join("java-compiler-args.txt");
        normalized(dir.path(), &fs::read_to_string(file).expect("arguments are written"))
    });
    let out = attributes.chain([built]).chain(arguments).collect::<Vec<_>>();
    assert_fixture_snapshot!(COMPATIBILITY, out.join("\n"));
}

const RELEASE_TWICE: &str = indoc! {r#"
    --- build.toml
    plugins = ["java"]
    [tasks.compileJava]
    options = { release = 17, compiler-args = ["--release", "17"] }
    --- src/main/java/Main.java
    class Main {}
"#};

const UNKNOWN_VERSION: &str = indoc! {r#"
    --- build.toml
    plugins = ["java"]
    [java]
    source-compatibility = "x"
"#};

const WITHOUT_JAVA: &str = indoc! {r#"
    --- build.toml
    plugins = ["base"]
    [java]
    target-compatibility = 17
"#};

#[test]
fn java_extension_and_release_errors_match_gradle() {
    let fixtures = [RELEASE_TWICE, UNKNOWN_VERSION, WITHOUT_JAVA];
    let out = fixtures.map(|fixture| {
        let dir = unpack(fixture).expect("fixture unpacks");
        load(dir.path(), StartParameter::default()).map_or_else(
            |error| error.to_string(),
            |_| summary(dir.path(), &["compileJava"], &[]),
        )
    });
    assert_fixture_snapshot!(&fixtures.join("\n"), out.join("\n"));
}

const DOCUMENTED: &str = indoc! {r#"
    --- settings.toml
    name = "docs"
    --- gradle.properties
    version = 1.0
    --- build.toml
    plugins = ["java"]
    [java]
    with-javadoc-jar = true
    with-sources-jar = true
    --- src/main/java/docs/Greeting.java
    package docs;

    /** Greets the caller. */
    public final class Greeting {
        private Greeting() {}

        /** Returns the greeting. @return the greeting */
        public static String text() {
            return "hello";
        }
    }
    --- src/main/resources/docs.properties
    name=docs
"#};

#[test]
fn javadoc_and_documentation_jars_run_like_gradle() {
    let dir = unpack(DOCUMENTED).expect("fixture unpacks");
    let built = summary(dir.path(), &["assemble"], &[]);
    let options =
        fs::read_to_string(dir.path().join("build/tmp/javadoc/javadoc.options")).expect("options are written");
    let javadoc = entries(&dir.path().join("build/libs/docs-1.0-javadoc.jar"));
    let unchanged = summary(dir.path(), &["javadoc"], &[]);
    let out = [
        built,
        normalized(dir.path(), &options),
        format!(
            "documented: {}",
            javadoc.split(' ').any(|entry| entry == "docs/Greeting.html")
        ),
        format!(
            "docs-1.0-sources.jar: {}",
            entries(&dir.path().join("build/libs/docs-1.0-sources.jar"))
        ),
        unchanged,
    ];
    assert_fixture_snapshot!(DOCUMENTED, out.join("\n"));
}

const UNDOCUMENTED: &str = indoc! {r#"
    --- build.toml
    plugins = ["java"]
    [tasks.javadoc]
    title = ""
    --- src/main/java/Broken.java
    /** See {@link Missing}. */
    public final class Broken {}
"#};

#[test]
fn javadoc_failures_name_the_options_file_like_gradle() {
    let dir = unpack(UNDOCUMENTED).expect("fixture unpacks");
    let failed = summary(dir.path(), &["javadoc"], &[]);
    let options =
        fs::read_to_string(dir.path().join("build/tmp/javadoc/javadoc.options")).expect("options are written");
    let out = [failed, options].map(|text| normalized(dir.path(), &text));
    assert_fixture_snapshot!(UNDOCUMENTED, out.join("\n"));
}

const APPLICATION: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    include = ["lib"]
    --- lib/build.toml
    plugins = ["java"]
    version = "1.0"
    --- lib/src/main/java/lib/Greeting.java
    package lib;

    public final class Greeting {
        public static String text() {
            return "hello";
        }
    }
    --- build.toml
    plugins = ["application"]
    [application]
    main-class = "app.Main"
    application-default-jvm-args = ["-Dsuffix=!", "-Dtricky=a'b\"c$d`e%f\\\"g"]
    [dependencies]
    implementation = [{ project = ":lib" }]
    [tasks.run]
    args = ["world"]
    --- src/main/java/app/Main.java
    package app;

    import java.nio.file.Files;
    import java.nio.file.Path;

    public final class Main {
        public static void main(String[] args) throws Exception {
            String text = lib.Greeting.text() + " " + args[0] + System.getProperty("suffix");
            Files.writeString(Path.of("ran.txt"), text + " " + System.getProperty("tricky"));
        }
    }
"#};

#[test]
fn application_plugin_runs_and_writes_start_scripts_like_gradle() {
    let dir = unpack(APPLICATION).expect("fixture unpacks");
    let ran = summary(dir.path(), &["run"], &[]);
    let output = fs::read_to_string(dir.path().join("ran.txt")).expect("the application ran");
    let scripts = summary(dir.path(), &["startScripts"], &[]);
    let unix = fs::read_to_string(dir.path().join("build/scripts/demo")).expect("unix script is written");
    let windows = fs::read_to_string(dir.path().join("build/scripts/demo.bat")).expect("windows script is written");
    let unchanged = summary(dir.path(), &["startScripts"], &[]);
    let out = [
        ran,
        output,
        scripts,
        unchanged,
        format!(
            "windows script uses CRLF: {}",
            !windows.replace("\r\n", "").contains('\n')
        ),
        unix,
        windows.replace("\r\n", "\n"),
    ];
    assert_fixture_snapshot!(APPLICATION, out.join("\n"));
}

const UNNAMED: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- build.toml
    plugins = ["application"]
"#};

#[test]
fn run_without_main_class_fails_like_gradle() {
    let dir = unpack(UNNAMED).expect("fixture unpacks");
    assert_fixture_snapshot!(UNNAMED, summary(dir.path(), &["run"], &[]));
}
