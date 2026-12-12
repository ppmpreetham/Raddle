pub(crate) const VERSION_SEPARATORS: [u8; 4] = *b"._-+";
pub(crate) const SPECIAL_MEANINGS: [(&str, i32); 7] = [
    ("dev", -1),
    ("rc", 1),
    ("snapshot", 2),
    ("final", 3),
    ("ga", 4),
    ("release", 5),
    ("sp", 6),
];
pub(crate) const SUB_VERSION: char = '+';
pub(crate) const LATEST_PREFIX: &str = "latest.";
pub(crate) const INTEGRATION_STATUS: &str = "integration";
pub(crate) const RELEASE_STATUS: &str = "release";
pub(crate) const DEFAULT_STATUS_SCHEME: [&str; 3] = [INTEGRATION_STATUS, "milestone", RELEASE_STATUS];
pub(crate) const STATUS_ATTRIBUTE: &str = "org.gradle.status";
pub(crate) const SNAPSHOT_MARKER: &str = "SNAPSHOT";
pub(crate) const SNAPSHOT_SUFFIX: &str = "-SNAPSHOT";
pub(crate) const RANGE_OPEN: [char; 3] = ['[', ']', '('];
pub(crate) const RANGE_CLOSE: [char; 3] = [']', '[', ')'];
pub(crate) const INCLUSIVE_OPEN: char = '[';
pub(crate) const INCLUSIVE_CLOSE: char = ']';
pub(crate) const RANGE_LOWER_INFINITE: char = '(';
pub(crate) const RANGE_UPPER_INFINITE: char = ')';
pub(crate) const RANGE_SEPARATOR: char = ',';
pub(crate) const POM_EXTENSION: &str = "pom";
pub(crate) const JAR_EXTENSION: &str = "jar";
pub(crate) const METADATA_FILE: &str = "maven-metadata.xml";
pub(crate) const RUNTIME_SCOPES: [&str; 2] = ["compile", "runtime"];
pub(crate) const KNOWN_SCOPES: [&str; 5] = ["compile", "runtime", "provided", "test", "system"];
pub(crate) const POM_ROOTS: [&str; 2] = ["project", "model"];
pub(crate) const TRUE: &str = "true";
pub(crate) const ABSENT_PROPERTY: char = '!';
pub(crate) const JAR_TYPES: [&str; 6] = [
    "test-jar",
    "ejb-client",
    "ejb",
    "bundle",
    "maven-plugin",
    "eclipse-plugin",
];
pub(crate) const TYPE_CLASSIFIERS: [(&str, &str); 2] = [("test-jar", "tests"), ("ejb-client", "client")];
pub(crate) const MAVEN_SELECTORS: [(&str, &str); 2] = [("RELEASE", "latest.release"), ("LATEST", "latest.integration")];
pub(crate) const IMPORT_SCOPE: &str = "import";
pub(crate) const PARENT_DEPTH: usize = 16;
pub(crate) const INTERPOLATION_DEPTH: usize = 8;
pub(crate) const GROUP_SEPARATOR: char = '.';
pub(crate) const PATH_SEPARATOR: &str = "/";
pub(crate) const WILDCARD: &str = "*";
pub(crate) const MODULE_SEPARATOR: char = ':';
pub(crate) const REPO_LOCAL: &str = "maven.repo.local";
pub(crate) const SYSTEM_REPO_LOCAL: &str = "systemProp.maven.repo.local";
pub(crate) const USER_MAVEN_DIR: &str = ".m2";
pub(crate) const USER_SETTINGS: &str = "settings.xml";
pub(crate) const GLOBAL_SETTINGS: &str = "conf/settings.xml";
pub(crate) const M2_HOME: &str = "M2_HOME";
pub(crate) const LOCAL_REPOSITORY: &str = "localRepository";
pub(crate) const LOCAL_REPOSITORY_DIR: &str = "repository";
pub(crate) const PLACEHOLDER_START: &str = "${";
pub(crate) const PLACEHOLDER_END: char = '}';
pub(crate) const ENV_PREFIX: &str = "env.";
pub(crate) const MAX_SELECTION_CHANGE: usize = 50;
pub(crate) const PROJECT_VERSION: &str = "unspecified";
pub(crate) const REJECT_ALL: &str = "+";
pub(crate) const SIZE_LIMIT: usize = 5;
pub(crate) const DEPENDENCY_PATH: &str = "Dependency path";
pub(crate) const CONSTRAINT_PATH: &str = "Constraint path";
pub(crate) const PATH_ARROW: &str = " --> ";
pub(crate) const RUNTIME_VARIANT: &str = "runtime";
pub(crate) const MODULE_EXTENSION: &str = "module";
pub(crate) const FORMAT_VERSION: &str = "1.1";
pub(crate) const GRADLE_METADATA_MARKERS: [&str; 2] = [
    "do-not-remove: published-with-gradle-metadata",
    "do_not_remove: published-with-gradle-metadata",
];
pub(crate) const USAGE_ATTRIBUTE: &str = "org.gradle.usage";
pub(crate) const LIBRARY_ELEMENTS_ATTRIBUTE: &str = "org.gradle.libraryelements";
pub(crate) const LEGACY_USAGES: [(&str, &str); 3] =
    [("-jars", "jar"), ("-classes", "classes"), ("-resources", "resources")];
pub(crate) const CATEGORY_ATTRIBUTE: &str = "org.gradle.category";
pub(crate) const REGULAR_PLATFORM: &str = "platform";
pub(crate) const ENFORCED_PLATFORM: &str = "enforced-platform";
pub(crate) const ENFORCED_PREFIX: &str = "enforced";
pub(crate) const BACKSLASH: char = '\\';
pub(crate) const FILES_STORE: &str = "caches/modules-2/files-2.1";
pub(crate) const TEMPORARY_STORE: &str = "raddle-files";
pub(crate) const NOT_FOUND: u16 = 404;
pub(crate) const LISTINGS_STORE: &str = "caches/modules-2/raddle-listings-1";
pub(crate) const MISSING_STORE: &str = "caches/modules-2/raddle-missing-1";
pub(crate) const CACHE_EXPIRY: std::time::Duration = std::time::Duration::from_hours(24);
pub(crate) const NETWORK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
pub(crate) const PART_SUFFIX: &str = ".part";
pub(crate) const COPY_BUFFER: usize = 64 * 1024;
pub(crate) const MISSING_MARKER: &str = ".missing";
pub(crate) const UNSAFE_PATH_CHARACTERS: [char; 10] = ['/', BACKSLASH, ':', '*', '?', '"', '<', '>', '|', '%'];
pub(crate) const RESERVED_FILE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
pub(crate) const DOWNLOADS_STORE: &str = "caches/modules-2/raddle-downloads-1";
pub(crate) const NULL_VERSION: &str = "null";
pub(crate) const ENFORCED_APPENDIX: &str = "-derived-enforced-platform";
pub(crate) const LOCK_HEADER: [&str; 3] = [
    "# This is a Gradle generated file for dependency locking.",
    "# Manual edits can break the build and are not advised.",
    "# This file is expected to be part of source control.",
];
pub(crate) const LOCK_EMPTY_ENTRY: &str = "empty=";
pub(crate) const LOCK_ENTRY_SEPARATOR: char = '=';
pub(crate) const LOCK_ID_SEPARATOR: char = ',';
pub(crate) const LOCK_COMMENT: char = '#';
pub(crate) const LOCK_TASK: &str = "dependencies";
pub(crate) const BUNDLING_ATTRIBUTE: &str = "org.gradle.dependency.bundling";
pub(crate) const JVM_VERSION_ATTRIBUTE: &str = "org.gradle.jvm.version";
pub(crate) const JVM_ENVIRONMENT_ATTRIBUTE: &str = "org.gradle.jvm.environment";
pub(crate) const JVM_PRECEDENCE: [&str; 6] = [
    CATEGORY_ATTRIBUTE,
    USAGE_ATTRIBUTE,
    JVM_VERSION_ATTRIBUTE,
    LIBRARY_ELEMENTS_ATTRIBUTE,
    BUNDLING_ATTRIBUTE,
    JVM_ENVIRONMENT_ATTRIBUTE,
];
pub(crate) const JAVA_API: &str = "java-api";
pub(crate) const JAVA_RUNTIME: &str = "java-runtime";
pub(crate) const JAVA_API_JARS: &str = "java-api-jars";
pub(crate) const JAVA_RUNTIME_JARS: &str = "java-runtime-jars";
pub(crate) const JAR_ELEMENTS: &str = "jar";
pub(crate) const CLASS_ELEMENTS: [&str; 3] = ["classes", "resources", "classes+resources"];
pub(crate) const EXTERNAL_BUNDLING: &str = "external";
pub(crate) const EMBEDDED_BUNDLING: &str = "embedded";
pub(crate) const SHADOWED_BUNDLING: &str = "shadowed";
pub(crate) const STANDARD_JVM: &str = "standard-jvm";
pub(crate) const LIBRARY_CATEGORY: &str = "library";
pub(crate) const DOCUMENTATION_CATEGORY: &str = "documentation";
pub(crate) const DOCS_TYPE_ATTRIBUTE: &str = "org.gradle.docstype";
pub(crate) const JAR_PACKAGINGS: [&str; 5] = ["jar", "ejb", "bundle", "maven-plugin", "eclipse-plugin"];
pub(crate) const COMPILE_SCOPES: [&str; 1] = ["compile"];
pub(crate) const DERIVED_PLATFORM: &str = "-derived-platform";
pub(crate) const DERIVED_ENFORCED_PLATFORM: &str = "-derived-enforced-platform";
pub(crate) const PLUGIN_API_ATTRIBUTE: &str = "org.gradle.plugin.api-version";
pub(crate) const TREE_CHILD: &str = "  - ";
pub(crate) const TREE_INDENT: &str = "    ";
pub(crate) const TREE_COLLAPSE_WIDTH: usize = 60;
pub(crate) const PLATFORM_VARIANT: &str = "default";
pub(crate) const AUTHORIZATION_HEADER: &str = "Authorization";
pub(crate) const BASIC_SCHEME: &str = "Basic";
pub(crate) const USERNAME_PROPERTY: &str = "Username";
pub(crate) const PASSWORD_PROPERTY: &str = "Password";
pub(crate) const HEADER_NAME_PROPERTY: &str = "AuthHeaderName";
pub(crate) const HEADER_VALUE_PROPERTY: &str = "AuthHeaderValue";
pub(crate) const MAX_REDIRECTS: usize = 10;
pub(crate) const TOKEN_START: char = '[';
pub(crate) const TOKEN_END: char = ']';
pub(crate) const HREF_ATTRIBUTE: &str = "href=\"";
pub(crate) const PARENT_ENTRY: &str = "..";
pub(crate) const IVY_ARROW: &str = "->";
pub(crate) const IVY_PARENT_LOCATION: &str = "../ivy.xml";
pub(crate) const IVY_EXTEND_ALL: &str = "all";
pub(crate) const IVY_CONF_SEPARATOR: char = ';';
pub(crate) const IVY_LIST_SEPARATOR: char = ',';
pub(crate) const IVY_PUBLIC_WILDCARD: &str = "*(public)";
pub(crate) const IVY_PRIVATE_WILDCARD: &str = "*(private)";
pub(crate) const IVY_DEFAULT_CONF: &str = "default";
pub(crate) const IVY_DEFAULT_MAPPING: &str = "*->*";
pub(crate) const IVY_ALL_CONFS: &str = "%";
pub(crate) const IVY_DESCRIPTOR: &str = "ivy";
pub(crate) const IVY_EXTENSION: &str = "xml";
pub(crate) const ARTIFACT_SEGMENT: &str = "/[artifact]";
pub(crate) const LEGACY_CONFIGURATIONS: [&str; 2] = ["default", "runtime"];
pub(crate) const IVY_ABSENT_REVISION: &str = "null";
pub(crate) const VERIFICATION_FILE: [&str; 2] = ["gradle", "verification-metadata.xml"];
pub(crate) const VERIFICATION_PROPERTY: &str = "org.gradle.dependency.verification";
pub(crate) const VERIFICATION_OFF: &str = "off";
pub(crate) const VERIFICATION_LENIENT: &str = "lenient";
pub(crate) const VERIFICATION_DOCS: &str =
    "https://docs.gradle.org/current/userguide/securing_dependencies.html#sec:dealing-verification-failure";
pub(crate) const VERIFICATION_ORIGIN: &str = "Generated by Gradle";
pub(crate) const VERIFICATION_INDENT: &str = "   ";
pub(crate) const VERIFICATION_DECLARATION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
pub(crate) const VERIFICATION_ROOT: &str = r#"<verification-metadata xmlns="https://schema.gradle.org/dependency-verification" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="https://schema.gradle.org/dependency-verification https://schema.gradle.org/dependency-verification/dependency-verification-1.4.xsd">"#;
pub(crate) const VERIFICATION_PGP: &str = "pgp";
pub(crate) const VERIFICATION_UNSUPPORTED: [&str; 6] = [
    "trusted-keys",
    "ignored-keys",
    "key-servers",
    "keyring-format",
    "pgp",
    "ignored-key",
];
pub(crate) const DIGEST_BUFFER: usize = 8192;
pub(crate) const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
pub(crate) const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

pub(crate) const ARTIFACT_TYPE: &str = "artifactType";
pub(crate) const TRANSFORMS_STORE: &str = "caches/raddle-transforms-1";
pub(crate) const TRANSFORMED_DIR: &str = "transformed";
pub(crate) const TRANSFORM_INPUT: &str = "{input}";
pub(crate) const TRANSFORM_OUTPUT: &str = "{output}";
pub(crate) const UNZIP_TRANSFORM: &str = "UnzipTransform";

pub(crate) const SIGNATURE_EXTENSION: &str = ".asc";
pub(crate) const KEYRING_FILES: [&str; 2] = ["verification-keyring.gpg", "verification-keyring.keys"];
pub(crate) const KEY_SERVERS: [&str; 4] = [
    "hkp://ha.pool.sks-keyservers.net",
    "https://keyserver.ubuntu.com",
    "https://keys.openpgp.org",
    "https://pgp.mit.edu",
];
pub(crate) const HKP_SCHEME: &str = "hkp://";
pub(crate) const HKP_PORT: &str = "11371";
pub(crate) const KEY_LOOKUP: &str = "/pks/lookup?op=get&options=mr&search=0x";
pub(crate) const KEY_STORE: &str = "raddle-keys";
pub(crate) const MINIMUM_FINGERPRINT: usize = 40;
pub(crate) const UNMATCHED_VERSIONS: &str = "Versions that do not match";
pub(crate) const RULE_REJECTED_VERSIONS: &str = "Versions rejected by component selection rules";
pub(crate) const CHECKSUM_SUFFIX: &str = ".sha1";
pub(crate) const METADATA_EXTENSIONS: [&str; 3] = ["pom", "module", "xml"];
pub(crate) const CAUSE_STEP: usize = 3;
pub(crate) const CAUSE_OFFSET: usize = 2;
pub(crate) const CAUSE_INDENT: &str = "                              ";
pub(crate) const GROUP_PROPERTY: &str = "group";
pub(crate) const VERSION_PROPERTY: &str = "version";
pub const NOTATION_CAPACITY: usize = 128;
pub(crate) const FORMAT_VERSION_KEY: &str = "formatVersion";
pub(crate) const AVAILABLE_AT: &str = "available-at";
pub(crate) const STATUS_PROPERTY: &str = "status";
pub(crate) const JAR_SUFFIX: &str = ".jar";
pub(crate) const REVISION_TOKEN: &str = "[revision]";
pub(crate) const SNAPSHOT_TAG: &str = "snapshot";
pub(crate) const TIMESTAMP_TAG: &str = "timestamp";
pub(crate) const BUILD_NUMBER_TAG: &str = "buildNumber";
pub(crate) const NULL_TEXT: &str = "null";
pub(crate) const VERSIONING_TAG: &str = "versioning";
pub(crate) const UNPARSEABLE_SETTINGS: &str = "Unable to parse local Maven settings: ";
pub(crate) const IVY_INCLUDE_LOCATION: &str = "include tag must have a file or an url attribute";
