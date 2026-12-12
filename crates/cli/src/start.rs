use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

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
    #[arg(
        short = 'I',
        long = "init-script",
        value_name = "FILE",
        help = "Specifies an initialization script."
    )]
    init_scripts: Vec<PathBuf>,
    #[arg(long = "offline", help = "Execute the build without accessing network resources.")]
    offline: bool,
    #[arg(
        short = 'U',
        long = "refresh-dependencies",
        help = "Refreshes the state of dependencies."
    )]
    refresh_dependencies: bool,
    #[arg(
        long = "write-locks",
        help = "Persists dependency resolution for locked configurations. Ignores existing locking information if it exists."
    )]
    write_locks: bool,
    #[arg(
        short = 'M',
        long = "write-verification-metadata",
        value_name = "KINDS",
        value_delimiter = ',',
        help = "Generates checksums for dependencies used in the project (comma-separated list)."
    )]
    write_verification_metadata: Vec<String>,
    #[arg(
        short = 'F',
        long = "dependency-verification",
        value_name = "MODE",
        value_parser = ["strict", "lenient", "off"],
        help = "Configures the dependency verification mode. Values are 'strict', 'lenient' or 'off'."
    )]
    dependency_verification: Option<String>,
    #[arg(
        long = "update-locks",
        value_name = "MODULES",
        help = "Performs a partial update of the dependency lock. Allows passed-in module notations to change version."
    )]
    update_locks: Vec<String>,
}

impl Start {
    pub fn user_home(&self) -> Option<PathBuf> {
        user_home(
            self.user_home.as_deref(),
            &self.system_properties,
            env::var_os(USER_HOME_ENV),
            env::home_dir(),
        )
    }

    pub fn into_parameter(self, user_home: Option<&Path>) -> StartParameter<'_> {
        StartParameter::new(
            user_home,
            env::vars_os(),
            self.system_properties,
            self.project_properties,
        )
        .init_scripts(self.init_scripts)
        .offline(self.offline, self.refresh_dependencies)
        .locks(self.write_locks, self.update_locks)
        .verification(self.dependency_verification)
        .write_verification(self.write_verification_metadata)
    }
}

fn user_home(
    flag: Option<&Path>,
    system: &[Property],
    environment: Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    flag.map(Path::to_path_buf)
        .or_else(|| {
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
    use std::{
        ffi::OsString,
        path::{Path, PathBuf},
    };

    use super::{property, user_home};

    #[test]
    fn user_home_follows_gradle_precedence() {
        let system = [property("gradle.user.home=system".to_owned())];
        let environment = || Some(OsString::from("environment"));
        let home = || Some(PathBuf::from("home"));
        assert_eq!(
            [
                user_home(Some(Path::new("flag")), &system, environment(), home()),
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
