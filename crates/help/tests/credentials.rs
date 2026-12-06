use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    thread,
};

use raddle_model::{Projects, StartParameter, load};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};

const CREDENTIALS: &str = indoc! {r#"
    --- settings.toml
    name = "demo"
    --- served/basic/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- served/basic/g/a/1/a-1.jar
    a
    --- served/token/g/a/1/a-1.pom
    <project><groupId>g</groupId><artifactId>a</artifactId><version>1</version></project>
    --- served/token/g/a/1/a-1.jar
    a
"#};

const BASIC: &str = "authorization: basic dxnlcjpwyxnz";
const TOKEN: &str = "x-token: secret";

fn respond(root: &Path, request: &[String]) -> Vec<u8> {
    let path = request
        .first()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .trim_start_matches('/');
    let required = if path.starts_with("basic/") {
        Some(BASIC)
    } else if path.starts_with("token/") {
        Some(TOKEN)
    } else {
        None
    };
    if required.is_some_and(|required| !request.iter().any(|line| line.to_lowercase() == required)) {
        return b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
    }
    match fs::read(root.join(path)) {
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
    }
}

fn serve(root: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port is free");
    let address = listener.local_addr().expect("listener has an address");
    thread::spawn(move || {
        listener.incoming().flatten().for_each(|mut stream| {
            let request = BufReader::new(&stream)
                .lines()
                .map_while(Result::ok)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>();
            stream.write_all(&respond(&root, &request)).ok();
        });
    });
    format!("http://{address}/")
}

fn resolve(dir: &Path, repository: &str, properties: &str) -> String {
    fs::write(
        dir.join("build.toml"),
        format!("repositories = [{repository}]\n[configurations.runtime]\n[dependencies]\nruntime = [\"g:a:1\"]\n"),
    )
    .expect("build file is writable");
    fs::write(dir.join("gradle.properties"), properties).expect("properties are writable");
    let home = dir.join("home");
    fs::remove_dir_all(&home).ok();
    let parameter = StartParameter::new(Some(&home), [], Vec::new(), Vec::new());
    let (build, _) = load(dir, parameter).expect("build loads");
    let configurations = build.configurations();
    configurations
        .of(Projects::ROOT)
        .map(|id| match raddle_deps::files(&build, id) {
            Ok(files) => format!("{} files", files.len()),
            Err(error) => std::iter::successors(std::error::Error::source(&error), |&cause| cause.source())
                .fold(error.to_string(), |message, cause| format!("{message}\n> {cause}")),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn repository_credentials_authenticate_like_gradle() {
    let dir = unpack(CREDENTIALS).expect("fixture unpacks");
    let url = serve(dir.path().join("served"));
    let cases = [
        (
            "explicit password",
            format!(
                r#"{{ maven = {{ url = "{url}basic", credentials = {{ username = "user", password = "pass" }} }} }}"#
            ),
            "",
        ),
        (
            "password properties",
            format!(r#"{{ maven = {{ url = "{url}basic", name = "corp", credentials = "password" }} }}"#),
            "corpUsername=user\ncorpPassword=pass\n",
        ),
        (
            "default name",
            format!(r#"{{ maven = {{ url = "{url}basic", credentials = "password" }} }}"#),
            "mavenUsername=user\nmavenPassword=pass\n",
        ),
        (
            "missing properties",
            format!(r#"{{ maven = {{ url = "{url}basic", name = "corp", credentials = "password" }} }}"#),
            "corpUsername=user\n",
        ),
        (
            "invalid identity",
            format!(r#"{{ maven = {{ url = "{url}basic", name = "my-repo", credentials = "password" }} }}"#),
            "",
        ),
        (
            "header",
            format!(
                r#"{{ maven = {{ url = "{url}token", credentials = {{ header = "X-Token", value = "secret" }} }} }}"#
            ),
            "",
        ),
        (
            "header properties",
            format!(r#"{{ maven = {{ url = "{url}token", name = "tokens", credentials = "header" }} }}"#),
            "tokensAuthHeaderName=X-Token\ntokensAuthHeaderValue=secret\n",
        ),
        (
            "second maven name",
            format!(r#"{{ maven = "libs" }}, {{ maven = {{ url = "{url}basic", credentials = "password" }} }}"#),
            "maven2Username=user\nmaven2Password=pass\n",
        ),
        (
            "credentials stay with their repository",
            format!(
                r#"{{ maven = {{ url = "{url}b", credentials = {{ username = "user", password = "pass" }} }} }}, {{ maven = "{url}basic" }}"#
            ),
            "",
        ),
        (
            "wrong password",
            format!(
                r#"{{ maven = {{ url = "{url}basic", credentials = {{ username = "user", password = "nope" }} }} }}"#
            ),
            "",
        ),
    ];
    let out = cases
        .iter()
        .map(|(title, repository, properties)| format!("## {title}\n{}", resolve(dir.path(), repository, properties)))
        .collect::<Vec<_>>()
        .join("\n")
        .replace(&url, "<url>/");
    assert_fixture_snapshot!(CREDENTIALS, out);
}
