use super::{Credentials, Deserialize};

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

impl CredentialsFile {
    pub fn resolve(&self, name: &str) -> Credentials {
        match self {
            Self::Properties(CredentialsKind::Password) => Credentials::PasswordProperties(name.to_owned()),
            Self::Properties(CredentialsKind::Header) => Credentials::HeaderProperties(name.to_owned()),
            Self::Password { username, password } => Credentials::Password {
                username: username.as_str().to_owned(),
                password: password.as_str().to_owned(),
            },
            Self::Header { header, value } => Credentials::Header {
                name: header.as_str().to_owned(),
                value: value.as_str().to_owned(),
            },
        }
    }
}
