use std::{
    cmp::Ordering,
    fmt::{self, Write as _},
    iter,
    path::{Path, PathBuf},
};

use roxmltree::Document;

use raddle_model::Scope;

use super::super::transform::{Chain, Pending, Selected};
use super::{
    Build, ConfigurationId, Coordinates, Failure, File, MODULE_SEPARATOR, Metadata, Projects, ResolveError,
    VERIFICATION_DOCS, VERIFICATION_LENIENT, VERIFICATION_OFF, VERIFICATION_PROPERTY, VerificationError,
    verification::{self, Problem, Session, Verification},
    written::{self, Entry},
};

struct Origin<'r> {
    index: usize,
    name: &'r str,
    module: Coordinates<'r>,
    version: &'r str,
    repository: usize,
    chain: Option<Chain<'r>>,
    signature: Option<PathBuf>,
}

#[derive(Default)]
pub struct Sink<'b, 'r> {
    files: Vec<File<'b>>,
    origins: Vec<Origin<'r>>,
    metadata: Vec<&'r Metadata<'r>>,
}

struct Failed<'f> {
    file: &'f str,
    coordinates: (&'f str, &'f str, &'f str),
    repository: &'f str,
    problem: Problem,
}

impl Failed<'_> {
    fn text(&self) -> impl Iterator<Item = char> + '_ {
        let (group, name, version) = self.coordinates;
        let separator = iter::once(MODULE_SEPARATOR);
        self.file
            .chars()
            .chain(" (".chars())
            .chain(group.chars())
            .chain(separator.clone())
            .chain(name.chars())
            .chain(separator)
            .chain(version.chars())
            .chain(iter::once(')'))
    }

    fn compare(&self, other: &Self) -> Ordering {
        self.text().cmp(other.text())
    }

    fn same(&self, other: &Self) -> bool {
        self.compare(other).is_eq()
    }
}

impl fmt::Display for Failed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (group, name, version) = self.coordinates;
        write!(
            f,
            "{} ({group}{MODULE_SEPARATOR}{name}{MODULE_SEPARATOR}{version}) from repository {}",
            self.file, self.repository
        )
    }
}

pub fn text(build: &Build) -> Result<Option<String>, VerificationError> {
    let writing = !build.properties().writes().verification.is_empty();
    let off = build.properties().get(Scope::Build, VERIFICATION_PROPERTY) == Some(VERIFICATION_OFF);
    if off && !writing {
        return Ok(None);
    }
    verification::read(build.projects().dir(Projects::ROOT))
}

impl<'b, 'r> Sink<'b, 'r> {
    pub fn extend(&mut self, files: impl IntoIterator<Item = File<'b>>) {
        self.files.extend(files);
    }

    pub fn read(&mut self, metadata: &'r Metadata<'r>) {
        if !self.metadata.iter().any(|known| std::ptr::eq(*known, metadata)) {
            self.metadata.push(metadata);
        }
    }

    pub fn push(
        &mut self,
        (path, name, signature): (PathBuf, &'r str, Option<PathBuf>),
        (module, version, repository): (Coordinates<'r>, &'r str, usize),
    ) {
        if self
            .files
            .iter()
            .any(|file| matches!(file, File::Path(known) if *known == path))
        {
            return;
        }
        self.origins.push(Origin {
            index: self.files.len(),
            name,
            module,
            version,
            repository,
            chain: None,
            signature,
        });
        self.files.push(File::Path(path));
    }

    pub const fn next_index(&self) -> usize {
        self.files.len()
    }

    pub fn transformed(&mut self, start: usize, selected: Selected<'r>) {
        let Selected::Transformed(chain) = selected else {
            return;
        };
        self.origins
            .iter_mut()
            .rev()
            .take_while(|origin| origin.index >= start)
            .for_each(|origin| origin.chain = Some(chain));
    }

    pub fn pending(&self) -> Vec<Pending<'r>> {
        self.origins
            .iter()
            .filter_map(|origin| {
                let chain = origin.chain?;
                Some((origin.index, chain, origin.name, (origin.module, origin.version)))
            })
            .collect()
    }

    fn entries(&self) -> impl Iterator<Item = ((Entry<'_>, Option<&Path>), usize)> {
        let artifacts = self
            .origins
            .iter()
            .filter_map(|origin| match &self.files[origin.index] {
                File::Path(path) => Some((
                    (
                        (
                            (origin.module.group, origin.module.name, origin.version),
                            origin.name,
                            path.as_path(),
                            false,
                        ),
                        origin.signature.as_deref(),
                    ),
                    origin.repository,
                )),
                File::Pattern(..) => None,
            });
        let descriptors = self.metadata.iter().flat_map(|metadata| {
            metadata.descriptors.iter().map(|&(coordinates, file, path)| {
                (((coordinates, file, Path::new(path), true), None), metadata.repository)
            })
        });
        artifacts.chain(descriptors)
    }

    pub fn verified(
        self,
        (build, configuration, session): (&Build, ConfigurationId, &Session),
        document: Option<&Document<'_>>,
        signed: impl Fn((&str, &str, &str), &str, usize) -> Option<PathBuf>,
        mut download: impl FnMut(&str, &str) -> Result<Option<PathBuf>, Failure>,
    ) -> Result<Vec<File<'b>>, ResolveError> {
        let kinds = build.properties().writes().verification;
        let mode = build.properties().get(Scope::Build, VERIFICATION_PROPERTY);
        let root = build.projects().dir(Projects::ROOT);
        if !kinds.is_empty() {
            written::write(root, kinds, document, self.entries().map(|((entry, _), _)| entry))?;
            return Ok(self.files);
        }
        let Some(document) = document.filter(|_| mode != Some(VERIFICATION_OFF)) else {
            return Ok(self.files);
        };
        let mut verification = Verification::new(document, root, session)?;
        let signing = verification.verifies_signatures();
        let configurations = build.configurations();
        let names = configurations.repository_names(configurations.get(configuration).project());
        let mut failures = Vec::new();
        for (((coordinates, file, path, descriptor), signature), repository) in self.entries() {
            if descriptor && !verification.verifies_metadata() {
                continue;
            }
            let fetched = (signing && descriptor)
                .then(|| signed(coordinates, file, repository))
                .flatten();
            let signature = signature.or(fetched.as_deref());
            let repository = names.get(repository).map_or_default(String::as_str);
            let mut report = |problem| {
                failures.push(Failed {
                    file,
                    coordinates,
                    repository,
                    problem,
                });
            };
            verification.verify((coordinates, file), (path, signature), &mut download, &mut report);
        }
        failures.sort_by(Failed::compare);
        let (mut start, mut kept) = (0, 0);
        while start < failures.len() {
            let end = start
                + failures[start..]
                    .iter()
                    .take_while(|failed| failed.same(&failures[start]))
                    .count();
            if failures[start..end].iter().any(|failed| failed.problem.fails_build()) {
                (start..end).for_each(|index| {
                    failures.swap(kept, index);
                    kept += 1;
                });
            }
            start = end;
        }
        failures.truncate(kept);
        if failures.is_empty() || mode == Some(VERIFICATION_LENIENT) {
            return Ok(self.files);
        }
        let title = configurations.get(configuration).display(build.projects());
        Err(ResolveError::Unverified(render(
            title,
            &mut failures,
            verification.key_servers_disabled(),
        )))
    }
}

fn render(title: impl fmt::Display, failures: &mut [Failed<'_>], servers_disabled: bool) -> String {
    let any = |test: fn(Problem) -> bool| failures.iter().any(|failed| test(failed.problem));
    let compromised = any(Problem::is_compromised);
    let signatures = any(Problem::fails_signature);
    let suggest = any(|problem| matches!(problem, Problem::Missing | Problem::Signature { untrusted: true }));
    failures.sort_by(Failed::compare);
    let mut keyed = failures
        .chunk_by(Failed::same)
        .flat_map(|group| {
            let has = |problem| group.iter().any(|failed| failed.problem == problem);
            let flags = (has(Problem::Deleted), has(Problem::Missing));
            group
                .iter()
                .enumerate()
                .filter(move |&(index, failed)| {
                    !group[..index]
                        .iter()
                        .any(|earlier| earlier.repository == failed.repository)
                })
                .map(move |(_, failed)| (flags, failed))
        })
        .collect::<Vec<_>>();
    keyed.sort_by_key(|&(flags, _)| flags);
    let mut out = String::new();
    writeln!(out, "Dependency verification failed for {title}").ok();
    match keyed.as_slice() {
        [(_, only)] => writeln!(out, "One artifact failed verification: {only}"),
        many => writeln!(out, "{} artifacts failed verification:", many.len())
            .and_then(|()| many.iter().try_for_each(|(_, failed)| writeln!(out, "  - {failed}"))),
    }
    .ok();
    if compromised {
        out.push_str("This can indicate that a dependency has been compromised. Please carefully verify the ");
        if signatures {
            out.push_str("signatures and ");
        }
        out.push_str("checksums.");
        if signatures && servers_disabled {
            out.push_str(
                " Key servers are disabled, this can indicate that you need to update the local keyring with the missing keys.",
            );
        }
    } else if suggest {
        write!(
            out,
            "If the artifacts are trustworthy, you will need to update the gradle/verification-metadata.xml file. For more on how to do this, please refer to {VERIFICATION_DOCS} in the Gradle documentation."
        )
        .ok();
    }
    out.truncate(out.trim_end().len());
    out
}
