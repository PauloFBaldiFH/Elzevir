// SPDX-License-Identifier: GPL-3.0-or-later
//! Closed JSON projection of the supported BIBFRAME paths.

use std::{fmt, marker::PhantomData};

use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor, value::MapAccessDeserializer},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
pub(super) struct Document {
    #[serde(default, deserialize_with = "object")]
    pub work: Work,
    #[serde(default, deserialize_with = "object")]
    pub instance: Instance,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Work {
    #[serde(default, deserialize_with = "text")]
    pub title: Option<String>,
    #[serde(default)]
    pub contribution: Vec<Agent>,
    #[serde(default)]
    pub language: Vec<String>,
}

// Missing means absent. An explicit null is an invalid text.
fn text<'de, D: Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    String::deserialize(input).map(Some)
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Instance {
    #[serde(default)]
    pub identified_by: Vec<Identifier>,
    #[serde(default, deserialize_with = "text")]
    pub edition_statement: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub provision_activity: Publication,
    #[serde(default, deserialize_with = "text")]
    pub extent: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub series_statement: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Publication {
    #[serde(default, deserialize_with = "text")]
    pub place: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub agent: Option<String>,
    #[serde(default, deserialize_with = "text")]
    pub date: Option<String>,
}

#[derive(Deserialize)]
pub(super) enum Agent {
    Person(String),
    Organization(String),
}

#[derive(Deserialize)]
pub(super) enum Identifier {
    Isbn(String),
}

// Serde's default struct decoder also accepts positional arrays. All entity and
// property names must be explicit at this boundary, including the outer document.
pub(super) fn object<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    input: D,
) -> Result<T, D::Error> {
    struct Object<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a named bibliographic object")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }
    input.deserialize_map(Object(PhantomData))
}
