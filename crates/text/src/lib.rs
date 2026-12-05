use std::{
    fmt::{self, Display, Write},
    hash::Hash,
    time::Duration,
};

use rustc_hash::FxHashSet;
use smallvec::SmallVec;

pub const SEPARATOR: &str = "------------------------------------------------------------";

const SECOND: u128 = 1000;
const MINUTE: u128 = 60 * SECOND;
const HOUR: u128 = 60 * MINUTE;
const LAST_CHILD: &str = r"\--- ";
const CHILD: &str = "+--- ";
const LAST_CHILD_INDENT: &str = "     ";
const CHILD_INDENT: &str = "|    ";
const SEEN: &str = " (*)";
const OMITTED: &str = "\n(*) - details omitted (listed previously)\n";

pub fn prefixed(value: impl Display, prefix: &str) -> impl Display {
    fmt::from_fn(move |f| write!(Prefix { out: f, prefix }, "{value}"))
}

pub fn heading(title: impl Display) -> impl Display {
    fmt::from_fn(move |f| write!(f, "\n{SEPARATOR}\n{title}\n{SEPARATOR}\n\n"))
}

pub fn subheading(title: impl Display) -> impl Display {
    fmt::from_fn(move |f| {
        writeln!(f, "{title}")?;
        (0..width(&title)).try_for_each(|_| f.write_char('-'))?;
        f.write_char('\n')
    })
}

pub fn capitalized(value: impl Display) -> impl Display {
    fmt::from_fn(move |f| write!(Capitalize { out: f, started: false }, "{value}"))
}

pub fn tree<T, I>(root: T, children: impl Fn(T) -> I, label: impl Fn(&mut String, T) -> fmt::Result) -> String
where
    T: Copy + Eq + Hash,
    I: IntoIterator<Item = T>,
{
    let mut out = String::new();
    let mut seen = FxHashSet::default();
    let mut prefix = String::new();
    let mut pending: Vec<(T, usize, bool)> = vec![(root, 0, true)];
    while let Some((node, depth, last)) = pending.pop() {
        prefix.truncate(depth.saturating_sub(1) * CHILD_INDENT.len());
        if depth > 0 {
            out.push_str(&prefix);
            out.push_str(if last { LAST_CHILD } else { CHILD });
        }
        if label(&mut out, node).is_err() {
            break;
        }
        if !seen.insert(node) {
            out.push_str(SEEN);
            out.push('\n');
            continue;
        }
        out.push('\n');
        if depth > 0 {
            prefix.push_str(if last { LAST_CHILD_INDENT } else { CHILD_INDENT });
        }
        let children = children(node).into_iter().collect::<SmallVec<[T; 16]>>();
        let count = children.len();
        let children = children
            .into_iter()
            .enumerate()
            .map(|(index, child)| (child, depth + 1, index + 1 == count));
        pending.extend(children.rev());
    }
    if out.contains(SEEN) {
        out.push_str(OMITTED);
    }
    out
}

fn width(value: &impl Display) -> usize {
    let mut counter = Counter(0);
    write!(counter, "{value}").map_or(0, |()| counter.0)
}

struct Counter(usize);

impl Write for Counter {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 += text.chars().count();
        Ok(())
    }
}

struct Capitalize<'f, 'a> {
    out: &'f mut fmt::Formatter<'a>,
    started: bool,
}

impl Write for Capitalize<'_, '_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let mut chars = text.chars();
        match chars.next().filter(|_| !self.started) {
            None => self.out.write_str(text),
            Some(first) => {
                self.started = true;
                first.to_uppercase().try_for_each(|c| self.out.write_char(c))?;
                self.out.write_str(chars.as_str())
            }
        }
    }
}

struct Prefix<'f, 'a, 'p> {
    out: &'f mut fmt::Formatter<'a>,
    prefix: &'p str,
}

impl Write for Prefix<'_, '_, '_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let mut parts = text.split('\n');
        parts.next().map_or(Ok(()), |first| self.out.write_str(first))?;
        parts.try_for_each(|part| {
            self.out.write_char('\n')?;
            self.out.write_str(self.prefix)?;
            self.out.write_str(part)
        })
    }
}

#[must_use]
pub fn terse(duration: Duration) -> impl Display {
    let millis = duration.as_millis();
    fmt::from_fn(move |f| {
        let seconds = if millis >= SECOND {
            Some(((millis % MINUTE) / SECOND, "s")).filter(|&(seconds, _)| seconds > 0)
        } else {
            Some((millis, "ms"))
        };
        let parts = [
            (millis >= HOUR).then_some((millis / HOUR, "h")),
            Some(((millis % HOUR) / MINUTE, "m")).filter(|&(minutes, _)| millis >= MINUTE && minutes > 0),
            seconds,
        ];
        parts
            .into_iter()
            .flatten()
            .enumerate()
            .try_for_each(|(index, (value, unit))| {
                let gap = if index > 0 { " " } else { "" };
                write!(f, "{gap}{value}{unit}")
            })
    })
}
