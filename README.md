# Raddle

Groovy + Cradle => Gradle

Rust + Cradle => Raddle

A port of [Gradle](https://github.com/gradle/gradle). Build scripts are declarative TOML instead of the Groovy/Kotlin DSL. (groovy/kotlin dsl will come later as opt-in)

```toml
# settings.toml
name = "demo"
include = ["core", "app"]

# core/build.toml
[tasks.compile]
command = ["javac", "-d", "out", "src/Main.java"]
inputs = ["src/**/*.java"]
outputs = ["out"]

[tasks.clean]
command = ["rm", "-rf", "out"]
destroys = ["out"]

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
| `option`  | built-in task options and their command line parsing                                  |
| `rows`    | compact row tables keyed by typed ids                                                 |
| `publish` | `MavenPublishPlugin`, `GenerateMavenPom`, `GenerateModuleMetadata`, maven publishers  |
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
- [x] finalizer groups, including members that wait for a finalized task to start
- [x] ordinal groups: `destroys` tasks ordered against producers across command line groups
- [x] built-in tasks `help`, `tasks`, `projects` with task options `--all`, `--task`, `--rerun`
- [x] live task output, grouped when tasks overlap
- [x] file hash cache keyed by length and modified time
- [x] `sources` with `NO-SOURCE` and cleanup of previous outputs, task `timeout`
- [x] properties: `gradle.properties` in the build, each project and the user home, `ORG_GRADLE_PROJECT_*`, `-Dorg.gradle.project.*`, `-P`, `-g`, the `properties` report with `--property`, `org.gradle.parallel` and `org.gradle.workers.max`
- [x] local build cache: `cacheable` tasks, `--build-cache`, `--no-build-cache`, `org.gradle.caching`, `FROM-CACHE`
- [x] task types `Exec`, `Delete`, `Copy`, `Zip` with gradle property checks, reproducible archives
- [x] project `group`, `version` and `description` in `build.toml`, overriding `gradle.properties`, with versioned jar names
- [x] built-in plugins applied with `plugins = [...]`, configured by task tables; the `base` plugin with `clean`, `assemble`, `check`, `build`, the `clean<TaskName>` rule and the `[base]` archive conventions for `Zip` and `Jar` tasks
- [x] task outputs wired into `inputs`, `sources` and `from` with `{ outputs = "task" }`, implying `depends-on`
- [x] gradle command line parsing: unknown options before the first task, `--`, short option clusters
- [ ] plugin resolution and plugin development
- [ ] lazy properties and providers: `Property`, `Provider`, `map`, `flatMap`
- [x] init scripts: `-I`/`--init-script`, `init.toml` and the sorted `init.d/*.toml` of the user home in gradle's order, with `[allprojects]` `plugins`, `repositories` and `properties` applied before each build file, and gradle's missing script errors
- [x] dependency management: configurations with `extends-from`, `transitive`, `can-be-resolved`, `can-be-consumed`, `can-be-declared`, locked `role`s, `artifacts` and `exclude` rules inherited through `extends-from`, the `base` plugin's `default` and `archives` configurations, module, project, file and version catalog dependencies, version catalog plugins applied by `alias`, project variants selected by consumer attributes from consumable configurations with the legacy `default` fallback, rich versions with `strictly`, `require`, `prefer`, `reject` and `!!` on modules, catalog libraries, bundles and constraints, dependency constraints on modules, catalog libraries and projects, `because` reasons in insight and rejection messages, strict versions inherited by transitive dependencies and endorsed from platforms, resolution strategies with `force`, `each-dependency` rules with `use-version`, `use-target` and `because`, `component-selection` rules rejecting versions, `substitute` with variant targets (`attributes`, `capabilities`, `features`, `platform`, `enforced-platform`) and artifact selectors (`classifier`, `artifacts`) and `fail-on` version conflicts, dynamic and changing versions, unique maven snapshot versions from `maven-metadata.xml` timestamps, module replacements, virtual and published platform alignment through `belongs-to` component rules, component metadata rules with `changing`, component and variant attributes, dependency and constraint `remove`, `modify` and `add`, capability and file rules and added variants with `base` and `lenient`, component statuses from pom, ivy and module metadata with `status` and `status-scheme` rules and `latest.<status>` selection, compile, runtime, sources, javadoc and platform variants derived from pom metadata under `jvm-ecosystem`, user attribute schemas with compatibility pairs, ordered compatibility, `pick` and `prefer` disambiguation and attribute precedence, dependency verification of artifacts, poms, parent poms, module metadata and ivy descriptors against md5, sha1, sha256 and sha512 checksums in `gradle/verification-metadata.xml` with `also-trust`, trusted artifacts and `--dependency-verification strict|lenient|off`, pgp signature verification of `.asc` files with `verify-signatures`, trusted keys with `trusting` coordinates, per-artifact `pgp` keys, ignored keys, the `verification-keyring.gpg` or `.keys` keyring and `keyring-format`, and key servers, `--write-verification-metadata` with md5, sha1, sha256 and sha512, artifact transforms with `[[transforms]]` from and to attributes, `unzip` and `command` actions, the implicit `artifactType` attribute, shortest chain search, chain disambiguation and a content-addressed transform workspace, capability conflicts with `capabilities` resolution rules, requested capabilities and features on module dependencies and in module metadata, dependency attributes, consistent resolution with `resolve-consistently-with` and the java plugin's `[java] consistent-resolution`, projects conflicting with modules by `group:name` and `prefer-project-modules`, dependency locking with `gradle.lockfile`, lock modes, ignored dependencies, `--write-locks` and `--update-locks`, remote maven repositories with `maven-central` and `google` shorthands, repository `metadata-sources`, repository content filters with `include` and `exclude` groups, subgroups, modules and versions by name or regex, `only-for-configurations`, `not-for-configurations`, `only-for-attribute`, `maven-content` releases or snapshots only and `exclusive-content`, password and header credentials from the build or gradle properties, the `files-2.1` module cache, `--offline`, `--refresh-dependencies`, `cache-dynamic-versions-for` and `cache-changing-modules-for`, gradle module metadata with variants selected by consumer attributes and the `jvm-ecosystem` attribute rules, `exclude`, file maven, flat dir and `maven-local` repositories, ivy repositories with `gradle`, `maven`, `ivy` and `pattern` layouts, `m2compatible` and credentials, ivy descriptors with configurations, `extends`, visibility, publications, configuration mappings with `->`, `*`, `@`, `#`, `%`, `!`, fallbacks and conditions, `defaultconf`, `defaultconfmapping`, `confmappingoverride`, dependency and module excludes, descriptor inheritance with `extends` and `extendType`, pom metadata with parents, properties, profiles, dependency management, bom imports and relocation, latest version conflict resolution, dynamic versions and ranges, configurations as task inputs, the `dependencies` report, `dependencyInsight` with selection reasons, variants, `--single-path` and `--all-variants`
- [ ] dependency management: buildscript and plugin resolution
- [x] publishing: the `publishing` and `maven-publish` plugins, `[publishing.publications.<name>]` maven publications `from = "java"` with `group-id`, `artifact-id` and `version`, file maven and `maven-local` repositories in `[publishing] repositories`, `generatePomFileFor<Name>Publication`, `generateMetadataFileFor<Name>Publication`, `publish<Name>PublicationTo<Repo>Repository`, `publish<Name>PublicationToMavenLocal`, `publishAllPublicationsTo<Repo>Repository`, `publishToMavenLocal` and `publish`, poms with compile and runtime scopes, exclusions, classifiers, types, platform imports and constraints in `dependencyManagement` and the gradle metadata marker, `.module` files with variants, attributes, rich versions, excludes, requested capabilities and file checksums, `.md5`, `.sha1`, `.sha256` and `.sha512` files, `maven-metadata.xml` and `maven-metadata-local.xml` merged with existing versioning and timestamped remote snapshots, classified artifacts, gradle's coordinate, artifact file and duplicate artifact checks (not the comparison with the written pom)
- [ ] publishing: `ivy-publish`
- [x] `java` plugin: `main` and `test` source sets with `compileJava`, `processResources`, `classes`, `jar`, `compileTestJava`, `processTestResources`, `testClasses`, the `implementation`, `compileOnly`, `runtimeOnly`, `annotationProcessor`, classpath and `apiElements`/`runtimeElements` configurations with jvm attributes, `assemble` building the jar, task types `JavaCompile` (javac from `JAVA_HOME` or the `PATH` with gradle's arguments file, `source`, `classpath`, `destination-directory`, `options.annotation-processor-path`, `options.header-output-directory`, `options.generated-source-output-directory`, `options.compiler-args`, `options.release`), `Javadoc` (javadoc next to javac with gradle's options file, `source`, `classpath`, `destination-directory`, `title`) and `Jar` with its manifest and `archive-classifier`, the `java` extension with `source-compatibility`, `target-compatibility`, `with-javadoc-jar` and `with-sources-jar`, the `javadoc` task and the `org.gradle.jvm.version` attribute on classpaths and elements through `target-jvm-from`
- [ ] java compilation: incremental compile, modules, cross-project `buildNeeded` and `buildDependents`
- [ ] `test`: test execution, junit and testng, reports
- [x] `application` plugin: the `[application]` extension with `main-class`, `application-name`, `application-default-jvm-args` and `executable-dir`, the `run` task of type `JavaExec` (`java` from `JAVA_HOME`, or next to the `javac` on the `PATH`, with `classpath`, `main-class`, `jvm-args` and `args`) and the `startScripts` task of type `CreateStartScripts` (gradle's unix and windows start scripts with `classpath`, `main-class`, `application-name`, `executable-dir`, `default-jvm-opts` and `output-directory`)
- [ ] `distribution` plugin: `distZip`, `distTar`, `installDist`, `assembleDist` and the application's distribution
- [ ] java toolchains
- [ ] configuration cache
- [ ] composite builds
- [ ] daemon, file watching, continuous build
- [x] log levels `-q`, `-w`, `-i`, `-d` with the last one winning, and `org.gradle.logging.level`
- [ ] rich console, info and debug logging
- [ ] wrapper and tooling api
- [x] `onlyIf` with declarative `only-if` specs on project properties and files, `because` reasons, `SKIPPED` outcomes and the `--info` skip reason
- [ ] kotlin dsl (opt-in)
- [ ] groovy dsl (opt-in)
