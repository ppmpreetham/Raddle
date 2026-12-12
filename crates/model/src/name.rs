use std::{borrow::Borrow, fmt, marker::PhantomData};

use derive_more::Into;
use itertools::Itertools;
use serde::Deserialize;
use strum::{Display, IntoStaticStr};
use thiserror::Error;

use super::{
    Path,
    config::{FORBIDDEN, FORBIDDEN_AT_EDGE, GROUP_SEPARATOR, INCLUDE_HINT, SEPARATOR},
};

pub(crate) fn implicit_group<'a>(path: &'a Path, root: &'a str) -> impl fmt::Display + 'a {
    fmt::from_fn(move |f| {
        let mut segments = path.segments();
        if segments.next_back().is_none() {
            return Ok(());
        }
        f.write_str(root)?;
        segments.try_for_each(|segment| write!(f, "{GROUP_SEPARATOR}{segment}"))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, Display)]
#[strum(serialize_all = "kebab-case")]
pub enum TaskProperty {
    Command,
    Delete,
    From,
    Into,
    Archive,
    #[strum(serialize = "archiveClassifier")]
    ArchiveClassifier,
    Source,
    Classpath,
    #[strum(serialize = "destinationDirectory")]
    DestinationDirectory,
    Options,
    Title,
    #[strum(serialize = "mainClass")]
    MainClass,
    #[strum(serialize = "jvmArgs")]
    JvmArgs,
    Args,
    #[strum(serialize = "applicationName")]
    ApplicationName,
    #[strum(serialize = "executableDir")]
    ExecutableDir,
    #[strum(serialize = "defaultJvmOpts")]
    DefaultJvmOpts,
    #[strum(serialize = "outputDirectory")]
    OutputDirectory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, IntoStaticStr, Display)]
pub enum TaskType {
    DefaultTask,
    Exec,
    Delete,
    Copy,
    Zip,
    Jar,
    JavaCompile,
    Javadoc,
    JavaExec,
    CreateStartScripts,
    #[serde(skip)]
    GenerateMavenPom,
    #[serde(skip)]
    GenerateModuleMetadata,
    #[serde(skip)]
    PublishToMavenRepository,
    #[serde(skip)]
    PublishToMavenLocal,
}

impl TaskType {
    pub(crate) const fn qualified(self) -> &'static str {
        match self {
            Self::DefaultTask => "raddle.DefaultTask",
            Self::Exec => "raddle.Exec",
            Self::Delete => "raddle.Delete",
            Self::Copy => "raddle.Copy",
            Self::Zip => "raddle.Zip",
            Self::Jar => "raddle.Jar",
            Self::JavaCompile => "raddle.JavaCompile",
            Self::Javadoc => "raddle.Javadoc",
            Self::JavaExec => "raddle.JavaExec",
            Self::CreateStartScripts => "raddle.CreateStartScripts",
            Self::GenerateMavenPom => "raddle.GenerateMavenPom",
            Self::GenerateModuleMetadata => "raddle.GenerateModuleMetadata",
            Self::PublishToMavenRepository => "raddle.PublishToMavenRepository",
            Self::PublishToMavenLocal => "raddle.PublishToMavenLocal",
        }
    }

    pub(crate) const fn properties(self) -> &'static [TaskProperty] {
        match self {
            Self::DefaultTask
            | Self::GenerateMavenPom
            | Self::GenerateModuleMetadata
            | Self::PublishToMavenRepository
            | Self::PublishToMavenLocal => &[],
            Self::Exec => &[TaskProperty::Command],
            Self::Delete => &[TaskProperty::Delete],
            Self::Copy => &[TaskProperty::From, TaskProperty::Into],
            Self::Zip => &[TaskProperty::From, TaskProperty::Archive],
            Self::Jar => &[
                TaskProperty::From,
                TaskProperty::Archive,
                TaskProperty::ArchiveClassifier,
            ],
            Self::JavaCompile => &[
                TaskProperty::Source,
                TaskProperty::Classpath,
                TaskProperty::DestinationDirectory,
                TaskProperty::Options,
            ],
            Self::Javadoc => &[
                TaskProperty::Source,
                TaskProperty::Classpath,
                TaskProperty::DestinationDirectory,
                TaskProperty::Title,
            ],
            Self::JavaExec => &[
                TaskProperty::Classpath,
                TaskProperty::MainClass,
                TaskProperty::JvmArgs,
                TaskProperty::Args,
            ],
            Self::CreateStartScripts => &[
                TaskProperty::Classpath,
                TaskProperty::MainClass,
                TaskProperty::ApplicationName,
                TaskProperty::ExecutableDir,
                TaskProperty::DefaultJvmOpts,
                TaskProperty::OutputDirectory,
            ],
        }
    }
}

pub trait Noun {
    const DESCRIPTION: &'static str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Task {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Project {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Configuration {}

impl Noun for Task {
    const DESCRIPTION: &'static str = "task name";
}

impl Noun for Project {
    const DESCRIPTION: &'static str = "project name";
}

impl Noun for Configuration {
    const DESCRIPTION: &'static str = "configuration name";
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String", bound = "N: Noun")]
pub struct Name<N> {
    text: String,
    noun: PhantomData<N>,
}

impl<N: Noun> Name<N> {
    pub fn into_string(self) -> String {
        self.text
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl<N> Borrow<str> for Name<N> {
    fn borrow(&self) -> &str {
        &self.text
    }
}

impl<N: Noun> TryFrom<String> for Name<N> {
    type Error = NameError;

    fn try_from(text: String) -> Result<Self, NameError> {
        validate(&text, N::DESCRIPTION).map(|()| Self {
            text,
            noun: PhantomData,
        })
    }
}

#[derive(Debug, Error)]
pub enum NameError {
    #[error("The {0} must not be empty.")]
    Empty(&'static str),
    #[error(
        "The {description} '{name}' must not contain any of the following characters: [{}].",
        FORBIDDEN.iter().format(", ")
    )]
    Forbidden { description: &'static str, name: String },
    #[error("The {description} '{name}' must not start or end with a '{FORBIDDEN_AT_EDGE}'.")]
    Edge { description: &'static str, name: String },
}

#[derive(Debug, Error)]
#[error("{0} {INCLUDE_HINT}")]
pub struct IncludeError(NameError);

#[derive(Debug, Deserialize, Into)]
#[serde(try_from = "String")]
pub struct Include(Path);

impl TryFrom<String> for Include {
    type Error = IncludeError;

    fn try_from(text: String) -> Result<Self, IncludeError> {
        let text = text
            .strip_prefix(SEPARATOR)
            .unwrap_or(&text)
            .trim_end_matches(SEPARATOR);
        if text.is_empty() {
            return Ok(Self(Path::ROOT));
        }
        text.split(SEPARATOR)
            .try_fold(Path::ROOT, |path, segment| {
                validate(segment, Project::DESCRIPTION).map(|()| path.child(segment))
            })
            .map(Self)
            .map_err(IncludeError)
    }
}

pub fn validate(name: &str, description: &'static str) -> Result<(), NameError> {
    let owned = || name.to_owned();
    if name.is_empty() {
        Err(NameError::Empty(description))
    } else if name.contains(FORBIDDEN) {
        Err(NameError::Forbidden {
            description,
            name: owned(),
        })
    } else if name.starts_with(FORBIDDEN_AT_EDGE) || name.ends_with(FORBIDDEN_AT_EDGE) {
        Err(NameError::Edge {
            description,
            name: owned(),
        })
    } else {
        Ok(())
    }
}
