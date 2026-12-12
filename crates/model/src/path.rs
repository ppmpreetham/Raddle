use std::{borrow::Cow, cmp::Ordering, fmt};

use glob::{Pattern, PatternError};
use serde::Deserialize;

use super::{ConfigurationId, TaskId, config::SEPARATOR};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Path(Cow<'static, str>);

impl Path {
    pub const ROOT: Self = Self(Cow::Borrowed(":"));

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        if text.is_empty() {
            return None;
        }
        let mut normalized = String::with_capacity(text.len());
        if text.starts_with(SEPARATOR) {
            normalized.push(SEPARATOR);
        }
        segments(text).enumerate().for_each(|(index, segment)| {
            if index > 0 {
                normalized.push(SEPARATOR);
            }
            normalized.push_str(segment);
        });
        Some(Self(Cow::Owned(normalized)))
    }

    #[must_use]
    pub fn is_absolute(&self) -> bool {
        self.0.starts_with(SEPARATOR)
    }

    pub(crate) fn depth(&self) -> usize {
        self.segments().count()
    }

    pub fn segments(&self) -> impl DoubleEndedIterator<Item = &str> {
        segments(&self.0)
    }

    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.segments().next_back()
    }

    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        match self.0.rfind(SEPARATOR) {
            Some(0) if self.0.len() > 1 => Some(Self::ROOT),
            Some(0) | None => None,
            Some(end) => Some(Self(Cow::Owned(self.0[..end].to_owned()))),
        }
    }

    #[must_use]
    pub fn child(&self, name: &str) -> Self {
        let separator = if self.0.is_empty() || self.0.ends_with(SEPARATOR) {
            ""
        } else {
            ":"
        };
        Self(Cow::Owned(format!("{}{separator}{name}", self.0)))
    }

    pub(crate) fn absolute(&self, path: Self) -> Self {
        if path.is_absolute() {
            return path;
        }
        let separator = if self.0.ends_with(SEPARATOR) { "" } else { ":" };
        Self(Cow::Owned(format!("{}{separator}{}", self.0, path.0)))
    }

    #[must_use]
    pub fn relative_to(&self, base: &Self) -> &str {
        self.0
            .strip_prefix(base.0.trim_end_matches(SEPARATOR))
            .and_then(|rest| rest.strip_prefix(SEPARATOR))
            .filter(|rest| !rest.is_empty())
            .unwrap_or(&self.0)
    }
}

impl AsRef<str> for Path {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Ord for Path {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_paths(&self.0, &other.0)
    }
}

impl PartialOrd for Path {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[must_use]
pub fn compare_paths(left: &str, right: &str) -> Ordering {
    let absolute = |path: &str| path.starts_with(SEPARATOR);
    absolute(left).cmp(&absolute(right)).then_with(|| {
        segments(left)
            .zip(segments(right))
            .map(|(left, right)| compare_names(left, right))
            .find(|ordering| ordering.is_ne())
            .unwrap_or_else(|| segments(left).count().cmp(&segments(right).count()))
    })
}

#[must_use]
pub fn compare_names(left: &str, right: &str) -> Ordering {
    compare_ignoring_case(left, right).then_with(|| left.cmp(right))
}

#[must_use]
pub fn compare_ignoring_case(left: &str, right: &str) -> Ordering {
    left.chars().map(fold_case).cmp(right.chars().map(fold_case))
}

fn segments(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    text.split(SEPARATOR).filter(|segment| !segment.is_empty())
}

fn fold_case(c: char) -> char {
    let upper = single(c.to_uppercase(), c);
    single(upper.to_lowercase(), upper)
}

fn single(mut mapped: impl ExactSizeIterator<Item = char>, fallback: char) -> char {
    (mapped.len() == 1).then(|| mapped.next()).flatten().unwrap_or(fallback)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct FilePattern {
    text: String,
    literal: bool,
}

impl FilePattern {
    pub(crate) const fn path(text: String) -> Self {
        Self { text, literal: true }
    }

    #[must_use]
    pub const fn is_literal(&self) -> bool {
        self.literal
    }

    #[must_use]
    pub fn is_path(&self) -> bool {
        self.literal || Pattern::escape(&self.text) == self.text
    }
}

impl AsRef<str> for FilePattern {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl TryFrom<String> for FilePattern {
    type Error = PatternError;

    fn try_from(text: String) -> Result<Self, PatternError> {
        Pattern::new(&text).map(|_| Self { text, literal: false })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSource {
    Pattern(FilePattern),
    Outputs(TaskId),
    Configuration(ConfigurationId),
}
