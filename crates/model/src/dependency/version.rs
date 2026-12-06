use std::fmt;

use itertools::Itertools;
use serde::Deserialize;

use super::config::{REJECT_ALL, STRICT_MARKER};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionConstraint {
    required: String,
    preferred: String,
    strict: String,
    rejected: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RichVersion {
    require: Option<String>,
    strictly: Option<String>,
    prefer: Option<String>,
    reject: Option<Vec<String>>,
    reject_all: Option<bool>,
}

impl VersionConstraint {
    pub(crate) fn parse(version: &str) -> Option<Self> {
        match version.find(STRICT_MARKER) {
            Some(0) => None,
            Some(index) => {
                let mut constraint = Self::default();
                constraint.strictly(&version[..index]);
                let prefer = &version[index + STRICT_MARKER.len()..];
                if !prefer.is_empty() {
                    constraint.prefer(prefer);
                }
                Some(constraint)
            }
            None => Some(Self {
                required: version.to_owned(),
                ..Self::default()
            }),
        }
    }

    pub(crate) fn configured(mut self, rich: RichVersion) -> Self {
        let RichVersion {
            require,
            strictly,
            prefer,
            reject,
            reject_all,
        } = rich;
        if let Some(version) = require {
            let preferred = std::mem::take(&mut self.preferred);
            self.update(preferred, version, String::new());
        }
        if let Some(version) = strictly {
            self.strictly(&version);
        }
        if let Some(version) = prefer {
            self.prefer(&version);
        }
        if let Some(versions) = reject {
            self.rejected = versions;
        }
        if reject_all == Some(true) {
            self.update(String::new(), String::new(), String::new());
            self.rejected.push(REJECT_ALL.to_owned());
        }
        self
    }

    fn update(&mut self, preferred: String, required: String, strict: String) {
        self.preferred = preferred;
        self.required = required;
        self.strict = strict;
        self.rejected.clear();
    }

    fn strictly(&mut self, version: &str) {
        let preferred = std::mem::take(&mut self.preferred);
        self.update(preferred, version.to_owned(), version.to_owned());
    }

    fn prefer(&mut self, version: &str) {
        let (required, strict) = (std::mem::take(&mut self.required), std::mem::take(&mut self.strict));
        self.update(version.to_owned(), required, strict);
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
