use std::{
    cmp::Ordering,
    fmt::{self, Write as _},
    iter,
    path::{Path, PathBuf},
};

use super::super::transform::{Chain, Pending, Selected};
use super::{
    Build, ConfigurationId, Coordinates, File, MODULE_SEPARATOR, Metadata, Projects, ResolveError, VERIFICATION_DOCS,
    VERIFICATION_LENIENT, VERIFICATION_OFF, VERIFICATION_PROPERTY,
    verification::{self, Problem, Verification},
    written::{self, Entry},
};

struct Origin<'r> {
    index: usize,
    name: &'r str,
    module: Coordinates<'r>,
    version: &'r str,
    repository: usize,
    chain: Option<Chain<'r>>,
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
        (path, name): (PathBuf, &'r str),
        (module, version, repository): (Coordinates<'r>, &'r str, usize),
    ) {
        self.origins.push(Origin {
            index: self.files.len(),
            name,
            module,
            version,
            repository,
            chain: None,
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

    fn entries(&self) -> impl Iterator<Item = (Entry<'_>, usize)> {
        let artifacts = self
            .origins
            .iter()
            .filter_map(|origin| match &self.files[origin.index] {
                File::Path(path) => Some((
                    (
                        (origin.module.group, origin.module.name, origin.version),
                        origin.name,
                        path.as_path(),
                        false,
                    ),
                    origin.repository,
                )),
                File::Pattern(..) => None,
            });
        let descriptors = self.metadata.iter().flat_map(|metadata| {
            metadata
                .descriptors
                .iter()
                .map(|&(coordinates, file, path)| ((coordinates, file, Path::new(path), true), metadata.repository))
        });
        artifacts.chain(descriptors)
    }

    pub fn verified(self, build: &Build, configuration: ConfigurationId) -> Result<Vec<File<'b>>, ResolveError> {
        let kinds = build.properties().writes().verification;
        let mode = build.properties().build_option(VERIFICATION_PROPERTY);
        if kinds.is_empty() && mode == Some(VERIFICATION_OFF) {
            return Ok(self.files);
        }
        let root = build.projects().dir(Projects::ROOT);
        let text = verification::read(root)?;
        let document = text.as_deref().map(verification::parse).transpose()?;
        if !kinds.is_empty() {
            written::write(root, kinds, document.as_ref(), self.entries().map(|(entry, _)| entry))?;
            return Ok(self.files);
        }
        let Some(document) = document.as_ref() else {
            return Ok(self.files);
        };
        let verification = Verification::new(document)?;
        let configurations = build.configurations();
        let names = configurations.repository_names(configurations.get(configuration).project());
        let mut failures = self
            .entries()
            .filter(|&((.., descriptor), _)| verification.verifies_metadata() || !descriptor)
            .filter_map(|((coordinates, file, path, _), repository)| {
                Some(Failed {
                    file,
                    coordinates,
                    repository: names.get(repository).map_or_default(String::as_str),
                    problem: verification.verify(coordinates, file, path)?,
                })
            })
            .collect::<Vec<_>>();
        if failures.is_empty() || mode == Some(VERIFICATION_LENIENT) {
            return Ok(self.files);
        }
        let title = configurations.get(configuration).display(build.projects());
        Err(ResolveError::Unverified(render(title, &mut failures)))
    }
}

fn render(title: impl fmt::Display, failures: &mut [Failed<'_>]) -> String {
    let compromised = failures.iter().any(|failed| failed.problem.is_compromised());
    let missing = failures.iter().any(|failed| failed.problem == Problem::Missing);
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
        out.push_str(
            "This can indicate that a dependency has been compromised. Please carefully verify the checksums.",
        );
    } else if missing {
        write!(
            out,
            "If the artifacts are trustworthy, you will need to update the gradle/verification-metadata.xml file. For more on how to do this, please refer to {VERIFICATION_DOCS} in the Gradle documentation."
        )
        .ok();
    }
    out.truncate(out.trim_end().len());
    out
}
