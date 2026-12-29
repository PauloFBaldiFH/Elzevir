// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of an order line's form (docs/specs/acquisitions/orders.md, item 18): the
//! fields every copy takes, read back into the command, and the Items already made.

use elzevir_app::catalog::CodeLists;
use elzevir_app::gifts::ItemPlace;
use elzevir_app::items::ItemFields;
use elzevir_app::order_line_items::{ItemsRefusal, LineCopies};
use elzevir_app::order_receipts::ReceivedItem;
use elzevir_app::serial_items::ItemsProblem;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, PolicyId, SublocationId};
use elzevir_web_templates::{I18n, OrderLineItems};
use jiff::civil::Date;

use crate::serials::subscription_form::{branches, grouped, policies};

/// What staff typed for the copies.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ItemsTyped {
    /// Whether the form sent the fields at all.
    posted: bool,
    branch: String,
    location: String,
    collection: String,
    policy: String,
    call_number: String,
    barcode: String,
    copy_number: String,
}

impl ItemsTyped {
    /// The fields as a form starts, with the place of other Items.
    pub(crate) fn at(place: ItemPlace) -> Self {
        let number = |id: Option<i64>| id.map(|id| id.to_string()).unwrap_or_default();
        Self {
            branch: place.branch.0.to_string(),
            policy: number(place.policy.map(|id| id.0)),
            location: number(place.location.map(|id| id.0)),
            collection: number(place.collection.map(|id| id.0)),
            ..Self::default()
        }
    }

    /// The first field still to choose, or the barcode once the Items have their place.
    pub(crate) fn lead(&self) -> &'static str {
        if self.branch.is_empty() {
            "item_branch"
        } else if self.policy.is_empty() {
            "item_policy"
        } else {
            "item_barcode"
        }
    }

    /// Takes the posted field `name`; `false` when it is not one of the Items'.
    pub(crate) fn read(&mut self, name: &str, value: &str) -> bool {
        let slot = match name {
            "item_branch" => &mut self.branch,
            "item_location" => &mut self.location,
            "item_collection" => &mut self.collection,
            "item_policy" => &mut self.policy,
            "item_call_number" => &mut self.call_number,
            "item_barcode" => &mut self.barcode,
            "item_copy_number" => &mut self.copy_number,
            _ => return false,
        };
        value.clone_into(slot);
        self.posted = true;
        true
    }

    /// The fields as the last Item received on the same invoice has them, for the next
    /// receipt to offer (receiving.md, item 26). Its call number and barcode are its own.
    pub(crate) fn like(item: &ReceivedItem) -> Self {
        let place = |id: Option<i64>| id.map(|id| id.to_string()).unwrap_or_default();
        Self {
            branch: item.branch.0.to_string(),
            location: place(item.location.map(|location| location.0)),
            collection: place(item.collection.map(|collection| collection.0)),
            policy: item.policy.0.to_string(),
            ..Self::default()
        }
    }

    /// The fields with `branch` where the form names the material type and no branch: the
    /// copies shared out among branches say it (orders.md, item 18a).
    pub(crate) fn or_branch(&self, branch: Option<BranchId>) -> Self {
        let mut fields = self.clone();
        if let Some(branch) = branch
            && fields.branch.trim().is_empty()
            && !fields.policy.trim().is_empty()
        {
            fields.branch = branch.0.to_string();
        }
        fields
    }

    /// Whether the form sent the Items' fields.
    pub(crate) const fn posted(&self) -> bool {
        self.posted
    }

    /// The copies' fields, none when the form had no Items' fields; the field to mark
    /// when the branch or the policy is missing.
    pub(crate) fn copies(
        &self,
        auto_barcode: AutoBarcode,
        today: Date,
    ) -> Result<Option<LineCopies>, &'static str> {
        // An edit that adds no copies leaves the fields empty: nothing for the writer.
        if !self.posted || (self.branch.trim().is_empty() && self.policy.trim().is_empty()) {
            return Ok(None);
        }
        let Some(branch) = id(&self.branch).map(BranchId) else {
            return Err("item_branch");
        };
        let Some(policy) = id(&self.policy).map(PolicyId) else {
            return Err("item_policy");
        };
        Ok(Some(LineCopies {
            fields: ItemFields {
                barcode: text(&self.barcode),
                inventory_number: None,
                home_branch: branch,
                holding_branch: branch,
                policy,
                call_number: text(&self.call_number),
                // A value that is not a number comes only from an altered form: no place.
                location: id(&self.location).map(SublocationId),
                collection: id(&self.collection).map(CollectionId),
                copy_number: text(&self.copy_number),
                price: None,
            },
            auto_barcode,
            acquired_on: today,
        }))
    }
}

fn text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn id(value: &str) -> Option<i64> {
    value.trim().parse().ok()
}

/// The Items' part of the form: what was typed, and the Items the line made.
pub(crate) fn fields(
    t: &I18n,
    codes: &CodeLists,
    typed: &ItemsTyped,
    made: (u16, Option<InstanceId>),
    auto_barcode: AutoBarcode,
) -> OrderLineItems {
    let (count, instance) = made;
    let barcode_hint = match auto_barcode {
        AutoBarcode::Off => "receive-items-barcode-none",
        AutoBarcode::Incremental
        | AutoBarcode::Annual
        | AutoBarcode::BranchYearMonth
        | AutoBarcode::Ean13 => "receive-items-barcode-auto",
    };
    OrderLineItems {
        title: t.get("order-line-items-title"),
        hint: t.get("order-line-items-hint"),
        lead: "",
        branches: branches(codes, &typed.branch),
        locations: grouped(codes, &codes.locations, &typed.location, |id| id.0),
        collections: grouped(codes, &codes.collections, &typed.collection, |id| id.0),
        policies: policies(t, codes, &typed.policy),
        call_number: typed.call_number.clone(),
        barcode: typed.barcode.clone(),
        barcode_hint: t.get(barcode_hint),
        copy_number: typed.copy_number.clone(),
        made: instance.filter(|_| count > 0).map(|instance| {
            (
                t.get_numbers("order-line-items-made", &[("count", u64::from(count))]),
                format!("/equipe/acervo/instancia/{}/exemplares", instance.0),
            )
        }),
    }
}

/// The field a refusal of the Items marks.
pub(crate) const fn refused_field(refusal: ItemsRefusal) -> &'static str {
    match refusal {
        ItemsRefusal::Missing => "item_branch",
        ItemsRefusal::BelowItems { .. } => "quantity",
        ItemsRefusal::BarcodeTaken
        | ItemsRefusal::Copies(
            ItemsProblem::CopiesNeedDigits
            | ItemsProblem::NoBarcodePrefix
            | ItemsProblem::NoAutomaticBarcode,
        ) => "item_barcode",
        ItemsRefusal::Copies(ItemsProblem::Place { column, .. }) => match column {
            elzevir_app::items::ItemColumn::Policy => "item_policy",
            _ => "item_branch",
        },
        ItemsRefusal::Shares(_) | ItemsRefusal::MadeElsewhere => crate::order_line_shares::FIELD,
        ItemsRefusal::NotNow
        | ItemsRefusal::Copies(_)
        | ItemsRefusal::Kept(_)
        | ItemsRefusal::UnknownCode(_) => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn the_copies_need_a_branch_and_a_policy_and_take_what_was_typed() {
        let mut typed = ItemsTyped::default();
        assert_eq!(typed.copies(AutoBarcode::Off, date(2027, 3, 10)), Ok(None));
        assert!(typed.read("item_call_number", "869.3"));
        assert_eq!(typed.copies(AutoBarcode::Off, date(2027, 3, 10)), Ok(None));
        for (name, value) in [
            ("item_branch", "2"),
            ("item_call_number", " 869.3 "),
            ("item_barcode", ""),
            ("item_location", "x"),
        ] {
            assert!(typed.read(name, value));
        }
        assert!(!typed.read("quantity", "2"));
        assert_eq!(
            typed.copies(AutoBarcode::Off, date(2027, 3, 10)),
            Err("item_policy")
        );
        typed.read("item_policy", "4");
        let copies = typed
            .copies(AutoBarcode::Incremental, date(2027, 3, 10))
            .unwrap()
            .unwrap();
        assert_eq!(copies.fields.home_branch, BranchId(2));
        assert_eq!(copies.fields.holding_branch, BranchId(2));
        assert_eq!(copies.fields.policy, PolicyId(4));
        assert_eq!(copies.fields.call_number.as_deref(), Some("869.3"));
        assert_eq!(copies.fields.barcode, None);
        assert_eq!(copies.fields.location, None);
        assert_eq!(copies.auto_barcode, AutoBarcode::Incremental);
    }
}
