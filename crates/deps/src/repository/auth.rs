use std::fmt::Write;

use raddle_model::{Build, Credentials, ProjectId};

use super::config::{
    AUTHORIZATION_HEADER, BASE64_ALPHABET, BASIC_SCHEME, HEADER_NAME_PROPERTY, HEADER_VALUE_PROPERTY,
    PASSWORD_PROPERTY, USERNAME_PROPERTY,
};

pub type Header = (String, String);

fn base64(input: &[u8]) -> String {
    let mut encoded = String::with_capacity(input.len().div_ceil(3) * 4);
    input.chunks(3).for_each(|chunk| {
        let bytes = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let sextets = [
            bytes[0] >> 2,
            ((bytes[0] & 0b11) << 4) | (bytes[1] >> 4),
            ((bytes[1] & 0b1111) << 2) | (bytes[2] >> 6),
            bytes[2] & 0b11_1111,
        ];
        sextets.iter().take(chunk.len() + 1).for_each(|&sextet| {
            encoded.push(char::from(BASE64_ALPHABET[usize::from(sextet)]));
        });
        (chunk.len()..3).for_each(|_| encoded.push('='));
    });
    encoded
}

fn basic(username: &str, password: &str) -> Header {
    let token = base64(format!("{username}:{password}").as_bytes());
    (AUTHORIZATION_HEADER.to_owned(), format!("{BASIC_SCHEME} {token}"))
}

fn from_properties(build: &Build, project: ProjectId, identity: &str, names: [&str; 2]) -> Result<[String; 2], String> {
    if identity.is_empty() || !identity.chars().all(char::is_alphanumeric) {
        return Err(format!(
            "Identity may contain only letters and digits, received: {identity}"
        ));
    }
    let properties = build.properties();
    let keys = names.map(|name| format!("{identity}{name}"));
    let values = keys.each_ref().map(|key| properties.get(project, key));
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
