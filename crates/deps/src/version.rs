mod constraint;
mod selector;

use std::{cmp::Ordering, iter};

pub use constraint::{Constraint, Requested, Rich};
pub use selector::Selector;

use smallvec::SmallVec;

use super::config::{self, SPECIAL_MEANINGS, VERSION_SEPARATORS};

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

pub fn base(text: &str) -> &str {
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

pub fn latest<'v, T: Copy>(
    candidates: impl IntoIterator<Item = (&'v str, T)>,
    mut classify: impl FnMut(T) -> Status,
) -> Option<T> {
    let mut matches = SmallVec::<[(&str, T); 4]>::new();
    candidates.into_iter().for_each(|(candidate, item)| {
        let known = matches.first().map(|&(known, _)| base(known));
        match known.map(|known| compare(base(candidate), known)) {
            None | Some(Ordering::Greater) => {
                matches.clear();
                matches.push((candidate, item));
            }
            _ if known == Some(base(candidate)) && !matches.iter().any(|&(seen, _)| seen == candidate) => {
                matches.push((candidate, item));
            }
            _ => {}
        }
    });
    if let [(_, only)] = *matches {
        return Some(only);
    }
    matches.sort_by(|(left, _), (right, _)| compare(right, left));
    let (mut snapshot, mut unqualified) = (false, None);
    for &(version, item) in &matches {
        if base(version) == version {
            if !snapshot {
                return Some(item);
            }
            unqualified = unqualified.or(Some(item));
        }
        if !snapshot {
            match classify(item) {
                Status::Release => return Some(item),
                Status::Snapshot => snapshot = true,
                Status::Other => {}
            }
        }
    }
    unqualified.or_else(|| matches.first().map(|&(_, item)| item))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Release,
    Snapshot,
    Other,
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::{Selector, Status, base, compare, latest, parts};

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
        let pick = |versions: &[&'static str]| {
            latest(versions.iter().map(|&version| (version, version)), |version: &str| {
                if version.ends_with("-SNAPSHOT") {
                    Status::Snapshot
                } else {
                    Status::Release
                }
            })
        };
        assert_eq!(pick(&["1.0", "2.0", "1.5"]), Some("2.0"));
        assert_eq!(pick(&["1.0-rc1", "1.0"]), Some("1.0"));
        assert_eq!(pick(&["1.0-SNAPSHOT", "1.0-rc1"]), Some("1.0-SNAPSHOT"));
        assert_eq!(pick(&["1.0-SNAPSHOT", "1.0-sp1"]), Some("1.0-sp1"));
        assert_eq!(pick(&["1.0-SNAPSHOT", "1.0"]), Some("1.0"));
        assert_eq!(pick(&["2.0-beta", "1.9"]), Some("2.0-beta"));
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
        assert!(accepts("latest.release", "1.0") && accepts("latest.release", "1.1-SNAPSHOT"));
        assert!(accepts("latest.integration", "1.1-SNAPSHOT"));
    }
}
