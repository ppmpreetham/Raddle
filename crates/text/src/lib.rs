mod config;

use std::{
    fmt::{self, Display, Write},
    hash::Hash,
    time::Duration,
};

use rustc_hash::FxHashSet;
use smallvec::SmallVec;

use config::{CHILD, CHILD_INDENT, HEADING_RULE, HOUR, LAST_CHILD, LAST_CHILD_INDENT, MINUTE, OMITTED, SECOND, SEEN};

pub fn prefixed(value: impl Display, prefix: &str) -> impl Display {
    fmt::from_fn(move |f| write!(Prefix { out: f, prefix }, "{value}"))
}

pub fn heading(title: impl Display) -> impl Display {
    fmt::from_fn(move |f| write!(f, "\n{HEADING_RULE}\n{title}\n{HEADING_RULE}\n\n"))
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
    if label(&mut out, root).is_err() {
        return out;
    }
    out.push('\n');
    let (rest, repeated) = forest(children(root), [root], Some, children, |out, node, repeated| {
        label(out, node)?;
        if repeated {
            out.push_str(SEEN);
        }
        Ok(())
    });
    out.push_str(&rest);
    if repeated {
        out.push_str(OMITTED);
    }
    out
}

pub fn forest<T, K, I>(
    roots: I,
    seen: impl IntoIterator<Item = K>,
    key: impl Fn(T) -> Option<K>,
    children: impl Fn(T) -> I,
    label: impl Fn(&mut String, T, bool) -> fmt::Result,
) -> (String, bool)
where
    T: Copy,
    K: Eq + Hash,
    I: IntoIterator<Item = T>,
{
    let (mut out, mut prefix, mut any) = (String::new(), String::new(), false);
    let mut seen = seen.into_iter().collect::<FxHashSet<_>>();
    let level = |nodes: I, depth: usize| {
        let nodes = nodes.into_iter().collect::<SmallVec<[T; 16]>>();
        let count = nodes.len();
        nodes
            .into_iter()
            .enumerate()
            .rev()
            .map(move |(index, node)| (node, depth, index + 1 == count))
    };
    let mut pending = level(roots, 1).collect::<Vec<_>>();
    while let Some((node, depth, last)) = pending.pop() {
        prefix.truncate((depth - 1) * CHILD_INDENT.len());
        out.push_str(&prefix);
        out.push_str(if last { LAST_CHILD } else { CHILD });
        let repeated = key(node).is_some_and(|key| !seen.insert(key));
        if label(&mut out, node, repeated).is_err() {
            break;
        }
        out.push('\n');
        any |= repeated;
        if !repeated {
            prefix.push_str(if last { LAST_CHILD_INDENT } else { CHILD_INDENT });
            pending.extend(level(children(node), depth + 1));
        }
    }
    (out, any)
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
