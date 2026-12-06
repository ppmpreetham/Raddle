use super::PathBuf;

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
