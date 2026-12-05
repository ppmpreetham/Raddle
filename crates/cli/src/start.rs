use std::{env, ffi::OsString, path::PathBuf};

use clap::{
    Args,
    builder::{StringValueParser, TypedValueParser},
};
use raddle_model::{Property, StartParameter};

use super::config::{PROPERTY_SEPARATOR, USER_HOME, USER_HOME_ENV, USER_HOME_PROPERTY};

#[derive(Debug, Args)]
pub struct Start {
    #[arg(
        short = 'P',
        long = "project-prop",
        value_name = "NAME=VALUE",
        value_parser = StringValueParser::new().map(property),
        help = "Sets a project property for the build script (for example, -Pmyprop=myvalue)."
    )]
    project_properties: Vec<Property>,
    #[arg(
        short = 'D',
        long = "system-prop",
        value_name = "NAME=VALUE",
        value_parser = StringValueParser::new().map(property),
        help = "Sets a JVM system property (for example, -Dmyprop=myvalue)."
    )]
    system_properties: Vec<Property>,
    #[arg(
        short = 'g',
        long = "gradle-user-home",
        value_name = "DIR",
        help = "Specifies the Raddle user home directory. Default is ~/.gradle."
    )]
    user_home: Option<PathBuf>,
}

impl From<Start> for StartParameter {
    fn from(start: Start) -> Self {
        let home = user_home(
            start.user_home,
            &start.system_properties,
            env::var_os(USER_HOME_ENV),
            env::home_dir(),
        );
        Self::new(home, env::vars_os(), start.system_properties, start.project_properties)
    }
}

fn user_home(
    flag: Option<PathBuf>,
    system: &[Property],
    environment: Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    flag.or_else(|| {
        system
            .iter()
            .rfind(|(name, _)| name == USER_HOME_PROPERTY)
            .map(|(_, value)| PathBuf::from(value))
    })
    .or_else(|| environment.map(PathBuf::from))
    .or_else(|| home.map(|home| home.join(USER_HOME)))
}

fn property(mut text: String) -> Property {
    let value = text.find(PROPERTY_SEPARATOR).map_or_else(String::new, |at| {
        let value = text.split_off(at + PROPERTY_SEPARATOR.len_utf8());
        text.pop();
        value
    });
    (text, value)
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, path::PathBuf};

    use super::{property, user_home};

    #[test]
    fn user_home_follows_gradle_precedence() {
        let system = [property("gradle.user.home=system".to_owned())];
        let environment = || Some(OsString::from("environment"));
        let home = || Some(PathBuf::from("home"));
        assert_eq!(
            [
                user_home(Some(PathBuf::from("flag")), &system, environment(), home()),
                user_home(None, &system, environment(), home()),
                user_home(None, &[], environment(), home()),
                user_home(None, &[], None, home()),
            ],
            [
                Some(PathBuf::from("flag")),
                Some(PathBuf::from("system")),
                Some(PathBuf::from("environment")),
                Some(PathBuf::from("home").join(".gradle")),
            ]
        );
    }

    #[test]
    fn properties_split_at_the_first_separator() {
        assert_eq!(
            ["name=value", "name", "name=a=b", "=value"].map(|text| property(text.to_owned())),
            [
                ("name".to_owned(), "value".to_owned()),
                ("name".to_owned(), String::new()),
                ("name".to_owned(), "a=b".to_owned()),
                (String::new(), "value".to_owned()),
            ]
        );
    }
}
