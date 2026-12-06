mod config;
mod conflict;
mod error;
mod files;
mod graph;
mod local;
mod metadata;
mod pom;
mod repository;
mod resolve;
mod version;
mod walk;

use std::fmt;

use config::MODULE_SEPARATOR;
use raddle_model::{Build, ConfigurationId, Declared};

pub use error::{Failure, ResolveError};
pub use files::File;
pub use graph::{Edge, NodeId, ROOT, Resolution};
use resolve::Resolver;
pub use version::{Selector, compare};

#[must_use]
pub fn resolve(build: &Build, configuration: ConfigurationId) -> Resolution<'_> {
    Resolver::new(build, configuration).resolve(configuration)
}

pub fn files(build: &Build, configuration: ConfigurationId) -> Result<Vec<File<'_>>, ResolveError> {
    if !build.configurations().get(configuration).is_resolvable() {
        return Err(ResolveError::Unresolvable {
            configuration: build
                .configurations()
                .display(build.projects(), configuration)
                .to_string(),
        });
    }
    resolve(build, configuration).into_files(configuration)
}

pub fn declared(build: &Build, configuration: ConfigurationId) -> impl Iterator<Item = impl fmt::Display> {
    build
        .configurations()
        .dependencies(configuration)
        .filter(|dependency| !matches!(dependency, Declared::Files(_)))
        .map(move |dependency| {
            fmt::from_fn(move |f| match dependency {
                Declared::Module(module) => write!(f, "{module}"),
                Declared::Library { module, version, .. } => write!(f, "{module}{MODULE_SEPARATOR}{version}"),
                Declared::Project(target) => {
                    let project = build.configurations().get(target).project();
                    write!(f, "project {}", build.projects().path(project))
                }
                Declared::Files(_) => Ok(()),
            })
        })
}
