use std::{
    borrow::Cow,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{self, Command},
};

use sha2::{Digest, Sha256};
use walkdir::WalkDir;
use zip::{ZipArchive, result::ZipError};

use super::{
    Chain, HEX_DIGITS, Reason, Registration, TRANSFORM_INPUT, TRANSFORM_OUTPUT, TRANSFORMED_DIR, TransformAction,
};

struct Hashing(Sha256);

impl Write for Hashing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn failed(error: &impl ToString) -> Reason {
    Reason(error.to_string())
}

fn identity(action: &TransformAction, input: &Path) -> io::Result<[u8; 64]> {
    let mut hashing = Hashing(Sha256::new());
    match action {
        TransformAction::Unzip => hashing.0.update(b"unzip"),
        TransformAction::Command(command) => command.iter().for_each(|argument| {
            hashing.0.update(argument.as_bytes());
            hashing.0.update([0]);
        }),
    }
    hashing.0.update(input.as_os_str().as_encoded_bytes());
    for entry in WalkDir::new(input).sort_by_file_name() {
        let entry = entry?;
        if entry.file_type().is_file() {
            let relative = entry.path().strip_prefix(input).unwrap_or_else(|_| entry.path());
            hashing.0.update(relative.as_os_str().as_encoded_bytes());
            io::copy(&mut File::open(entry.path())?, &mut hashing)?;
        }
    }
    let mut hex = [0; 64];
    hashing
        .0
        .finalize()
        .iter()
        .zip(hex.chunks_mut(2))
        .for_each(|(byte, pair)| {
            pair[0] = HEX_DIGITS[usize::from(byte >> 4)];
            pair[1] = HEX_DIGITS[usize::from(byte & 0x0f)];
        });
    Ok(hex)
}

fn is_unsafe(name: &str) -> bool {
    let windows = cfg!(windows);
    name.is_empty()
        || name.contains('\0')
        || (windows && name.contains([':', '<', '>', '"', '|', '?', '*']))
        || name.starts_with(['/', '\\'])
        || name
            .split(['/', '\\'])
            .any(|part| part == ".." || (windows && ((part != "." && part.ends_with('.')) || part.ends_with(' '))))
}

fn unzip(input: &Path, output: &Path) -> Result<(), Reason> {
    let name = input.file_name().map_or_else(Cow::default, OsStr::to_string_lossy);
    let stem = name.rsplit_once('.').map_or(&*name, |(stem, _)| stem);
    let target = output.join(stem);
    fs::create_dir_all(&target).map_err(|error| failed(&error))?;
    let mut archive = match ZipArchive::new(File::open(input).map_err(|error| failed(&error))?) {
        Ok(archive) => archive,
        Err(ZipError::InvalidArchive(_)) => return Ok(()),
        Err(error) => return Err(failed(&error)),
    };
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| failed(&error))?;
        let name = entry.name().map_err(|error| failed(&error))?;
        if is_unsafe(&name) {
            return Err(Reason(format!("'{name}' is not a safe archive entry or path name.")));
        }
        if entry.is_dir() {
            continue;
        }
        let path = target.join(&*name);
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .map_err(|error| failed(&error))?;
        io::copy(&mut entry, &mut File::create(&path).map_err(|error| failed(&error))?)
            .map_err(|error| failed(&error))?;
    }
    Ok(())
}

fn argument<'p>(argument: &'p str, input: &'p Path, output: &'p Path) -> Cow<'p, OsStr> {
    match argument {
        TRANSFORM_INPUT => Cow::Borrowed(input.as_os_str()),
        TRANSFORM_OUTPUT => Cow::Borrowed(output.as_os_str()),
        _ if argument.contains(TRANSFORM_INPUT) || argument.contains(TRANSFORM_OUTPUT) => Cow::Owned(
            argument
                .replace(TRANSFORM_INPUT, &input.to_string_lossy())
                .replace(TRANSFORM_OUTPUT, &output.to_string_lossy())
                .into(),
        ),
        _ => Cow::Borrowed(OsStr::new(argument)),
    }
}

fn command(command: &[String], input: &Path, output: &Path, dir: &Path) -> Result<(), Reason> {
    let [program, arguments @ ..] = command else {
        return Ok(());
    };
    let status = Command::new(program)
        .args(arguments.iter().map(|value| argument(value, input, output)))
        .current_dir(dir)
        .status()
        .map_err(|_| Reason(format!("A problem occurred starting process 'command '{program}''")))?;
    if status.success() {
        return Ok(());
    }
    let code = status
        .code()
        .map_or_else(|| String::from("unknown"), |code| code.to_string());
    Err(Reason(format!(
        "Process 'command '{program}'' finished with non-zero exit value {code}"
    )))
}

fn outputs(transformed: &Path) -> Result<Vec<PathBuf>, Reason> {
    let mut outputs = fs::read_dir(transformed)
        .map_err(|error| failed(&error))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| failed(&error))?;
    outputs.sort();
    Ok(outputs)
}

fn workspace(action: &TransformAction, input: &Path, (root, dir): (&Path, &Path)) -> Result<Vec<PathBuf>, Reason> {
    let hex = identity(action, input).map_err(|error| failed(&error))?;
    let identity = std::str::from_utf8(&hex).expect("hex digits are ascii");
    let workspace = root.join(identity);
    let transformed = workspace.join(TRANSFORMED_DIR);
    if !transformed.is_dir() {
        let temporary = root.join(format!("{identity}-{}", process::id()));
        fs::remove_dir_all(&temporary).ok();
        let output = temporary.join(TRANSFORMED_DIR);
        fs::create_dir_all(&output).map_err(|error| failed(&error))?;
        let executed = match action {
            TransformAction::Unzip => unzip(input, &output),
            TransformAction::Command(arguments) => command(arguments, input, &output, dir),
        };
        if let Err(reason) = executed {
            fs::remove_dir_all(&temporary).ok();
            return Err(reason);
        }
        if fs::rename(&temporary, &workspace).is_err() {
            fs::remove_dir_all(&temporary).ok();
        }
    }
    outputs(&transformed)
}

pub fn run(
    registrations: &[Registration<'_>],
    chain: Chain<'_>,
    input: PathBuf,
    context: (&Path, &Path),
) -> Result<Vec<PathBuf>, (usize, PathBuf, Reason)> {
    let mut current = vec![input];
    for step in chain.steps {
        let action = &registrations[step.registration].transform.action;
        let mut next = Vec::new();
        for path in current {
            match workspace(action, &path, context) {
                Ok(outputs) => next.extend(outputs),
                Err(reason) => return Err((step.registration, path, reason)),
            }
        }
        current = next;
    }
    Ok(current)
}
