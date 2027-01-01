// SPDX-License-Identifier: GPL-3.0-or-later
//! The registers of the library that have one History each, for all their rows
//! (docs/specs/catalog/history.md, section 11): the noticeboard, the currencies, the reasons
//! and so on. A row of them is too small to have a History of its own. What it shows is read
//! from the log by the kind of command, so it holds what was done before it was there too.

use serde_json::Value;

use super::{TrailEntry, What};

/// A register and the commands its History shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Register {
    /// Its name in the address of its History, which does not change once released.
    pub key: &'static str,
    /// The kinds of its commands, as the audit log writes them.
    pub kinds: &'static [&'static str],
}

const fn register(key: &'static str, kinds: &'static [&'static str]) -> Register {
    Register { key, kinds }
}

/// Every register, of every area of the staff.
pub const REGISTERS: &[Register] = &[
    register(
        "noticeboard",
        &["board.add", "board.update", "board.remove"],
    ),
    register(
        "contents",
        &[
            "content.save",
            "content.publish",
            "content.unpublish",
            "content.remove",
            "content.translate",
            "content.remove_translation",
        ],
    ),
    register("library-lists", &["catalog.change_library_list"]),
    register("branches-and-places", &["catalog.change_registry"]),
    register(
        "stocktaking",
        &[
            "catalog.inventory",
            "inventory.open_session",
            "inventory.close_session",
        ],
    ),
    register(
        "currencies",
        &[
            "acquisitions.add_currency",
            "acquisitions.edit_currency",
            "acquisitions.delete_currency",
        ],
    ),
    register(
        "purchase-fields",
        &[
            "acquisitions.add_field",
            "acquisitions.edit_field",
            "acquisitions.delete_field",
        ],
    ),
    register(
        "invoice-adjustments",
        &[
            "acquisitions.change_adjustment_reason",
            "acquisitions.change_invoice_adjustment",
        ],
    ),
    register(
        "order-cancellation-reasons",
        &["acquisitions.change_cancel_reason"],
    ),
    register(
        "vendor-payment-methods",
        &["acquisitions.change_payment_method"],
    ),
    register("order-sheet-models", &["acquisitions.change_sheet_model"]),
    register(
        "basket-groups",
        &[
            "acquisitions.add_basket_group",
            "acquisitions.edit_basket_group",
            "acquisitions.close_basket_group",
            "acquisitions.reopen_basket_group",
            "acquisitions.delete_basket_group",
        ],
    ),
    register(
        "vendor-contracts",
        &[
            "acquisitions.add_contract",
            "acquisitions.edit_contract",
            "acquisitions.delete_contract",
        ],
    ),
    register(
        "purchase-suggestions",
        &[
            "suggestions.create",
            "suggestions.update",
            "suggestions.set_status",
            "suggestions.set_manager",
            "suggestions.archive",
            "suggestions.delete",
        ],
    ),
    register("suggestion-reasons", &["suggestions.change_reason"]),
    register(
        "hold-cancellation-reasons",
        &["circ.change_cancellation_reason"],
    ),
    register("payment-methods", &["circ.change_payment_method"]),
    register("restriction-types", &["circ.change_restriction_type"]),
    register("status-names", &["circ.change_status_name"]),
    register(
        "notice-texts",
        &["circ.set_notice_text", "circ.set_short_notice_text"],
    ),
    register(
        "print-settings",
        &[
            "labels.add_sheet",
            "labels.edit_sheet",
            "labels.set_sheet_state",
            "labels.delete_sheet",
            "labels.add_adjustment",
            "labels.edit_adjustment",
            "labels.set_adjustment_state",
            "labels.delete_adjustment",
            "labels.add_design",
            "labels.edit_design",
            "labels.set_design_state",
            "labels.delete_design",
            "labels.add_card_design",
            "labels.edit_card_design",
            "labels.set_card_design_state",
            "labels.delete_card_design",
            "labels.add_image",
            "labels.edit_image",
            "labels.set_image_state",
            "labels.delete_image",
            "labels.set_print_defaults",
            "cards.set_print_defaults",
        ],
    ),
    register(
        "label-batches",
        &[
            "labels.create_batch",
            "labels.describe_batch",
            "labels.add_to_batch",
            "labels.move_in_batch",
            "labels.remove_from_batch",
            "labels.remove_batch_duplicates",
            "labels.delete_batch",
        ],
    ),
    register(
        "card-batches",
        &[
            "cards.create_batch",
            "cards.describe_batch",
            "cards.add_to_batch",
            "cards.move_in_batch",
            "cards.remove_from_batch",
            "cards.remove_batch_duplicates",
            "cards.delete_batch",
        ],
    ),
    register("missed-searches", &["opac.mark_missed_noise"]),
    register(
        "page-problems",
        &["opac.solve_page_problem", "opac.reopen_page_problem"],
    ),
    register(
        "patron-fields",
        &[
            "patrons.create_field",
            "patrons.update_field",
            "patrons.delete_field",
        ],
    ),
    register(
        "patron-template",
        &["patrons.save_template", "patrons.reset_template"],
    ),
    register("guarantor-relationships", &["patrons.set_relationships"]),
    register(
        "serial-frequencies-and-patterns",
        &[
            "serials.save_frequency",
            "serials.save_pattern",
            "serials.move",
            "serials.set_state",
            "serials.delete",
        ],
    ),
    register("cancelled-imports", &["import.batch_cancelled"]),
    register(
        "patron-batches",
        &[
            "patrons.open_batch",
            "patrons.change_batch",
            "patrons.undo_batch",
        ],
    ),
    register(
        "discharge-classes",
        &[
            "circ.open_discharge_class",
            "circ.issue_discharge_class",
            "circ.reverse_discharge_class",
        ],
    ),
    register(
        "server-discovery",
        &[
            "sources.start_discovery",
            "sources.pause_discovery",
            "sources.resume_discovery",
            "sources.finish_discovery",
        ],
    ),
    register(
        "deposits",
        &[
            "repository.draft",
            "repository.collection",
            "repository.version",
            "repository.file",
            "repository.join",
            "repository.publish",
            "repository.withdraw",
            "repository.retire",
            "repository.move",
            "repository.text",
            "repository.embargo",
            "repository.lift_embargo",
            "repository.end_embargo",
            "repository.licence",
        ],
    ),
];

impl Register {
    /// The register of that name.
    #[must_use]
    pub fn of_key(key: &str) -> Option<&'static Self> {
        REGISTERS.iter().find(|one| one.key == key)
    }
}

/// What a command did to a register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A row is new.
    Added,
    /// A row, or the whole register, is not as it was.
    Changed,
    /// A row is gone, or is no longer offered.
    Removed,
    /// A row has another place in its list.
    Moved,
    /// What had begun was given up.
    Cancelled,
}

/// The words a command, or the variant of its change, starts with for each act.
const ACTS: &[(&str, Act)] = &[
    ("add", Act::Added),
    ("create", Act::Added),
    ("draft", Act::Added),
    ("open", Act::Added),
    ("start", Act::Added),
    ("remove", Act::Removed),
    ("delete", Act::Removed),
    ("move", Act::Moved),
    ("cancel", Act::Cancelled),
    ("undo", Act::Cancelled),
    ("reverse", Act::Cancelled),
];

/// The act a word tells, such as `AddSheet` or `batch_cancelled`.
fn act_of(word: &str) -> Option<Act> {
    let word = word.to_lowercase();
    let word = word.strip_prefix("batch_").unwrap_or(&word);
    (ACTS.iter())
        .find(|(start, _)| word.starts_with(start))
        .map(|(_, act)| *act)
}

/// The fields that name a row, the best first.
const NAMES: &[&str] = &[
    "name",
    "title",
    "label",
    "heading",
    "code",
    "number",
    "description",
];

/// The first of [`NAMES`] in `value`, or in what it holds.
fn name_in(value: &Value) -> Option<String> {
    if let Some(name) = value.as_str() {
        return Some(name.to_owned());
    }
    let fields = value.as_object()?;
    let own = NAMES.iter().find_map(|name| fields.get(*name)?.as_str());
    own.map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let mut within = fields.values().filter(|held| held.is_object());
            within.find_map(name_in)
        })
}

/// The number of the batch or class the command is a part of: what has no name is known by it.
fn number_in(value: &Value) -> Option<String> {
    let number = value.get("batch").or_else(|| value.get("class"))?;
    number.as_i64().map(|number| number.to_string())
}

/// What the command of `entry` did to its register, with the name of the row where the log
/// has it.
#[must_use]
pub fn registered(entry: &TrailEntry) -> What {
    let command: Value = serde_json::from_str(&entry.command).unwrap_or_default();
    // A command is written as the variants it is made of, one inside the other.
    let mut inside = &command;
    let mut act = None;
    while let Some((variant, held)) = (inside.as_object())
        .filter(|fields| fields.len() == 1)
        .and_then(|fields| fields.iter().next())
        .filter(|(variant, _)| variant.starts_with(char::is_uppercase))
    {
        act = act_of(variant).or(act);
        inside = held;
    }
    let kind = entry.kind.rsplit('.').next().unwrap_or_default();
    // A note of the board may be for some people alone, and who keeps notes is not always one.
    let private = entry.kind.starts_with("board.");
    What::Registered {
        act: act.or_else(|| act_of(kind)).unwrap_or(Act::Changed),
        name: name_in(inside)
            .or_else(|| number_in(inside))
            .filter(|_| !private),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Every `"family.name"` the sources of this crate write.
    fn written(folder: &Path, into: &mut String) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                written(&path, into);
            } else if !path.ends_with("registers.rs") && path.extension().is_some_and(|e| e == "rs")
            {
                into.push_str(&std::fs::read_to_string(&path).unwrap());
            }
        }
    }

    #[test]
    fn each_command_is_of_one_register_and_exists() {
        let mut source = String::new();
        written(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut source,
        );
        let mut kinds: Vec<&str> = REGISTERS
            .iter()
            .flat_map(|one| one.kinds)
            .copied()
            .collect();
        for kind in &kinds {
            assert!(source.contains(&format!("\"{kind}\"")), "no command {kind}");
        }
        let count = kinds.len();
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(kinds.len(), count, "a command is of two registers");
    }

    #[test]
    fn each_register_has_a_name_of_its_own() {
        for one in REGISTERS {
            assert_eq!(Register::of_key(one.key), Some(one));
        }
        assert_eq!(Register::of_key("patrons"), None);
    }

    #[test]
    fn a_line_says_the_act_and_the_name_of_the_row() {
        let said = |kind: &str, command: &str| {
            registered(&TrailEntry {
                seq: 1,
                kind: kind.to_owned(),
                at: None,
                actor: None,
                own_device: false,
                command: command.to_owned(),
            })
        };
        let line = |act, name: Option<&str>| What::Registered {
            act,
            name: name.map(str::to_owned),
        };
        for (kind, command, expected) in [
            (
                "circ.change_payment_method",
                r#"{"Circulation":{"ChangePaymentMethod":{"Add":{"name":"Card"}}}}"#,
                line(Act::Added, Some("Card")),
            ),
            (
                "circ.change_payment_method",
                r#"{"Circulation":{"ChangePaymentMethod":{"Remove":{"id":3}}}}"#,
                line(Act::Removed, None),
            ),
            (
                "labels.edit_sheet",
                r#"{"PrintSettings":{"EditSheet":{"id":1,"row_version":2,"fields":{"name":"A4"}}}}"#,
                line(Act::Changed, Some("A4")),
            ),
            (
                "patrons.undo_batch",
                r#"{"PatronBatch":{"Undo":{"batch":7,"at":"2026-12-05T10:00:00Z"}}}"#,
                line(Act::Cancelled, Some("7")),
            ),
            (
                "serials.move",
                r#"{"Serials":{"Move":{"row":{"Frequency":1},"up":true}}}"#,
                line(Act::Moved, None),
            ),
            (
                "repository.draft",
                r#"{"deposit":"00","instance":1}"#,
                line(Act::Added, None),
            ),
            (
                "import.batch_cancelled",
                r#"{"CancelImportBatch":7}"#,
                line(Act::Cancelled, None),
            ),
            (
                "acquisitions.delete_currency",
                r#"{"Currencies":{"Delete":"USD"}}"#,
                line(Act::Removed, Some("USD")),
            ),
            ("board.update", "not JSON", line(Act::Changed, None)),
            (
                "board.add",
                r#"{"Board":{"Add":{"title":"For some alone"}}}"#,
                line(Act::Added, None),
            ),
        ] {
            assert_eq!(said(kind, command), expected, "{kind} {command}");
        }
    }
}
