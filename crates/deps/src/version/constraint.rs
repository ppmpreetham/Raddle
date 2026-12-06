use std::fmt;

use raddle_model::VersionConstraint;

use super::{Selector, config::REJECT_ALL};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requested<'a> {
    Declared(&'a VersionConstraint),
    Required(&'a str),
}

impl<'a> Requested<'a> {
    pub fn required(self) -> &'a str {
        match self {
            Self::Declared(constraint) => constraint.required(),
            Self::Required(version) => version,
        }
    }

    pub fn strict(self) -> &'a str {
        match self {
            Self::Declared(constraint) => constraint.strict(),
            Self::Required(_) => "",
        }
    }

    fn preferred(self) -> &'a str {
        match self {
            Self::Declared(constraint) => constraint.preferred(),
            Self::Required(_) => "",
        }
    }

    fn rejected(self) -> &'a [String] {
        match self {
            Self::Declared(constraint) => constraint.rejected(),
            Self::Required(_) => &[],
        }
    }
}

impl Requested<'_> {
    pub fn matches(self, constraint: &VersionConstraint) -> bool {
        match self {
            Self::Declared(declared) => declared == constraint,
            Self::Required(version) => {
                constraint.required() == version
                    && constraint.preferred().is_empty()
                    && constraint.strict().is_empty()
                    && constraint.rejected().is_empty()
            }
        }
    }

    pub fn is_required_only(self) -> bool {
        match self {
            Self::Declared(constraint) => constraint.is_required_only(),
            Self::Required(_) => true,
        }
    }

    pub fn is_empty(self) -> bool {
        match self {
            Self::Declared(constraint) => constraint.is_required_only() && constraint.required().is_empty(),
            Self::Required(version) => version.is_empty(),
        }
    }
}

impl fmt::Display for Requested<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declared(constraint) => write!(f, "{constraint}"),
            Self::Required(version) => f.write_str(version),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Constraint<'a> {
    required: Selector<'a>,
    preferred: Option<Selector<'a>>,
    strict: bool,
    reject_all: bool,
    rejected: &'a [String],
}

impl<'a> Constraint<'a> {
    pub fn new(requested: Requested<'a>) -> Self {
        let strict = !requested.strict().is_empty();
        let version = if strict {
            requested.strict()
        } else {
            requested.required()
        };
        let preferred = requested.preferred();
        let rejected = requested.rejected();
        Self {
            required: Selector::parse(version),
            preferred: (!preferred.is_empty()).then(|| Selector::parse(preferred)),
            strict,
            reject_all: !strict && version.is_empty() && rejected.iter().any(|version| version == REJECT_ALL),
            rejected,
        }
    }

    pub const fn required(self) -> Selector<'a> {
        self.required
    }

    pub const fn preferred(self) -> Option<Selector<'a>> {
        self.preferred
    }

    pub const fn is_reject_all(self) -> bool {
        self.reject_all
    }

    pub const fn has_rejects(self) -> bool {
        self.strict || !self.rejected.is_empty()
    }

    pub fn rejects(self, candidate: &str) -> bool {
        (self.strict && !self.required.accepts(candidate))
            || self
                .rejected
                .iter()
                .any(|rejected| Selector::parse(rejected).accepts(candidate))
    }

    pub fn accepts(self, candidate: &str) -> bool {
        self.required.accepts(candidate) && !self.rejects(candidate)
    }

    pub fn can_be_stable(self) -> bool {
        self.preferred.is_none_or(Selector::can_short_circuit)
            && self.required.can_short_circuit()
            && !self.strict
            && self
                .rejected
                .iter()
                .all(|rejected| Selector::parse(rejected).can_short_circuit())
    }

    pub const fn is_dynamic(self) -> bool {
        self.required.is_dynamic()
    }
}
