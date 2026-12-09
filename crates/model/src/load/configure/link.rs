use typed_index_collections::TiSlice;

use super::{
    Configuration, ConfigurationFile, ConfigurationId, Failure, ProjectId, Reference, ReferenceError, StrategyFile,
    Unresolved, position,
};

pub type Links = TiSlice<ConfigurationId, Link>;

pub fn consistent(
    configurations: &TiSlice<ConfigurationId, Configuration>,
    links: &Links,
) -> Result<Vec<Option<ConfigurationId>>, Failure> {
    links
        .iter_enumerated()
        .map(|(id, (_, _, _, source))| {
            let project = configurations[id].project;
            source
                .as_ref()
                .map(|source| local(configurations, project, source))
                .transpose()
                .map_err(|error| (project, error))
        })
        .collect()
}

pub type Link = (Vec<Reference>, Vec<Reference>, StrategyFile, Option<Reference>);

pub fn configuration(project: ProjectId, name: String, file: ConfigurationFile) -> (Configuration, Link) {
    let ConfigurationFile {
        description,
        extends_from,
        transitive,
        can_be_resolved,
        artifacts,
        resolution_strategy,
        attributes,
        resolve_consistently_with,
    } = file;
    let configuration = Configuration {
        project,
        name,
        description,
        transitive: transitive.unwrap_or(true),
        resolvable: can_be_resolved.unwrap_or(true),
        attributes: attributes.into_iter().collect(),
        consistent: None,
    };
    (
        configuration,
        (
            extends_from,
            artifacts,
            resolution_strategy.unwrap_or_default(),
            resolve_consistently_with,
        ),
    )
}

pub fn local(
    configurations: &TiSlice<ConfigurationId, Configuration>,
    project: ProjectId,
    reference: &Reference,
) -> Result<ConfigurationId, Unresolved> {
    let name = reference.get_ref();
    position(configurations, project, name).ok_or_else(|| Unresolved {
        reason: ReferenceError::Configuration(name.to_owned()),
        span: reference.span().into(),
    })
}
