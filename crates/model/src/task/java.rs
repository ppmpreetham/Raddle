use std::{
    env::{self, consts::EXE_EXTENSION},
    fmt, fs,
    path::{Path, PathBuf},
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
pub struct JavaVersion(u32);

impl JavaVersion {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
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
        Self(if major < HIGHEST_JAVA_VERSION { major } else { HIGHEST_JAVA_VERSION })
    }

    #[must_use]
    pub const fn major(self) -> u32 {
        self.0
    }
}

impl fmt::Display for JavaVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 <= LEGACY_JAVA_VERSION {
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
    pub headers: Option<FilePattern>,
    pub generated: Option<FilePattern>,
    pub arguments: Vec<String>,
    pub release: Option<u32>,
    pub compatibility: Compatibility,
}

impl Compile {
    #[must_use]
    pub fn versions(&self, toolchain: JavaVersion) -> Option<(JavaVersion, JavaVersion)> {
        self.release.is_none().then(|| {
            let source = self.compatibility.source.unwrap_or(toolchain);
            (source, self.compatibility.target.unwrap_or(source))
        })
    }

    #[must_use]
    pub fn flags_release(&self) -> bool {
        self.arguments.iter().any(|argument| argument == RELEASE_FLAG)
    }

    pub(crate) fn target_jvm(&self, toolchain: Option<JavaVersion>) -> Option<u32> {
        let flagged = self
            .arguments
            .iter()
            .skip_while(|argument| *argument != RELEASE_FLAG)
            .nth(1)
            .and_then(|release| release.parse().ok());
        self.release.or(flagged).or_else(|| {
            self.compatibility
                .target
                .or(self.compatibility.source)
                .or(toolchain)
                .map(JavaVersion::major)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Javadoc {
    pub source: Vec<FileSource>,
    pub classpath: Vec<FileSource>,
    pub destination: FilePattern,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub enum JavaTool {
    Javac,
    Javadoc,
}

#[must_use]
pub fn java_home() -> Option<PathBuf> {
    env::var_os(JAVA_HOME).map(PathBuf::from).or_else(|| {
        env::split_paths(&env::var_os(PATH_VARIABLE)?)
            .map(|dir| dir.join(<&str>::from(JavaTool::Javac)).with_extension(EXE_EXTENSION))
            .find(|javac| javac.is_file())
            .and_then(|javac| fs::canonicalize(javac).ok())
            .and_then(|javac| Some(javac.parent()?.parent()?.to_path_buf()))
    })
}

#[must_use]
pub fn java_tool(home: &Path, tool: JavaTool) -> PathBuf {
    home.join(JDK_BINARIES)
        .join(<&str>::from(tool))
        .with_extension(EXE_EXTENSION)
}

#[must_use]
pub fn java_version(home: &Path) -> Option<JavaVersion> {
    fs::read_to_string(home.join(RELEASE_FILE)).ok().and_then(|release| {
        release
            .lines()
            .find_map(|line| line.strip_prefix(JAVA_VERSION_KEY))
            .and_then(|version| JavaVersion::parse(version.trim_matches('"')))
    })
}

#[cfg(test)]
mod tests {
    use super::JavaVersion;

    #[test]
    fn java_versions_parse_like_gradle() {
        let parsed = ["1.8", "8", "11", "1.8.0_202", "21.0.2", "17.", "40", "1.0", "08", "x", "", "1..8", ".5"]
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
