use std::{
    fmt::{self, Write},
    fs,
    io,
    path::{Path, PathBuf},
};

use raddle_deps::Session;
use raddle_model::{Build, FilePattern, Launch};

use super::{
    ActionError,
    config::{
        BATCH_SUFFIX, BINDING_CLOSE, BINDING_OPEN, LIB_DIRECTORY, OPTS_SUFFIX, PARENT_DIRECTORY, SCRIPT_GIT_REF,
        WORD_SEPARATOR,
    },
    created,
    entries,
    fingerprint,
};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[cfg(unix)]
use super::config::EXECUTABLE_MODE;

struct Shell {
    template: &'static str,
    suffix: &'static str,
    newline: &'static str,
    home: &'static str,
    separator: char,
    foreign: char,
    paths: char,
    options: fn(&[String], &mut dyn Write) -> fmt::Result,
    executable: bool,
}

const UNIX: Shell = Shell {
    template: include_str!("unix.txt"),
    suffix: "",
    newline: "\n",
    home: "$APP_HOME/",
    separator: '/',
    foreign: '\\',
    paths: ':',
    options: unix_options,
    executable: true,
};

const WINDOWS: Shell = Shell {
    template: include_str!("windows.txt"),
    suffix: BATCH_SUFFIX,
    newline: "\r\n",
    home: "%APP_HOME%\\",
    separator: '\\',
    foreign: '/',
    paths: ';',
    options: windows_options,
    executable: false,
};

struct Binding<'a> {
    name: &'a str,
    main_class: &'a str,
    options: &'a [String],
    depth: usize,
    classpath: &'a [PathBuf],
}

struct Lines<'a> {
    out: &'a mut String,
    newline: &'static str,
}

impl Write for Lines<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        text.split_inclusive('\n').for_each(|line| match line.strip_suffix('\n') {
            Some(line) => {
                self.out.push_str(line.strip_suffix('\r').unwrap_or(line));
                self.out.push_str(self.newline);
            }
            None => self.out.push_str(line),
        });
        Ok(())
    }
}

pub fn write(
    context: (&Build, &Session),
    dir: &Path,
    launch: &Launch,
    (name, executable_dir, output): (&str, &str, &FilePattern),
) -> Result<bool, ActionError> {
    let classpath = entries(fingerprint::roots(context, dir, &launch.classpath)?)?;
    let output = created(dir.join(output.as_ref()))?;
    let binding = Binding {
        name,
        main_class: launch.main_class.as_deref().unwrap_or_default(),
        options: &launch.jvm_args,
        depth: if executable_dir.is_empty() {
            0
        } else {
            executable_dir.matches('/').count() + 1
        },
        classpath: &classpath,
    };
    let mut text = String::new();
    [UNIX, WINDOWS].iter().try_for_each(|shell| {
        text.clear();
        let mut path = output.join(name);
        path.as_mut_os_string().push(shell.suffix);
        render(shell, &binding, &mut text)
            .map_err(io::Error::other)
            .and_then(|()| fs::write(&path, &text))
            .and_then(|()| {
                if shell.executable {
                    fs::metadata(&path).and_then(|metadata| fs::set_permissions(&path, permissions(&metadata)))
                } else {
                    Ok(())
                }
            })
            .map_err(|source| ActionError::Script { path, source })
    })?;
    Ok(true)
}

fn render(shell: &Shell, binding: &Binding<'_>, out: &mut String) -> fmt::Result {
    let lines = &mut Lines {
        out,
        newline: shell.newline,
    };
    let mut parts = shell.template.split(BINDING_OPEN);
    lines.write_str(parts.next().unwrap_or_default())?;
    parts.try_for_each(|part| {
        let (name, text) = part.split_once(BINDING_CLOSE).unwrap_or_default();
        value(name, shell, binding, lines)?;
        lines.write_str(text)
    })
}

fn value(name: &str, shell: &Shell, binding: &Binding<'_>, out: &mut dyn Write) -> fmt::Result {
    match name {
        "applicationName" => out.write_str(binding.name),
        "optsEnvironmentVar" => constant(binding.name, out).and_then(|()| out.write_str(OPTS_SUFFIX)),
        "gitRef" => out.write_str(SCRIPT_GIT_REF),
        "appHomeRelativePath" => (0..binding.depth).try_for_each(|index| {
            if index > 0 {
                out.write_char(shell.separator)?;
            }
            out.write_str(PARENT_DIRECTORY)
        }),
        "classpath" => binding.classpath.iter().enumerate().try_for_each(|(index, path)| {
            if index > 0 {
                out.write_char(shell.paths)?;
            }
            write!(out, "{}{LIB_DIRECTORY}{}", shell.home, shell.separator)?;
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .try_for_each(|c| out.write_char(if c == shell.foreign { shell.separator } else { c }))
        }),
        "defaultJvmOpts" => (shell.options)(binding.options, out),
        "mainClassName" => out.write_str(binding.main_class),
        _ => Ok(()),
    }
}

fn constant(name: &str, out: &mut dyn Write) -> fmt::Result {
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

fn unix_options(options: &[String], out: &mut dyn Write) -> fmt::Result {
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

fn windows_options(options: &[String], out: &mut dyn Write) -> fmt::Result {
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

#[cfg(unix)]
fn permissions(metadata: &fs::Metadata) -> fs::Permissions {
    let mut permissions = metadata.permissions();
    permissions.set_mode(permissions.mode() | EXECUTABLE_MODE);
    permissions
}

#[cfg(not(unix))]
fn permissions(metadata: &fs::Metadata) -> fs::Permissions {
    metadata.permissions()
}
