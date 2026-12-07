use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

use super::{
    Build, ConfigurationId, Coordinates, File, MODULE_SEPARATOR, Metadata, Projects, ResolveError, VERIFICATION_DOCS,
    VERIFICATION_LENIENT, VERIFICATION_OFF, VERIFICATION_PROPERTY,
    verification::{Problem, Verification},
    written,
};

struct Origin<'r> {
    index: usize,
    name: String,
    module: Coordinates<'r>,
    version: &'r str,
    repository: usize,
}

#[derive(Default)]
pub struct Sink<'b, 'r> {
    files: Vec<File<'b>>,
    origins: Vec<Origin<'r>>,
    metadata: Vec<&'r Metadata<'r>>,
}

impl<'b, 'r> Sink<'b, 'r> {
    pub fn extend(&mut self, files: Vec<File<'b>>) {
        self.files.extend(files);
    }

    pub fn read(&mut self, metadata: &'r Metadata<'r>) {
        if !self.metadata.iter().any(|known| std::ptr::eq(*known, metadata)) {
            self.metadata.push(metadata);
        }
    }

    pub fn push(
        &mut self,
        (path, name): (PathBuf, String),
        (module, version, repository): (Coordinates<'r>, &'r str, usize),
    ) {
        self.origins.push(Origin {
            index: self.files.len(),
            name,
            module,
            version,
            repository,
        });
        self.files.push(File::Path(path));
    }

    fn entries(&self) -> impl Iterator<Item = ((&str, &str, &str), &str, &Path)> {
        let artifacts = self
            .origins
            .iter()
            .filter_map(|origin| match &self.files[origin.index] {
                File::Path(path) => Some((
                    (origin.module.group, origin.module.name, origin.version),
                    origin.name.as_str(),
                    path.as_path(),
                )),
                File::Pattern(..) => None,
            });
        let descriptors = self.metadata.iter().flat_map(|metadata| {
            metadata
                .descriptors
                .iter()
                .map(|&(coordinates, file, path)| (coordinates, file, Path::new(path)))
        });
        artifacts.chain(descriptors)
    }

    pub fn verified(self, build: &Build, configuration: ConfigurationId) -> Result<Vec<File<'b>>, ResolveError> {
        let sink = self;
        let configurations = build.configurations();
        let title = configurations.get(configuration).display(build.projects()).to_string();
        let kinds = build.properties().writes().verification;
        if !kinds.is_empty() {
            let root = build.projects().dir(Projects::ROOT);
            written::write(root, kinds, sink.entries()).map_err(ResolveError::Verification)?;
            return Ok(sink.files);
        }
        let mode = build.properties().build_option(VERIFICATION_PROPERTY);
        if mode == Some(VERIFICATION_OFF) {
            return Ok(sink.files);
        }
        let Some(verification) =
            Verification::load(build.projects().dir(Projects::ROOT)).map_err(ResolveError::Verification)?
        else {
            return Ok(sink.files);
        };
        let names = configurations.repository_names(configurations.get(configuration).project());
        let repository = |index: usize| names.get(index).map_or_default(String::as_str);
        let descriptors = sink
            .metadata
            .iter()
            .filter(|_| verification.verifies_metadata())
            .flat_map(|metadata| {
                metadata
                    .descriptors
                    .iter()
                    .map(move |descriptor| (descriptor, metadata.repository))
            })
            .filter_map(|(&((group, name, version), file, path), index)| {
                let problem = verification.verify((group, name, version), file, Path::new(path))?;
                Some(Failed {
                    artifact: format!("{file} ({group}{MODULE_SEPARATOR}{name}{MODULE_SEPARATOR}{version})"),
                    repository: repository(index),
                    problem,
                })
            });
        let failures = sink
            .origins
            .iter()
            .filter_map(|origin| {
                let File::Path(path) = &sink.files[origin.index] else {
                    return None;
                };
                let (module, version) = (origin.module, origin.version);
                let problem = verification.verify((module.group, module.name, version), &origin.name, path)?;
                Some(Failed {
                    artifact: format!("{} ({module}{MODULE_SEPARATOR}{version})", origin.name),
                    repository: repository(origin.repository),
                    problem,
                })
            })
            .chain(descriptors)
            .collect::<Vec<_>>();
        if failures.is_empty() || mode == Some(VERIFICATION_LENIENT) {
            return Ok(sink.files);
        }
        Err(ResolveError::Verification(render(&title, &failures)))
    }
}

pub struct Failed<'v> {
    pub artifact: String,
    pub repository: &'v str,
    pub problem: Problem<'v>,
}

pub fn render(title: &str, failures: &[Failed<'_>]) -> String {
    let any = |artifact: &str, problem: &Problem<'_>| {
        failures
            .iter()
            .any(|failed| failed.artifact == artifact && failed.problem == *problem)
    };
    let mut ordered = failures.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|failed| {
        let artifact = failed.artifact.as_str();
        (
            any(artifact, &Problem::Deleted),
            any(artifact, &Problem::Missing),
            artifact,
        )
    });
    let mut artifacts = Vec::<String>::new();
    ordered.iter().for_each(|failed| {
        let line = format!("{} from repository {}", failed.artifact, failed.repository);
        if !artifacts.contains(&line) {
            artifacts.push(line);
        }
    });
    let mut out = String::new();
    writeln!(out, "Dependency verification failed for {title}").ok();
    match artifacts.as_slice() {
        [only] => writeln!(out, "One artifact failed verification: {only}").ok(),
        many => {
            writeln!(out, "{} artifacts failed verification:", many.len()).ok();
            many.iter()
                .try_for_each(|artifact| writeln!(out, "  - {artifact}"))
                .ok()
        }
    };
    let compromised = failures.iter().any(|failed| failed.problem.is_compromised());
    if compromised {
        out.push_str(
            "This can indicate that a dependency has been compromised. Please carefully verify the checksums.",
        );
    } else if failures.iter().any(|failed| failed.problem == Problem::Missing) {
        write!(
            out,
            "If the artifacts are trustworthy, you will need to update the gradle/verification-metadata.xml file. For more on how to do this, please refer to {VERIFICATION_DOCS} in the Gradle documentation."
        )
        .ok();
    }
    out.truncate(out.trim_end().len());
    out
}
