mod encode;

use std::{
    fmt::{self, Write},
    fs,
    io,
    path::{Path, PathBuf},
};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use raddle_deps::Session;
use raddle_model::{Build, StartScripts};

#[cfg(unix)]
use super::config::EXECUTABLE_MODE;
use super::{
    ActionError,
    config::{
        self, BATCH_SUFFIX, BINDING_CLOSE, BINDING_OPEN, LIB_DIRECTORY, OPTS_SUFFIX, PARENT_DIRECTORY, SCRIPT_GIT_REF,
        UNIX_HOME, UNIX_NEWLINE, UNIX_PATH_SEPARATOR, UNIX_SEPARATOR, WINDOWS_HOME, WINDOWS_NEWLINE,
        WINDOWS_PATH_SEPARATOR, WINDOWS_SEPARATOR,
    },
    Record,
    created,
    entries,
    fingerprint,
};
use encode::{constant, unix_options, windows_options};

struct Shell {
    template: &'static str,
    suffix: &'static str,
    newline: &'static str,
    home: &'static str,
    separator: char,
    foreign: char,
    paths: char,
    options: fn(&[String], &mut dyn Write) -> fmt::Result,
    #[cfg(unix)]
    executable: bool,
}

const UNIX: Shell = Shell {
    template: include_str!("unix.txt"),
    suffix: "",
    newline: UNIX_NEWLINE,
    home: UNIX_HOME,
    separator: UNIX_SEPARATOR,
    foreign: WINDOWS_SEPARATOR,
    paths: UNIX_PATH_SEPARATOR,
    options: unix_options,
    #[cfg(unix)]
    executable: true,
};

const WINDOWS: Shell = Shell {
    template: include_str!("windows.txt"),
    suffix: BATCH_SUFFIX,
    newline: WINDOWS_NEWLINE,
    home: WINDOWS_HOME,
    separator: WINDOWS_SEPARATOR,
    foreign: UNIX_SEPARATOR,
    paths: WINDOWS_PATH_SEPARATOR,
    options: windows_options,
    #[cfg(unix)]
    executable: false,
};

#[derive(Clone, Copy)]
enum Binding {
    ApplicationName,
    OptsEnvironmentVar,
    GitRef,
    AppHomeRelativePath,
    Classpath,
    DefaultJvmOpts,
    MainClassName,
}

const BINDINGS: [(&str, Binding); 7] = [
    ("applicationName", Binding::ApplicationName),
    ("optsEnvironmentVar", Binding::OptsEnvironmentVar),
    ("gitRef", Binding::GitRef),
    ("appHomeRelativePath", Binding::AppHomeRelativePath),
    ("classpath", Binding::Classpath),
    ("defaultJvmOpts", Binding::DefaultJvmOpts),
    ("mainClassName", Binding::MainClassName),
];

struct Details<'a> {
    name: &'a str,
    main_class: &'a str,
    options: &'a [String],
    depth: usize,
    classpath: &'a [PathBuf],
}

struct Lines<'a> {
    out: &'a mut String,
    newline: &'static str,
    carriage: bool,
}

impl Write for Lines<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        text.split_inclusive(['\r', '\n']).for_each(|piece| {
            let line = piece.trim_end_matches(['\r', '\n']);
            if !(self.carriage && piece == "\n") {
                self.out.push_str(line);
                if line.len() < piece.len() {
                    self.out.push_str(self.newline);
                }
            }
            self.carriage = piece.ends_with('\r');
        });
        Ok(())
    }
}

pub fn write(
    context: (&Build, &Session),
    (dir, previous): (&Path, Option<&Record>),
    start: &StartScripts,
) -> Result<bool, ActionError> {
    let StartScripts {
        launch,
        application_name: name,
        executable_dir,
        output,
    } = start;
    fingerprint::clean(dir, previous)?;
    let classpath = entries(fingerprint::roots(context, dir, &launch.classpath)?)?;
    let output = created(dir.join(output.as_ref()))?;
    let details = Details {
        name,
        main_class: launch.main_class.as_deref().unwrap_or_default(),
        options: &launch.jvm_args,
        depth: if executable_dir.is_empty() {
            0
        } else {
            executable_dir.matches(UNIX_SEPARATOR).count() + 1
        },
        classpath: &classpath,
    };
    let mut text = String::new();
    [UNIX, WINDOWS].iter().try_for_each(|shell| {
        text.clear();
        let mut path = output.join(name);
        path.as_mut_os_string().push(shell.suffix);
        let written = render(shell, &details, &mut text)
            .map_err(io::Error::other)
            .and_then(|()| fs::write(&path, &text));
        #[cfg(unix)]
        let written = written.and_then(|()| executable(&path, shell));
        written.map_err(|source| ActionError::Script { path, source })
    })?;
    Ok(true)
}

fn render(shell: &Shell, details: &Details<'_>, out: &mut String) -> fmt::Result {
    let lines = &mut Lines {
        out,
        newline: shell.newline,
        carriage: false,
    };
    let mut parts = shell.template.split(BINDING_OPEN);
    lines.write_str(parts.next().unwrap_or_default())?;
    parts.try_for_each(|part| {
        let (name, text) = part.split_once(BINDING_CLOSE).ok_or(fmt::Error)?;
        Binding::parse(name).ok_or(fmt::Error)?.write(shell, details, lines)?;
        lines.write_str(text)
    })
}

impl Binding {
    fn parse(name: &str) -> Option<Self> {
        BINDINGS
            .iter()
            .find(|(key, _)| *key == name)
            .map(|&(_, binding)| binding)
    }

    fn write(self, shell: &Shell, details: &Details<'_>, out: &mut dyn Write) -> fmt::Result {
        match self {
            Self::ApplicationName => out.write_str(details.name),
            Self::OptsEnvironmentVar => constant(details.name, out).and_then(|()| out.write_str(OPTS_SUFFIX)),
            Self::GitRef => out.write_str(SCRIPT_GIT_REF),
            Self::AppHomeRelativePath => (0..details.depth).try_for_each(|index| {
                if index > 0 {
                    out.write_char(shell.separator)?;
                }
                out.write_str(PARENT_DIRECTORY)
            }),
            Self::Classpath => details.classpath.iter().enumerate().try_for_each(|(index, path)| {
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
            Self::DefaultJvmOpts => (shell.options)(details.options, out),
            Self::MainClassName => out.write_str(details.main_class),
        }
    }
}

#[cfg(unix)]
fn executable(path: &Path, shell: &Shell) -> io::Result<()> {
    if !shell.executable {
        return Ok(());
    }
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_mode(permissions.mode() | EXECUTABLE_MODE);
    fs::set_permissions(path, permissions)
}

#[cfg(test)]
mod tests {
    use super::{BINDING_CLOSE, BINDING_OPEN, Binding, UNIX, WINDOWS};

    #[test]
    fn every_template_binding_parses() {
        assert!([UNIX, WINDOWS].iter().all(|shell| {
            shell.template.split(BINDING_OPEN).skip(1).all(|part| {
                part.split_once(BINDING_CLOSE)
                    .and_then(|(name, _)| Binding::parse(name))
                    .is_some()
            })
        }));
    }
}
