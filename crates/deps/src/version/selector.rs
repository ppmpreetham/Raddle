use super::{
    compare,
    config::{
        INCLUSIVE_CLOSE, INCLUSIVE_OPEN, INTEGRATION_STATUS, LATEST_PREFIX, RANGE_CLOSE, RANGE_LOWER_INFINITE,
        RANGE_OPEN, RANGE_SEPARATOR, RANGE_UPPER_INFINITE, SNAPSHOT_SUFFIX, SUB_VERSION,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bound<'a> {
    version: &'a str,
    inclusive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selector<'a> {
    Exact(&'a str),
    Prefix(&'a str),
    Range {
        lower: Option<Bound<'a>>,
        upper: Option<Bound<'a>>,
    },
    Latest(&'a str),
}

impl<'a> Selector<'a> {
    #[must_use]
    pub fn parse(text: &'a str) -> Self {
        if let Some(selector) = range(text) {
            return selector;
        }
        if let Some(prefix) = text.strip_suffix(SUB_VERSION) {
            return Self::Prefix(prefix);
        }
        text.strip_prefix(LATEST_PREFIX).map_or(Self::Exact(text), Self::Latest)
    }

    #[must_use]
    pub const fn is_dynamic(self) -> bool {
        !matches!(self, Self::Exact(_))
    }

    #[must_use]
    pub const fn can_short_circuit(self) -> bool {
        matches!(self, Self::Exact(_) | Self::Range { .. })
    }

    #[must_use]
    pub fn accepts(self, candidate: &str) -> bool {
        match self {
            Self::Exact(version) => version.is_empty() || version == candidate,
            Self::Prefix(prefix) => candidate.starts_with(prefix),
            Self::Range { lower, upper } => {
                lower.is_none_or(|bound| {
                    let ordering = compare(candidate, bound.version);
                    ordering.is_gt() || (bound.inclusive && ordering.is_eq())
                }) && upper.is_none_or(|bound| {
                    let ordering = compare(candidate, bound.version);
                    if bound.inclusive {
                        ordering.is_le()
                    } else {
                        ordering.is_lt() && !candidate.starts_with(bound.version)
                    }
                })
            }
            Self::Latest(status) => status == INTEGRATION_STATUS || !candidate.ends_with(SNAPSHOT_SUFFIX),
        }
    }
}

fn range(text: &str) -> Option<Selector<'_>> {
    let open = text.chars().next().filter(|open| RANGE_OPEN.contains(open))?;
    let close = text.chars().last().filter(|close| RANGE_CLOSE.contains(close))?;
    let inner = text.get(1..text.len() - 1)?;
    let plain = |value: &str| {
        !value.is_empty()
            && !value.chars().any(|c| {
                c.is_whitespace() || c == RANGE_SEPARATOR || RANGE_OPEN.contains(&c) || RANGE_CLOSE.contains(&c)
            })
    };
    let Some((lower, upper)) = inner.split_once(RANGE_SEPARATOR) else {
        let value = inner.trim();
        return (open == INCLUSIVE_OPEN && close == INCLUSIVE_CLOSE && plain(value)).then_some(Selector::Exact(value));
    };
    let (lower, upper) = (lower.trim(), upper.trim());
    let lower = match lower {
        "" if open == RANGE_LOWER_INFINITE => None,
        value if plain(value) => Some(Bound {
            version: value,
            inclusive: open == INCLUSIVE_OPEN,
        }),
        _ => return None,
    };
    let upper = match upper {
        "" if close == RANGE_UPPER_INFINITE => None,
        value if plain(value) => Some(Bound {
            version: value,
            inclusive: close == INCLUSIVE_CLOSE,
        }),
        _ => return None,
    };
    (lower.is_some() || upper.is_some()).then_some(Selector::Range { lower, upper })
}
