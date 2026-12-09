use std::{ffi::OsStr, fs};

use bumpalo::collections::Vec as ArenaVec;
use raddle_model::{IvyRepository, IvyRoot};

use super::{
    config::{ARTIFACT_SEGMENT, GROUP_SEPARATOR, HREF_ATTRIBUTE, PARENT_ENTRY, PATH_SEPARATOR, TOKEN_END, TOKEN_START},
    error::{Failure, Location},
};

#[derive(Debug, Clone, Copy, Default)]
pub struct Tokens<'t> {
    pub organisation: &'t str,
    pub module: &'t str,
    pub revision: Option<&'t str>,
    pub artifact: &'t str,
    pub kind: &'t str,
    pub ext: &'t str,
    pub classifier: Option<&'t str>,
}

impl<'t> Tokens<'t> {
    fn value(&self, token: &str, m2compatible: bool) -> Option<String> {
        let organisation = || {
            if m2compatible {
                self.organisation.replace(GROUP_SEPARATOR, PATH_SEPARATOR)
            } else {
                self.organisation.to_owned()
            }
        };
        match token {
            "organisation" | "organization" | "org" => Some(organisation()),
            "module" => Some(self.module.to_owned()),
            "revision" => self.revision.map(str::to_owned),
            "artifact" => Some(self.artifact.to_owned()),
            "type" => Some(self.kind.to_owned()),
            "ext" => (!self.ext.is_empty()).then(|| self.ext.to_owned()),
            "classifier" => self
                .classifier
                .filter(|classifier| !classifier.is_empty())
                .map(str::to_owned),
            _ => None,
        }
    }

    pub const fn descriptor(organisation: &'t str, module: &'t str, revision: Option<&'t str>) -> Self {
        Self {
            organisation,
            module,
            revision,
            artifact: "ivy",
            kind: "ivy",
            ext: "xml",
            classifier: None,
        }
    }
}

fn substitute_plain(pattern: &str, tokens: &Tokens<'_>, m2compatible: bool) -> Option<String> {
    let mut out = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(start) = rest.find(TOKEN_START) {
        out.push_str(&rest[..start]);
        let end = rest[start..].find(TOKEN_END)? + start;
        out.push_str(&tokens.value(&rest[start + 1..end], m2compatible)?);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

pub fn substitute(pattern: &str, tokens: &Tokens<'_>, m2compatible: bool) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(start) = rest.find('(') {
        out.push_str(&substitute_plain(&rest[..start], tokens, m2compatible).unwrap_or_default());
        let Some(end) = rest[start..].find(')').map(|end| end + start) else {
            break;
        };
        if let Some(optional) = substitute_plain(&rest[start + 1..end], tokens, m2compatible) {
            out.push_str(&optional);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(&substitute_plain(rest, tokens, m2compatible).unwrap_or_default());
    out
}

pub struct Listing {
    pub parent: String,
    pub prefix: String,
    pub suffix: String,
}

pub fn listing(pattern: &str, tokens: &Tokens<'_>, m2compatible: bool) -> Option<Listing> {
    let marker = format!("{TOKEN_START}revision{TOKEN_END}");
    let position = pattern.find(&marker)?;
    let segment_start = pattern[..position].rfind(PATH_SEPARATOR).map_or(0, |index| index + 1);
    let segment_end = pattern[position..]
        .find(PATH_SEPARATOR)
        .map_or(pattern.len(), |index| index + position);
    let parent = substitute(&pattern[..segment_start], tokens, m2compatible);
    let prefix = substitute(&pattern[segment_start..position], tokens, m2compatible);
    let suffix = substitute(&pattern[position + marker.len()..segment_end], tokens, m2compatible);
    Some(Listing { parent, prefix, suffix })
}

impl Listing {
    pub fn revision<'e>(&self, entry: &'e str) -> Option<&'e str> {
        entry
            .trim_end_matches(PATH_SEPARATOR)
            .strip_prefix(self.prefix.as_str())?
            .strip_suffix(self.suffix.as_str())
            .filter(|revision| !revision.is_empty())
    }
}

fn descriptor_patterns(repository: &IvyRepository) -> &[String] {
    if repository.ivy_patterns.is_empty() {
        &repository.artifact_patterns
    } else {
        &repository.ivy_patterns
    }
}

pub fn location(repository: &IvyRepository, relative: &str) -> Location {
    match &repository.root {
        IvyRoot::Path(root) => Location::Path(
            root.iter()
                .chain(
                    relative
                        .split(PATH_SEPARATOR)
                        .filter(|part| !part.is_empty())
                        .map(OsStr::new),
                )
                .collect(),
        ),
        IvyRoot::Url(url) => Location::Url(format!(
            "{}{PATH_SEPARATOR}{relative}",
            url.trim_end_matches(PATH_SEPARATOR)
        )),
    }
}

pub fn descriptors(repository: &IvyRepository, group: &str, name: &str, version: &str) -> Vec<Location> {
    let tokens = Tokens::descriptor(group, name, Some(version));
    descriptor_patterns(repository)
        .iter()
        .map(|pattern| location(repository, &substitute(pattern, &tokens, repository.m2compatible)))
        .collect()
}

pub fn artifacts(repository: &IvyRepository, tokens: &Tokens<'_>) -> Vec<Location> {
    repository
        .artifact_patterns
        .iter()
        .map(|pattern| location(repository, &substitute(pattern, tokens, repository.m2compatible)))
        .collect()
}

fn module_directory(pattern: &str) -> Option<&str> {
    let last = pattern.rfind(PATH_SEPARATOR)?;
    if last == 0 {
        return Some("");
    }
    let end = pattern[last..].find(ARTIFACT_SEGMENT)? + last;
    Some(&pattern[..end])
}

pub fn module_files(repository: &IvyRepository, tokens: &Tokens<'_>, url: &str) -> Vec<Location> {
    repository
        .artifact_patterns
        .iter()
        .filter_map(|pattern| module_directory(pattern))
        .map(|directory| {
            let directory = substitute(directory, tokens, repository.m2compatible);
            location(repository, &format!("{directory}{PATH_SEPARATOR}{url}"))
        })
        .collect()
}

pub fn listings(repository: &IvyRepository, group: &str, name: &str) -> Vec<(Location, Listing)> {
    let descriptor = Tokens::descriptor(group, name, None);
    let artifact = Tokens {
        artifact: name,
        kind: "jar",
        ext: "jar",
        ..descriptor
    };
    let ivys = descriptor_patterns(repository)
        .iter()
        .map(|pattern| (pattern, descriptor));
    let artifacts = repository.artifact_patterns.iter().map(|pattern| (pattern, artifact));
    ivys.chain(artifacts)
        .filter_map(|(pattern, tokens)| listing(pattern, &tokens, repository.m2compatible))
        .map(|listing| (location(repository, &listing.parent), listing))
        .collect()
}

pub fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.split(HREF_ATTRIBUTE)
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|href| !href.contains('?') && !href.starts_with(PATH_SEPARATOR) && !href.contains("://"))
        .map(|href| href.trim_end_matches(PATH_SEPARATOR))
        .filter(|href| !href.is_empty() && *href != PARENT_ENTRY && !href.contains(PATH_SEPARATOR))
}

pub fn versions<'a>(
    ivy: &IvyRepository,
    (group, name): (&str, &str),
    versions: &mut ArenaVec<'a, &'a str>,
    mut text: impl FnMut(&str) -> Result<Option<String>, Failure>,
) -> Result<Option<Location>, Failure> {
    let mut first = None;
    for (location, listing) in listings(ivy, group, name) {
        let mut push = |revision: &str| {
            if !versions.contains(&revision) {
                let revision = versions.bump().alloc_str(revision);
                versions.push(revision);
            }
        };
        match &location {
            Location::Path(path) => fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| entry.file_name().into_string().ok())
                .for_each(|entry| listing.revision(&entry).into_iter().for_each(&mut push)),
            Location::Url(url) => {
                if let Some(text) = text(&format!("{}{PATH_SEPARATOR}", url.trim_end_matches(PATH_SEPARATOR)))? {
                    entries(&text).for_each(|entry| listing.revision(entry).into_iter().for_each(&mut push));
                }
            }
        }
        first = first.or(Some(location));
    }
    Ok(first)
}
