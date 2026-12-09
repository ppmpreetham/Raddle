# P0

- `onlyIf` is missing: gradle takes a closure, there is no declarative form yet
- remote maven repositories fetch over http(s) with no proxies or percent-encoding; files land in gradle's `caches/modules-2/files-2.1` layout, while version listings and missing resources are remembered for `cache-dynamic-versions-for` (24 hours by default) in raddle's own `raddle-listings-1` and `raddle-missing-1` stores instead of gradle's `metadata-2.x` index
- cached files are shared by every repository and are found before any network request of that repository, but gradle first looks through all repositories' caches; only `-SNAPSHOT` versions count as changing for `cache-changing-modules-for`, not `changing = true` dependencies, `--refresh-dependencies` re-checks each cached file once per resolved configuration instead of once per build, and a file is re-checked against its published `.sha1` only, without gradle's etag and last-modified checks
- repository credentials are sent with every request instead of in answer to the server's challenge, there are no aws credentials or `authentication` schemes, and missing credential properties fail the configuration that resolves instead of failing the build with "Credentials required for this build could not be resolved." before tasks run
- remote resource failures are reported without gradle's `Could not resolve g:n:v.` wrapper, a malformed `maven-metadata.xml` lacks gradle's `Failed to list versions` level, and searched locations show plain paths and urls
- a gradle module metadata variant with both `available-at` and `dependencies` always uses `available-at`; gradle keeps whichever key comes last
- `maven-local` reads `localRepository` from the user `settings.xml`, else from `$M2_HOME/conf/settings.xml`; maven merges both files and gradle makes a drive-relative windows path absolute
- pom metadata outside `jvm-ecosystem` is read for the legacy runtime view only; the `optional`, `test`, `provided`, `system`, `master`, `sources` and `javadoc` maven configurations are not selectable by name, and relocated poms keep their main artifact in derived variants where gradle has none
- `metadata-sources` choose between `gradle-metadata`, `maven-pom` or `ivy-descriptor`, `artifact` and `ignore-gradle-metadata-redirection`, but ivy repositories neither find `.module` files nor follow the redirection marker, and version listing ignores the sources (maven always reads `maven-metadata.xml`)
- dependency verification checks resolved artifacts and the metadata files read for them, but not imported bom poms; `--write-verification-metadata` covers only the configurations the build resolves, refuses files with pgp keys, silently skips invalid checksum types and missing files where gradle warns, and writes `\n` line endings where gradle uses the platform's, lenient mode skips the report gradle prints as a warning, trusted-artifact regexes use rust's regex syntax where gradle accepts java's (look-around, possessive quantifiers), no html report is written, the documentation link points at `current`, a malformed metadata file is not validated tag by tag like gradle's reader, an unreadable artifact is reported as deleted where gradle fails with the read error, and no warning is logged when every requested checksum type is insecure
- attribute schema rules are declarative instead of rule classes: `compatible` pairs and `order` (optionally `reverse`) for compatibility, `prefer` and `pick` over `order` for disambiguation; user rules run after the jvm ecosystem's, and values outside `order` get no decision where gradle's explicit ordering comparator fails resolution
- component metadata rules are declarative instead of closures: dependencies and constraints are removed and modified by `group:name` patterns, a modification reconfigures the existing version constraint and merges attributes, and within one rule removals run before modifications and additions; rules run when metadata is read for each resolution, not once per build
- component metadata rules on pom metadata see the legacy `default` and `runtime` configurations only, as raddle derives no `compile` or java variants from pom scopes
- the component status is kept beside the variants instead of as the `org.gradle.status` component attribute, so it takes no part in attribute matching and is not shown among variant attributes; `latest.<status>` reads each candidate's metadata again for every resolution, and a url file in an ivy repository whose artifact pattern has no `/[artifact]` segment is reported as missing instead of failing with gradle's "Cannot locate module version for non standard Ivy layout."
- artifact transforms run on module artifacts only: file dependencies and project outputs are not transformed, there is no `artifactTypes` registry and no artifact views, actions are `unzip` and external commands instead of `TransformAction` classes, so a command transform is named after its program and parameters take no part in chain fingerprints beyond the command line, the dependency's own attributes do not override the consumer's for artifact selection, transforms run one after another without the transform cache's build-wide sharing, and the failure messages leave out gradle's suggested resolutions
- an included ivy file that cannot be found, fetched or parsed reports gradle's message without the underlying cause; ivy repositories read only `ivy.xml` descriptors: no gradle module metadata marker, no `include` configuration files, no `conflicts` or `override` sections, no `${...}` variable substitution, and exact matchers only
- ivy mapping conditions know `organisation`, `module` and `revision` but not `branch` or extra attributes, a guessed `*` target drops its `!conf` exclusions, and the first invalid conf fails the parse where ivy reports them all, without the dependency's configuration map or the ` in <resource>` suffix
- ivy dependencies keep the first `artifact` of the mapped configuration only, artifact-level `exclude` rules and `[type]` filters are ignored, and ivy configuration mappings are not applied when the target is gradle or maven metadata
- ivy version listing reads directory listings of the pattern's `[revision]` segment only; `[revision]` patterns that span segments, `latest.status` statuses and ivy's `branch` token are not supported
- the module metadata parser accepts any `formatVersion`, ignores component-level attributes and status, `requestedCapabilities`, constraint attributes and classifier tie-breaks between files
- attribute compatibility, disambiguation and precedence rules come from the `jvm-ecosystem` plugin only (usage, library elements, bundling, jvm version and environment); there are no user-declared rules or attribute types, failures use the generic attribute descriptions instead of the java ecosystem describer ("compatible with Java 8"), and `jvm-ecosystem` does not install the java variant derivation strategy, so pom-only modules keep one legacy `runtime` variant
- dependencies cannot request capabilities or declare attributes in the build file
- capability conflicts record no selection reason for `dependencyInsight`; project components have no group and version, so they have no implicit capability and never take part in capability conflicts; capability rules select modules only (not projects), an invalid `select` notation fails when the build loads instead of during resolution, the rejection lacks gradle's two documentation hints, and a rule naming no candidate marks the root dependencies failed instead of failing the whole configuration
- variant selection failures use gradle's texts without styling, without the one-line form for a single child, and without the suggestions gradle adds under "Try"
- `dependencyManagement` entries are not applied as constraints; gradle adds them as `(c)` constraints on transitive modules
- `because` is declared on module dependencies and constraints only, not on library, bundle or project dependencies
- `--configuration` that matches nothing prints the matcher text in the report instead of failing the task
- the `dependencies` report leaves out gradle's closing line about `--scan`
- `dependencyInsight` has no `--all-variants`, cannot match project dependencies by module coordinates, its variants do not list gradle's `org.gradle.status` attribute, its selection reasons leave out rejected and unmatched versions and `because` texts, a missing `--configuration` or `--dependency` is printed instead of failing the task, a blank `--dependency` prints only the last line of gradle's notation error, `--configuration` shares the `dependencies` option description, and failures omit gradle's resolution hints and the `--scan` line
- dependency lock state is read and rewritten under a file lock each time a configuration resolves, while gradle loads it once and writes it when the build finishes, normalising the file even without `--write-locks`; raddle prints neither `Persisted dependency lock state` nor the warning about changing modules
- legacy per-configuration lock files under `gradle/dependency-locks`, buildscript locks and the composite-build substitution check are not supported; only the first out-of-date lock entry is reported, and lock failures do not appear in the `dependencies` report
- maven repositories list versions from `maven-metadata.xml` only and have no unique snapshot versions; flat dir repositories list no versions; parent and bom versions are exact paths, not maven selectors
- pom entities beyond xml's own are rejected, a `${...}` cycle is left unexpanded instead of failing, and optional and managed dependencies are not kept as variants or constraints
- `latest.release` and `latest.integration` decide status by the `-SNAPSHOT` suffix; project components have no status
- component metadata rules are declarative `[components."group:name"]` or `[components."group:*"]` tables that only declare `belongs-to` platforms; gradle's rules run arbitrary code and can also change dependencies, attributes, status, variants and capabilities
- strict versions are endorsed with `endorse-strict-versions` on a module dependency, while gradle's `endorseStrictVersions()` also applies to platform project dependencies; a module without gradle module metadata has one legacy `runtime` variant
- a rich version is declared with a `version` table on a `module` dependency; gradle's `version { }` block also applies to catalog libraries and project dependencies, and constraints only take modules and libraries
- project components are keyed by project, not by their `group:name` coordinates, so a project never conflicts with an external module and excludes never match projects
- configurations have no excludes of their own and the root configuration may be selected as a variant; gradle fails when a resolvable root is also consumed
- a resolution strategy is declared per configuration with `force`, `fail-on`, `substitute` and `each-dependency`, and module replacements per project with `[modules."group:name"] replaced-by`; `each-dependency` rules are declarative (a `module` pattern with `use-version` or `use-target` and `because`) instead of closures, run after every `substitute` rule instead of in declaration order, match module dependencies only, cannot select artifacts, and only the last applying rule's `because` is reported; `component-selection` rules are declarative (a `module` pattern rejecting `reject` version selectors) instead of closures over the candidate and its metadata, their `because` is not reported in `dependencyInsight`, and a rejected static version is still downloaded before it is treated as missing, as gradle does; there are no `all { }` substitution closures or `configurations.all`
- `preferProjectModules` is missing, since projects are not keyed by coordinates
- consistent resolution is declared with `resolve-consistently-with` on a configuration; the java plugin's `consistentResolution { useCompileClasspathVersions() }` shorthand is missing, and the source configuration is resolved again for every configuration that names it
- a version conflict failure leaves out gradle's suggestion to run `dependencyInsight`
- a module whose selection keeps changing stops after 50 changes without gradle's warning
- the cyclic `extendsFrom` error leaves out gradle's "See existing hierarchy" suffix
- version catalog `[plugins]` are ignored
- a failed resolution reports its first failure only, without gradle's "Required by" lines
- the `base` plugin adds no `default` or `archives` configurations
- a task whose name starts with `-` can't be selected after `--`: the plan still reads it as an unknown option
- file hashes are reused when length and modified time match; gradle's virtual file system also invalidates through file watching, so an edit that keeps both is missed here
- a timeout kills the whole process tree; gradle interrupts the worker thread of in-process work
- `NO-SOURCE` cleanup removes empty parent directories up to the project directory; gradle only removes directories recorded in the output snapshot
- a failed execution keeps the previous history record; gradle stores the state of the failed execution
- after a normal exit, a grandchild that still holds the output pipe keeps the task running until it exits
- `-D` only feeds `org.gradle.project.*` project properties and `systemProp.*` entries stay plain properties; there is no JVM to receive system properties
- the `gradle.properties` of a gradle installation is not read: there is no installation directory
- the `properties` report lists only the built-in project properties raddle models; gradle also lists `ant`, `buildDir`, `configurations`, `extensions`, `tasks` and others
- of the `org.gradle.*` build options only `org.gradle.parallel` and `org.gradle.workers.max` are read from properties
- the user home defaults to `~/.gradle`, the same directory a gradle installation uses
- the local build cache lives in `caches/raddle-build-cache-1` of the user home, beside gradle's own `build-cache-1`, since the entry formats differ; there is no remote cache
- tasks with outputs outside their project directory are never cached; gradle stores every output root wherever it lives
- the cache key hashes the command, the output patterns and the input files; gradle also hashes the task implementation and every input property
- loading from the cache removes the files that match the output patterns, not whole output directories
- `Copy` and `Zip` take plain paths in `from`; gradle also takes file trees with includes, excludes, renames, filters and a duplicates strategy
- an unknown task property is reported for the first property in a fixed order; gradle reports whichever assignment its script runs first
- the duplicate entry and missing value failures leave out gradle's links to its documentation
- only `Exec`, `Delete`, `Copy` and `Zip` exist among gradle's task types
- plugins are built in and applied by id; gradle resolves plugins from the plugin portal, included builds and the classpath
- the `base` plugin leaves out `buildDependents`, `buildNeeded`, archive conventions and the `base` extension
- `clean<TaskName>` rule tasks exist for every task of a project with the `base` plugin, hidden from reports and abbreviations; gradle creates them on demand
- the `build<ConfigurationName>` rule is listed in the tasks report but creates no tasks, as there are no configurations
- a wired input takes every output of the task; gradle can wire one output property or a mapped provider
- input file paths are hashed relative to the build root; gradle normalizes each input property by its own path sensitivity
- `--info` and `--debug` print the same as the default lifecycle level; gradle adds info and debug messages and, for `--debug`, stacktraces

- the `java` plugin always recompiles everything (gradle compiles incrementally), runs `javac` from `JAVA_HOME` or the `PATH` instead of the toolchain gradle runs on, reads the language version from the jdk's `release` file, has no `release`, `sourceCompatibility`, `targetCompatibility`, `encoding`, `debug` or fork options besides `compiler-args`, no module path inference, no `org.gradle.jvm.version` attribute on classpaths and elements, no `classes` and `resources` secondary variants on `runtimeElements`, no `javadoc`, `test`, `archives` or `java` extension, and project dependencies still resolve the target's `default` configuration instead of selecting `apiElements` or `runtimeElements` by attributes
- `compileJava` deletes the files it produced last time before compiling, but not stale files in the header and annotation processor directories, which are not tracked as outputs; the arguments file is written in utf-8 with `\n` line endings and quotes arguments containing unicode whitespace, where gradle uses the native charset and java's ascii `\s`; a `JAVA_HOME` without `javac` or a `release` file fails without gradle's toolchain capability message
- `buildNeeded` and `buildDependents` depend only on `build`: they do not reach the projects in `testRuntimeClasspath` or the projects depending on this one, and print no deprecation warning
- java plugin configurations do not lock their roles: `can-be-resolved` can be changed and every configuration is consumable by name, where gradle locks `implementation`, `compileOnly` and `runtimeOnly` as dependency scopes, the classpaths as resolvable and the elements as consumable
- the jar skips the source tree's own `META-INF/` directory entry after writing its own; gradle may write the directory entry twice
- `processResources` and `processTestResources` are `Copy` tasks where gradle has `ProcessResources`, jar names have no version or classifier because projects have no `version`, and the base plugin does not declare `default` and `archives` itself
# P1

- the output pump zero-fills its 8 KiB buffer before every read, and drops the pooled buffer at end of stream instead of recycling it
- `Rows::grouped` sorts its pairs; a counting placement would be O(n)
- `waits::acyclic` recomputes every rank after an out-of-order ordinal edge, O(W·(V+E)) in the worst case; Pearce–Kelly would only move the affected ranks
- one `PathBuf` clone when deleting a stale output fails: the error owns its path, the path is borrowed from history
- the file hash cache checks every entry on save to prune deleted files
- property names in the `properties` report are sorted by UTF-8 bytes; java sorts by UTF-16 code units, which differ only for characters outside the basic multilingual plane
- `childProjects` follows java `HashMap` bucket order but ignores `treeifyBin`: once nine names share a bucket java resizes a table smaller than 64 or turns the bucket into a tree, which changes iteration order

# P2

# P3

# P4

# P5
- the build cache cleanup scans every entry at the end of each build with the cache enabled; gradle cleans up at most once a day
- requested capabilities, features and attributes are declared on module dependencies only, not on project, library or bundle dependencies or through component metadata rules, and a single requested classifier does not break a tie between variants that still match
- substitution targets with `attributes`, `capabilities`, `features` or a platform, and artifact selectors, apply to `using` module targets only, not to project targets; a target with both `attributes` and `platform` or `enforced-platform` is rejected where gradle lets the last call replace the selector's attributes, `classifier` and `artifacts` are single choices where gradle composes `withClassifier`, `withoutClassifier` and `withoutArtifactSelectors` in call order, and a variant-backed module ignores dependency artifact selectors when picking its files
- repository content filters are declared on `maven` and `ivy` repository tables only, not on `maven-central`, `google`, `maven-local` or `flat-dir`; `exclusive-content` names repositories declared in the same build file instead of declaring them inline, content regexes use rust's regex syntax
- pgp signature verification uses rpgp instead of bouncy castle: key servers are tried in order instead of shuffled with exponential backoff, downloaded keys are cached in the module file store without keyring stripping, results are not kept in a cross-build signature cache, headerless base64 and compressed signature files are reported as corrupt, signatures under ivy `[type]` patterns are looked for next to the artifact instead of under the `asc` type, `--refresh-keys` and `--export-keys` are not supported, and `--write-verification-metadata pgp` still refuses to write keys
- requested attributes do not merge the attributes of dependency constraints on the same module, which gradle folds into every edge's request
- repository content regexes compile when the build loads, so a bad pattern on an unused repository fails, and they use rust's regex dialect instead of java's
