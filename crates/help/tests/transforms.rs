use std::{fs, io::Write, path::Path};

use raddle_model::{Build, Projects, StartParameter, load};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};
use zip::{ZipWriter, write::SimpleFileOptions};

const UNZIP: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [[transforms]]
    from = { artifactType = "zip" }
    to = { artifactType = "unzipped" }
    unzip = true
    [[transforms]]
    from = { artifactType = "zip" }
    to = { artifactType = "broken" }
    command = ["raddle-no-such-program", "{input}", "{output}"]
    [configurations.unzipped]
    attributes = { artifactType = "unzipped" }
    [configurations.plain]
    [configurations.broken]
    attributes = { artifactType = "broken" }
    [dependencies]
    unzipped = ["g:a:1@zip"]
    plain = ["g:a:1@zip"]
    broken = ["g:a:1@zip"]
"#};

const SELECTION: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- repo/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- build.toml
    repositories = [{ maven = "repo" }]
    [[transforms]]
    from = { artifactType = "zip" }
    to = { artifactType = "extracted" }
    unzip = true
    [[transforms]]
    from = { artifactType = "extracted" }
    to = { artifactType = "listed" }
    command = ["first", "{input}", "{output}"]
    [[transforms]]
    from = { artifactType = "extracted", usage = "any" }
    to = { artifactType = "listed" }
    command = ["second", "{input}", "{output}"]
    [configurations.ambiguous]
    attributes = { artifactType = "listed" }
    [configurations.unknown]
    attributes = { artifactType = "classes" }
    [dependencies]
    ambiguous = ["g:a:1@zip"]
    unknown = ["g:a:1@zip"]
"#};

fn archive(path: &Path) {
    let mut zip = ZipWriter::new(fs::File::create(path).expect("archive is created"));
    let options = SimpleFileOptions::default();
    zip.add_directory("lib/", options).expect("directory is added");
    zip.start_file("lib/x.txt", options).expect("entry starts");
    zip.write_all(b"x").expect("entry is written");
    zip.start_file("y.txt", options).expect("entry starts");
    zip.write_all(b"y").expect("entry is written");
    zip.finish().expect("archive is finished");
}

fn listed(path: &Path) -> String {
    if !path.is_dir() {
        return path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    }
    let mut files = walk(path, path);
    files.sort();
    format!(
        "{}/ [{}]",
        path.file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
        files.join(", ")
    )
}

fn walk(root: &Path, dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .expect("output is listed")
        .flat_map(|entry| {
            let path = entry.expect("entry is read").path();
            if path.is_dir() {
                walk(root, &path)
            } else {
                let relative = path.strip_prefix(root).expect("entry is inside the output");
                vec![relative.to_string_lossy().replace('\\', "/")]
            }
        })
        .collect()
}

fn resolved(build: &Build) -> String {
    let configurations = build.configurations();
    configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(build, id) {
            Ok(files) => {
                let names = files
                    .iter()
                    .filter_map(|file| match file {
                        raddle_deps::File::Path(path) => Some(listed(path)),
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

#[test]
fn unzip_transform_extracts_like_gradle() {
    let dir = unpack(UNZIP).expect("fixture unpacks");
    archive(&dir.path().join("repo/g/a/1/a-1.zip"));
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    let output = resolved(&build)
        .replace(&*root.to_string_lossy(), "<dir>")
        .replace(&*dir.path().to_string_lossy(), "<dir>")
        .replace('\\', "/");
    assert_fixture_snapshot!(UNZIP, format!("{output}\n"));
}

#[test]
fn transform_chains_are_selected_like_gradle() {
    let dir = unpack(SELECTION).expect("fixture unpacks");
    archive(&dir.path().join("repo/g/a/1/a-1.zip"));
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    assert_fixture_snapshot!(SELECTION, format!("{}\n", resolved(&build)));
}

#[test]
fn transform_registrations_are_validated_like_gradle() {
    let dir = unpack(indoc! {r#"
        --- settings.toml
        name = "demo"
        --- build.toml
        [[transforms]]
        from = { usage = "any" }
        to = { artifactType = "unzipped" }
        unzip = true
    "#})
    .expect("fixture unpacks");
    let error = load(dir.path(), StartParameter::default()).expect_err("registration is rejected");
    assert!(
        format!("{error:?}").contains("Each 'to' attribute must be included as a 'from' attribute."),
        "{error:?}"
    );
}
