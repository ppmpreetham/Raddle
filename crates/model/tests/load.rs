use raddle_model::{Build, ProjectId, Relation, StartParameter, load};
use raddle_testing::{assert_fixture_snapshot, indoc, unpack};
use strum::IntoEnumIterator;

fn render(fixture: &str, start: &str) -> String {
    let dir = unpack(fixture).expect("fixture unpacks");
    let root = dunce::canonicalize(dir.path()).expect("fixture dir exists");
    let out = match load(&dir.path().join(start), StartParameter::default()) {
        Ok((build, current)) => describe(&build, current),
        Err(error) => format!("error: {error}"),
    };
    out.replace(&*root.to_string_lossy(), "<dir>")
}

fn describe(build: &Build, current: ProjectId) -> String {
    let projects = build.projects();
    let header = format!("current: {}\n", projects.path(current));
    let projects = projects
        .ids()
        .map(|id| format!("{} ({})\n", projects.path(id), projects.display(id)));
    let tasks = build.tasks().ids().map(|task| {
        let related = Relation::iter().flat_map(|relation| {
            build
                .tasks()
                .related(task, relation)
                .iter()
                .map(move |&other| format!(" {relation:?}={}", build.tasks().path(other)))
        });
        format!("{}{}\n", build.tasks().path(task), related.collect::<String>())
    });
    header + &projects.chain(tasks).collect::<String>()
}

#[test]
fn projects_and_tasks_follow_gradle_order() {
    let fixture = indoc! {r#"
        --- settings.toml
        name = "demo"
        include = ["B", "a", "a-b:c", ":a:c", "", ":"]
        --- B/build.toml
        --- build.toml
        [tasks.zeta]
        [tasks.Alpha]
        --- a/build.toml
        [tasks.x]
        --- a-b/c/build.toml
        [tasks.x]
        depends-on = [":a:x", "x", ":a:c:x"]
        --- a/c/build.toml
        [tasks.x]
        finalized-by = [":zeta"]
        must-run-after = ["::a::x"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn relative_paths_resolve_against_the_declaring_project() {
    let fixture = indoc! {r#"
        --- settings.toml
        name = "app"
        include = ["lib", "lib:util"]
        --- lib/build.toml
        [tasks.compile]
        depends-on = ["util:compile", "check", ":lib:util:check"]
        [tasks.check]
        --- lib/util/build.toml
        [tasks.compile]
        [tasks.check]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "lib"));
}

#[test]
fn unknown_task_names_the_target_project() {
    let fixture = indoc! {r#"
        --- settings.toml
        include = ["lib"]
        --- build.toml
        [tasks.build]
        depends-on = ["lib:missing"]
        --- lib/build.toml
        [tasks.compile]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn unknown_project_is_reported() {
    let fixture = indoc! {r#"
        --- settings.toml
        --- build.toml
        [tasks.build]
        depends-on = [":nope:build"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn root_path_is_not_a_task_path() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.build]
        depends-on = [":"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn task_names_are_validated() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks."lib:x"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn project_names_are_validated() {
    let fixture = indoc! {r#"
        --- settings.toml
        include = ["a::b"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn empty_command_is_rejected() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.run]
        command = [""]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn file_patterns_are_validated() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.run]
        inputs = ["src/[a"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn directory_outside_the_build_is_rejected() {
    let fixture = indoc! {r#"
        --- settings.toml
        name = "demo"
        --- other/readme.txt
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, "other"));
}

#[test]
fn directory_without_build_is_rejected() {
    let fixture = indoc! {"
        --- readme.txt
    "};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn project_directories_must_exist() {
    let fixture = indoc! {r#"
        --- settings.toml
        include = ["missing"]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn build_src_is_reserved() {
    let fixture = indoc! {r#"
        --- settings.toml
        include = ["buildSrc"]
        --- buildSrc/build.toml
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn task_types_check_their_properties_like_gradle() {
    let fixtures = [
        indoc! {r#"
            --- build.toml
            [tasks.clean]
            type = "Delete"
            into = "out"
        "#},
        indoc! {r#"
            --- settings.toml
            name = "demo"
            --- build.toml
            [tasks.copy]
            type = "Copy"
            from = ["src"]
        "#},
        indoc! {r#"
            --- build.toml
            [tasks.lifecycle]
            delete = ["out"]
        "#},
    ];
    let out = fixtures.map(|fixture| render(fixture, "")).join("\n");
    assert_fixture_snapshot!(fixtures.join("\n"), out);
}

#[test]
fn task_types_imply_their_roles() {
    let fixture = indoc! {r#"
        --- build.toml
        [tasks.clean]
        type = "Delete"
        delete = ["out"]
        [tasks.copy]
        type = "Copy"
        from = ["src"]
        into = "out/copy"
        [tasks.dist]
        type = "Zip"
        from = ["out/copy"]
        archive = "out/dist.zip"
        [tasks.run]
        command = ["rustc", "--version"]
    "#};
    let dir = unpack(fixture).expect("fixture unpacks");
    let (build, _) = load(dir.path(), StartParameter::default()).expect("build loads");
    let tasks = build.tasks();
    let out = tasks
        .ids()
        .map(|task| {
            let spec = tasks.spec(task);
            format!("{} {:?} {:?}", tasks.path(task), spec.type_name(), spec.role())
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_fixture_snapshot!(fixture, out);
}

#[test]
fn plugins_reject_unknown_ids_and_redeclared_types() {
    let fixtures = [
        indoc! {r#"
            --- build.toml
            plugins = ["base", "org.example.unknown"]
        "#},
        indoc! {r#"
            --- build.toml
            plugins = ["base"]
            [tasks.clean]
            type = "Delete"
            delete = ["out"]
        "#},
    ];
    let out = fixtures.map(|fixture| render(fixture, "")).join("\n");
    assert_fixture_snapshot!(fixtures.join("\n"), out);
}

#[test]
fn task_outputs_wired_into_inputs_imply_dependencies_like_gradle() {
    let fixtures = [
        indoc! {r#"
            --- settings.toml
            name = "demo"
            include = ["core"]
            --- core/build.toml
            [tasks.gen]
            outputs = ["build/gen"]
            --- build.toml
            [tasks.pack]
            type = "Zip"
            from = ["docs", { outputs = ":core:gen" }]
            archive = "build/pack.zip"
            [tasks.check]
            inputs = [{ outputs = "pack" }, "rules.txt"]
            sources = [{ outputs = "pack" }]
        "#},
        indoc! {r#"
            --- settings.toml
            name = "demo"
            --- build.toml
            [tasks.check]
            inputs = [{ outputs = "missing" }]
        "#},
        indoc! {r#"
            --- build.toml
            [tasks.check]
            inputs = [{ outputs = "check", extra = true }]
        "#},
        indoc! {r#"
            --- settings.toml
            name = "demo"
            --- build.toml
            [tasks.pack]
            type = "Copy"
            from = [{ outputs = "nope" }]
        "#},
    ];
    let out = fixtures.map(|fixture| render(fixture, "")).join("\n");
    assert_fixture_snapshot!(fixtures.join("\n"), out);
}

#[test]
fn dependency_declarations_are_validated_like_gradle() {
    let fixtures = [
        indoc! {r#"
            --- build.toml
            [dependencies]
            implementation = ["org.example:a:1.0"]
        "#},
        indoc! {r#"
            --- build.toml
            [configurations.implementation]
            [dependencies]
            implementation = [{ library = "missing-lib" }]
        "#},
        indoc! {r#"
            --- settings.toml
            name = "demo"
            --- build.toml
            [configurations.a]
            extends-from = ["b"]
            [configurations.b]
            extends-from = ["a"]
        "#},
        indoc! {r#"
            --- build.toml
            [configurations.implementation]
            [dependencies]
            implementation = ["org.example"]
        "#},
        indoc! {r#"
            --- gradle/libs.versions.toml
            [versions]
            lib = "1.0"
            [libraries]
            my-lib = { module = "org.example:lib", version.ref = "lib" }
            [bundles]
            all = ["my_lib", "missing"]
            --- build.toml
        "#},
    ];
    let out = fixtures.map(|fixture| render(fixture, "")).join("\n");
    assert_fixture_snapshot!(fixtures.join("\n"), out);
}

#[test]
fn publications_declare_gradle_tasks_and_lifecycle_dependencies() {
    let fixture = indoc! {r#"
        --- settings.toml
        name = "demo"
        --- build.toml
        plugins = ["java", "maven-publish"]
        [publishing]
        repositories = [{ maven = "repo" }, { maven = { name = "other", url = "other" } }, { ivy = "ivy" }]
        [publishing.publications.mavenJava]
        from = "java"
        [publishing.publications.bare]
    "#};
    assert_fixture_snapshot!(fixture, render(fixture, ""));
}

#[test]
fn invalid_publishing_declarations_fail_like_gradle() {
    let fixtures = [
        indoc! {r#"
            --- settings.toml
            name = "demo"
            --- build.toml
            [publishing]
        "#},
        indoc! {r#"
            --- build.toml
            plugins = ["publishing"]
            [publishing.publications.maven]
        "#},
        indoc! {r#"
            --- build.toml
            plugins = ["maven-publish"]
            [publishing.publications.maven]
            from = "java"
        "#},
        indoc! {r#"
            --- build.toml
            plugins = ["maven-publish"]
            [publishing]
            repositories = [{ maven = { name = "my repo", url = "repo" } }]
        "#},
        indoc! {r#"
            --- build.toml
            plugins = ["maven-publish"]
            [publishing.publications."my publication"]
        "#},
        indoc! {r#"
            --- build.toml
            plugins = ["maven-publish"]
            [publishing]
            repositories = [{ maven = "https://repo.example.org/releases" }]
        "#},
        indoc! {r#"
            --- build.toml
            plugins = ["maven-publish"]
            [publishing.publications.maven]
            [tasks.generatePomFileForMavenPublication]
        "#},
    ];
    let out = fixtures.map(|fixture| render(fixture, "")).join("\n");
    assert_fixture_snapshot!(fixtures.join("\n"), out);
}
