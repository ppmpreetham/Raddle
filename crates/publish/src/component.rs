use std::{
    borrow::Cow,
    ffi::OsStr,
    fmt,
    path::{Path, PathBuf},
};

use itertools::Itertools;
use raddle_model::{
    AttributeValue, Build, ConfigurationId, Coordinates, Exclude, ProjectId, Publication, TaskId, VersionConstraint,
    Work,
};

use super::{
    config::{
        API_VARIANTS, CATEGORY_ATTRIBUTE, COMPILE_SCOPE, LATEST, LATEST_INTEGRATION, LATEST_RELEASE,
        PLATFORM_CATEGORIES, POM_EXTENSION, RANGE_CLOSE, RANGE_OPEN, RELEASE, RUNTIME_SCOPE, SNAPSHOT,
        STAMP_DATE_DIGITS, STAMP_SEPARATOR, STAMP_TIME_DIGITS, VERSION_SEPARATOR, WILDCARD,
    },
    error::Failure,
};

#[derive(Debug, Clone, Copy)]
pub struct Variant<'a> {
    pub name: &'a str,
    pub configuration: ConfigurationId,
    pub scope: &'static str,
}

pub fn variants<'a>(build: &'a Build, publication: &'a Publication) -> impl Iterator<Item = Variant<'a>> {
    let configurations = build.configurations();
    publication
        .component()
        .into_iter()
        .flat_map(move |component| component.variants(configurations, publication.project()))
        .map(move |configuration| {
            let name = configurations.get(configuration).name();
            Variant {
                name,
                configuration,
                scope: if API_VARIANTS.contains(&name) {
                    COMPILE_SCOPE
                } else {
                    RUNTIME_SCOPE
                },
            }
        })
}

#[derive(Debug)]
pub struct Artifact<'a> {
    pub file: PathBuf,
    pub extension: &'a str,
    pub classifier: Option<&'a str>,
}

impl Artifact<'_> {
    fn is_unclassified(&self) -> bool {
        self.classifier.is_none_or(str::is_empty) && !self.extension.is_empty()
    }
}

pub fn task_artifacts(build: &Build, task: TaskId) -> impl Iterator<Item = Artifact<'_>> {
    let (tasks, dir) = (build.tasks(), build.projects().dir(build.tasks().project(task)));
    let spec = tasks.spec(task);
    let classifier = match spec.work() {
        Work::Action(action) => action.classifier(),
        Work::Lifecycle | Work::Builtin(_) | Work::Invalid(_) => None,
    };
    spec.outputs().map(move |pattern| Artifact {
        file: dir.join(pattern.as_ref()),
        extension: Path::new(pattern.as_ref())
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default(),
        classifier,
    })
}

pub fn artifacts(build: &Build, configuration: ConfigurationId) -> impl Iterator<Item = Artifact<'_>> {
    build
        .configurations()
        .artifacts(configuration)
        .flat_map(move |task| task_artifacts(build, task))
}

pub fn component_artifacts<'a>(build: &'a Build, publication: &'a Publication) -> Vec<Artifact<'a>> {
    variants(build, publication)
        .flat_map(|variant| build.configurations().artifacts(variant.configuration))
        .fold(Vec::new(), |mut unique, task| {
            if !unique.contains(&task) {
                unique.push(task);
            }
            unique
        })
        .into_iter()
        .flat_map(|task| task_artifacts(build, task))
        .collect()
}

pub fn packaging<'a>(artifacts: &[Artifact<'a>]) -> &'a str {
    let mut unclassified = artifacts.iter().filter(|artifact| artifact.is_unclassified());
    match (unclassified.next(), unclassified.next()) {
        (Some(only), None) => only.extension,
        _ => POM_EXTENSION,
    }
}

pub fn main_artifact(artifacts: &[Artifact<'_>]) -> Option<usize> {
    let packaging = packaging(artifacts);
    artifacts
        .iter()
        .position(|artifact| artifact.is_unclassified() && artifact.extension == packaging)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Excludes<'a> {
    All,
    Listed(&'a [Exclude]),
}

impl<'a> Excludes<'a> {
    pub const fn of(transitive: bool, excludes: &'a [Exclude]) -> Self {
        if transitive { Self::Listed(excludes) } else { Self::All }
    }

    pub fn rules(self) -> impl Iterator<Item = (&'a str, &'a str)> {
        let listed = match self {
            Self::All => &[][..],
            Self::Listed(excludes) => excludes,
        };
        matches!(self, Self::All)
            .then_some((WILDCARD, WILDCARD))
            .into_iter()
            .chain(listed.iter().map(|exclude| {
                (
                    exclude.group().unwrap_or(WILDCARD),
                    exclude.module().unwrap_or(WILDCARD),
                )
            }))
    }

    pub fn is_empty(&self) -> bool {
        self.rules().next().is_none()
    }
}

pub fn is_platform(attributes: &[(String, AttributeValue)]) -> bool {
    attributes.iter().any(|(name, value)| {
        name == CATEGORY_ATTRIBUTE
            && matches!(value, AttributeValue::Text(category) if PLATFORM_CATEGORIES.contains(&category.as_str()))
    })
}

pub fn requested(version: &VersionConstraint) -> Option<&str> {
    let (required, preferred, ..) = version.parts();
    Some(if required.is_empty() { preferred } else { required }).filter(|version| !version.is_empty())
}

pub fn maven_version(version: &str) -> Cow<'_, str> {
    match version {
        LATEST_INTEGRATION => Cow::Borrowed(LATEST),
        LATEST_RELEASE => Cow::Borrowed(RELEASE),
        _ => {
            let opened = version.strip_prefix(RANGE_OPEN.0);
            let inner = opened.unwrap_or(version);
            let closed = inner.strip_suffix(RANGE_CLOSE.0);
            match (opened, closed) {
                (None, None) => Cow::Borrowed(version),
                (Some(_), _) | (None, Some(_)) => Cow::Owned(format!(
                    "{}{}{}",
                    opened.map_or("", |_| RANGE_OPEN.1),
                    closed.unwrap_or(inner),
                    closed.map_or("", |_| RANGE_CLOSE.1)
                )),
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FileName<'a> {
    pub artifact: &'a str,
    pub version: &'a str,
    pub classifier: Option<&'a str>,
    pub extension: &'a str,
}

impl fmt::Display for FileName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{VERSION_SEPARATOR}{}", self.artifact, self.version)?;
        if let Some(classifier) = self.classifier.filter(|classifier| !classifier.is_empty()) {
            write!(f, "{VERSION_SEPARATOR}{classifier}")?;
        }
        if self.extension.is_empty() {
            Ok(())
        } else {
            write!(f, ".{}", self.extension)
        }
    }
}

fn stamp(version: &str) -> Option<(&str, &[u8])> {
    let (stamped, build) = version.rsplit_once(VERSION_SEPARATOR)?;
    let start = stamped.len().checked_sub(STAMP_DATE_DIGITS + STAMP_TIME_DIGITS + 2)?;
    let stamp = &stamped.as_bytes()[start..];
    let (date, time) = (&stamp[1..=STAMP_DATE_DIGITS], &stamp[STAMP_DATE_DIGITS + 2..]);
    let digits = |text: &[u8]| !text.is_empty() && text.iter().all(u8::is_ascii_digit);
    (stamp[0] == VERSION_SEPARATOR as u8 && digits(build.as_bytes()) && digits(date) && digits(time))
        .then(|| (&stamped[..start], &stamp[1..]))
}

pub fn is_integration(version: &str) -> bool {
    version.ends_with(SNAPSHOT)
        || stamp(version)
            .is_some_and(|(base, stamp)| !base.is_empty() && stamp[STAMP_DATE_DIGITS] == STAMP_SEPARATOR as u8)
}

pub fn is_snapshot(version: &str) -> bool {
    version
        .len()
        .checked_sub(SNAPSHOT.len())
        .and_then(|start| version.get(start..))
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(SNAPSHOT))
        || stamp(version).is_some()
}

pub fn project_coordinates(build: &Build, project: ProjectId) -> Result<Coordinates<'_>, Failure> {
    let publications = build.publications();
    let declared = move || publications.of(project).map(move |id| publications.get(id));
    let mut components = declared().filter(|publication| publication.component().is_some());
    if let (Some(only), None) = (components.next(), components.next()) {
        return Ok(only.coordinates(build));
    }
    let mut coordinates = declared().map(|publication| publication.coordinates(build));
    let Some(first) = coordinates.next() else {
        return Ok(Coordinates::implicit(build, project));
    };
    if coordinates.all(|other| other == first) {
        return Ok(first);
    }
    Err(Failure::Coordinates {
        project: build.projects().display(project).to_string(),
        publications: declared()
            .format_with("", |publication, f| {
                f(&format_args!(
                    "\n  - Maven publication '{}' with coordinates {}",
                    publication.name(),
                    publication.coordinates(build)
                ))
            })
            .to_string(),
    })
}
