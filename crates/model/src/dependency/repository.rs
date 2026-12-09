use regex::Regex;
use serde::Deserialize;

use super::{AttributeValue, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Credentials {
    Password { username: String, password: String },
    Header { name: String, value: String },
    PasswordProperties(String),
    HeaderProperties(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IvyRoot {
    Path(PathBuf),
    Url(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IvyRepository {
    pub root: IvyRoot,
    pub artifact_patterns: Vec<String>,
    pub ivy_patterns: Vec<String>,
    pub m2compatible: bool,
    pub credentials: Option<Credentials>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repository {
    Maven(PathBuf),
    Remote(String, Option<Credentials>),
    Ivy(IvyRepository),
    MavenLocal,
    FlatDir(Vec<PathBuf>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentMatch {
    Simple,
    SubGroup,
    Regex,
    Module,
}

#[derive(Debug, Clone)]
pub struct Patterns {
    pub group: Regex,
    pub module: Option<Regex>,
    pub version: Option<Regex>,
}

impl PartialEq for Patterns {
    fn eq(&self, other: &Self) -> bool {
        let same = |left: Option<&Regex>, right: Option<&Regex>| left.map(Regex::as_str) == right.map(Regex::as_str);
        self.group.as_str() == other.group.as_str()
            && same(self.module.as_ref(), other.module.as_ref())
            && same(self.version.as_ref(), other.version.as_ref())
    }
}

impl Eq for Patterns {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentSpec {
    pub kind: ContentMatch,
    pub group: String,
    pub module: Option<String>,
    pub version: Option<String>,
    pub patterns: Option<Patterns>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MavenContent {
    #[default]
    All,
    ReleasesOnly,
    SnapshotsOnly,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Content {
    pub includes: Vec<ContentSpec>,
    pub excludes: Vec<ContentSpec>,
    pub only_for: Option<Vec<String>>,
    pub not_for: Option<Vec<String>>,
    pub required: Vec<(String, Vec<AttributeValue>)>,
    pub maven: MavenContent,
    pub sources: Vec<MetadataSource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataSource {
    GradleMetadata,
    Descriptor,
    Artifact,
    IgnoreRedirection,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exclusive {
    pub repositories: Vec<usize>,
    pub includes: Vec<ContentSpec>,
}
