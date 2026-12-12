use std::{
    env::{self, consts::EXE_EXTENSION},
    fmt, fs,
    path::PathBuf,
};

use serde::{
    Deserialize, Deserializer,
    de::{self, Visitor},
};
use strum::IntoStaticStr;

use super::{
    FilePattern, FileSource,
    config::{
        HIGHEST_JAVA_VERSION, JAVA_HOME, JAVA_VERSION_KEY, JDK_BINARIES, LEGACY_JAVA_VERSION, PATH_VARIABLE,
        RELEASE_FILE, RELEASE_FLAG,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JavaVersion(u8);

impl JavaVersion {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let end = text
            .find(|character: char| !character.is_ascii_digit() && character != '.')
            .unwrap_or(text.len());
        let mut numbers = text[..end].trim_end_matches('.').split('.').map(|part| {
            part.parse::<i32>()
                .ok()
                .filter(|_| part.len() == 1 || !part.starts_with('0'))
                .and_then(|number| u32::try_from(number).ok())
        });
        let first = numbers.next().flatten().filter(|&first| first > 0)?;
        let second = numbers.next();
        if numbers.any(|number| number.is_none()) {
            return None;
        }
        let major = match (first, second) {
            (_, None) => first,
            (1, Some(minor)) => minor.filter(|&minor| minor > 0)?,
            (_, Some(minor)) => minor.map(|_| first)?,
        };
        Some(Self::of(major))
    }

    const fn of(major: u32) -> Self {
        Self(if major < HIGHEST_JAVA_VERSION {
            major as u8
        } else {
            HIGHEST_JAVA_VERSION as u8
        })
    }

    #[must_use]
    pub fn major(self) -> u32 {
        u32::from(self.0)
    }
}

impl fmt::Display for JavaVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.major() <= LEGACY_JAVA_VERSION {
            write!(f, "1.{}", self.0)
        } else {
            write!(f, "{}", self.0)
        }
    }
}

struct VersionVisitor;

impl Visitor<'_> for VersionVisitor {
    type Value = JavaVersion;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a java version")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<JavaVersion, E> {
        JavaVersion::parse(text)
            .ok_or_else(|| E::custom(format_args!("Could not determine Java version from '{text}'.")))
    }

    fn visit_i64<E: de::Error>(self, number: i64) -> Result<JavaVersion, E> {
        u32::try_from(number)
            .ok()
            .filter(|&major| major > 0)
            .map(JavaVersion::of)
            .ok_or_else(|| E::custom(format_args!("Could not determine Java version from '{number}'.")))
    }
}

impl<'de> Deserialize<'de> for JavaVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(VersionVisitor)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Compatibility {
    pub source: Option<JavaVersion>,
    pub target: Option<JavaVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compile {
    pub source: Vec<FileSource>,
    pub classpath: Vec<FileSource>,
    pub processors: Vec<FileSource>,
    pub destination: FilePattern,
    pub headers: Option<String>,
    pub generated: Option<String>,
    pub arguments: Vec<String>,
    pub(crate) release: Option<u8>,
    pub(crate) compatibility: Compatibility,
}

impl Compile {
    #[must_use]
    pub fn language(&self, toolchain: &Toolchain) -> Option<Language> {
        let source = self.compatibility.source.or(toolchain.version)?;
        let target = self.compatibility.target.unwrap_or(source);
        let flagged = self.arguments.iter().position(|argument| argument == RELEASE_FLAG);
        Some(match (self.release, flagged) {
            (Some(release), _) => Language::Release(release),
            (None, Some(flag)) => Language::Flagged {
                release: self.arguments.get(flag + 1).and_then(|release| release.parse().ok()),
                source,
                target,
            },
            (None, None) => Language::Compatibility { source, target },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Release(u8),
    Flagged {
        release: Option<u32>,
        source: JavaVersion,
        target: JavaVersion,
    },
    Compatibility {
        source: JavaVersion,
        target: JavaVersion,
    },
}

impl Language {
    #[must_use]
    pub const fn source(self) -> Option<JavaVersion> {
        match self {
            Self::Release(_) => None,
            Self::Flagged { source, .. } | Self::Compatibility { source, .. } => Some(source),
        }
    }

    pub(crate) fn target_jvm(self) -> u32 {
        match self {
            Self::Release(release) => u32::from(release),
            Self::Flagged { release, target, .. } => release.unwrap_or_else(|| target.major()),
            Self::Compatibility { target, .. } => target.major(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Javadoc {
    pub source: Vec<FileSource>,
    pub classpath: Vec<FileSource>,
    pub destination: FilePattern,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub classpath: Vec<FileSource>,
    pub main_class: Option<String>,
    pub jvm_args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartScripts {
    pub launch: Launch,
    pub application_name: String,
    pub executable_dir: String,
    pub output: FilePattern,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub enum JavaTool {
    Java,
    Javac,
    Javadoc,
}

#[derive(Debug)]
pub struct Toolchain {
    home: PathBuf,
    version: Option<JavaVersion>,
}

impl Toolchain {
    #[must_use]
    pub fn tool(&self, tool: JavaTool) -> PathBuf {
        self.home
            .join(JDK_BINARIES)
            .join(<&str>::from(tool))
            .with_extension(EXE_EXTENSION)
    }
}

pub(crate) fn toolchain() -> Option<Toolchain> {
    let home = env::var_os(JAVA_HOME).map(PathBuf::from).or_else(|| {
        env::split_paths(&env::var_os(PATH_VARIABLE)?)
            .map(|dir| dir.join(<&str>::from(JavaTool::Javac)).with_extension(EXE_EXTENSION))
            .find(|javac| javac.is_file())
            .and_then(|javac| fs::canonicalize(javac).ok())
            .and_then(|javac| Some(javac.parent()?.parent()?.to_path_buf()))
    })?;
    let version = fs::read_to_string(home.join(RELEASE_FILE)).ok().and_then(|release| {
        release
            .lines()
            .find_map(|line| line.strip_prefix(JAVA_VERSION_KEY))
            .and_then(|version| JavaVersion::parse(version.trim_matches('"')))
    });
    Some(Toolchain { home, version })
}

#[cfg(test)]
mod tests {
    use super::JavaVersion;

    #[test]
    fn java_versions_parse_like_gradle() {
        let parsed = [
            "1.8",
            "8",
            "11",
            "1.8.0_202",
            "21.0.2",
            "17.",
            "40",
            "1.0",
            "08",
            "x",
            "",
            "1..8",
            ".5",
        ]
        .map(|text| JavaVersion::parse(text).map(|version| version.to_string()));
        assert_eq!(
            parsed,
            [
                Some("1.8".to_owned()),
                Some("1.8".to_owned()),
                Some("11".to_owned()),
                Some("1.8".to_owned()),
                Some("21".to_owned()),
                Some("17".to_owned()),
                Some("32".to_owned()),
                None,
                None,
                None,
                None,
                None,
                None
            ]
        );
    }
}
