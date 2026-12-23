// SPDX-License-Identifier: GPL-3.0-or-later
//! What the relation maps of every module are written with
//! (docs/specs/interface/relation-map.md).

use std::sync::Arc;

use elzevir_app::cords::{Block, CordReader, ItemName};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{Carries, I18n, RelationBlock, Tie, url_encode};

/// A whole cord with the block `to`: the keys of what the block says of it and of what it
/// says of the block, and which of the two the cord carries.
pub(crate) fn tie(t: &I18n, to: String, (back, onward): (&str, &str), carries: Carries) -> Tie {
    Tie {
        to,
        back: t.get(back),
        onward: t.get(onward),
        carries,
        broken: None,
    }
}

/// The block of `item`, which `tie` joins to where it came from; never who has it
/// (item 13).
pub(crate) fn item_block(t: &I18n, item: &ItemName, tie: Tie) -> RelationBlock {
    RelationBlock {
        id: format!("exemplar-{}", item.id.0),
        kind: t.get("cords-kind-item"),
        name: item.shown(),
        href: item
            .barcode
            .as_deref()
            .map(|barcode| format!("/equipe/acervo?q={}", url_encode(barcode))),
        current: false,
        details: Vec::new(),
        ties: vec![tie],
    }
}

/// The family of `instance` with the focus on it; none when it cannot be read, so the
/// Instance shows without a link (item 14).
pub(crate) fn instance_page(
    cords: Option<&Arc<dyn CordReader>>,
    instance: InstanceId,
) -> Option<String> {
    let block = Block::Instance(instance);
    let family = cords?.cords(block, 0, 1).ok()??.family?;
    Some(crate::cords::address(&family, block))
}
