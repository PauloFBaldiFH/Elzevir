// SPDX-License-Identifier: GPL-3.0-or-later
//! The Item blocks of the receiving form (docs/specs/serials/receiving.md, items 22.1 to
//! 22.3 and 22.6): prefilled from the subscription, read back into the command, and the
//! refusals placed beside them.

use elzevir_app::items::ItemFields;
use elzevir_app::serial_issues::{Issue, IssueId};
use elzevir_app::serial_items::{IssueItems, ItemsFor, ItemsReasons, TakenBarcode};
use elzevir_app::subscriptions::SubscriptionDraft;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use elzevir_domain::serial::receiving::IssueState;
use elzevir_web_templates::{I18n, ReceiveBlock, ReceiveItemFields};
use jiff::civil::Date;

use super::subscription_form::{branches, grouped, policies};
use super::subscription_page::Read;

/// What staff typed in one Item block.
#[derive(Debug, Default, Clone)]
pub(super) struct ItemsTyped {
    /// Whether the form sent the block at all.
    posted: bool,
    branch: String,
    location: String,
    collection: String,
    policy: String,
    call_number: String,
    enumeration: String,
    barcode: String,
    copy_number: String,
    copies: String,
}

impl ItemsTyped {
    /// Takes the posted field `field` (its name before the key); `false` when it is not
    /// one of the block's.
    pub(super) fn set(&mut self, field: &str, value: String) -> bool {
        let slot = match field {
            "item_branch" => &mut self.branch,
            "item_location" => &mut self.location,
            "item_collection" => &mut self.collection,
            "item_policy" => &mut self.policy,
            "item_call_number" => &mut self.call_number,
            "item_enumeration" => &mut self.enumeration,
            "item_barcode" => &mut self.barcode,
            "item_copy_number" => &mut self.copy_number,
            "item_copies" => &mut self.copies,
            _ => return false,
        };
        *slot = value;
        self.posted = true;
        true
    }

    /// The block as the form first shows it: the subscription's values and the issue's
    /// number as the enumeration (Koha: `PrepareItemrecordDisplay` and the form's
    /// script, which copies the number into `enumchron`).
    pub(super) fn of_subscription(draft: &SubscriptionDraft, enumeration: &str) -> Self {
        let id = |id: Option<i64>| id.map(|id| id.to_string()).unwrap_or_default();
        Self {
            posted: false,
            branch: draft.branch.0.to_string(),
            location: id(draft.sublocation.map(|place| place.0)),
            collection: id(draft.collection.map(|place| place.0)),
            policy: id(draft.item_policy.map(|policy| policy.0)),
            call_number: draft.terms.call_number.clone().unwrap_or_default(),
            enumeration: enumeration.to_owned(),
            barcode: String::new(),
            copy_number: String::new(),
            copies: "1".to_owned(),
        }
    }
}

/// What the Item blocks of one form need.
pub(super) struct ItemsForm<'a> {
    found: &'a Read,
    auto_barcode: AutoBarcode,
}

impl<'a> ItemsForm<'a> {
    pub(super) const fn new(found: &'a Read, auto_barcode: AutoBarcode) -> Self {
        Self {
            found,
            auto_barcode,
        }
    }

    /// The subscription and its names.
    pub(super) const fn found(&self) -> &'a Read {
        self.found
    }

    fn draft(&self) -> &SubscriptionDraft {
        &self.found.line.subscription.draft
    }

    /// Whether the subscription adds Items (item 22).
    pub(super) fn adds_items(&self) -> bool {
        self.draft().adds_items
    }

    /// Puts the Item part in `entry`, the block of `issue` (none for the new line): the
    /// Items it has, or its Item block with what was typed.
    pub(super) fn attach(
        &self,
        t: &I18n,
        entry: &mut ReceiveBlock,
        issue: Option<&Issue>,
        typed: Option<&ItemsTyped>,
    ) {
        if !self.adds_items() {
            return;
        }
        if let Some(issue) = issue.filter(|issue| issue.items > 0) {
            let count = t.get_numbers("receive-items-made", &[("count", u64::from(issue.items))]);
            let url = format!(
                "/equipe/acervo/instancia/{}/exemplares",
                self.draft().instance.0
            );
            entry.items_made = Some((count, url));
            return;
        }
        let typed = typed
            .filter(|typed| typed.posted)
            .cloned()
            .unwrap_or_else(|| {
                let number = if issue.is_some() {
                    entry.number.as_str()
                } else {
                    ""
                };
                ItemsTyped::of_subscription(self.draft(), number)
            });
        let state = entry
            .states
            .iter()
            .find(|state| state.selected)
            .map(|state| state.value.as_str());
        let codes = &self.found.codes;
        let barcode_hint = match self.auto_barcode {
            AutoBarcode::Incremental => "receive-items-barcode-auto",
            // Only `incremental` numbers a serial issue's Items until automatic-barcodes.md,
            // part d4, as Koha's `serials-edit.pl` does.
            AutoBarcode::Off
            | AutoBarcode::Annual
            | AutoBarcode::BranchYearMonth
            | AutoBarcode::Ean13 => "receive-items-barcode-none",
        };
        entry.items = Some(ReceiveItemFields {
            shown: state == Some(IssueState::Arrived.as_str()),
            branches: branches(codes, &typed.branch),
            locations: grouped(codes, &codes.locations, &typed.location, |id| id.0),
            collections: grouped(codes, &codes.collections, &typed.collection, |id| id.0),
            policies: policies(t, codes, &typed.policy),
            call_number: typed.call_number,
            enumeration: typed.enumeration,
            barcode: typed.barcode,
            barcode_hint: t.get(barcode_hint),
            copy_number: typed.copy_number,
            copies: typed.copies,
            errors: Vec::new(),
        });
    }
}

fn text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn id(value: &str) -> Option<i64> {
    value.trim().parse().ok()
}

/// The block `typed` asks for `issue`, numbered `number`, or the Fluent keys of what the
/// form itself refuses: no library or circulation policy, or copies that are not a number.
/// An empty enumeration takes the issue's number, as Koha's script fills `enumchron`.
pub(super) fn items_block(
    typed: &ItemsTyped,
    issue: ItemsFor,
    number: &str,
    today: Date,
) -> Result<IssueItems, Vec<&'static str>> {
    let branch = id(&typed.branch).map(BranchId);
    let policy = id(&typed.policy).map(PolicyId);
    let copies = typed.copies.trim().parse::<u16>().ok();
    let (Some(branch), Some(policy), Some(copies)) = (branch, policy, copies) else {
        let mut problems = Vec::new();
        if branch.is_none() || policy.is_none() {
            problems.push("receive-items-required");
        }
        if copies.is_none() {
            problems.push("issue-items-copies");
        }
        return Err(problems);
    };
    Ok(IssueItems {
        issue,
        fields: ItemFields {
            barcode: text(&typed.barcode),
            inventory_number: None,
            home_branch: branch,
            holding_branch: branch,
            policy,
            call_number: text(&typed.call_number),
            // A value that is not a number comes only from an altered form: no place.
            location: id(&typed.location).map(SublocationId),
            collection: id(&typed.collection).map(CollectionId),
            copy_number: text(&typed.copy_number),
            price: None,
        },
        enumeration: text(&typed.enumeration).or_else(|| text(number)),
        copies,
        acquired_on: today,
    })
}

/// The key of the form block `issue` is in.
fn key_of(issue: ItemsFor) -> String {
    match issue {
        ItemsFor::Listed(issue) => issue.0.to_string(),
        ItemsFor::Added => super::receive::NEW.to_owned(),
    }
}

/// Puts every reason of `refused` in the Item block it is about.
pub(super) fn place_items_refusal(
    t: &I18n,
    blocks: &mut [ReceiveBlock],
    added: &mut ReceiveBlock,
    refused: &[ItemsReasons],
) {
    for reasons in refused {
        let key = key_of(reasons.issue);
        let entry = if added.key == key {
            Some(&mut *added)
        } else {
            blocks.iter_mut().find(|entry| entry.key == key)
        };
        if let Some(items) = entry.and_then(|entry| entry.items.as_mut()) {
            items.errors = reasons
                .problems
                .iter()
                .map(|problem| t.get(problem.message_key()))
                .collect();
        }
    }
}

/// The query of the list of issues for the copies not made: one line per copy, the
/// issue's id and the barcode apart by a tab (item 22.6). A barcode typed in a text
/// field holds no line break.
pub(super) fn taken_query(taken: &[TakenBarcode]) -> String {
    taken
        .iter()
        .map(|copy| format!("{}\t{}", copy.issue.0, copy.barcode))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The lines of `query` that name an issue of `issues`, read back as the issue and the
/// barcode.
pub(super) fn taken_of(query: &str) -> Vec<(IssueId, String)> {
    query
        .lines()
        .filter_map(|line| {
            let (issue, barcode) = line.split_once('\t')?;
            Some((IssueId(issue.trim().parse().ok()?), barcode.to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn typed(pairs: &[(&str, &str)]) -> ItemsTyped {
        let mut typed = ItemsTyped::default();
        for (field, value) in pairs {
            assert!(typed.set(field, (*value).to_owned()));
        }
        typed
    }

    #[test]
    fn a_typed_block_becomes_the_items_of_its_issue() {
        let block = items_block(
            &typed(&[
                ("item_branch", "2"),
                ("item_policy", "4"),
                ("item_location", "7"),
                ("item_collection", ""),
                ("item_barcode", " ab0099 "),
                ("item_enumeration", ""),
                ("item_copies", "3"),
            ]),
            ItemsFor::Listed(IssueId(9)),
            "No. 5",
            date(2026, 12, 10),
        )
        .unwrap();
        assert_eq!(block.fields.home_branch, BranchId(2));
        assert_eq!(block.fields.holding_branch, BranchId(2));
        assert_eq!(block.fields.policy, PolicyId(4));
        assert_eq!(block.fields.location, Some(SublocationId(7)));
        assert_eq!(block.fields.collection, None);
        assert_eq!(block.fields.barcode.as_deref(), Some("ab0099"));
        assert_eq!(block.enumeration.as_deref(), Some("No. 5"));
        assert_eq!(block.copies, 3);
    }

    #[test]
    fn the_form_refuses_a_block_without_library_policy_or_count() {
        assert_eq!(
            items_block(
                &typed(&[("item_branch", "1"), ("item_copies", "x")]),
                ItemsFor::Added,
                "",
                date(2026, 12, 10)
            ),
            Err(vec!["receive-items-required", "issue-items-copies"])
        );
        assert!(!ItemsTyped::default().set("number", String::new()));
    }

    #[test]
    fn taken_barcodes_go_through_the_query_and_back() {
        let query = taken_query(&[
            TakenBarcode {
                issue: IssueId(3),
                barcode: "ab 01".to_owned(),
            },
            TakenBarcode {
                issue: IssueId(4),
                barcode: "x".to_owned(),
            },
        ]);
        assert_eq!(
            taken_of(&query),
            vec![
                (IssueId(3), "ab 01".to_owned()),
                (IssueId(4), "x".to_owned())
            ]
        );
        assert!(taken_of("bad\nline").is_empty());
    }
}
