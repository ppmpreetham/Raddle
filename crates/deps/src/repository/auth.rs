use std::fmt::Write;

use base64::{Engine, engine::general_purpose::STANDARD};
use raddle_model::{Build, Credentials, ProjectId, Scope};

use super::config::{
    AUTHORIZATION_HEADER, BASIC_SCHEME, HEADER_NAME_PROPERTY, HEADER_VALUE_PROPERTY, PASSWORD_PROPERTY,
    USERNAME_PROPERTY,
};

pub type Header = (String, String);

fn basic(username: &str, password: &str) -> Header {
    let token = STANDARD.encode(format!("{username}:{password}"));
    (AUTHORIZATION_HEADER.to_owned(), format!("{BASIC_SCHEME} {token}"))
}

fn from_properties(build: &Build, project: ProjectId, identity: &str, names: [&str; 2]) -> Result<[String; 2], String> {
    if identity.is_empty()
        || !identity
            .chars()
            .all(|character| character.is_alphabetic() || character.is_ascii_digit())
    {
        return Err(format!(
            "Identity may contain only letters and digits, received: {identity}"
        ));
    }
    let properties = build.properties();
    let keys = names.map(|name| format!("{identity}{name}"));
    let values = keys.each_ref().map(|key| properties.get(Scope::Gradle(project), key));
    if let [Some(first), Some(second)] = values {
        return Ok([first.to_owned(), second.to_owned()]);
    }
    let missing =
        keys.iter()
            .zip(values)
            .filter(|(_, value)| value.is_none())
            .fold(String::new(), |mut missing, (key, _)| {
                write!(
                    missing,
                    "
  - {key}"
                )
                .ok();
                missing
            });
    Err(format!(
        "The following Gradle properties are missing for '{identity}' credentials:{missing}"
    ))
}

pub fn header(build: &Build, project: ProjectId, credentials: &Credentials) -> Result<Header, String> {
    match credentials {
        Credentials::Password { username, password } => Ok(basic(username, password)),
        Credentials::Header { name, value } => Ok((name.to_owned(), value.to_owned())),
        Credentials::PasswordProperties(identity) => {
            let [username, password] =
                from_properties(build, project, identity, [USERNAME_PROPERTY, PASSWORD_PROPERTY])?;
            Ok(basic(&username, &password))
        }
        Credentials::HeaderProperties(identity) => {
            let [name, value] =
                from_properties(build, project, identity, [HEADER_NAME_PROPERTY, HEADER_VALUE_PROPERTY])?;
            Ok((name, value))
        }
    }
}
