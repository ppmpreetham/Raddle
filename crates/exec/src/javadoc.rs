use std::{
    ffi::OsString,
    fmt::{self, Display},
    fs::{self, File},
    io::{self, BufWriter, ErrorKind, Write},
    marker::PhantomData,
    path::{Path, PathBuf},
    process::Command as Process,
};

use itertools::{Either, Itertools};
use raddle_deps::Session;
use raddle_model::{Build, JavaTool, Javadoc, ProjectId, api_title};

use super::{
    ActionError,
    config::{CLASSPATH_SEPARATOR, JAVADOC_OPTIONS_FILE, LINE_SEPARATOR, TEMPORARY_DIRECTORY},
    fingerprint, javac, operations,
};

struct Core;
struct Standard;
struct Sources;

struct OptionsFile<W, S> {
    out: W,
    stage: PhantomData<S>,
}

struct Quoted<'w, W> {
    out: &'w mut W,
    result: io::Result<()>,
}

impl<W: Write> fmt::Write for Quoted<'_, W> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.result = text.split(LINE_SEPARATOR).enumerate().try_for_each(|(index, line)| {
            if index > 0 {
                write!(self.out, "\\{LINE_SEPARATOR}")?;
            }
            line.as_bytes()
                .split_inclusive(|byte| matches!(byte, b'\\' | b'\''))
                .try_for_each(|chunk| match chunk.split_last() {
                    Some((&last @ (b'\\' | b'\''), head)) => {
                        self.out.write_all(head).and_then(|()| self.out.write_all(&[b'\\', last]))
                    }
                    _ => self.out.write_all(chunk),
                })
        });
        self.result.as_ref().map(|&()| ()).map_err(|_| fmt::Error)
    }
}

impl<W: Write, S> OptionsFile<W, S> {
    fn next<T>(self) -> OptionsFile<W, T> {
        OptionsFile {
            out: self.out,
            stage: PhantomData,
        }
    }

    fn flag(&mut self, option: &str) -> io::Result<()> {
        write!(self.out, "-{option} {LINE_SEPARATOR}")
    }

    fn option(&mut self, option: &str, value: &impl Display) -> io::Result<()> {
        write!(self.out, "-{option} ")?;
        self.value(value)?;
        self.out.write_all(LINE_SEPARATOR.as_bytes())
    }

    fn value(&mut self, value: &impl Display) -> io::Result<()> {
        self.out.write_all(b"'")?;
        let mut quoted = Quoted {
            out: &mut self.out,
            result: Ok(()),
        };
        let formatted = fmt::Write::write_fmt(&mut quoted, format_args!("{value}"));
        quoted.result?;
        formatted.map_err(|_| io::Error::from(ErrorKind::InvalidData))?;
        self.out.write_all(b"'")
    }
}

impl<W: Write> OptionsFile<W, Core> {
    const fn new(out: W) -> Self {
        Self {
            out,
            stage: PhantomData,
        }
    }

    fn core(mut self, classpath: &[PathBuf]) -> io::Result<OptionsFile<W, Standard>> {
        if !classpath.is_empty() {
            let mut separator = [0; 4];
            let separator = CLASSPATH_SEPARATOR.encode_utf8(&mut separator);
            self.option("classpath", &classpath.iter().map(|path| path.display()).format(separator))?;
        }
        self.flag("quiet")?;
        Ok(self.next())
    }
}

impl<W: Write> OptionsFile<W, Standard> {
    fn standard(mut self, destination: &Path, title: Option<&impl Display>) -> io::Result<OptionsFile<W, Sources>> {
        self.option("d", &destination.display())?;
        if let Some(title) = title {
            self.option("windowtitle", title)?;
            self.option("doctitle", title)?;
        }
        self.flag("notimestamp")?;
        Ok(self.next())
    }
}

impl<W: Write> OptionsFile<W, Sources> {
    fn sources(mut self, sources: &[PathBuf]) -> io::Result<W> {
        sources.iter().try_for_each(|source| {
            self.value(&source.display())?;
            self.out.write_all(LINE_SEPARATOR.as_bytes())
        })?;
        Ok(self.out)
    }
}

pub fn command(
    (build, session): (&Build, &Session),
    (dir, project): (&Path, ProjectId),
    task: &str,
    javadoc: &Javadoc,
) -> Result<(Process, PathBuf, PathBuf), ActionError> {
    let (executable, _) = javac::toolchain(JavaTool::Javadoc)?;
    operations::delete(dir, [&javadoc.destination])?;
    let destination = javac::created(dir.join(javadoc.destination.as_ref()))?;
    let classpath = javac::entries(fingerprint::roots((build, session), dir, &javadoc.classpath)?)?;
    let sources = fingerprint::files(fingerprint::roots((build, session), dir, &javadoc.source)?)?;
    let title = javadoc.title.as_deref().map_or_else(
        || Some(Either::Right(api_title(build, project))),
        |title| (!title.is_empty()).then_some(Either::Left(title)),
    );
    let file = dir.join(TEMPORARY_DIRECTORY).join(task).join(JAVADOC_OPTIONS_FILE);
    let written = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| File::create(&file))
        .and_then(|out| {
            OptionsFile::new(BufWriter::new(out))
                .core(&classpath)?
                .standard(&destination, title.as_ref())?
                .sources(&sources)?
                .flush()
        });
    if let Err(source) = written {
        return Err(ActionError::JavadocOptions { source });
    }
    let mut argument = OsString::from("@");
    argument.push(&file);
    let mut process = Process::new(&executable);
    process.arg(argument);
    Ok((process, executable, file))
}
