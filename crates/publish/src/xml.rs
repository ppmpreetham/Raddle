use std::fmt::{self, Display, Formatter};

use raddle_deps::Escaped;

use super::config::INDENT;

fn indent(f: &mut Formatter<'_>, depth: usize) -> fmt::Result {
    write!(f, "\n{:width$}", "", width = depth * INDENT)
}

fn open(f: &mut Formatter<'_>, depth: usize, name: &str) -> fmt::Result {
    indent(f, depth)?;
    write!(f, "<{name}>")
}

pub fn value(f: &mut Formatter<'_>, depth: usize, name: &str, value: impl Display) -> fmt::Result {
    open(f, depth, name)?;
    write!(f, "{value}</{name}>")
}

pub fn text(f: &mut Formatter<'_>, depth: usize, name: &str, text: &str) -> fmt::Result {
    value(f, depth, name, Escaped(text))
}

pub fn comment(f: &mut Formatter<'_>, depth: usize, content: &str) -> fmt::Result {
    indent(f, depth)?;
    write!(f, "<!-- {content} -->")
}

pub fn nested(
    f: &mut Formatter<'_>,
    depth: usize,
    name: &str,
    children: impl FnOnce(&mut Formatter<'_>) -> fmt::Result,
) -> fmt::Result {
    open(f, depth, name)?;
    children(f)?;
    indent(f, depth)?;
    write!(f, "</{name}>")
}
