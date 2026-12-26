// SPDX-License-Identifier: GPL-3.0-or-later
//! What the OPAC's pages tell the programs that read them
//! (docs/specs/opac/found-by-search-engines.md, items 1 to 9).

use elzevir_app::catalog::InstanceView;
use elzevir_app::found_by::{Cited, coins, description, schema_org};
use elzevir_app::material::ContentKind;
use elzevir_app::search::SearchHit;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{CoverLink, RecordTold, url_encode};
use serde_json::{Map, Value, json};

/// What a record tells, kept with its rendered body: all but the addresses, which depend
/// on how each reader reached the library.
pub(crate) struct Told {
    schema: Map<String, Value>,
    description: String,
    coins: String,
    content: Option<ContentKind>,
    title: String,
    author: Option<String>,
}

impl Told {
    /// What `instance` tells.
    pub(crate) fn of(instance: &InstanceView) -> Self {
        Self {
            schema: schema_org(instance),
            description: description(instance),
            coins: attribute(&Cited::of(instance)),
            content: instance.material.content,
            title: instance.title.clone(),
            author: (instance.contributors.first()).map(|(_, name)| name.clone()),
        }
    }

    /// What it says of itself to a link resolver.
    pub(crate) fn keys(&self) -> &str {
        &self.coins
    }

    /// Its title and its first contributor, by which another catalog finds it.
    pub(crate) fn sought(&self) -> (&str, Option<&str>) {
        (&self.title, self.author.as_deref())
    }

    /// Its kind of content.
    pub(crate) const fn content(&self) -> Option<ContentKind> {
        self.content
    }

    /// The same with the addresses of record `id` and of its `cover`, for a reader who
    /// reached the library at `origin`.
    pub(crate) fn at(
        &self,
        origin: Option<&str>,
        id: InstanceId,
        cover: Option<&CoverLink>,
    ) -> RecordTold {
        let address = origin.map(|origin| format!("{origin}/record/{}", id.0));
        let image = cover.and_then(|cover| {
            if cover.image.starts_with('/') {
                origin.map(|origin| format!("{origin}{}", cover.image))
            } else {
                Some(cover.image.clone())
            }
        });
        let mut schema = self.schema.clone();
        if let Some(address) = &address {
            schema.insert("@id".to_owned(), json!(address));
            schema.insert("url".to_owned(), json!(address));
        }
        if let Some(image) = &image {
            schema.insert("image".to_owned(), json!(image));
        }
        RecordTold {
            description: self.description.clone(),
            address,
            image,
            // What the cataloguer typed cannot end the script, nor open a comment in it.
            json_ld: Value::Object(schema).to_string().replace('<', "\\u003c"),
            coins: self.coins.clone(),
        }
    }
}

/// The attribute a reference manager reads of `cited`.
fn attribute(cited: &Cited<'_>) -> String {
    coins(cited)
        .iter()
        .map(|(key, value)| format!("{key}={}", url_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The attribute of a row of the results or of a list.
pub(crate) fn row_coins(hit: &SearchHit) -> String {
    attribute(&Cited {
        serial: hit.material.content == Some(ContentKind::Serial),
        title: &hit.title,
        author: hit.main_contributor.as_deref(),
        date: hit.date.as_deref(),
        ..Cited::default()
    })
}
