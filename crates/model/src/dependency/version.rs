use std::{fmt, iter};

use itertools::{Either, Itertools};
use serde::Deserialize;

use super::config::{REJECT_ALL, STRICT_MARKER};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionConstraint {
    required: String,
    preferred: String,
    strict: String,
    rejected: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RichVersion {
    require: Option<String>,
    strictly: Option<String>,
    prefer: Option<String>,
    reject: Option<Vec<String>>,
    reject_all: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rejection<'v> {
    Keep,
    Clear,
    Replace(&'v [String]),
    All,
}

impl VersionConstraint {
    fn rejection<'v>(
        rich: &'v RichVersion,
        (mut required, mut preferred, mut strict): (&'v str, &'v str, &'v str),
    ) -> ((&'v str, &'v str, &'v str), Rejection<'v>) {
        let mut rejection = Rejection::Keep;
        if let Some(version) = &rich.require {
            (required, strict, rejection) = (version, "", Rejection::Clear);
        }
        if let Some(version) = &rich.strictly {
            (required, strict, rejection) = (version, version, Rejection::Clear);
        }
        if let Some(version) = &rich.prefer {
            (preferred, rejection) = (version, Rejection::Clear);
        }
        if let Some(versions) = &rich.reject {
            rejection = Rejection::Replace(versions);
        }
        if rich.reject_all == Some(true) {
            (required, preferred, strict, rejection) = ("", "", "", Rejection::All);
        }
        ((required, preferred, strict), rejection)
    }

    pub fn reconfigured<'v>(
        rich: &'v RichVersion,
        (required, preferred, strict, rejected): (&'v str, &'v str, &'v str, impl Iterator<Item = &'v str>),
    ) -> (&'v str, &'v str, &'v str, impl Iterator<Item = &'v str>) {
        let ((required, preferred, strict), rejection) = Self::rejection(rich, (required, preferred, strict));
        let rejected = match rejection {
            Rejection::Keep => Either::Left(Either::Left(rejected)),
            Rejection::Clear => Either::Left(Either::Right(iter::empty())),
            Rejection::Replace(versions) => Either::Right(Either::Left(versions.iter().map(String::as_str))),
            Rejection::All => Either::Right(Either::Right(iter::once(REJECT_ALL))),
        };
        (required, preferred, strict, rejected)
    }

    pub(crate) fn parse(version: &str) -> Option<Self> {
        match version.find(STRICT_MARKER) {
            Some(0) => None,
            Some(index) => {
                let strict = &version[..index];
                Some(Self {
                    required: strict.to_owned(),
                    preferred: version[index + STRICT_MARKER.len()..].to_owned(),
                    strict: strict.to_owned(),
                    rejected: Vec::new(),
                })
            }
            None => Some(Self {
                required: version.to_owned(),
                ..Self::default()
            }),
        }
    }

    #[must_use]
    pub(crate) fn overridden(&self, rich: &RichVersion) -> Self {
        Self {
            required: self.required.as_str().to_owned(),
            preferred: self.preferred.as_str().to_owned(),
            strict: self.strict.as_str().to_owned(),
            rejected: self.rejected.iter().map(String::as_str).map(str::to_owned).collect(),
        }
        .configured(rich)
    }

    #[must_use]
    pub fn configured(mut self, rich: &RichVersion) -> Self {
        let ((required, preferred, strict), rejection) =
            Self::rejection(rich, (&self.required, &self.preferred, &self.strict));
        let (required, preferred, strict) = (required.to_owned(), preferred.to_owned(), strict.to_owned());
        match rejection {
            Rejection::Keep => {}
            Rejection::Clear => self.rejected.clear(),
            Rejection::Replace(versions) => {
                self.rejected.clear();
                self.rejected.extend_from_slice(versions);
            }
            Rejection::All => {
                self.rejected.clear();
                self.rejected.push(REJECT_ALL.to_owned());
            }
        }
        self.required = required;
        self.preferred = preferred;
        self.strict = strict;
        self
    }

    pub fn parts(&self) -> (&str, &str, &str, impl Iterator<Item = &str> + Clone) {
        (
            &self.required,
            &self.preferred,
            &self.strict,
            self.rejected.iter().map(String::as_str),
        )
    }

    #[must_use]
    pub fn is_required_only<'a>(
        (required, preferred, strict, mut rejected): (&str, &str, &str, impl Iterator<Item = &'a str>),
    ) -> bool {
        (preferred.is_empty() || required == preferred) && strict.is_empty() && rejected.next().is_none()
    }

    pub fn describe<'a>(
        (required, preferred, strict, rejected): (
            &'a str,
            &'a str,
            &'a str,
            impl Iterator<Item = &'a str> + Clone + 'a,
        ),
    ) -> impl fmt::Display + 'a {
        fmt::from_fn(move |f| {
            if Self::is_required_only((required, preferred, strict, rejected.clone())) {
                return f.write_str(required);
            }
            let mut rejects = rejected.clone().peekable();
            let first = rejects.next();
            let reject_all = first == Some(REJECT_ALL) && rejects.peek().is_none();
            let rejected = fmt::from_fn(|f| {
                if reject_all {
                    f.write_str("all versions")
                } else {
                    write!(f, "{}", rejected.clone().format(" & "))
                }
            });
            let parts: [(&str, bool, &dyn fmt::Display); 4] = [
                ("strictly", !strict.is_empty(), &strict),
                ("require", !required.is_empty() && required != strict, &required),
                (
                    "prefer",
                    !preferred.is_empty() && preferred != required && preferred != strict,
                    &preferred,
                ),
                ("reject", first.is_some(), &rejected),
            ];
            write!(
                f,
                "{{{}}}",
                parts
                    .iter()
                    .filter(|(_, shown, _)| *shown)
                    .format_with("; ", |(name, _, version), part| part(&format_args!("{name} {version}")))
            )
        })
    }
}

impl fmt::Display for VersionConstraint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", Self::describe(self.parts()))
    }
}
