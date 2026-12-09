use std::{
    borrow::Cow,
    env::{self, consts::EXE_EXTENSION},
    ffi::OsString,
    fmt,
    fs::{self, File},
    io::{self, BufWriter, ErrorKind, Write},
    iter,
    marker::PhantomData,
    path::{Path, PathBuf},
    process::Command as Process,
};

use raddle_deps::{File as Root, Session};
use raddle_model::{Build, Compile};

use super::{
    ActionError,
    config::{
        CLASSPATH_SEPARATOR, COMPILER_ARGUMENTS_FILE, JAVA_HOME, JAVA_VERSION_KEY, JAVAC, PATH_VARIABLE, RELEASE_FILE,
        TEMPORARY_DIRECTORY, UNSHARED_TABLE,
    },
    fingerprint,
};

struct Main;
struct Classpath;
struct User;
struct Sources;

struct Arguments<W, S> {
    out: W,
    stage: PhantomData<S>,
}

struct Options<'a> {
    version: Option<Version>,
    destination: &'a Path,
    headers: Option<&'a Path>,
    generated: Option<&'a Path>,
    processors: &'a [PathBuf],
    sourcepath: bool,
}

#[derive(Clone, Copy)]
struct Version(u32);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 <= 8 {
            write!(f, "1.{}", self.0)
        } else {
            write!(f, "{}", self.0)
        }
    }
}

impl<W: Write, S> Arguments<W, S> {
    fn next<T>(self) -> Arguments<W, T> {
        Arguments {
            out: self.out,
            stage: PhantomData,
        }
    }

    fn word(&mut self, word: &str) -> io::Result<()> {
        self.joined(iter::once(Cow::Borrowed(word)))
    }

    fn path(&mut self, flag: &str, path: Option<&Path>) -> io::Result<()> {
        path.map_or(Ok(()), |path| {
            self.word(flag)?;
            self.joined(iter::once(path.to_string_lossy()))
        })
    }

    fn joined<'w>(&mut self, words: impl Iterator<Item = Cow<'w, str>> + Clone) -> io::Result<()> {
        let (empty, quoted) = words.clone().fold((true, false), |(empty, quoted), word| {
            (empty && word.is_empty(), quoted || word.contains(char::is_whitespace))
        });
        if empty {
            return self.out.write_all(b"\"\"\n");
        }
        let quote: &[u8] = if quoted { b"\"" } else { b"" };
        self.out.write_all(quote)?;
        words.enumerate().try_for_each(|(index, word)| {
            if index > 0 {
                write!(self.out, "{CLASSPATH_SEPARATOR}")?;
            }
            escaped(&mut self.out, &word)
        })?;
        self.out.write_all(quote)?;
        self.out.write_all(b"\n")
    }
}

impl<W: Write> Arguments<W, Main> {
    const fn new(out: W) -> Self {
        Self {
            out,
            stage: PhantomData,
        }
    }

    fn main(mut self, options: &Options<'_>) -> io::Result<Arguments<W, Classpath>> {
        if let Some(version) = options.version {
            ["-source", "-target"]
                .into_iter()
                .try_for_each(|flag| writeln!(self.out, "{flag}\n{version}"))?;
        }
        self.path("-d", Some(options.destination))?;
        self.path("-h", options.headers)?;
        self.word("-g")?;
        if options.sourcepath {
            self.word("-sourcepath")?;
            self.word("")?;
        }
        if options.processors.is_empty() {
            self.word("-proc:none")?;
        } else {
            self.word("-processorpath")?;
            self.joined(options.processors.iter().map(|path| path.to_string_lossy()))?;
        }
        self.path("-s", options.generated)?;
        self.word(UNSHARED_TABLE)?;
        Ok(self.next())
    }
}

impl<W: Write> Arguments<W, Classpath> {
    fn classpath(mut self, classpath: &[PathBuf]) -> io::Result<Arguments<W, User>> {
        self.word("-classpath")?;
        self.joined(classpath.iter().map(|path| path.to_string_lossy()))?;
        Ok(self.next())
    }
}

impl<W: Write> Arguments<W, User> {
    fn user(mut self, arguments: &[String]) -> io::Result<Arguments<W, Sources>> {
        arguments.iter().try_for_each(|argument| self.word(argument))?;
        Ok(self.next())
    }
}

impl<W: Write> Arguments<W, Sources> {
    fn sources(mut self, sources: &[PathBuf]) -> io::Result<W> {
        sources
            .iter()
            .try_for_each(|source| self.joined(iter::once(source.to_string_lossy())))?;
        Ok(self.out)
    }
}

fn escaped(out: &mut impl Write, word: &str) -> io::Result<()> {
    word.as_bytes()
        .split_inclusive(|byte| matches!(byte, b'\\' | b'"'))
        .try_for_each(|chunk| match chunk.split_last() {
            Some((&last @ (b'\\' | b'"'), head)) => out.write_all(head).and_then(|()| out.write_all(&[b'\\', last])),
            _ => out.write_all(chunk),
        })
}

pub fn command(
    context: (&Build, &Session),
    dir: &Path,
    task: &str,
    compile: &Compile,
) -> Result<(Process, PathBuf), ActionError> {
    let arguments = &compile.arguments;
    if let Some(reason) = arguments.iter().find_map(|argument| rejected(argument)) {
        return Err(ActionError::CompilerArguments(reason));
    }
    let (javac, version) = toolchain()?;
    let destination = dir.join(compile.destination.as_ref());
    let [generated, headers] = [&compile.generated, &compile.headers]
        .map(|directory| directory.as_ref().map(|directory| dir.join(directory.as_ref())));
    iter::once(&destination)
        .chain(&generated)
        .chain(&headers)
        .try_for_each(|directory| recreated(directory))?;
    let sources = fingerprint::files(fingerprint::roots(context, dir, &compile.source)?)?;
    let classpath = entries(fingerprint::roots(context, dir, &compile.classpath)?)?;
    let processors = entries(fingerprint::roots(context, dir, &compile.processors)?)?;
    let options = Options {
        version: (!arguments.iter().any(|argument| argument == "--release")).then_some(version),
        destination: &destination,
        headers: headers.as_deref(),
        generated: generated.as_deref(),
        processors: &processors,
        sourcepath: !arguments.iter().any(|argument| argument == "--module-source-path"),
    };
    let file = dir.join(TEMPORARY_DIRECTORY).join(task).join(COMPILER_ARGUMENTS_FILE);
    let written = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| File::create(&file))
        .and_then(|out| {
            Arguments::new(BufWriter::new(out))
                .main(&options)?
                .classpath(&classpath)?
                .user(arguments)?
                .sources(&sources)?
                .flush()
        });
    if let Err(source) = written {
        return Err(ActionError::ArgumentsFile { path: file, source });
    }
    let mut argument = OsString::from("@");
    argument.push(&file);
    let mut process = Process::new(&javac);
    process.arg(argument);
    Ok((process, javac))
}

const fn rejected(argument: &str) -> Option<&'static str> {
    match argument.as_bytes() {
        b"-sourcepath" | b"--source-path" => Some(
            "Cannot specify -sourcepath or --source-path via `CompileOptions.compilerArgs`. Use the `CompileOptions.sourcepath` property instead.",
        ),
        b"-processorpath" | b"--processor-path" => Some(
            "Cannot specify -processorpath or --processor-path via `CompileOptions.compilerArgs`. Use the `CompileOptions.annotationProcessorPath` property instead.",
        ),
        [b'-', b'J', ..] => Some(
            "Cannot specify -J flags via `CompileOptions.compilerArgs`. Use the `CompileOptions.forkOptions.jvmArgs` property instead.",
        ),
        _ => None,
    }
}

fn toolchain() -> Result<(PathBuf, Version), ActionError> {
    let executable = |home: &Path| home.join("bin").join(JAVAC).with_extension(EXE_EXTENSION);
    let home = env::var_os(JAVA_HOME).map(PathBuf::from).or_else(|| {
        env::split_paths(&env::var_os(PATH_VARIABLE)?)
            .map(|dir| dir.join(JAVAC).with_extension(EXE_EXTENSION))
            .find(|javac| javac.is_file())
            .and_then(|javac| fs::canonicalize(javac).ok())
            .and_then(|javac| Some(javac.parent()?.parent()?.to_path_buf()))
    });
    let home = home.ok_or(ActionError::NoToolchain)?;
    let version = fs::read_to_string(home.join(RELEASE_FILE))
        .ok()
        .and_then(|release| {
            release
                .lines()
                .find_map(|line| line.strip_prefix(JAVA_VERSION_KEY))
                .and_then(|version| language(version.trim_matches('"')))
        })
        .ok_or_else(|| ActionError::ToolchainVersion {
            home: executable(&home),
        })?;
    Ok((executable(&home), version))
}

fn language(version: &str) -> Option<Version> {
    let mut parts = version.split(['.', '_', '-', '+']);
    let major = parts.next()?.parse().ok()?;
    let major = if major == 1 { parts.next()?.parse().ok()? } else { major };
    Some(Version(major))
}

fn recreated(directory: &Path) -> Result<(), ActionError> {
    let removed = match fs::remove_dir_all(directory) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    };
    removed
        .and_then(|()| fs::create_dir_all(directory))
        .map_err(|source| ActionError::Remove {
            path: directory.to_path_buf(),
            directory: true,
            source,
        })
}

fn entries(roots: Vec<Root<'_>>) -> Result<Vec<PathBuf>, ActionError> {
    roots.into_iter().try_fold(Vec::new(), |mut entries, root| {
        match root {
            Root::Path(path) => entries.push(path),
            Root::Pattern(dir, pattern) if pattern.is_path() => entries.push(dir.join(pattern.as_ref())),
            root @ Root::Pattern(..) => entries.extend(fingerprint::files([root])?),
        }
        Ok(entries)
    })
}
