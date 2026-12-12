use std::ops::Range;

use itertools::Itertools;
use miette::SourceSpan;
use serde::Deserialize;
use strum::{Display, EnumIter, EnumString};
use toml::Spanned;

use super::{
    Catalog, CatalogPlugin, LoadErrorKind,
    apply::TaskFiles,
    config::{
        APPLICATION_EXTENSION, ARCHIVE_NAME_SEPARATOR, BUILD_RULE_DESCRIPTION, CLEAN_RULE_DESCRIPTION, DEFAULT_STATUS,
        DISTS_DIRECTORY, INTEGRATION_STATUS, JAR_EXTENSION, LIBS_DIRECTORY,
    },
    error::Source,
    file::ApplicationFile,
};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct BaseFile {
    archives_name: Option<String>,
    libs_directory: Option<String>,
    dists_directory: Option<String>,
}

impl BaseFile {
    pub(crate) fn archive(
        &self,
        (name, version): (&str, Option<&str>),
        (extension, classifier): (&str, Option<&str>),
        java: bool,
    ) -> String {
        let directory = if java && extension == JAR_EXTENSION {
            self.libs_directory.as_deref().unwrap_or(LIBS_DIRECTORY)
        } else {
            self.dists_directory.as_deref().unwrap_or(DISTS_DIRECTORY)
        };
        let name = self.archives_name.as_deref().unwrap_or(name);
        let parts = [Some(name), version, classifier].into_iter().flatten();
        let parts = parts.filter(|part| !part.is_empty()).format(ARCHIVE_NAME_SEPARATOR);
        format!("{directory}/{parts}.{extension}")
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum PluginRequest {
    Id(String),
    Alias { alias: String },
}

pub fn requested(request: Spanned<PluginRequest>, catalog: &Catalog) -> Result<Plugin, (Rejected, SourceSpan)> {
    let span = request.span().into();
    let rejected = match request.into_inner() {
        PluginRequest::Id(id) => match id.parse() {
            Ok(plugin) => return Ok(plugin),
            Err(_) => Rejected::Unknown(id),
        },
        PluginRequest::Alias { alias } => match catalog.plugin(&alias) {
            None => Rejected::Unresolved(alias),
            Some(CatalogPlugin { id, versioned }) => match (id.parse(), versioned) {
                (Ok(plugin), false) => return Ok(plugin),
                (Ok(_), true) => Rejected::Versioned(id.to_owned()),
                (Err(_), _) => Rejected::Unknown(id.to_owned()),
            },
        },
    };
    Err((rejected, span))
}

pub enum Rejected {
    Unknown(String),
    Versioned(String),
    Unresolved(String),
}

impl Rejected {
    pub fn into_error(self, src: Source, span: SourceSpan) -> LoadErrorKind {
        match self {
            Self::Unknown(id) => LoadErrorKind::UnknownPlugin { id, src, span },
            Self::Versioned(id) => LoadErrorKind::CorePluginVersion { id, src, span },
            Self::Unresolved(name) => LoadErrorKind::UnresolvedReference { name, src, span },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Convention {
    CleanRule,
    IntegrationStatus,
    JvmEcosystem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Feature {
    JavadocJar,
    SourcesJar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString, EnumIter, Display)]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum Plugin {
    Base,
    JvmEcosystem,
    Java,
    Application,
}

impl Plugin {
    pub(crate) const fn rules(self) -> &'static [&'static str] {
        match self {
            Self::Base => &[CLEAN_RULE_DESCRIPTION, BUILD_RULE_DESCRIPTION],
            Self::JvmEcosystem | Self::Java | Self::Application => &[],
        }
    }

    pub(crate) const fn applied(self) -> &'static [Self] {
        match self {
            Self::Base => &[Self::Base],
            Self::JvmEcosystem => &[Self::JvmEcosystem],
            Self::Java => &[Self::Base, Self::JvmEcosystem, Self::Java],
            Self::Application => &[Self::Base, Self::JvmEcosystem, Self::Java, Self::Application],
        }
    }

    pub(crate) const fn applies(self, convention: Convention) -> bool {
        match (self, convention) {
            (Self::Base, Convention::CleanRule | Convention::IntegrationStatus)
            | (Self::JvmEcosystem, Convention::JvmEcosystem) => true,
            (Self::Base, Convention::JvmEcosystem)
            | (Self::JvmEcosystem, Convention::CleanRule | Convention::IntegrationStatus)
            | (Self::Java | Self::Application, _) => false,
        }
    }
}

pub fn applying(mut applied: Vec<Plugin>, plugin: Plugin) -> Vec<Plugin> {
    plugin.applied().iter().for_each(|&plugin| {
        if !applied.contains(&plugin) {
            applied.push(plugin);
        }
    });
    applied
}

pub fn status(plugins: &[Plugin]) -> &'static str {
    if plugins
        .iter()
        .any(|plugin| plugin.applies(Convention::IntegrationStatus))
    {
        INTEGRATION_STATUS
    } else {
        DEFAULT_STATUS
    }
}

pub fn application(
    extension: Option<Spanned<ApplicationFile>>,
    plugins: &[Plugin],
    (tasks, project): (&mut TaskFiles, &str),
) -> Result<(), (&'static str, Range<usize>)> {
    match (extension, plugins.contains(&Plugin::Application)) {
        (Some(extension), false) => Err((APPLICATION_EXTENSION, extension.span())),
        (extension, true) => {
            extension.map_or_default(Spanned::into_inner).configure(tasks, project);
            Ok(())
        }
        (None, false) => Ok(()),
    }
}
