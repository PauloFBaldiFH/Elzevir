// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a merge from the page and the notice that undo a change, in words
//! (docs/specs/catalog/record-merge.md, section 9).

use axum::http::StatusCode;
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::record_merge::{KeptMerge, Standing, UndoMerge, UnmergeRefusal, Unmerged};
use elzevir_app::staff::StaffId;
use elzevir_app::undo::{InstancePart, WorkPart};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::I18n;

use crate::bin_pages::unfit_text;
use crate::block_deletion::{counts, number_text};
use crate::undoing::Outcome;

/// Most things in the way one answer names; the rest are counted.
const NAMED: usize = 20;

/// What undoing `merge` gives back: the record that went, what is in it, and the rest that
/// moved, a line each.
pub(crate) fn goes_back(t: &I18n, merge: &KeptMerge) -> Vec<String> {
    let (absorbed, title) = &merge.absorbed;
    let (kept, _) = &merge.kept;
    let mut lines = vec![t.get_texts(
        "undo-merge-back",
        &[
            ("absorbed", &titled(t, *absorbed, title)),
            ("kept", &number_text(t, *kept)),
        ],
    )];
    lines.extend(crate::record_merging::moves(t, &merge.moves));
    lines
}

/// "Instance 12 · Vilas"; an Item by its barcode or accession number.
fn titled(t: &I18n, block: EntityRef, name: &str) -> String {
    match (block.entity, name) {
        (_, "") => number_text(t, block),
        (EntityKind::Item, code) => t.get_with("bin-item", "item", code),
        (_, title) => format!("{} · {title}", number_text(t, block)),
    }
}

/// `catalog.undo_merge`, and what came of it.
pub(crate) fn undo(
    t: &I18n,
    editor: &dyn CatalogEditor,
    actor: StaffId,
    merge: &KeptMerge,
) -> Result<Outcome, StatusCode> {
    let batch = merge.batch;
    match editor.apply(actor, Edit::UndoMerge(UndoMerge { batch })) {
        Ok(CatalogOutput::Unmerged(unmerged)) => Ok(undone(t, merge, &unmerged)),
        Ok(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
        Err(EditFailed::Refused(CatalogRefusal::Unmerge(refusal))) => {
            Ok(refused(t, merge, &refusal))
        }
        Err(EditFailed::Refused(_)) => Err(StatusCode::CONFLICT),
        Err(EditFailed::Busy | EditFailed::Unavailable(_)) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

fn undone(t: &I18n, merge: &KeptMerge, unmerged: &Unmerged) -> Outcome {
    let mut lines = Vec::new();
    let back = counts(t, |kind| {
        unmerged
            .moved
            .iter()
            .filter(|moved| moved.entity == kind)
            .count()
    });
    if !back.is_empty() {
        lines.push(t.get_with("undo-merge-with", "what", &back.join(", ")));
    }
    for restored in &unmerged.restored {
        let block = number_text(t, *restored);
        lines.push(t.get_with("undo-merge-restored", "block", &block));
    }
    lines.extend(unmerged.unfit.iter().map(|unfit| unfit_text(t, unfit)));
    let (absorbed, title) = &merge.absorbed;
    Outcome {
        done: true,
        said: t.get_with("undo-merge-done", "block", &titled(t, *absorbed, title)),
        lines,
        ..Outcome::default()
    }
}

fn refused(t: &I18n, merge: &KeptMerge, refusal: &UnmergeRefusal) -> Outcome {
    let (said, lines) = match refusal {
        UnmergeRefusal::Unknown(_) | UnmergeRefusal::Undone(_) | UnmergeRefusal::Purged(_) => {
            ("undo-nothing", Vec::new())
        }
        UnmergeRefusal::Kept(standing) => {
            let mut lines: Vec<String> = standing
                .iter()
                .take(NAMED)
                .map(|standing| in_the_way(t, merge, standing))
                .collect();
            if let Some(rest) = standing.len().checked_sub(NAMED).filter(|rest| *rest > 0) {
                let rest = crate::block_deletion::count(rest);
                lines.push(t.get_numbers("undo-more", &[("count", rest)]));
            }
            ("undo-merge-refused", lines)
        }
    };
    Outcome {
        said: t.get(said),
        lines,
        ..Outcome::default()
    }
}

/// What stands in the way, and what to do about it (item 17).
fn in_the_way(t: &I18n, merge: &KeptMerge, standing: &Standing) -> String {
    let (kept, title) = &merge.kept;
    let kept = titled(t, *kept, title);
    let named = |block: &EntityRef| {
        let name = merge
            .moved
            .iter()
            .find(|(moved, _)| moved == block)
            .map_or("", |(_, name)| name.as_str());
        titled(t, *block, name)
    };
    let changed = |parts: Vec<&'static str>| {
        let parts: Vec<String> = parts.into_iter().map(|part| t.get(part)).collect();
        t.get_texts(
            "undo-merge-changed",
            &[("block", &kept), ("parts", &parts.join(", "))],
        )
    };
    let number = |key, id: &i64| t.get_with(key, "id", &id.to_string());
    match standing {
        Standing::Changed(parts) => changed(parts.iter().copied().map(instance_part).collect()),
        Standing::WorkChanged(parts) => changed(parts.iter().copied().map(work_part).collect()),
        Standing::HubEdited => t.get_with("undo-merge-hub-edited", "block", &kept),
        Standing::HubChanged => t.get_with("undo-merge-hub-changed", "block", &kept),
        Standing::KeptGone(_) => t.get_with("undo-merge-kept-gone", "block", &kept),
        Standing::KeptAbsorbed(_) => t.get_with("undo-merge-kept-absorbed", "block", &kept),
        Standing::Elsewhere(block) => t.get_with("undo-merge-elsewhere", "block", &named(block)),
        Standing::InBin(block) => t.get_with("undo-merge-in-bin", "block", &named(block)),
        Standing::Named(block) => t.get_with("undo-merge-named", "block", &named(block)),
        Standing::Subscription(id) => number("undo-merge-subscription", id),
        Standing::OrderLine(id) => number("undo-merge-order-line", id),
        Standing::Suggestion(id) => number("undo-merge-suggestion", id),
        Standing::GiftTitle(id) => number("undo-merge-gift-title", id),
        Standing::Deposit => t.get("undo-merge-deposit"),
        Standing::Hold(id) => number("undo-merge-hold", id),
    }
}

/// The name of a part, as the form has it.
const fn instance_part(part: InstancePart) -> &'static str {
    match part {
        InstancePart::Title => "staff-fields-title",
        InstancePart::Edition => "staff-fields-edition",
        InstancePart::Place => "staff-fields-place",
        InstancePart::Publisher => "staff-fields-publisher",
        InstancePart::Date => "staff-fields-date",
        InstancePart::Extent => "staff-fields-extent",
        InstancePart::Series => "staff-fields-series",
        InstancePart::OpacHidden => "staff-fields-opac-hidden",
        InstancePart::Identifiers => "staff-fields-identifiers",
        InstancePart::Notes => "undo-merge-part-notes",
        InstancePart::Contributions => "staff-fields-contributions",
        InstancePart::Places => "link-role-place",
        InstancePart::Description => "undo-merge-part-description",
    }
}

const fn work_part(part: WorkPart) -> &'static str {
    match part {
        WorkPart::Title => "staff-fields-preferred-title",
        WorkPart::Classification => "staff-fields-classification",
        WorkPart::Summary => "staff-fields-summary",
        WorkPart::Audience => "staff-fields-audience",
        WorkPart::Languages => "staff-fields-languages",
        WorkPart::Contributions => "staff-fields-contributions",
        WorkPart::Subjects => "staff-fields-subjects",
        WorkPart::Relations => "undo-merge-part-relations",
        WorkPart::Hub => "staff-badge-hub",
        WorkPart::Description => "undo-merge-part-description",
    }
}
