use raddle_model::{Coordinates, is_identifier};

use super::{
    component::Artifact,
    config::{ARTIFACT_ID, EXTENSION_FIELD, FORBIDDEN_IN_FILE_NAME, GROUP_ID, VERSION_FIELD},
    error::{Failure, Reason},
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
    identifier(ARTIFACT_ID, coordinates.artifact)
        .and_then(|()| identifier(GROUP_ID, &coordinates.group))
        .and_then(|()| not_empty(VERSION_FIELD, coordinates.version))
        .and_then(|()| file_name(VERSION_FIELD, coordinates.version))
        .and_then(|()| {
            artifacts
                .iter()
                .try_for_each(|artifact| file_name(EXTENSION_FIELD, artifact.extension))
        })
        .map_err(invalid)?;
    match artifacts.iter().position(|artifact| !artifact.file.is_file()) {
        None => Ok(artifacts),
        Some(index) => {
            let file = artifacts.swap_remove(index).file;
            Err(invalid(if file.is_dir() {
                Reason::Directory(file)
            } else {
                Reason::Missing(file)
            }))
        }
    }
}

fn not_empty(field: &'static str, value: &str) -> Result<(), Reason> {
    if value.is_empty() { Err(Reason::Empty(field)) } else { Ok(()) }
}

fn identifier(field: &'static str, value: &str) -> Result<(), Reason> {
    not_empty(field, value)?;
    if is_identifier(value) {
        Ok(())
    } else {
        Err(Reason::Identifier {
            field,
            value: value.to_owned(),
        })
    }
}

fn file_name(field: &'static str, value: &str) -> Result<(), Reason> {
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
