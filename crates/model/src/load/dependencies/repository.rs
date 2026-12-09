use std::{fmt, marker::PhantomData};

use super::{
    Content, ContentFile, Credentials, DEFAULT_REPOSITORY_NAME, Deserialize, Deserializer, FLAT_DIR_NAME, FsPath,
    GOOGLE_NAME, GOOGLE_URL, GRADLE_ARTIFACT_PATTERN, GRADLE_IVY_PATTERN, IVY_ARTIFACT_PATTERN, IVY_REPOSITORY_NAME,
    IvyRepository, IvyRoot, MAVEN_CENTRAL_NAME, MAVEN_CENTRAL_URL, MAVEN_LOCAL_NAME, MapAccess, MapAccessDeserializer,
    MavenContent, MetadataSource, REMOTE_SCHEMES, Repository, Visitor, de,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub enum RepositoryFile {
    Maven(UrlOr<MavenTable>),
    Ivy(UrlOr<IvyTable>),
    MavenLocal,
    MavenCentral,
    Google,
    FlatDir(Vec<String>),
}

#[derive(Debug)]
pub struct UrlOr<T>(T);

struct UrlOrVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de> + From<String>> Visitor<'de> for UrlOrVisitor<T> {
    type Value = UrlOr<T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a repository url or table")
    }

    fn visit_str<E: de::Error>(self, url: &str) -> Result<Self::Value, E> {
        Ok(UrlOr(T::from(url.to_owned())))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(UrlOr)
    }
}

impl<'de, T: Deserialize<'de> + From<String>> Deserialize<'de> for UrlOr<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(UrlOrVisitor(PhantomData))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "kebab-case")]
pub struct MavenTable {
    url: String,
    name: Option<String>,
    credentials: Option<CredentialsFile>,
    #[serde(default)]
    content: ContentFile,
    #[serde(default)]
    maven_content: MavenContent,
    #[serde(default)]
    metadata_sources: Vec<MavenSource>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MavenSource {
    GradleMetadata,
    MavenPom,
    Artifact,
    IgnoreGradleMetadataRedirection,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IvySource {
    GradleMetadata,
    IvyDescriptor,
    Artifact,
    IgnoreGradleMetadataRedirection,
}

impl From<MavenSource> for MetadataSource {
    fn from(source: MavenSource) -> Self {
        match source {
            MavenSource::GradleMetadata => Self::GradleMetadata,
            MavenSource::MavenPom => Self::Descriptor,
            MavenSource::Artifact => Self::Artifact,
            MavenSource::IgnoreGradleMetadataRedirection => Self::IgnoreRedirection,
        }
    }
}

impl From<IvySource> for MetadataSource {
    fn from(source: IvySource) -> Self {
        match source {
            IvySource::GradleMetadata => Self::GradleMetadata,
            IvySource::IvyDescriptor => Self::Descriptor,
            IvySource::Artifact => Self::Artifact,
            IvySource::IgnoreGradleMetadataRedirection => Self::IgnoreRedirection,
        }
    }
}

fn sources<T: Into<MetadataSource>>(declared: Vec<T>) -> Vec<MetadataSource> {
    declared.into_iter().map(Into::into).collect()
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IvyLayout {
    #[default]
    Gradle,
    Maven,
    Ivy,
    Pattern,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct IvyTable {
    url: String,
    name: Option<String>,
    #[serde(default)]
    layout: IvyLayout,
    #[serde(default)]
    artifact_patterns: Vec<String>,
    #[serde(default)]
    ivy_patterns: Vec<String>,
    #[serde(default)]
    m2compatible: bool,
    credentials: Option<CredentialsFile>,
    #[serde(default)]
    content: ContentFile,
    #[serde(default)]
    metadata_sources: Vec<IvySource>,
}

impl From<String> for MavenTable {
    fn from(url: String) -> Self {
        Self {
            url,
            name: None,
            credentials: None,
            content: ContentFile::default(),
            maven_content: MavenContent::All,
            metadata_sources: Vec::new(),
        }
    }
}

impl From<String> for IvyTable {
    fn from(url: String) -> Self {
        Self {
            url,
            name: None,
            layout: IvyLayout::Gradle,
            artifact_patterns: Vec::new(),
            ivy_patterns: Vec::new(),
            m2compatible: false,
            credentials: None,
            content: ContentFile::default(),
            metadata_sources: Vec::new(),
        }
    }
}

impl IvyTable {
    fn located(self, dir: &FsPath, name: &str) -> (Repository, Content) {
        let (artifacts, ivys, m2compatible) = match self.layout {
            IvyLayout::Gradle => (
                vec![GRADLE_ARTIFACT_PATTERN.to_owned()],
                vec![GRADLE_IVY_PATTERN.to_owned()],
                false,
            ),
            IvyLayout::Maven => (
                vec![GRADLE_ARTIFACT_PATTERN.to_owned()],
                vec![GRADLE_IVY_PATTERN.to_owned()],
                true,
            ),
            IvyLayout::Ivy => (
                vec![IVY_ARTIFACT_PATTERN.to_owned()],
                vec![IVY_ARTIFACT_PATTERN.to_owned()],
                false,
            ),
            IvyLayout::Pattern => (self.artifact_patterns, self.ivy_patterns, self.m2compatible),
        };
        let root = if REMOTE_SCHEMES.iter().any(|scheme| self.url.starts_with(scheme)) {
            IvyRoot::Url(self.url)
        } else {
            IvyRoot::Path(dir.join(self.url))
        };
        let repository = Repository::Ivy(IvyRepository {
            root,
            artifact_patterns: artifacts,
            ivy_patterns: ivys,
            m2compatible,
            credentials: self.credentials.map(|credentials| credentials.resolve(name)),
        });
        (
            repository,
            self.content
                .into_content((MavenContent::All, sources(self.metadata_sources))),
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CredentialsKind {
    Password,
    Header,
}

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum CredentialsFile {
    Properties(CredentialsKind),
    Password { username: String, password: String },
    Header { header: String, value: String },
}

fn uniquify(proposed: &str, taken: &[String]) -> String {
    if !taken.iter().any(|name| name == proposed) {
        return proposed.to_owned();
    }
    (2..=taken.len() + 1)
        .map(|index| format!("{proposed}{index}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_default()
}

impl CredentialsFile {
    fn resolve(self, name: &str) -> Credentials {
        match self {
            Self::Properties(CredentialsKind::Password) => Credentials::PasswordProperties(name.to_owned()),
            Self::Properties(CredentialsKind::Header) => Credentials::HeaderProperties(name.to_owned()),
            Self::Password { username, password } => Credentials::Password { username, password },
            Self::Header { header, value } => Credentials::Header { name: header, value },
        }
    }
}

impl RepositoryFile {
    const fn default_name(&self) -> &'static str {
        match self {
            Self::Maven(_) => DEFAULT_REPOSITORY_NAME,
            Self::Ivy(_) => IVY_REPOSITORY_NAME,
            Self::MavenLocal => MAVEN_LOCAL_NAME,
            Self::MavenCentral => MAVEN_CENTRAL_NAME,
            Self::Google => GOOGLE_NAME,
            Self::FlatDir(_) => FLAT_DIR_NAME,
        }
    }

    pub fn located(self, dir: &FsPath, taken: &mut Vec<String>) -> (Repository, Content) {
        let explicit = match &self {
            Self::Maven(UrlOr(MavenTable { name: Some(name), .. }))
            | Self::Ivy(UrlOr(IvyTable { name: Some(name), .. })) => Some(name.as_str()),
            Self::Maven(_) | Self::Ivy(_) | Self::MavenLocal | Self::MavenCentral | Self::Google | Self::FlatDir(_) => {
                None
            }
        };
        let proposed = explicit
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.default_name());
        let name = uniquify(proposed, taken);
        taken.push(name);
        let name = taken.last().map_or(DEFAULT_REPOSITORY_NAME, String::as_str);
        match self {
            Self::Maven(UrlOr(MavenTable {
                url,
                credentials,
                content,
                maven_content,
                metadata_sources,
                ..
            })) => {
                let repository = if REMOTE_SCHEMES.iter().any(|scheme| url.starts_with(scheme)) {
                    Repository::Remote(url, credentials.map(|credentials| credentials.resolve(name)))
                } else {
                    Repository::Maven(dir.join(url))
                };
                (
                    repository,
                    content.into_content((maven_content, sources(metadata_sources))),
                )
            }
            Self::Ivy(UrlOr(table)) => table.located(dir, name),
            Self::MavenLocal => (Repository::MavenLocal, Content::default()),
            Self::MavenCentral => (
                Repository::Remote(MAVEN_CENTRAL_URL.to_owned(), None),
                Content::default(),
            ),
            Self::Google => (Repository::Remote(GOOGLE_URL.to_owned(), None), Content::default()),
            Self::FlatDir(dirs) => (
                Repository::FlatDir(dirs.into_iter().map(|path| dir.join(path)).collect()),
                Content::default(),
            ),
        }
    }
}
