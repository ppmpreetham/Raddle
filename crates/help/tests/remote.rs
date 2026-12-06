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
    let parameter = StartParameter::new(Some(home), [], Vec::new(), Vec::new()).offline(offline);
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
