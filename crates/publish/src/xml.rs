use std::fmt::{self, Display, Formatter, Write};

use super::config::INDENT;

struct Escaped<'f, 'g>(&'f mut Formatter<'g>);

impl Write for Escaped<'_, '_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        text.chars().try_for_each(|character| match character {
            '&' => self.0.write_str("&amp;"),
            '<' => self.0.write_str("&lt;"),
            _ => self.0.write_char(character),
        })
    }
}

fn indent(f: &mut Formatter<'_>, depth: usize) -> fmt::Result {
    write!(f, "\n{:width$}", "", width = depth * INDENT)
}

pub fn open(f: &mut Formatter<'_>, depth: usize, name: &str) -> fmt::Result {
    indent(f, depth)?;
    write!(f, "<{name}>")
}

pub fn close(f: &mut Formatter<'_>, depth: usize, name: &str) -> fmt::Result {
    indent(f, depth)?;
    write!(f, "</{name}>")
}

pub fn text(f: &mut Formatter<'_>, depth: usize, name: &str, value: impl Display) -> fmt::Result {
    open(f, depth, name)?;
    write!(Escaped(&mut *f), "{value}")?;
    write!(f, "</{name}>")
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
    close(f, depth, name)
}
