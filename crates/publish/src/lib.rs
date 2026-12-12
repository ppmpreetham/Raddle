mod component;
mod config;
mod error;
mod json;
mod metadata;
mod module;
mod pom;
mod repository;
mod validate;
mod xml;

use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
};

use raddle_model::{Build, PublicationId, Publish};

use error::Failure;
use json::Module;

pub use error::PublishError;
pub use pom::Pom;

pub fn pom(build: &Build, publication: PublicationId) -> Result<Pom<'_>, PublishError> {
    Pom::new(build, publication).map_err(PublishError::from)
}

pub fn generate_pom(build: &Build, publication: PublicationId, destination: &Path) -> Result<(), PublishError> {
    let pom = pom(build, publication)?;
    write(destination, |out| write!(out, "{pom}")).map_err(PublishError::from)
}

pub fn generate_module(build: &Build, publication: PublicationId, output: &Path) -> Result<(), PublishError> {
    let module = Module::new(build, publication)?;
    write(output, |out| module.write(out)).map_err(PublishError::from)
}

pub fn publish(build: &Build, publish: &Publish) -> Result<(), PublishError> {
    repository::publish(build, publish)
}

fn write(path: &Path, content: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>) -> Result<(), Failure> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| File::create(path))
        .and_then(|file| {
            let mut out = BufWriter::new(file);
            content(&mut out)?;
            out.flush()
        })
        .map_err(|source| Failure::Write {
            path: path.to_path_buf(),
            source,
        })
}
