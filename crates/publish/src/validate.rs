use raddle_model::{Coordinates, Publications};

use super::{
    component::Artifact,
    config::{FORBIDDEN_IN_FILE_NAME, NULL},
    error::{Failure, Field, Reason},
};

pub fn publication<'a>(
    name: &str,
    coordinates: &Coordinates<'_>,
    mut artifacts: Vec<Artifact<'a>>,
) -> Result<Vec<Artifact<'a>>, Failure> {
    let invalid = |reason| Failure::Invalid {
        publication: name.to_owned(),
        reason,
    };
    identifier(Field::ArtifactId, coordinates.artifact)
        .and_then(|()| identifier(Field::GroupId, coordinates.group))
        .and_then(|()| not_empty(Field::Version, coordinates.version))
        .and_then(|()| file_name(Field::Version, coordinates.version))
        .map_err(invalid)?;
    let problem = artifacts.iter().enumerate().find_map(|(index, artifact)| {
        file_name(Field::Extension, artifact.extension)
            .and_then(|()| {
                artifact.classifier.map_or(Ok(()), |classifier| {
                    optional_not_empty(Field::Classifier, classifier)
                        .and_then(|()| file_name(Field::Classifier, classifier))
                })
            })
            .err()
            .map(Some)
            .or_else(|| (!artifact.file.is_file()).then_some(None))
            .map(|reason| (index, reason))
    });
    match problem {
        Some((_, Some(reason))) => Err(invalid(reason)),
        Some((index, None)) => {
            let file = artifacts.swap_remove(index).file;
            Err(invalid(if file.is_dir() {
                Reason::Directory(file)
            } else {
                Reason::Missing(file)
            }))
        }
        None => duplicate(&artifacts).map_or(Ok(artifacts), |reason| Err(invalid(reason))),
    }
}

fn duplicate(artifacts: &[Artifact<'_>]) -> Option<Reason> {
    artifacts.iter().enumerate().find_map(|(index, artifact)| {
        artifacts[..index]
            .iter()
            .any(|known| (known.extension, known.classifier) == (artifact.extension, artifact.classifier))
            .then(|| {
                Reason::Duplicate(format!(
                    "('{}', '{}')",
                    artifact.extension,
                    artifact.classifier.unwrap_or(NULL)
                ))
            })
    })
}

const fn not_empty(field: Field, value: &str) -> Result<(), Reason> {
    if value.is_empty() {
        Err(Reason::Empty(field))
    } else {
        Ok(())
    }
}

const fn optional_not_empty(field: Field, value: &str) -> Result<(), Reason> {
    if value.is_empty() {
        Err(Reason::Blank(field))
    } else {
        Ok(())
    }
}

fn identifier(field: Field, value: &str) -> Result<(), Reason> {
    not_empty(field, value)?;
    if Publications::is_identifier(value) {
        Ok(())
    } else {
        Err(Reason::Identifier {
            field,
            value: value.to_owned(),
        })
    }
}

fn file_name(field: Field, value: &str) -> Result<(), Reason> {
    value.chars().try_for_each(|character| {
        if character.is_control() {
            Err(Reason::Control {
                field,
                code: u32::from(character),
            })
        } else if FORBIDDEN_IN_FILE_NAME.contains(&character) {
            Err(Reason::Character { field, character })
        } else {
            Ok(())
        }
    })
}
