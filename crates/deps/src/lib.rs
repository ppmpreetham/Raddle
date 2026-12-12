mod builder;
mod config;
mod declared;
mod descriptor;
mod error;
mod metadata;
mod repository;
mod result;
mod version;

use std::fmt;

use config::MODULE_SEPARATOR;
use raddle_model::{Build, ConfigurationId, Declared, VersionConstraint};

use builder::DependencyGraphBuilder;
pub use builder::{ComponentId, EdgeId, NodeId, ROOT, Resolution};
pub use bumpalo::Bump as Arena;
pub use descriptor::{Attribute, AttributeValue as VariantValue, configuration_attributes, declared_attribute};
pub use error::Failure;
pub use repository::maven_local;
pub use result::{
    Checksum, Digest, Entry, Escaped, File, Header, Insight, Requested, ResolveError, Row, Section, Session, Variant,
    children as xml_children,
};
pub use version::{Selector, compare};

#[must_use]
pub fn resolve<'a>(build: &'a Build, arena: &'a Arena, configuration: ConfigurationId) -> Resolution<'a> {
    let lock = result::load(build, arena, configuration);
    let locked = lock
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .map_or(&[][..], result::Lock::constraints);
    let source = result::consistent_source(build, configuration);
    let constraints = match source {
        Ok(Some(source)) => {
            let consistent = result::consistent_constraints(build, arena, (source, &resolve(build, arena, source)));
            bumpalo::collections::Vec::from_iter_in(locked.iter().chain(consistent).copied(), arena).into_bump_slice()
        }
        Ok(None) | Err(_) => locked,
    };
    let mut resolution = DependencyGraphBuilder::new(build, arena, configuration, constraints)
        .traverse()
        .validate()
        .assemble();
    if let Err(failure) = source {
        resolution.abort(failure);
    }
    match lock {
        Ok(Some(lock)) => result::check(build, configuration, &mut resolution, &lock),
        Ok(None) => {}
        Err(failure) => resolution.abort(failure),
    }
    resolution
}

pub fn files(build: &Build, configuration: ConfigurationId) -> Result<Vec<File<'_>>, ResolveError> {
    files_in(build, configuration, &Session::default())
}

pub fn files_in<'b>(
    build: &'b Build,
    configuration: ConfigurationId,
    session: &Session,
) -> Result<Vec<File<'b>>, ResolveError> {
    if !build.configurations().get(configuration).is_resolvable() {
        return Err(ResolveError::Unresolvable {
            configuration: build
                .configurations()
                .get(configuration)
                .display(build.projects())
                .to_string(),
        });
    }
    let arena = Arena::new();
    result::into_files(resolve(build, &arena, configuration), build, (configuration, session))
}

pub fn declared(build: &Build, configuration: ConfigurationId) -> impl Iterator<Item = impl fmt::Display> {
    build
        .configurations()
        .dependencies(configuration)
        .filter(|dependency| !matches!(dependency, Declared::Files(_)))
        .map(move |dependency| {
            fmt::from_fn(move |f| match dependency {
                Declared::Module { module, version, .. } | Declared::Constraint { module, version, .. }
                    if version.parts().0.is_empty() && VersionConstraint::is_required_only(version.parts()) =>
                {
                    write!(f, "{module}")
                }
                Declared::Module { module, version, .. } | Declared::Constraint { module, version, .. } => {
                    write!(f, "{module}{MODULE_SEPARATOR}{version}")
                }
                Declared::Project(project, ..) | Declared::ProjectConstraint(project, _) => {
                    write!(f, "project {}", build.projects().path(project))
                }
                Declared::Files(_) => Ok(()),
            })
        })
}
