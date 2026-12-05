# Raddle

Groovy + Cradle => Gradle
Rust + Cradle => Raddle

A port of [Gradle](https://github.com/gradle/gradle). Build scripts are declarative TOML instead of the Groovy/Kotlin DSL.

```toml
# settings.toml
name = "demo"
include = ["core", "app"]

# core/build.toml
[tasks.compile]
command = ["javac", "-d", "out", "src/Main.java"]
inputs = ["src/**/*.java"]
outputs = ["out"]

[tasks.build]
depends-on = ["compile"]
finalized-by = [":report"]
```

```sh
raddle build -x test --parallel --continue
```

## Crates

| crate     | gradle counterpart                                                                    |
| --------- | ------------------------------------------------------------------------------------- |
| `model`   | settings, project tree, task container, `Path`, name validation                       |
| `plan`    | task selection, `NameMatcher`, `DefaultExecutionPlan`, `DetermineExecutionPlanAction` |
| `exec`    | task executer chain, up-to-date checks, worker scheduling                             |
| `help`    | `help`, `tasks` and `projects` reports                                                |
| `text`    | report headings and tree rendering                                                    |
| `cli`     | command line, build result and failure reporting                                      |
| `testing` | fixture and snapshot helpers                                                          |

## Status

- [x] settings and projects: `include`, project paths and ordering, name validation
- [x] tasks: `depends-on`, `must-run-after`, `should-run-after`, `finalized-by`, `enabled`, command action
- [x] task selection: exact, camel case and kebab case abbreviations, project paths, default tasks, gradle error messages
- [x] execution plan: ordering, should-run-after cycle breaking, finalizers, cycle report
- [x] execution: plan-ordered workers, per-project locks, `--parallel`, `--max-workers`, `--continue`, lifecycle outcomes, finalizers after failure
- [x] incremental build: input and output fingerprints, task history, `--rerun-tasks`
- [x] cli: `-x`, `-m`, `-p`, `-q`, grouped task output, gradle failure report, build result and task statistics
- [x] finalizer groups
- [x] built-in tasks `help`, `tasks`, `projects` with task options `--all`, `--task`, `--rerun`
- [x] live task output, grouped when tasks overlap
- [ ] ordinal groups (destroyer and producer ordering)
- [ ] finalizer group members that wait for a finalized task to start
- [ ] built-in tasks `properties`, `dependencies`
- [ ] `NO-SOURCE`, `onlyIf`, timeouts
- [ ] file hash cache keyed by length and modified time
- [ ] build cache and `FROM-CACHE`
- [ ] configuration cache
- [ ] properties: `gradle.properties`, `-P`, `-D`, init scripts
- [ ] dependency management: repositories, resolution, pom and module metadata, version catalogs
- [ ] plugins: `base`, `java`, `application`, `test`
- [ ] composite builds
- [ ] daemon, file watching, continuous build
- [ ] rich console, log levels `-i`, `-d`, `-w`
- [ ] wrapper and tooling api
