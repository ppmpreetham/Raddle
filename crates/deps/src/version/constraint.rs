use std::fmt;

use itertools::Either;
use raddle_model::VersionConstraint;

use super::{Selector, config::REJECT_ALL};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rich<'a> {
    pub required: &'a str,
    pub preferred: &'a str,
    pub strict: &'a str,
    pub rejected: &'a [&'a str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requested<'a> {
    Declared(&'a VersionConstraint),
    Required(&'a str),
    Rich(&'a Rich<'a>),
}

#[derive(Debug, Clone, Copy)]
pub struct VersionView<'a, R> {
    pub required: &'a str,
    pub preferred: &'a str,
    pub strict: &'a str,
    pub rejected: R,
}

impl<'a> Requested<'a> {
    pub fn view(self) -> VersionView<'a, impl Iterator<Item = &'a str> + Clone> {
        match self {
            Self::Declared(constraint) => {
                let (required, preferred, strict, rejected) = constraint.parts();
                VersionView {
                    required,
                    preferred,
                    strict,
                    rejected: Either::Left(rejected),
                }
            }
            Self::Required(required) => VersionView {
                required,
                preferred: "",
                strict: "",
                rejected: Either::Right([].iter().copied()),
            },
            Self::Rich(rich) => VersionView {
                required: rich.required,
                preferred: rich.preferred,
                strict: rich.strict,
                rejected: Either::Right(rich.rejected.iter().copied()),
            },
        }
    }

    fn parts(self) -> (&'a str, &'a str, &'a str, impl Iterator<Item = &'a str> + Clone) {
        let view = self.view();
        (view.required, view.preferred, view.strict, view.rejected)
    }

    pub fn required(self) -> &'a str {
        self.view().required
    }

    pub fn strict(self) -> &'a str {
        self.view().strict
    }

    pub fn matches(self, constraint: &VersionConstraint) -> bool {
        let (required, preferred, strict, rejected) = constraint.parts();
        let view = self.view();
        view.required == required && view.preferred == preferred && view.strict == strict && view.rejected.eq(rejected)
    }

    pub fn is_required_only(self) -> bool {
        VersionConstraint::is_required_only(self.parts())
    }

    pub fn is_empty(self) -> bool {
        self.is_required_only() && self.required().is_empty()
    }
}

impl fmt::Display for Requested<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", VersionConstraint::describe(self.parts()))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Constraint<'a> {
    required: Selector<'a>,
    preferred: Option<Selector<'a>>,
    strict: bool,
    reject_all: bool,
    requested: Requested<'a>,
}

impl<'a> Constraint<'a> {
    pub fn new(requested: Requested<'a>) -> Self {
        let view = requested.view();
        let strict = !view.strict.is_empty();
        let version = if strict { view.strict } else { view.required };
        let preferred = view.preferred;
        Self {
            required: Selector::parse(version),
            preferred: (!preferred.is_empty()).then(|| Selector::parse(preferred)),
            strict,
            reject_all: !strict && version.is_empty() && view.rejected.clone().any(|version| version == REJECT_ALL),
            requested,
        }
    }

    pub const fn required(self) -> Selector<'a> {
        self.required
    }

    pub const fn preferred(self) -> Option<Selector<'a>> {
        self.preferred
    }

    pub const fn is_strict(self) -> bool {
        self.strict
    }

    pub const fn is_reject_all(self) -> bool {
        self.reject_all
    }

    pub fn has_rejects(self) -> bool {
        self.strict || self.requested.view().rejected.next().is_some()
    }

    pub fn rejects(self, candidate: &str) -> bool {
        (self.strict && !self.required.accepts(candidate))
            || self
                .requested
                .view()
                .rejected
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
                .requested
                .view()
                .rejected
                .all(|rejected| Selector::parse(rejected).can_short_circuit())
    }

    pub const fn is_dynamic(self) -> bool {
        self.required.is_dynamic()
    }
}
