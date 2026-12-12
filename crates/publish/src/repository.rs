use std::{
    borrow::Cow,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
    time::SystemTime,
};

use raddle_deps::{Checksum, maven_local};
use raddle_model::{Build, Coordinates, Publication, Publish, PublishingRepository, RepositoryRoot};
use roxmltree::Document;

use super::{
    component::{self, Artifact, FileName},
    config::{
        CHECKSUMS, GROUP_SEPARATOR, LOCAL_METADATA_FILE, MAVEN_LOCAL, METADATA_FILE, MODULE_EXTENSION, POM_EXTENSION,
        SNAPSHOT, VERSION_SEPARATOR,
    },
    error::{Failure, PublishError},
    metadata::{self, ModuleMetadata, Snapshot, SnapshotMetadata, Stamp},
    validate, write,
};

pub fn publish(build: &Build, publish: &Publish) -> Result<(), PublishError> {
    let publications = build.publications();
    let publication = publications.get(publish.publication);
    let repository = publish.repository.map(|id| publications.repository(id));
    deploy(build, publish, publication, repository).map_err(|cause| PublishError::Publish {
        publication: publication.name().to_owned(),
        repository: repository.map_or(MAVEN_LOCAL, PublishingRepository::name).to_owned(),
        cause,
    })
}

fn artifacts<'a>(build: &'a Build, publish: &Publish, publication: &'a Publication) -> Vec<Artifact<'a>> {
    let tasks = build.tasks();
    let generated = |task, extension| {
        let dir = build.projects().dir(tasks.project(task));
        tasks.spec(task).outputs().next().map(|pattern| Artifact {
            file: dir.join(pattern.as_ref()),
            extension,
        })
    };
    let mut component = component::component_artifacts(build, publication);
    let main = component::main_artifact(&component).map(|index| component.remove(index));
    main.into_iter()
        .chain(generated(publish.pom, POM_EXTENSION))
        .chain(component)
        .chain(publish.metadata.and_then(|task| generated(task, MODULE_EXTENSION)))
        .collect()
}

fn deploy(
    build: &Build,
    publish: &Publish,
    publication: &Publication,
    repository: Option<&PublishingRepository>,
) -> Result<(), Failure> {
    let coordinates = publication.coordinates(build);
    let artifacts = validate::publication(
        publication.name(),
        &coordinates,
        artifacts(build, publish, publication),
    )?;
    let root = match repository.map(PublishingRepository::root) {
        Some(RepositoryRoot::Directory(dir)) => Cow::Borrowed(dir.as_path()),
        Some(RepositoryRoot::MavenLocal) | None => Cow::Owned(maven_local(build).map_err(Failure::MavenLocal)?),
    };
    let module = coordinates
        .group
        .split(GROUP_SEPARATOR)
        .chain([coordinates.artifact])
        .fold(root.into_owned(), |path, segment| path.join(segment));
    let directory = module.join(coordinates.version);
    let local = repository.is_none();
    let layout = Layout {
        coordinates: &coordinates,
        local,
        updated: SystemTime::now(),
        metadata: if local { LOCAL_METADATA_FILE } else { METADATA_FILE },
    };
    let snapshot = is_snapshot(coordinates.version)
        .then(|| layout.snapshot(&directory))
        .transpose()?;
    let value = match snapshot {
        Some(Snapshot::Remote { build }) => Cow::Owned(coordinates.version.replace(
            SNAPSHOT,
            &format!("{}{VERSION_SEPARATOR}{build}", Stamp::snapshot(layout.updated)),
        )),
        Some(Snapshot::Local) | None => Cow::Borrowed(coordinates.version),
    };
    artifacts.iter().try_for_each(|artifact| {
        let name = FileName {
            artifact: coordinates.artifact,
            version: &value,
            extension: artifact.extension,
        };
        layout.put(&directory.join(name.to_string()), |out| {
            io::copy(&mut File::open(&artifact.file)?, out).map(drop)
        })
    })?;
    if let Some(snapshot) = snapshot {
        let metadata = SnapshotMetadata {
            group: &coordinates.group,
            artifact: coordinates.artifact,
            version: coordinates.version,
            value: &value,
            snapshot,
            extensions: artifacts.iter().map(|artifact| artifact.extension).collect(),
            updated: layout.updated,
        };
        layout.put(&directory.join(layout.metadata), |out| write!(out, "{metadata}"))?;
    }
    layout.module(&module.join(layout.metadata), snapshot.is_some())
}

struct Layout<'a> {
    coordinates: &'a Coordinates<'a>,
    local: bool,
    updated: SystemTime,
    metadata: &'static str,
}

impl Layout<'_> {
    fn put(&self, path: &Path, content: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>) -> Result<(), Failure> {
        write(path, content)?;
        if self.local {
            return Ok(());
        }
        let digests = Checksum::digests(path, CHECKSUMS.into_iter()).ok_or_else(|| Failure::Read {
            path: path.to_path_buf(),
            source: io::ErrorKind::NotFound.into(),
        })?;
        CHECKSUMS.into_iter().try_for_each(|kind| {
            digests(kind).map_or(Ok(()), |digest| {
                write(&path.with_added_extension(kind.name()), |out| write!(out, "{digest}"))
            })
        })
    }

    fn snapshot(&self, directory: &Path) -> Result<Snapshot, Failure> {
        if self.local {
            return Ok(Snapshot::Local);
        }
        let path = directory.join(self.metadata);
        let text = existing(&path)?;
        let build = parse(&path, text.as_deref())?
            .as_ref()
            .and_then(metadata::versioning)
            .and_then(metadata::build_number)
            .filter(|number| *number > 0)
            .map_or(1, |number| number + 1);
        Ok(Snapshot::Remote { build })
    }

    fn module(&self, path: &Path, snapshot: bool) -> Result<(), Failure> {
        let text = existing(path)?;
        let document = parse(path, text.as_deref())?;
        let versioning = document.as_ref().and_then(metadata::versioning);
        let version = self.coordinates.version;
        let mut versions = versioning.into_iter().flat_map(metadata::versions).collect::<Vec<_>>();
        if !versions.contains(&version) {
            versions.push(version);
        }
        let metadata = ModuleMetadata {
            group: &self.coordinates.group,
            artifact: self.coordinates.artifact,
            latest: version,
            release: if snapshot {
                versioning.and_then(|node| metadata::child(node, "release"))
            } else {
                Some(version)
            },
            versions,
            updated: self.updated,
        };
        self.put(path, |out| write!(out, "{metadata}"))
    }
}

fn is_snapshot(version: &str) -> bool {
    version
        .len()
        .checked_sub(SNAPSHOT.len())
        .and_then(|start| version.get(start..))
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(SNAPSHOT))
        || component::is_timestamped(version)
}

fn existing(path: &Path) -> Result<Option<String>, Failure> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Failure::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn parse<'t>(path: &Path, text: Option<&'t str>) -> Result<Option<Document<'t>>, Failure> {
    text.map(Document::parse).transpose().map_err(|source| Failure::Parse {
        path: path.to_path_buf(),
        source,
    })
}
