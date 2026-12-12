use super::super::{error::Location, repository::Root};
use super::{
    Artifact, Coordinates, Failure, IvyArtifact, JAR_EXTENSION, JAR_PACKAGINGS, MODULE_EXTENSION, MODULE_SEPARATOR,
    Metadata, NodeId, PLACEHOLDER_END, PLACEHOLDER_START, POM_EXTENSION, Resolution, Sink, Variant, VariantFile,
    repository, transform,
};

pub fn legacy_type(packaging: &str) -> &str {
    let placeholder = packaging.starts_with(PLACEHOLDER_START) && packaging.ends_with(PLACEHOLDER_END);
    if packaging == POM_EXTENSION || JAR_PACKAGINGS.contains(&packaging) || placeholder {
        JAR_EXTENSION
    } else {
        packaging
    }
}

pub fn file_type<'r>(file: &VariantFile<'r>) -> &'r str {
    file.ivy.map_or_else(|| transform::extension(file.name), |ivy| ivy.kind)
}

pub fn module_files<'r>(
    (resolution, signing): (&Resolution<'r>, bool),
    node: NodeId,
    (module, version, metadata): (Coordinates<'r>, &'r str, &'r Metadata<'r>),
    sink: &mut Sink<'_, 'r>,
) -> Result<(), Failure> {
    let mut artifacts = resolution.artifacts(node).map(Some).peekable();
    if artifacts.peek().is_some() {
        return artifacts
            .try_for_each(|artifact| module_file((resolution, signing), metadata, (module, version), artifact, sink));
    }
    if metadata.relocated {
        return Ok(());
    }
    match metadata.files {
        Some(declared) => declared.iter().try_for_each(|file| {
            variant_file(
                (resolution, signing),
                metadata.repository,
                (module, version),
                file,
                sink,
            )
        }),
        None => module_file((resolution, signing), metadata, (module, version), None, sink),
    }
}

pub fn variant_files<'r>(
    (resolution, signing): (&Resolution<'r>, bool),
    node: NodeId,
    (module, version, metadata, variant): (Coordinates<'r>, &'r str, &'r Metadata<'r>, &'r Variant<'r>),
    sink: &mut Sink<'_, 'r>,
) -> Result<(), Failure> {
    let repository = metadata.repository;
    let mut requested = resolution.artifacts(node).peekable();
    if variant.ivy.is_none() || requested.peek().is_none() {
        return variant
            .files
            .iter()
            .try_for_each(|file| variant_file((resolution, signing), repository, (module, version), file, sink));
    }
    requested.try_for_each(|artifact| {
        let ext = artifact.extension.unwrap_or(JAR_EXTENSION);
        let artifact_name = artifact.name.unwrap_or(module.name);
        let (separator, classifier) = artifact.classifier.map_or(("", ""), |classifier| ("-", classifier));
        let name =
            bumpalo::format!(in resolution.arena(), "{}-{}{}{}.{}", artifact_name, version, separator, classifier, ext)
                .into_bump_str();
        let ivy = IvyArtifact {
            name: artifact_name,
            kind: artifact.kind.unwrap_or(ext),
            ext,
            classifier: artifact.classifier,
        };
        let file = VariantFile {
            name,
            url: name,
            ivy: Some(ivy),
            optional: false,
            fallback: None,
        };
        variant_file((resolution, signing), repository, (module, version), &file, sink)
    })
}

pub fn variant_file<'r>(
    (resolution, signing): (&Resolution<'_>, bool),
    repository: usize,
    (module, version): (Coordinates<'r>, &'r str),
    file: &VariantFile<'r>,
    sink: &mut Sink<'_, 'r>,
) -> Result<(), Failure> {
    let key = (module.group, module.name, version);
    let locate = |file| variant_locations(key, file);
    let fallback = file.fallback.map(|fallback| VariantFile {
        name: fallback,
        url: fallback,
        fallback: None,
        ..*file
    });
    let found = match (resolution.find(repository, key, locate(file))?, fallback.as_ref()) {
        (Err(mut locations), Some(fallback)) => resolution
            .find(repository, key, locate(fallback))?
            .map(|found| (found, fallback))
            .map_err(|more| {
                locations.extend(more);
                locations
            }),
        (found, _) => found.map(|found| (found, file)),
    };
    match found {
        Ok(((path, _), chosen)) => {
            let signature = signing
                .then(|| resolution.signature(repository, key, locate(chosen)))
                .flatten();
            sink.push((path, chosen.name, signature), (module, version, repository));
            Ok(())
        }
        Err(_) if file.optional => Ok(()),
        Err(locations) => Err(Failure::Artifact {
            file: file.name.to_owned(),
            notation: format!("{module}{MODULE_SEPARATOR}{version}"),
            locations,
        }),
    }
}

fn module_file<'r>(
    (resolution, signing): (&Resolution<'r>, bool),
    metadata: &Metadata<'_>,
    (module, version): (Coordinates<'r>, &'r str),
    artifact: Option<Artifact<'_>>,
    sink: &mut Sink<'_, 'r>,
) -> Result<(), Failure> {
    let classifier = artifact.and_then(|artifact| artifact.classifier);
    let extension = artifact.and_then(|artifact| artifact.extension);
    let optional = artifact.is_none() && metadata.packaging == POM_EXTENSION;
    let key = (module.group, module.name, version);
    let file = metadata.snapshot.unwrap_or(version);
    let locate = |root: Root<'_>| {
        repository::artifacts(
            root,
            module.group,
            module.name,
            file,
            classifier,
            extension.unwrap_or(JAR_EXTENSION),
        )
    };
    let found = resolution.find(metadata.repository, key, locate)?;
    match found {
        Ok((path, _)) => {
            let (separator, classifier) = classifier.map_or(("", ""), |classifier| ("-", classifier));
            let extension = extension.unwrap_or(JAR_EXTENSION);
            let name = bumpalo::format!(in resolution.arena(), "{}-{}{}{}.{}", module.name, file, separator, classifier, extension);
            let signature = signing
                .then(|| resolution.signature(metadata.repository, key, locate))
                .flatten();
            sink.push(
                (path, name.into_bump_str(), signature),
                (module, version, metadata.repository),
            );
            Ok(())
        }
        Err(_) if optional => Ok(()),
        Err(candidates) => Err(Failure::Artifact {
            file: candidates
                .first()
                .map_or_default(|candidate| candidate.file_name().to_owned()),
            notation: format!("{module}{MODULE_SEPARATOR}{version}"),
            locations: candidates,
        }),
    }
}

pub fn descriptors(root: Root<'_>, (group, name, version): (&str, &str, &str), file: &str) -> Vec<Location> {
    if file.ends_with(POM_EXTENSION) {
        return repository::pom(root, group, name, version).into_iter().collect();
    }
    if file.ends_with(MODULE_EXTENSION) {
        return repository::module(root, group, name, version).into_iter().collect();
    }
    repository::ivy_descriptors(root, group, name, version).unwrap_or_default()
}

fn variant_locations<'v>(
    (group, name, version): (&'v str, &'v str, &'v str),
    file: &'v VariantFile<'_>,
) -> impl FnOnce(Root<'_>) -> Vec<Location> + 'v {
    move |root| repository::variant_file(root, group, name, version, file)
}

pub const fn variant_kind(metadata: &Metadata<'_>, variant: &Variant<'_>) -> &'static str {
    if metadata.maven.is_some() || variant.ivy.is_some() {
        "configuration"
    } else {
        "variant"
    }
}
