// SPDX-License-Identifier: GPL-3.0-or-later
//! The page editor without scripts (docs/specs/interface/page-builder.md, items 11, 17
//! and 18): the blocks a form sends, and the buttons that move them before saving.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use elzevir_app::page_document::{
    BlockMove, BlockType, DocumentProblem, DocumentRefusal, TypedBlock,
};
use elzevir_web_templates::{BlockForm, ContentChoice, I18n};
use serde::de::DeserializeOwned;

/// Most bytes of a content form (spec, item 11).
pub(crate) const FORM_BYTES: usize = 1 << 20;

/// Most fields of a content form (spec, item 11).
pub(crate) const FORM_FIELDS: usize = 4_000;

/// A content form as posted: its plain fields, the blocks typed, in their numbers' order,
/// and the type picked beside each "Add block".
pub(crate) struct Posted<T> {
    pub(crate) fields: T,
    pub(crate) blocks: Vec<TypedBlock>,
    pub(crate) adding: BTreeMap<usize, String>,
}

/// Reads a posted content form, whose blocks are fields named `block-{n}-type` and
/// `block-{n}-text`.
///
/// # Errors
/// 413 past the limits of size or fields, 400 for a form no page sends.
pub(crate) fn posted<T: DeserializeOwned>(body: &[u8]) -> Result<Posted<T>, StatusCode> {
    if body.len() > FORM_BYTES {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let pairs: Vec<(String, String)> =
        serde_urlencoded::from_bytes(body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if pairs.len() > FORM_FIELDS {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let fields = serde_urlencoded::from_bytes(body).map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut blocks: BTreeMap<usize, TypedBlock> = BTreeMap::new();
    let mut adding = BTreeMap::new();
    for (name, value) in pairs {
        if let Some(gap) = name.strip_prefix("add-type-") {
            adding.insert(number(gap)?, value);
        } else if let Some(rest) = name.strip_prefix("block-") {
            let (number_part, field) = rest.split_once('-').ok_or(StatusCode::BAD_REQUEST)?;
            let block = blocks.entry(number(number_part)?).or_default();
            match field {
                "type" => block.kind = value,
                "text" => block.text = value,
                _ => return Err(StatusCode::BAD_REQUEST),
            }
        }
    }
    Ok(Posted {
        fields,
        blocks: blocks.into_values().collect(),
        adding,
    })
}

/// A block or gap number of the form.
fn number(typed: &str) -> Result<usize, StatusCode> {
    typed.parse().map_err(|_| StatusCode::BAD_REQUEST)
}

/// What a button of the editor asks, other than saving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    /// "Convert to blocks" (spec, item 17).
    Convert,
    /// A block moved, copied, removed or added (spec, item 18).
    Move(BlockMove),
}

/// The edit the button `op` asks; `None` when the form was sent to be saved.
///
/// # Errors
/// 400 for a button no page has.
pub(crate) fn edit(op: &str, adding: &BTreeMap<usize, String>) -> Result<Option<Edit>, StatusCode> {
    if op.is_empty() {
        return Ok(None);
    }
    if op == "convert" {
        return Ok(Some(Edit::Convert));
    }
    let (verb, place) = op.rsplit_once('-').ok_or(StatusCode::BAD_REQUEST)?;
    let place = number(place)?;
    let moved = match verb {
        "up" => BlockMove::Up(place),
        "down" => BlockMove::Down(place),
        "duplicate" => BlockMove::Duplicate(place),
        "remove" => BlockMove::Remove(place),
        "add" => {
            let kind = adding
                .get(&place)
                .map_or(Some(BlockType::Text), |name| BlockType::from_name(name))
                .ok_or(StatusCode::BAD_REQUEST)?;
            BlockMove::Add(place, kind)
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    Ok(Some(Edit::Move(moved)))
}

/// The Fluent key of a block type's name.
pub(crate) const fn type_key(kind: BlockType) -> &'static str {
    match kind {
        BlockType::Text => "contents-block-type-text",
    }
}

/// The blocks typed, as the form draws them.
pub(crate) fn block_forms(t: &I18n, blocks: &[TypedBlock]) -> Vec<BlockForm> {
    blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            let kind = BlockType::from_name(&block.kind).unwrap_or(BlockType::Text);
            let number = index + 1;
            BlockForm {
                number,
                kind: kind.as_str(),
                heading: t.get_texts(
                    "contents-block-number",
                    &[
                        ("number", &number.to_string()),
                        ("type", &t.get(type_key(kind))),
                    ],
                ),
                text: block.text.clone(),
            }
        })
        .collect()
}

/// The types "Add block" offers.
pub(crate) fn block_types(t: &I18n) -> Vec<ContentChoice> {
    BlockType::ALL
        .into_iter()
        .map(|kind| ContentChoice {
            value: kind.as_str().to_owned(),
            label: t.get(type_key(kind)),
            selected: kind == BlockType::Text,
        })
        .collect()
}

/// Why a document is refused, naming the block and its type (spec, item 11); `None`
/// for an unknown type, which no page sends.
pub(crate) fn refusal_text(
    t: &I18n,
    refusal: DocumentRefusal,
    field_text: impl Fn(elzevir_app::contents::ContentFieldError) -> String,
) -> Option<String> {
    let problem = match refusal.problem {
        DocumentProblem::NoBlocks => t.get("contents-error-no-blocks"),
        DocumentProblem::TooManyBlocks => t.get("contents-error-many-blocks"),
        DocumentProblem::TooLong => t.get("contents-error-blocks-long"),
        DocumentProblem::UnknownType => return None,
        DocumentProblem::Field(error) => field_text(error),
    };
    Some(match refusal.block {
        Some((number, kind)) => t.get_texts(
            "contents-error-in-block",
            &[
                ("number", &number.to_string()),
                ("type", &t.get(type_key(kind))),
                ("problem", &problem),
            ],
        ),
        None => problem,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Title {
        #[serde(default)]
        title: String,
    }

    #[test]
    fn the_blocks_are_read_in_their_numbers_order() {
        let body = b"title=P%C3%A1gina&block-2-type=text&block-2-text=Dois&block-1-type=text&block-1-text=Um&block-10-type=text&block-10-text=Dez&add-type-3=text";
        let posted: Posted<Title> = posted(body).unwrap();
        assert_eq!(posted.fields.title, "Página");
        let texts: Vec<&str> = posted
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect();
        assert_eq!(texts, ["Um", "Dois", "Dez"]);
        assert_eq!(posted.adding.get(&3).map(String::as_str), Some("text"));
    }

    #[test]
    fn a_form_past_its_limits_or_with_unknown_block_fields_is_refused() {
        let many = "a=1&".repeat(FORM_FIELDS + 1);
        assert_eq!(
            posted::<Title>(many.as_bytes()).err(),
            Some(StatusCode::PAYLOAD_TOO_LARGE)
        );
        let big = format!("title={}", "a".repeat(FORM_BYTES));
        assert_eq!(
            posted::<Title>(big.as_bytes()).err(),
            Some(StatusCode::PAYLOAD_TOO_LARGE)
        );
        for body in [
            "block-1-style=x",
            "block-x-text=a",
            "block-1=a",
            "add-type-a=text",
        ] {
            assert_eq!(
                posted::<Title>(body.as_bytes()).err(),
                Some(StatusCode::BAD_REQUEST),
                "{body}"
            );
        }
    }

    #[test]
    fn every_key_the_block_editor_uses_is_translated() {
        for lang in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for kind in BlockType::ALL {
                assert!(lang.has(type_key(kind)));
            }
            for key in [
                "contents-blocks-legend",
                "contents-blocks-hint",
                "contents-block-number",
                "contents-block-up",
                "contents-block-down",
                "contents-block-duplicate",
                "contents-block-remove",
                "contents-block-add",
                "contents-block-add-type",
                "contents-convert",
                "contents-convert-hint",
                "contents-error-in-block",
                "contents-error-no-blocks",
                "contents-error-many-blocks",
                "contents-error-blocks-long",
                "contents-error-blocks-here",
            ] {
                assert!(lang.has(key), "{key}");
            }
        }
    }

    #[test]
    fn each_button_names_its_edit() {
        let adding = BTreeMap::from([(2, "text".to_owned()), (3, "slider".to_owned())]);
        assert_eq!(edit("", &adding), Ok(None));
        assert_eq!(edit("convert", &adding), Ok(Some(Edit::Convert)));
        assert_eq!(
            edit("up-2", &adding),
            Ok(Some(Edit::Move(BlockMove::Up(2))))
        );
        assert_eq!(
            edit("add-2", &adding),
            Ok(Some(Edit::Move(BlockMove::Add(2, BlockType::Text))))
        );
        for op in ["add-3", "jump-1", "up", "up-x"] {
            assert_eq!(edit(op, &adding), Err(StatusCode::BAD_REQUEST), "{op}");
        }
    }
}
