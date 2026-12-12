use std::{borrow::Cow, fs, io};

use raddle_deps::{Checksum, configuration_attributes, declared_attribute};
use raddle_model::{Build, CapabilityRequest, Coordinates, Declared, PublicationId, VersionConstraint};

use super::{
    component::{self, Artifact, Excludes, FileName, Variant},
    config::{CHECKSUMS, DEFAULT_TYPE, FORMAT_VERSION, INTEGRATION_STATUS, RADDLE_VERSION, RELEASE_STATUS},
    error::Failure,
    json::{
        ArtifactSelector, Attributes, Capability, Constraint, CreatedBy, Creator, Dependency, File, Identity,
        LocalVariant, Module, Rejects, Status, ThirdParty, Version,
    },
};

impl<'a> Module<'a> {
    pub fn new(build: &'a Build, id: PublicationId) -> Result<Self, Failure> {
        let publication = build.publications().get(id);
        let coordinates = publication.coordinates();
        let variants = component::variants(build, publication)
            .map(|variant| local(build, &coordinates, variant))
            .collect::<Result<Vec<_>, _>>()?;
        let Coordinates {
            group,
            artifact,
            version,
        } = coordinates;
        let integration = component::is_integration(version);
        Ok(Self {
            format_version: FORMAT_VERSION,
            component: Identity {
                group,
                module: artifact,
                version,
                attributes: Status {
                    status: if integration {
                        INTEGRATION_STATUS
                    } else {
                        RELEASE_STATUS
                    },
                },
            },
            created_by: CreatedBy {
                gradle: Creator {
                    version: RADDLE_VERSION,
                },
            },
            variants,
        })
    }

    pub fn write(&self, out: &mut impl io::Write) -> io::Result<()> {
        serde_json::to_writer_pretty(&mut *out, self)?;
        out.write_all(b"\n")
    }
}

fn local<'a>(
    build: &'a Build,
    coordinates: &Coordinates<'a>,
    variant: Variant<'a>,
) -> Result<LocalVariant<'a>, Failure> {
    let configurations = build.configurations();
    let declared = move || configurations.dependencies(variant.configuration);
    Ok(LocalVariant {
        name: variant.name,
        attributes: configuration_attributes(build, variant.configuration).collect(),
        dependencies: declared()
            .filter_map(|dependency| self::dependency(build, dependency).transpose())
            .collect::<Result<_, _>>()?,
        dependency_constraints: declared()
            .filter_map(|dependency| constraint(build, dependency).transpose())
            .collect::<Result<_, _>>()?,
        files: component::artifacts(build, variant.configuration)
            .map(|artifact| file(coordinates, artifact))
            .collect::<Result<_, _>>()?,
    })
}

fn dependency<'a>(build: &'a Build, declared: Declared<'a>) -> Result<Option<Dependency<'a>>, Failure> {
    Ok(Some(match declared {
        Declared::Module {
            module,
            version,
            artifact,
            transitive,
            endorse,
            excludes,
            attributes,
            capabilities,
            reason,
            ..
        } => Dependency {
            group: module.group(),
            module: module.name(),
            version: self::version(version),
            excludes: Excludes::of(transitive, excludes),
            attributes: attributes.iter().map(declared_attribute).collect(),
            requested_capabilities: capabilities
                .iter()
                .map(|capability| match capability {
                    CapabilityRequest::Specific(target) => Capability {
                        group: target.group(),
                        name: Cow::Borrowed(target.name()),
                    },
                    CapabilityRequest::Feature(feature) => Capability {
                        group: module.group(),
                        name: Cow::Owned(format!("{}-{feature}", module.name())),
                    },
                })
                .collect(),
            endorse_strict_versions: endorse,
            reason: reason.filter(|reason| !reason.is_empty()),
            third_party_compatibility: artifact.map(|(classifier, extension)| ThirdParty {
                artifact_selector: ArtifactSelector {
                    name: module.name(),
                    kind: extension.unwrap_or(DEFAULT_TYPE),
                    extension: extension.unwrap_or(DEFAULT_TYPE),
                    classifier,
                },
            }),
        },
        Declared::Project(project, _, reason) => {
            let Coordinates {
                group,
                artifact,
                version,
            } = component::project_coordinates(build, project)?;
            Dependency {
                group,
                module: artifact,
                version: Some(Version::required(version)),
                excludes: Excludes::Listed(&[]),
                attributes: Attributes::default(),
                requested_capabilities: Vec::new(),
                endorse_strict_versions: false,
                reason: reason.filter(|reason| !reason.is_empty()),
                third_party_compatibility: None,
            }
        }
        Declared::Files(_) | Declared::Constraint { .. } | Declared::ProjectConstraint(..) => return Ok(None),
    }))
}

fn constraint<'a>(build: &'a Build, declared: Declared<'a>) -> Result<Option<Constraint<'a>>, Failure> {
    Ok(match declared {
        Declared::Constraint {
            module,
            version,
            reason,
        } => Some(Constraint {
            group: module.group(),
            module: module.name(),
            version: self::version(version),
            reason: reason.filter(|reason| !reason.is_empty()),
        }),
        Declared::ProjectConstraint(project, reason) => {
            let Coordinates {
                group,
                artifact,
                version,
            } = component::project_coordinates(build, project)?;
            Some(Constraint {
                group,
                module: artifact,
                version: Some(Version::required(version)),
                reason: reason.filter(|reason| !reason.is_empty()),
            })
        }
        Declared::Module { .. } | Declared::Project(..) | Declared::Files(_) => None,
    })
}

fn version(constraint: &VersionConstraint) -> Option<Version<'_>> {
    let (required, preferred, strict, mut rejected) = constraint.parts();
    let rejects = rejected.next().is_some().then_some(Rejects(constraint));
    if [required, preferred, strict].iter().all(|part| part.is_empty()) && rejects.is_none() {
        return None;
    }
    let requires = Some(if strict.is_empty() { required } else { strict }).filter(|version| !version.is_empty());
    Some(Version {
        strictly: requires.filter(|_| !strict.is_empty()),
        requires,
        prefers: Some(preferred).filter(|preferred| !preferred.is_empty()),
        rejects,
    })
}

fn file<'a>(
    coordinates: &Coordinates<'a>,
    Artifact {
        file,
        extension,
        classifier,
    }: Artifact<'a>,
) -> Result<File<'a>, Failure> {
    let measured = fs::metadata(&file).and_then(|metadata| {
        let digests = Checksum::digests(&file, CHECKSUMS.into_iter())?;
        let digest = |kind| digests(kind).ok_or(io::ErrorKind::Unsupported);
        Ok((
            metadata.len(),
            [
                digest(Checksum::Sha512)?,
                digest(Checksum::Sha256)?,
                digest(Checksum::Sha1)?,
                digest(Checksum::Md5)?,
            ],
        ))
    });
    let (size, [sha512, sha256, sha1, md5]) = measured.map_err(|source| Failure::Read { path: file, source })?;
    let name = FileName {
        artifact: coordinates.artifact,
        version: coordinates.version,
        classifier,
        extension,
    };
    Ok(File {
        name,
        url: name,
        size,
        sha512,
        sha256,
        sha1,
        md5,
    })
}
