use super::{
    graph::{Request, Store, Version},
    version::latest,
};

pub type Selected<'b> = Vec<(Request<'b>, Version<'b>)>;

pub fn choose<'b>(store: &Store<'b>, candidates: &[(Request<'b>, Vec<Version<'b>>)]) -> Selected<'b> {
    candidates
        .iter()
        .filter_map(|(module, versions)| {
            let best = latest(versions.iter().map(|&version| store.version(version)))?;
            versions
                .iter()
                .find(|&&version| store.version(version) == best)
                .map(|&version| (*module, version))
        })
        .collect()
}

pub fn same_selection<'b>(store: &Store<'b>, left: &Selected<'b>, right: &Selected<'b>) -> bool {
    left.len() == right.len()
        && left.iter().all(|&(module, version)| {
            right.iter().any(|&(known, known_version)| {
                store.same_module(module, known) && store.version(version) == store.version(known_version)
            })
        })
}
