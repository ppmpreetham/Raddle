use std::{fmt, marker::PhantomData};

use miette::SourceSpan;
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor, value::MapAccessDeserializer},
};

use super::{FilePattern, FileSource, Reference, ReferenceError, Resolve};

#[derive(Debug)]
pub struct Unresolved {
    pub reason: ReferenceError,
    pub span: SourceSpan,
}

#[derive(Debug)]
pub enum FileNotation<T> {
    Pattern(T),
    Wired(Wiring),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wiring {
    Outputs(Reference),
    Configuration(Reference),
}

struct NotationVisitor<T>(PhantomData<T>);

impl<'de, T: TryFrom<String, Error: fmt::Display>> Visitor<'de> for NotationVisitor<T> {
    type Value = FileNotation<T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a file pattern, or a table with `outputs` or `configuration`")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
        self.visit_string(text.to_owned())
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<Self::Value, E> {
        T::try_from(text).map(FileNotation::Pattern).map_err(E::custom)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        Wiring::deserialize(MapAccessDeserializer::new(map)).map(FileNotation::Wired)
    }
}

impl<'de, T: TryFrom<String, Error: fmt::Display>> Deserialize<'de> for FileNotation<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NotationVisitor(PhantomData))
    }
}

impl<T> FileNotation<T> {
    pub(super) fn source(
        self,
        pattern: impl FnOnce(T) -> FilePattern,
        resolver: &impl Resolve,
    ) -> Result<FileSource, Unresolved> {
        match self {
            Self::Pattern(text) => Ok(FileSource::Pattern(pattern(text))),
            Self::Wired(Wiring::Outputs(task)) => resolver.task(&task).map(FileSource::Outputs),
            Self::Wired(Wiring::Configuration(configuration)) => {
                resolver.configuration(&configuration).map(FileSource::Configuration)
            }
        }
    }
}
