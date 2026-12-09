use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    thread,
};

use raddle_model::{Projects, StartParameter, load};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const REMOTE: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- served/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version>
      <dependencies>
        <dependency><groupId>g</groupId><artifactId>b</artifactId><version>[1,2)</version></dependency>
        <dependency><groupId>g</groupId><artifactId>p</artifactId><version>1</version></dependency>
      </dependencies>
    </project>
    --- served/g/p/1/p-1.pom
    <project><groupId>g</groupId><artifactId>p</artifactId><version>1</version><packaging>pom</packaging></project>
    --- served/g/broken/maven-metadata.xml
    <metadata><versioning>
    --- served/g/a/1/a-1.jar
    a
    --- served/g/b/maven-metadata.xml
    <metadata><versioning><versions><version>1.0</version><version>1.5</version></versions></versioning></metadata>
    --- served/g/b/1.5/b-1.5.pom
    <project><groupId>g</groupId><artifactId>b</artifactId><version>1.5</version></project>
    --- served/g/b/1.5/b-1.5.jar
    b
"#};

fn serve(root: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port is free");
    let address = listener.local_addr().expect("listener has an address");
    thread::spawn(move || {
        listener.incoming().flatten().for_each(|mut stream| {
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).ok();
            let path = line.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/');
            let response = match fs::read(root.join(path)) {
                Ok(body) => [
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes(),
                    body,
                ]
                .concat(),
                Err(_) => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
            };
            stream.write_all(&response).ok();
        });
    });
    format!("http://{address}/")
}

fn resolve(dir: &Path, home: &Path, offline: bool) -> String {
    resolved(dir, home, (offline, false))
}

fn resolved(dir: &Path, home: &Path, (offline, refresh): (bool, bool)) -> String {
    let parameter = StartParameter::new(Some(home), [], Vec::new(), Vec::new()).offline(offline, refresh);
    let (build, _) = load(dir, parameter).expect("build loads");
    let configurations = build.configurations();
    configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(files) => files
                .iter()
                .map(|file| match file {
                    raddle_deps::File::Path(path) => path
                        .strip_prefix(home)
                        .map_or_default(|path| path.components().count().to_string()),
                    raddle_deps::File::Pattern(..) => String::new(),
                })
                .collect::<Vec<_>>()
                .join(" "),
            Err(error) => std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}")),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn remote_repositories_cache_files_like_gradle() {
    let dir = unpack(REMOTE).expect("fixture unpacks");
    let url = serve(dir.path().join("served"));
    fs::write(
        dir.path().join("build.toml"),
        format!(
            "repositories = [{{ maven = \"{url}\" }}]\n[configurations.runtime]\n[configurations.broken]\n[dependencies]\nruntime = [\"g:a:1\"]\nbroken = [\"g:broken:+\"]\n"
        ),
    )
    .expect("build file is writable");
    let home = dir.path().join("home");
    let online = resolve(dir.path(), &home, false);
    let offline = resolve(dir.path(), &home, true);
    let cold = resolve(dir.path(), &dir.path().join("cold"), true).replace(&url, "<url>/");
    let online = online.replace(&url, "<url>/");
    let offline = offline.replace(&url, "<url>/");
    let cached = home.join("caches/modules-2/files-2.1/g/a/1");
    let stored = fs::read_dir(&cached)
        .expect("cache holds the module")
        .flatten()
        .flat_map(|entry| fs::read_dir(entry.path()).into_iter().flatten().flatten())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(" ");
    assert_fixture_snapshot!(
        REMOTE,
        format!("online: {online}\noffline: {offline}\nstored: {stored}\ncold: {cold}\n")
    );
}

const CONTENT: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- first/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- first/g/a/1/a-1.jar
    a
    --- first/h/b/1/b-1.pom
    <project><groupId>h</groupId><artifactId>b</artifactId><version>1</version></project>
    --- first/h/b/1/b-1.jar
    b
    --- first/x/c/1/c-1.pom
    <project><groupId>x</groupId><artifactId>c</artifactId><version>1</version></project>
    --- first/x/c/1/c-1.jar
    c
    --- first/s/d/1.0-SNAPSHOT/d-1.0-SNAPSHOT.pom
    <project><groupId>s</groupId><artifactId>d</artifactId><version>1.0-SNAPSHOT</version></project>
    --- first/s/d/1.0-SNAPSHOT/d-1.0-SNAPSHOT.jar
    d
    --- second/x/c/1/c-1.pom
    <project><groupId>x</groupId><artifactId>c</artifactId><version>1</version></project>
    --- second/x/c/1/c-1.jar
    c
    --- third/h/b/1/b-1.pom
    <project><groupId>h</groupId><artifactId>b</artifactId><version>1</version></project>
    --- third/h/b/1/b-1.jar
    b
    --- build.toml
    [[repositories]]
    maven = { url = "first", name = "first", maven-content = "releases-only", content = { include = { group = ["g", "x", "s"] }, only-for-configurations = ["grouped", "exclusive", "snapshot"] } }
    [[repositories]]
    maven = { url = "second", name = "second" }
    [[repositories]]
    maven = { url = "third", name = "third" }
    [[exclusive-content]]
    repositories = ["second"]
    filter = { group = ["x"] }
    [configurations.grouped]
    [configurations.exclusive]
    [configurations.snapshot]
    [configurations.skipped]
    [dependencies]
    grouped = ["g:a:1", "h:b:1"]
    exclusive = ["x:c:1"]
    snapshot = ["s:d:1.0-SNAPSHOT"]
    skipped = ["g:a:1"]
"#};

#[test]
fn repository_content_filters_like_gradle() {
    let dir = unpack(CONTENT).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    let configurations = build.configurations();
    let files = configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(files) => {
                let names = files
                    .iter()
                    .filter_map(|file| match file {
                        raddle_deps::File::Path(path) => Some(path.display().to_string()),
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
        .replace(&*root.to_string_lossy(), "<dir>")
        .replace(&*dir.path().to_string_lossy(), "<dir>")
        .replace('\\', "/");
    assert_fixture_snapshot!(CONTENT, format!("{files}\n"));
}

#[test]
fn invalid_content_regexes_fail_when_the_build_loads() {
    let dir = unpack(indoc! {r#"
        --- settings.toml
        name = "demo"
        --- build.toml
        [[repositories]]
        maven = { url = "repo", content = { include = { group-by-regex = ["(unclosed"] } } }
    "#})
    .expect("fixture unpacks");
    let error = load(dir.path(), StartParameter::default()).expect_err("the regex is rejected");
    assert!(format!("{error:?}").contains("unclosed group"), "{error:?}");
}

#[test]
fn excluded_modules_match_literally_like_gradle() {
    let dir = unpack(indoc! {r#"
        --- settings.toml
        name = "demo"
        --- build.toml
        [[repositories]]
        maven = { url = "repo", content = { exclude = { module = [{ group = "org.c++", module = "lib" }] } } }
    "#})
    .expect("fixture unpacks");
    load(dir.path(), StartParameter::default()).expect("a literal exclude is not compiled as a regex");
}

const REFRESH: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- served/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- served/g/a/1/a-1.jar
    first
    --- served/g/d/maven-metadata.xml
    <metadata><versioning><versions><version>1</version></versions></versioning></metadata>
    --- served/g/d/1/d-1.pom
    <project><groupId>g</groupId><artifactId>d</artifactId><version>1</version></project>
    --- served/g/d/1/d-1.jar
    d1
    --- served/g/d/2/d-2.pom
    <project><groupId>g</groupId><artifactId>d</artifactId><version>2</version></project>
    --- served/g/d/2/d-2.jar
    d2
    --- served/g/s/1-SNAPSHOT/s-1-SNAPSHOT.pom
    <project><groupId>g</groupId><artifactId>s</artifactId><version>1-SNAPSHOT</version></project>
    --- served/g/s/1-SNAPSHOT/s-1-SNAPSHOT.jar
    s1
"#};

fn contents(dir: &Path, home: &Path, network: (bool, bool)) -> String {
    resolved(dir, home, network);
    let parameter = StartParameter::new(Some(home), [], Vec::new(), Vec::new()).offline(true, false);
    let (build, _) = load(dir, parameter).expect("build loads");
    let configurations = build.configurations();
    configurations
        .of(Projects::ROOT)
        .map(|id| {
            let files = raddle_deps::files(&build, id).expect("configuration resolves from the cache");
            let read = files
                .iter()
                .filter_map(|file| match file {
                    raddle_deps::File::Path(path) => fs::read_to_string(path).ok(),
                    raddle_deps::File::Pattern(..) => None,
                })
                .map(|text| text.trim().to_owned())
                .collect::<Vec<_>>()
                .join(" ");
            format!("{}: {read}", configurations.get(id).name())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn refresh_and_cache_timeouts_revalidate_like_gradle() {
    let dir = unpack(REFRESH).expect("fixture unpacks");
    let url = serve(dir.path().join("served"));
    let served = dir.path().join("served");
    fs::write(
        dir.path().join("build.toml"),
        format!(
            "repositories = [{{ maven = \"{url}\" }}]\n[configurations.fixed]\n[configurations.dynamic.resolution-strategy]\ncache-dynamic-versions-for = \"0s\"\n[configurations.snapshot.resolution-strategy]\ncache-changing-modules-for = \"0s\"\n[dependencies]\nfixed = [\"g:a:1\"]\ndynamic = [\"g:d:+\"]\nsnapshot = [\"g:s:1-SNAPSHOT\"]\n"
        ),
    )
    .expect("build file is writable");
    let home = dir.path().join("home");
    let first = contents(dir.path(), &home, (false, false));
    fs::write(served.join("g/a/1/a-1.jar"), "second").expect("jar is writable");
    fs::write(
        served.join("g/d/maven-metadata.xml"),
        "<metadata><versioning><versions><version>1</version><version>2</version></versions></versioning></metadata>",
    )
    .expect("listing is writable");
    fs::write(served.join("g/s/1-SNAPSHOT/s-1-SNAPSHOT.jar"), "s2").expect("snapshot is writable");
    let cached = contents(dir.path(), &home, (false, false));
    let refreshed = contents(dir.path(), &home, (false, true));
    let jar = home.join("caches/modules-2/files-2.1/g/a/1");
    let count = || fs::read_dir(&jar).map_or(0, Iterator::count);
    let before = count();
    let hash = fs::read_dir(&jar)
        .expect("cache holds the jar")
        .flatten()
        .filter(|entry| entry.path().join("a-1.jar").is_file())
        .max_by_key(|entry| entry.metadata().and_then(|metadata| metadata.modified()).ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .expect("the jar is cached");
    fs::write(served.join("g/a/1/a-1.jar.sha1"), &hash).expect("checksum is writable");
    let unchanged = contents(dir.path(), &home, (false, true));
    let after = count();
    assert_fixture_snapshot!(
        REFRESH,
        format!(
            "first: {first}\ncached: {cached}\nrefreshed: {refreshed}\nunchanged: {unchanged}\nhash directories: {before} -> {after}\n"
        )
    );
}
