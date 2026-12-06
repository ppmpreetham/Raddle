use std::{fmt::Write, fs, path::Path};

use raddle_model::{Projects, StartParameter, load};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const LOCKING: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/maven-metadata.xml
    <metadata><versioning><versions><version>1</version><version>2</version></versions></versioning></metadata>
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- repo/g/a/1/a-1.jar
    a1
    --- repo/g/a/2/a-2.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>2</version></project>
    --- repo/g/a/2/a-2.jar
    a2
    --- repo/g/a/3/a-3.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>3</version></project>
    --- repo/g/a/3/a-3.jar
    a3
    --- repo/g/b/maven-metadata.xml
    <metadata><versioning><versions><version>1</version></versions></versioning></metadata>
    --- repo/g/b/1/b-1.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1</version></project>
    --- repo/g/b/1/b-1.jar
    b1
"#};

const BUILD: &str = r#"repositories = [{ maven = "repo" }]
[dependency-locking]
lock-all-configurations = true
[configurations.runtime]
[configurations.free.resolution-strategy]
dependency-locking = false
[dependencies]
runtime = ["g:a:+"]
free = ["g:b:1"]
"#;

fn resolve(dir: &Path, write: bool, update: &[&str]) -> String {
    let parameter = StartParameter::default().locks(write, update.iter().map(|&module| module.to_owned()).collect());
    let (build, _) = load(dir, parameter).expect("build loads");
    let configurations = build.configurations();
    configurations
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
        .join("\n")
}

fn lockfile(dir: &Path) -> String {
    fs::read_to_string(dir.join("gradle.lockfile")).unwrap_or_else(|_| "<none>\n".to_owned())
}

#[test]
fn dependency_locks_resolve_like_gradle() {
    let dir = unpack(LOCKING).expect("fixture unpacks");
    let root = dir.path();
    fs::write(root.join("build.toml"), BUILD).expect("build file is writable");
    let mut out = String::new();
    let mut step = |title: &str, text: String| writeln!(out, "## {title}\n{text}\n").expect("strings accept writes");
    step("unlocked", resolve(root, false, &[]));
    step("write", resolve(root, true, &[]));
    step("lockfile", lockfile(root));
    let listing = "<metadata><versioning><versions><version>1</version><version>2</version><version>3</version></versions></versioning></metadata>";
    fs::write(root.join("repo/g/a/maven-metadata.xml"), listing).expect("listing is writable");
    step("locked", resolve(root, false, &[]));
    step("update", resolve(root, false, &["g:a"]));
    step("lockfile after update", lockfile(root));
    fs::write(
        root.join("build.toml"),
        BUILD.replace(r#"runtime = ["g:a:+"]"#, r#"runtime = ["g:a:+", "g:b:1"]"#),
    )
    .expect("build file is writable");
    step("extra", resolve(root, false, &[]));
    fs::write(
        root.join("build.toml"),
        BUILD
            .replace(
                "lock-all-configurations = true",
                "lock-all-configurations = true\nlock-mode = \"strict\"",
            )
            .replace(
                "[configurations.runtime]",
                "[configurations.runtime]\n[configurations.other]",
            ),
    )
    .expect("build file is writable");
    step("strict", resolve(root, false, &[]));
    fs::write(root.join("gradle.lockfile"), "g:a:2=runtime=x\n").expect("lockfile is writable");
    step("invalid", resolve(root, false, &[]));
    fs::write(root.join("gradle.lockfile"), "g:a=runtime\n").expect("lockfile is writable");
    step("invalid notation", resolve(root, false, &[]));
    step("bad update", resolve(root, false, &["g"]));
    step("trailing separator", resolve(root, false, &["g:"]));
    let pinned = BUILD.replace(r#"runtime = ["g:a:+"]"#, r#"runtime = ["g:a:+", "g:b:+"]"#);
    fs::write(
        root.join("gradle.lockfile"),
        "g:a:2=runtime\ng:b:1=runtime\nempty=free\n",
    )
    .expect("lockfile is writable");
    fs::write(
        root.join("build.toml"),
        pinned.replace(
            "lock-all-configurations = true",
            "lock-all-configurations = true\nlock-mode = \"lenient\"",
        ),
    )
    .expect("build file is writable");
    step("lenient", resolve(root, false, &[]));
    fs::write(root.join("build.toml"), &pinned).expect("build file is writable");
    step("partial update", resolve(root, false, &["g:b"]));
    step("lockfile after partial update", lockfile(root));
    assert_fixture_snapshot!(
        LOCKING,
        out.replace(&*root.to_string_lossy(), "<dir>").replace('\\', "/")
    );
}
