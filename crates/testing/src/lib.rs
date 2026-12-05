mod config;
mod macros;

use std::{
    fs, io,
    path::{Component, Path},
};

pub use indoc::indoc;
pub use insta;
use tempfile::{Builder, TempDir};

use config::FILE_MARKER;

pub fn unpack(fixture: &str) -> io::Result<TempDir> {
    let dir = Builder::new().prefix("fixture").tempdir()?;
    let fixture = format!("\n{fixture}");
    let mut files = fixture.split(FILE_MARKER);
    if files.next().is_some_and(|preamble| !preamble.trim().is_empty()) {
        return Err(invalid("text before the first file marker"));
    }
    files.try_for_each(|file| {
        let (name, text) = file.split_once('\n').unwrap_or((file, ""));
        let name = Path::new(name.trim());
        if !name
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        {
            return Err(invalid("file names must be relative and stay inside the fixture"));
        }
        write(&dir.path().join(name), text)
    })?;
    Ok(dir)
}

fn write(path: &Path, text: &str) -> io::Result<()> {
    path.parent().map_or(Ok(()), fs::create_dir_all)?;
    fs::write(path, text)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
