use std::fmt::{self, Write as _};

use roxmltree::Node;

use super::config::VERIFICATION_INDENT;

pub struct Escaped<'t>(pub &'t str);

pub struct Safe<'t>(pub &'t str);

fn safe(f: &mut fmt::Formatter<'_>, character: char) -> fmt::Result {
    match character {
        '\t' | '\n' | '\r' => f.write_char(character),
        '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => f.write_char('?'),
        '\u{7f}'..='\u{84}' | '\u{86}'..='\u{9f}' | '\u{10000}'.. => write!(f, "&#x{:x};", u32::from(character)),
        _ => f.write_char(character),
    }
}

impl fmt::Display for Safe<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.chars().try_for_each(|character| safe(f, character))
    }
}

impl fmt::Display for Escaped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.chars().try_for_each(|character| match character {
            '<' => f.write_str("&lt;"),
            '>' => f.write_str("&gt;"),
            '&' => f.write_str("&amp;"),
            '"' => f.write_str("&quot;"),
            _ => safe(f, character),
        })
    }
}

pub struct Indent(pub usize);

impl fmt::Display for Indent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (0..self.0).try_for_each(|_| f.write_str(VERIFICATION_INDENT))
    }
}

pub fn children<'d, 'i>(node: Node<'d, 'i>, name: &'static str) -> impl Iterator<Item = Node<'d, 'i>> {
    node.children()
        .filter(move |child| child.is_element() && child.tag_name().name() == name)
}

pub fn flag(configuration: Option<Node<'_, '_>>, name: &'static str, default: bool) -> bool {
    configuration
        .and_then(|configuration| children(configuration, name).next())
        .and_then(|node| node.text())
        .map_or(default, |value| value.trim().eq_ignore_ascii_case("true"))
}
