use typed_index_collections::TiSlice;

use super::{
    Configuration, ConfigurationFile, ConfigurationId, Declared, Failure, LoadError, LoadErrorKind, ProjectId,
    Projects, Reference, ReferenceError, StrategyFile, TaskId, Unresolved, position,
};

pub type Links = TiSlice<ConfigurationId, Link>;
type References = Vec<(Option<ConfigurationId>, Option<TaskId>)>;

pub fn acyclic<'a>(
    projects: &Projects,
    configurations: &TiSlice<ConfigurationId, Configuration>,
    parents: impl Iterator<Item = &'a [ConfigurationId]>,
) -> Result<(), LoadError> {
    let parents = parents.collect::<Vec<_>>();
    let Some((child, parent, hierarchy)) = cycle(&parents) else {
        return Ok(());
    };
    let display = |id: ConfigurationId| configurations[id].display(projects).to_string();
    let hierarchy = hierarchy.into_iter().map(display).collect::<Vec<_>>().join(", ");
    Err(LoadErrorKind::CyclicConfiguration {
        child: display(child),
        parent: display(parent),
        hierarchy,
    }
    .into())
}

fn cycle(parents: &[&[ConfigurationId]]) -> Option<(ConfigurationId, ConfigurationId, Vec<ConfigurationId>)> {
    let mut added = Vec::new();
    parents.iter().enumerate().find_map(|(child, declared)| {
        let child = ConfigurationId::from(child);
        declared.iter().find_map(|&parent| {
            let mut hierarchy = vec![parent];
            collect(parent, &added, &mut hierarchy);
            if hierarchy.contains(&child) {
                return Some((child, parent, hierarchy));
            }
            added.push((child, parent));
            None
        })
    })
}

fn collect(id: ConfigurationId, edges: &[(ConfigurationId, ConfigurationId)], hierarchy: &mut Vec<ConfigurationId>) {
    edges
        .iter()
        .filter(|&&(child, _)| child == id)
        .for_each(|&(_, parent)| {
            hierarchy.retain(|&known| known != parent);
            hierarchy.push(parent);
            if Some(&parent) != hierarchy.first() {
                collect(parent, edges, hierarchy);
            }
        });
}

pub fn references(
    configurations: &TiSlice<ConfigurationId, Configuration>,
    links: &Links,
    (declared, projects): (&Declared, &Projects),
) -> Result<References, Failure> {
    links
        .iter_enumerated()
        .map(|(id, (_, _, _, source, target_jvm))| {
            let project = configurations[id].project;
            let source = source
                .as_ref()
                .map(|source| local(configurations, project, source))
                .transpose();
            let target_jvm = target_jvm
                .as_ref()
                .map(|task| declared.task(projects, project, task))
                .transpose();
            source
                .and_then(|source| Ok((source, target_jvm?)))
                .map_err(|error| (project, error))
        })
        .collect()
}

pub type Link = (
    Vec<Reference>,
    Vec<Reference>,
    StrategyFile,
    Option<Reference>,
    Option<Reference>,
);

pub fn configuration(
    project: ProjectId,
    name: String,
    file: ConfigurationFile,
) -> Result<(Configuration, Link), (&'static str, bool, String)> {
    let usage = match file.usage() {
        Ok(usage) => usage,
        Err((method, value)) => return Err((method, value, name)),
    };
    let ConfigurationFile {
        description,
        extends_from,
        transitive,
        artifacts,
        resolution_strategy,
        attributes,
        resolve_consistently_with,
        target_jvm_from,
        exclude,
        ..
    } = file;
    let configuration = Configuration {
        project,
        name,
        description,
        transitive: transitive.unwrap_or(true),
        usage,
        attributes: attributes.into_iter().collect(),
        consistent: None,
        target_jvm: None,
        excludes: exclude,
    };
    Ok((
        configuration,
        (
            extends_from,
            artifacts,
            resolution_strategy.unwrap_or_default(),
            resolve_consistently_with,
            target_jvm_from,
        ),
    ))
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

pub fn declarable(configuration: &Configuration, key: &Reference, constraint: bool) -> Result<(), Unresolved> {
    if configuration.is_declarable() {
        return Ok(());
    }
    let name = key.get_ref().to_owned();
    Err(Unresolved {
        span: key.span().into(),
        reason: if constraint {
            ReferenceError::UnconstrainedConfiguration(name)
        } else {
            ReferenceError::Undeclarable(name)
        },
    })
}
