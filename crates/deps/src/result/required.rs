use std::{collections::VecDeque, error::Error, fmt};

use raddle_model::{Build, ConfigurationId};

use super::{
    builder::{ComponentId, EdgeId, Resolution},
    error::Failure,
};

#[derive(Debug)]
pub struct Required {
    pub failure: Failure,
    pub paths: Vec<String>,
}

impl fmt::Display for Required {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.failure)?;
        if self.paths.is_empty() {
            return Ok(());
        }
        f.write_str("\nRequired by:")?;
        self.paths.iter().try_for_each(|path| write!(f, "\n    {path}"))
    }
}

impl Error for Required {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.failure.source()
    }
}

pub fn paths(resolution: &Resolution<'_>, build: &Build, configuration: ConfigurationId) -> Vec<String> {
    if resolution.is_aborted() {
        return Vec::new();
    }
    let failing = resolution
        .nodes()
        .flat_map(|(node, _)| resolution.edges(node).collect::<Vec<_>>())
        .filter_map(|edge| Some((edge, resolution.failure(edge)?)))
        .collect::<Vec<_>>();
    let Some(&(_, first)) = failing.first() else {
        return Vec::new();
    };
    let mut starts = Vec::new();
    failing
        .iter()
        .filter(|&&(_, failure)| failure == first)
        .for_each(|&(edge, _)| {
            let origin = resolution.origin(edge);
            if !starts.contains(&origin) {
                starts.push(origin);
            }
        });
    let project = build.configurations().get(configuration).project();
    let root = build.projects().display(project).to_string();
    starts
        .into_iter()
        .filter_map(|start| {
            let chain = chain(resolution, start);
            let (_, rest) = chain.split_first()?;
            Some(rest.iter().fold(root.as_str().to_owned(), |mut path, &component| {
                path.push_str(" > ");
                path.push_str(&resolution.component_display(component).to_string());
                path
            }))
        })
        .collect()
}

fn chain(resolution: &Resolution<'_>, start: ComponentId) -> Vec<ComponentId> {
    let mut predecessors: Vec<(ComponentId, Option<ComponentId>)> = vec![(start, None)];
    let mut queue = VecDeque::from([start]);
    while let Some(current) = queue.pop_front() {
        let mut dependents = resolution
            .incoming(current)
            .map(|edge: EdgeId| resolution.origin(edge))
            .peekable();
        if dependents.peek().is_none() {
            let mut chain = Vec::new();
            let mut walk = Some(current);
            while let Some(component) = walk {
                chain.push(component);
                walk = predecessors
                    .iter()
                    .find(|&&(known, _)| known == component)
                    .and_then(|&(_, previous)| previous);
            }
            return chain;
        }
        dependents.for_each(|next| {
            if !predecessors.iter().any(|&(known, _)| known == next) {
                predecessors.push((next, Some(current)));
                queue.push_back(next);
            }
        });
    }
    Vec::new()
}
