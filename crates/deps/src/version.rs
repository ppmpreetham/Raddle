use std::{cmp::Ordering, iter};

use super::config::{
    INCLUSIVE_CLOSE, INCLUSIVE_OPEN, INTEGRATION_STATUS, LATEST_PREFIX, RANGE_CLOSE, RANGE_LOWER_INFINITE, RANGE_OPEN,
    RANGE_SEPARATOR, RANGE_UPPER_INFINITE, SNAPSHOT_SUFFIX, SPECIAL_MEANINGS, SUB_VERSION, VERSION_SEPARATORS,
};

fn parts(text: &str) -> impl Iterator<Item = &str> {
    let bytes = text.as_bytes();
    let (mut start, mut position, mut digit) = (0, 0, false);
    iter::from_fn(move || {
        while position < bytes.len() {
            let byte = bytes[position];
            let at = position;
            position += 1;
            if VERSION_SEPARATORS.contains(&byte) {
                let part = &text[start..at];
                (start, digit) = (position, false);
                return Some(part);
            }
            let is_digit = byte.is_ascii_digit();
            if is_digit != digit && at > start {
                let part = &text[start..at];
                (start, digit) = (at, is_digit);
                return Some(part);
            }
            digit = is_digit;
        }
        (position > start).then(|| {
            let part = &text[start..position];
            start = position;
            part
        })
    })
}

fn numeric(part: &str) -> Option<i64> {
    part.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| part.parse().ok())
        .flatten()
}

fn special(part: &str) -> Option<i32> {
    SPECIAL_MEANINGS
        .iter()
        .find(|(word, _)| part.eq_ignore_ascii_case(word))
        .map(|&(_, meaning)| meaning)
}

#[must_use]
pub fn compare(left: &str, right: &str) -> Ordering {
    if left == right {
        return Ordering::Equal;
    }
    let (mut lefts, mut rights) = (parts(left), parts(right));
    loop {
        let ordering = match (lefts.next(), rights.next()) {
            (None, None) => return Ordering::Equal,
            (Some(rest), None) => return extra(rest),
            (None, Some(rest)) => return extra(rest).reverse(),
            (Some(left), Some(right)) if left == right => Ordering::Equal,
            (Some(left), Some(right)) => match (numeric(left), numeric(right)) {
                (Some(left), Some(right)) => left.cmp(&right),
                (Some(_), None) => Ordering::Greater,
                (None, Some(_)) => Ordering::Less,
                (None, None) => match (special(left), special(right)) {
                    (Some(left), Some(right)) if left == right => Ordering::Equal,
                    (Some(left), right) => left.cmp(&right.unwrap_or(0)),
                    (None, Some(right)) => 0.cmp(&right),
                    (None, None) => left.cmp(right),
                },
            },
        };
        if ordering.is_ne() {
            return ordering;
        }
    }
}

fn extra(part: &str) -> Ordering {
    if numeric(part).is_some() {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}

fn base(text: &str) -> &str {
    let mut state = (0, false, None);
    text.bytes().enumerate().for_each(|(at, byte)| {
        let (start, digit, end) = &mut state;
        let boundary = if VERSION_SEPARATORS.contains(&byte) {
            (*start, *digit) = (at + 1, false);
            byte != VERSION_SEPARATORS[0]
        } else {
            let is_digit = byte.is_ascii_digit();
            let boundary = is_digit != *digit && (*digit || at > *start);
            if boundary {
                *start = at;
            }
            *digit = is_digit;
            boundary
        };
        if boundary && end.is_none() {
            *end = Some(at);
        }
    });
    state.2.filter(|&end| end > 0).map_or(text, |end| &text[..end])
}

pub fn latest<'v>(candidates: impl IntoIterator<Item = &'v str>) -> Option<&'v str> {
    let mut matches: Vec<&str> = Vec::new();
    candidates.into_iter().for_each(|candidate| {
        let known = matches.first().map(|known| base(known));
        match known.map(|known| compare(base(candidate), known)) {
            None | Some(Ordering::Greater) => {
                matches.clear();
                matches.push(candidate);
            }
            _ if known == Some(base(candidate)) && !matches.contains(&candidate) => matches.push(candidate),
            _ => {}
        }
    });
    matches.sort_by(|left, right| compare(right, left));
    let (mut best, mut unqualified) = (None, None);
    for &version in &matches {
        if base(version) == version {
            if best.is_none() {
                return Some(version);
            }
            unqualified = unqualified.or(Some(version));
        }
        if best.is_none() {
            if !version.ends_with(SNAPSHOT_SUFFIX) {
                return Some(version);
            }
            best = Some(version);
        }
    }
    unqualified.or(best).or_else(|| matches.first().copied())
}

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

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::{Selector, base, compare, latest, parts};

    #[test]
    fn parts_split_like_gradle() {
        assert_eq!(parts("1.0-rc1").collect::<Vec<_>>(), ["1", "0", "rc", "1"]);
        assert_eq!(parts("1..2").collect::<Vec<_>>(), ["1", "", "2"]);
        assert_eq!(parts("a1b").collect::<Vec<_>>(), ["a", "1", "b"]);
    }

    #[test]
    fn versions_order_like_gradle() {
        let ordered = [
            "1.0-dev",
            "1.0-alpha",
            "1.0-rc",
            "1.0-SNAPSHOT",
            "1.0-final",
            "1.0-ga",
            "1.0-release",
            "1.0-sp",
            "1.0",
            "1.0.1",
            "1.1",
            "1.10",
            "2",
        ];
        assert!(
            ordered
                .windows(2)
                .all(|pair| compare(pair[0], pair[1]) == Ordering::Less)
        );
        assert_eq!(compare("1.0", "1.0.0"), Ordering::Less);
        assert_eq!(compare("01", "1"), Ordering::Equal);
    }

    #[test]
    fn conflicts_pick_the_latest_like_gradle() {
        assert_eq!(latest(["1.0", "2.0", "1.5"]), Some("2.0"));
        assert_eq!(latest(["1.0-rc1", "1.0"]), Some("1.0"));
        assert_eq!(latest(["1.0-SNAPSHOT", "1.0-rc1"]), Some("1.0-SNAPSHOT"));
        assert_eq!(latest(["2.0-beta", "1.9"]), Some("2.0-beta"));
        assert_eq!(base("1.0-rc1"), "1.0");
        assert_eq!(base("1.0rc"), "1.0");
    }

    #[test]
    fn selectors_accept_like_gradle() {
        let accepts = |selector, candidate| Selector::parse(selector).accepts(candidate);
        assert!(accepts("1.+", "1.5") && !accepts("1.+", "2.0"));
        assert!(accepts("[1.0,2.0)", "1.5") && !accepts("[1.0,2.0)", "2.0") && !accepts("[1.0,2.0)", "2.0-rc1"));
        assert!(accepts("[1.0,)", "9") && accepts("(,2.0]", "2.0") && !accepts("]1.0,2.0]", "1.0"));
        assert_eq!(Selector::parse("[1.5]"), Selector::Exact("1.5"));
        assert!(accepts("latest.release", "1.0") && !accepts("latest.release", "1.1-SNAPSHOT"));
        assert!(accepts("latest.integration", "1.1-SNAPSHOT"));
    }
}
