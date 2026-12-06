use super::{
    Credentials, DEFAULT_REPOSITORY_NAME, Deserialize, FLAT_DIR_NAME, FsPath, GOOGLE_NAME, GOOGLE_URL,
    GRADLE_ARTIFACT_PATTERN, GRADLE_IVY_PATTERN, IVY_ARTIFACT_PATTERN, IVY_REPOSITORY_NAME, IvyRepository, IvyRoot,
    MAVEN_CENTRAL_NAME, MAVEN_CENTRAL_URL, MAVEN_LOCAL_NAME, REMOTE_SCHEMES, Repository,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub enum RepositoryFile {
    Maven(MavenFile),
    Ivy(IvyFile),
    MavenLocal,
    MavenCentral,
    Google,
    FlatDir(Vec<String>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum MavenFile {
    Url(String),
    Table(MavenTable),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MavenTable {
    url: String,
    name: Option<String>,
    credentials: Option<CredentialsFile>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum IvyFile {
    Url(String),
    Table(IvyTable),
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
}

impl IvyTable {
    fn located(self, dir: &FsPath, name: &str) -> Repository {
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
        Repository::Ivy(IvyRepository {
            root,
            artifact_patterns: artifacts,
            ivy_patterns: ivys,
            m2compatible,
            credentials: self.credentials.map(|credentials| credentials.resolve(name)),
        })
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

    pub fn located(self, dir: &FsPath, taken: &mut Vec<String>) -> Repository {
        let explicit = match &self {
            Self::Maven(MavenFile::Table(MavenTable { name: Some(name), .. }))
            | Self::Ivy(IvyFile::Table(IvyTable { name: Some(name), .. })) => Some(name.as_str()),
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
            Self::Maven(MavenFile::Url(url)) if REMOTE_SCHEMES.iter().any(|scheme| url.starts_with(scheme)) => {
                Repository::Remote(url, None)
            }
            Self::Maven(MavenFile::Table(MavenTable { url, credentials, .. }))
                if REMOTE_SCHEMES.iter().any(|scheme| url.starts_with(scheme)) =>
            {
                Repository::Remote(url, credentials.map(|credentials| credentials.resolve(name)))
            }
            Self::Maven(MavenFile::Url(url) | MavenFile::Table(MavenTable { url, .. })) => {
                Repository::Maven(dir.join(url))
            }
            Self::Ivy(IvyFile::Url(url)) => IvyTable {
                url,
                name: None,
                layout: IvyLayout::Gradle,
                artifact_patterns: Vec::new(),
                ivy_patterns: Vec::new(),
                m2compatible: false,
                credentials: None,
            }
            .located(dir, name),
            Self::Ivy(IvyFile::Table(table)) => table.located(dir, name),
            Self::MavenLocal => Repository::MavenLocal,
            Self::MavenCentral => Repository::Remote(MAVEN_CENTRAL_URL.to_owned(), None),
            Self::Google => Repository::Remote(GOOGLE_URL.to_owned(), None),
            Self::FlatDir(dirs) => Repository::FlatDir(dirs.into_iter().map(|path| dir.join(path)).collect()),
        }
    }
}
