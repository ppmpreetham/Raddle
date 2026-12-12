use raddle_deps::Checksum;

pub(crate) const XML_DECLARATION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
pub(crate) const POM_ROOT: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0" xsi:schemaLocation="http://maven.apache.org/POM/4.0.0 https://maven.apache.org/xsd/maven-4.0.0.xsd" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">"#;
pub(crate) const GRADLE_METADATA_MARKER: [&str; 5] = [
    "This module was also published with a richer model, Gradle metadata, ",
    "which should be used instead. Do not delete the following line which ",
    "is to indicate to Gradle or any Gradle module metadata file consumer ",
    "that they should prefer consuming it instead.",
    "do_not_remove: published-with-gradle-metadata",
];
pub(crate) const INDENT: usize = 2;
pub(crate) const MODEL_VERSION: &str = "4.0.0";
pub(crate) const DEFAULT_PACKAGING: &str = "jar";
pub(crate) const POM_EXTENSION: &str = "pom";
pub(crate) const MODULE_EXTENSION: &str = "module";
pub(crate) const DEFAULT_TYPE: &str = "jar";
pub(crate) const COMPILE_SCOPE: &str = "compile";
pub(crate) const RUNTIME_SCOPE: &str = "runtime";
pub(crate) const IMPORT_SCOPE: &str = "import";
pub(crate) const API_VARIANTS: [&str; 2] = ["api", "apiElements"];
pub(crate) const CATEGORY_ATTRIBUTE: &str = "org.gradle.category";
pub(crate) const PLATFORM_CATEGORIES: [&str; 2] = ["platform", "enforced-platform"];
pub(crate) const WILDCARD: &str = "*";
pub(crate) const LATEST_INTEGRATION: &str = "latest.integration";
pub(crate) const LATEST_RELEASE: &str = "latest.release";
pub(crate) const LATEST: &str = "LATEST";
pub(crate) const RELEASE: &str = "RELEASE";
pub(crate) const RANGE_OPEN: (&str, &str) = ("]", "(");
pub(crate) const RANGE_CLOSE: (&str, &str) = ("[", ")");
pub(crate) const FORMAT_VERSION: &str = "1.1";
pub(crate) const RADDLE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const RELEASE_STATUS: &str = "release";
pub(crate) const INTEGRATION_STATUS: &str = "integration";
pub(crate) const SNAPSHOT: &str = "SNAPSHOT";
pub(crate) const STAMP_SEPARATOR: char = '.';
pub(crate) const TIME_DESIGNATOR: char = 'T';
pub(crate) const STAMP_DATE_DIGITS: usize = 8;
pub(crate) const STAMP_TIME_DIGITS: usize = 6;
pub(crate) const GROUP_SEPARATOR: char = '.';
pub(crate) const VERSION_SEPARATOR: char = '-';
pub(crate) const MAVEN_LOCAL: &str = "mavenLocal";
pub(crate) const METADATA_FILE: &str = "maven-metadata.xml";
pub(crate) const LOCAL_METADATA_FILE: &str = "maven-metadata-local.xml";
pub(crate) const METADATA_MODEL_VERSION: &str = "1.1.0";
pub(crate) const CHECKSUMS: [Checksum; 4] = [Checksum::Sha1, Checksum::Md5, Checksum::Sha256, Checksum::Sha512];
pub(crate) const ARTIFACT_ID: &str = "artifactId";
pub(crate) const GROUP_ID: &str = "groupId";
pub(crate) const VERSION_FIELD: &str = "version";
pub(crate) const EXTENSION_FIELD: &str = "artifact extension";
pub(crate) const CLASSIFIER_FIELD: &str = "artifact classifier";
pub(crate) const NULL: &str = "null";
pub(crate) const FORBIDDEN_IN_FILE_NAME: [char; 2] = ['\\', '/'];
