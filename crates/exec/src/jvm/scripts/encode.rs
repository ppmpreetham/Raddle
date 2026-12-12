use std::fmt::{self, Write};

use super::config::WORD_SEPARATOR;

pub fn constant(name: &str, out: &mut dyn Write) -> fmt::Result {
    let mut rest = name;
    let mut separated = false;
    loop {
        rest = rest.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        if rest.is_empty() {
            return Ok(());
        }
        let upper = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_uppercase()).len();
        let tail = rest[upper..].trim_start_matches(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
        let end = rest.len() - tail.len();
        let split = if end > upper && upper > 1 {
            upper - 1
        } else {
            0
        };
        [&rest[..split], &rest[split..end]]
            .into_iter()
            .filter(|word| !word.is_empty())
            .try_for_each(|word| {
                if separated {
                    out.write_char(WORD_SEPARATOR)?;
                }
                separated = true;
                word.chars().try_for_each(|c| out.write_char(c.to_ascii_uppercase()))
            })?;
        rest = tail;
    }
}

pub fn unix_options(options: &[String], out: &mut dyn Write) -> fmt::Result {
    if options.is_empty() {
        return out.write_str("\"\"");
    }
    out.write_char('\'')?;
    quoted(options, out, |option, out| {
        option.chars().try_for_each(|c| match c {
            '\\' => out.write_str("\\\\"),
            '"' => out.write_str("\\\""),
            '\'' => out.write_str("'\"'\"'"),
            '`' => out.write_str("'\"`\"'"),
            '$' => out.write_str("\\$"),
            c => out.write_char(c),
        })
    })?;
    out.write_char('\'')
}

pub fn windows_options(options: &[String], out: &mut dyn Write) -> fmt::Result {
    quoted(options, out, |option, out| {
        option
            .chars()
            .try_fold(false, |backslash, c| {
                let written = match c {
                    '%' => out.write_str("%%"),
                    '"' if backslash => out.write_str("\\\\\""),
                    '"' => out.write_str("\\\""),
                    c => out.write_char(c),
                };
                written.map(|()| c == '\\')
            })
            .map(drop)
    })
}

fn quoted(
    options: &[String],
    out: &mut dyn Write,
    escaped: impl Fn(&str, &mut dyn Write) -> fmt::Result,
) -> fmt::Result {
    options.iter().enumerate().try_for_each(|(index, option)| {
        if index > 0 {
            out.write_char(' ')?;
        }
        out.write_char('"')?;
        escaped(option.as_str(), out)?;
        out.write_char('"')
    })
}
