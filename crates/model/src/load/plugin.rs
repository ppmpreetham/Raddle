use miette::SourceSpan;
use serde::Deserialize;
use strum::{Display, EnumIter, EnumString};
use toml::Spanned;

use super::{
    Catalog, CatalogPlugin, LoadErrorKind,
    config::{BUILD_RULE_DESCRIPTION, CLEAN_RULE_DESCRIPTION},
    error::Source,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumString, EnumIter, Display)]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum Plugin {
    Base,
    JvmEcosystem,
    Java,
}

impl Plugin {
    pub(crate) const fn rules(self) -> &'static [&'static str] {
        match self {
            Self::Base => &[CLEAN_RULE_DESCRIPTION, BUILD_RULE_DESCRIPTION],
            Self::JvmEcosystem | Self::Java => &[],
        }
    }

    pub(crate) const fn applied(self) -> &'static [Self] {
        match self {
            Self::Base => &[Self::Base],
            Self::JvmEcosystem => &[Self::JvmEcosystem],
            Self::Java => &[Self::Base, Self::JvmEcosystem, Self::Java],
        }
    }

    pub(crate) const fn applies(self, convention: Convention) -> bool {
        match (self, convention) {
            (Self::Base, Convention::CleanRule | Convention::IntegrationStatus)
            | (Self::JvmEcosystem, Convention::JvmEcosystem) => true,
            (Self::Base, Convention::JvmEcosystem)
            | (Self::JvmEcosystem, Convention::CleanRule | Convention::IntegrationStatus)
            | (Self::Java, _) => false,
        }
    }
}
