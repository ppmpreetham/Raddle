pub const HELP_GROUP: &str = "help";
pub(crate) const ENABLED_SPEC: &str = "Task is enabled";
pub(crate) const ONLY_IF_SPEC: &str = "Task satisfies onlyIf spec";
pub const SETTINGS_FILE: &str = "settings.toml";
pub const BUILD_FILE: &str = "build.toml";
pub(crate) const INIT_FILE: &str = "init.toml";
pub(crate) const INIT_DIR: &str = "init.d";
pub(crate) const SCRIPT_EXTENSION: &str = ".toml";
pub(crate) const BUILD_SRC: &str = "buildSrc";
pub(crate) const FORBIDDEN: [char; 9] = ['/', '\\', ':', '<', '>', '"', '?', '*', '|'];
pub(crate) const FORBIDDEN_AT_EDGE: char = '.';
pub(crate) const INCLUDE_HINT: &str = "Set the 'name' or adjust the 'include' entry in settings.toml.";
pub const SEPARATOR: char = ':';
pub(crate) const PROPERTIES_FILE: &str = "gradle.properties";
pub(crate) const ENVIRONMENT_PREFIX: &str = "ORG_GRADLE_PROJECT_";
pub(crate) const SYSTEM_PREFIX: &str = "org.gradle.project.";
pub(crate) const DEFAULT_VERSION: &str = "unspecified";
pub(crate) const NULL: &str = "null";
pub(crate) const ELIDED: &str = "{...}";
pub(crate) const INITIAL_CAPACITY: u32 = 16;
pub(crate) const HASH_MULTIPLIER: u32 = 31;
pub(crate) const DEFAULT_STATUS: &str = "release";
pub(crate) const INTEGRATION_STATUS: &str = "integration";
pub(crate) const GROUP_SEPARATOR: char = '.';
pub(crate) const CLEAN_RULE_PREFIX: &str = "clean";
pub(crate) const CLEAN_RULE_DESCRIPTION: &str = "Pattern: clean<TaskName>: Cleans the output files of a task.";
pub(crate) const BUILD_RULE_DESCRIPTION: &str =
    "Pattern: build<ConfigurationName>: Assembles the artifacts of a configuration.";
pub(crate) const MODULE_SEPARATOR: char = ':';
pub(crate) const ARTIFACT_SEPARATOR: char = '@';
pub(crate) const DEFAULT_CONFIGURATION: &str = "default";
pub(crate) const CATALOG_FILE: &str = "gradle/libs.versions.toml";
pub(crate) const CATALOG_SEPARATORS: [char; 2] = ['_', '.'];
pub(crate) const CATALOG_SEPARATOR: char = '-';
pub(crate) const STRICT_MARKER: &str = "!!";
pub(crate) const REJECT_ALL: &str = "+";
pub(crate) const REMOTE_SCHEMES: [&str; 2] = ["http://", "https://"];
pub(crate) const MAVEN_CENTRAL_URL: &str = "https://repo.maven.apache.org/maven2/";
pub(crate) const GOOGLE_URL: &str = "https://dl.google.com/dl/android/maven2/";
pub(crate) const LOCK_FILE: &str = "gradle.lockfile";
pub(crate) const WILDCARD: &str = "*";
pub(crate) const DEFAULT_REPOSITORY_NAME: &str = "maven";
pub(crate) const MAVEN_LOCAL_NAME: &str = "MavenLocal";
pub(crate) const MAVEN_CENTRAL_NAME: &str = "MavenRepo";
pub(crate) const GOOGLE_NAME: &str = "Google";
pub(crate) const FLAT_DIR_NAME: &str = "flatDir";
pub(crate) const IVY_REPOSITORY_NAME: &str = "ivy";
pub(crate) const GRADLE_ARTIFACT_PATTERN: &str =
    "[organisation]/[module]/[revision]/[artifact]-[revision](-[classifier])(.[ext])";
pub(crate) const GRADLE_IVY_PATTERN: &str = "[organisation]/[module]/[revision]/ivy-[revision].xml";
pub(crate) const IVY_ARTIFACT_PATTERN: &str = "[organisation]/[module]/[revision]/[type]s/[artifact](.[ext])";
pub(crate) const JVM_VERSION_ATTRIBUTE: &str = "org.gradle.jvm.version";
pub(crate) const JVM_PRECEDENCE: [&str; 6] = [
    "org.gradle.category",
    "org.gradle.usage",
    JVM_VERSION_ATTRIBUTE,
    "org.gradle.libraryelements",
    "org.gradle.dependency.bundling",
    "org.gradle.jvm.environment",
];
pub(crate) const VERIFICATION_PROPERTY: &str = "org.gradle.dependency.verification";
pub(crate) const LIBS_DIRECTORY: &str = "build/libs";
pub(crate) const JAR_EXTENSION: &str = "jar";
pub(crate) const ARCHIVE_NAME_SEPARATOR: &str = "-";
pub(crate) const JAVADOC_DIRECTORY: &str = "build/docs/javadoc";
pub(crate) const JAVA_HOME: &str = "JAVA_HOME";
pub(crate) const PATH_VARIABLE: &str = "PATH";
pub(crate) const JDK_BINARIES: &str = "bin";
pub(crate) const RELEASE_FILE: &str = "release";
pub(crate) const JAVA_VERSION_KEY: &str = "JAVA_VERSION=";
pub const RELEASE_FLAG: &str = "--release";
pub(crate) const LEGACY_JAVA_VERSION: u32 = 8;
pub(crate) const HIGHEST_JAVA_VERSION: u32 = 32;
pub(crate) const GROUP: &str = "group";
pub(crate) const VERSION: &str = "version";
pub(crate) const DESCRIPTION: &str = "description";
pub(crate) const COMPILE_CLASSPATH: &str = "compileClasspath";
pub(crate) const RUNTIME_CLASSPATH: &str = "runtimeClasspath";
pub(crate) const TEST_COMPILE_CLASSPATH: &str = "testCompileClasspath";
pub(crate) const TEST_RUNTIME_CLASSPATH: &str = "testRuntimeClasspath";
pub(crate) const JAVA_EXTENSION: &str = "java";
pub(crate) const DISTS_DIRECTORY: &str = "build/distributions";
pub(crate) const ZIP_EXTENSION: &str = "zip";
pub(crate) const BASE_EXTENSION: &str = "base";
pub(crate) const BUILD_NEEDED: &str = "buildNeeded";
pub(crate) const BUILD_DEPENDENTS: &str = "buildDependents";
pub(crate) const APPLICATION_EXTENSION: &str = "application";
pub(crate) const RUN_TASK: &str = "run";
pub(crate) const START_SCRIPTS_TASK: &str = "startScripts";
pub(crate) const EXECUTABLE_DIR: &str = "bin";
