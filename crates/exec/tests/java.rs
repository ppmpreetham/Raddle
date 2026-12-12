use std::{borrow::Cow, error::Error, fmt::Write, fs, io::Read, iter, num::NonZeroUsize, path::Path};

use raddle_exec::{LogLevel, Options, execute};
use raddle_model::{StartParameter, load};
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
        format!("windows script uses CRLF: {}", !windows.replace("\r\n", "").contains('\n')),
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
