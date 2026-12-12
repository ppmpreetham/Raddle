use std::{io, path::Path as FsPath};

use serde::Deserialize;

use super::{ONLY_IF_SPEC, ProjectId, Properties, Scope};

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum OnlyIf {
    Property {
        property: String,
        equals: Option<String>,
        because: Option<String>,
    },
    File {
        exists: String,
        because: Option<String>,
    },
}

impl OnlyIf {
    pub(super) fn reason(&self) -> &str {
        match self {
            Self::Property { because, .. } | Self::File { because, .. } => because.as_deref().unwrap_or(ONLY_IF_SPEC),
        }
    }

    pub(super) fn is_satisfied(&self, properties: &Properties, project: ProjectId, dir: &FsPath) -> io::Result<bool> {
        match self {
            Self::Property { property, equals, .. } => Ok(properties
                .get(Scope::Project(project), property)
                .is_some_and(|value| equals.as_deref().is_none_or(|equals| equals == value))),
            Self::File { exists, .. } => dir.join(exists).try_exists(),
        }
    }
}
