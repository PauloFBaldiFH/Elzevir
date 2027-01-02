// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the last save of a block (docs/specs/catalog/undo.md; ADR 0026, decisions 3
//! and 4): the command, its answers, which blocks a save writes, and which parts of a
//! block two images tell apart.

use elzevir_domain::catalog::{HubId, InstanceId, ItemId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use serde::{Deserialize, Serialize};

use crate::authority_unlink::LinkedAuthority;
use crate::catalog::{AuthorityLink, AuthorityRole, CatalogCommand, NamePart};
use crate::editing::Edit;
use crate::entity_image::{
    ContributionImage, EntityImage, FORMAT, HubImage, ImageError, InstanceImage, ItemImage,
    SubjectImage, WorkImage,
};
use crate::record_bin::{MissingPlace, Unfit};

/// `catalog.undo_save`: what a save changed goes back to what it was (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoSave {
    /// The audit entry of the save.
    pub save: i64,
}

/// What a save writes: a block of a record, or the name of an authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    /// A Hub, a Work, an Instance or an Item.
    Block(EntityRef),
    /// An agent or a subject.
    Authority(LinkedAuthority),
}

/// What `edit` saves, from which it can go back; empty when it is not a save (item 2).
#[must_use]
pub fn saved_by(edit: &Edit) -> Vec<Saved> {
    let command = CatalogCommand::from(edit.clone());
    renamed_authority(&command).map_or_else(
        || {
            saved_blocks(&command)
                .unwrap_or_default()
                .into_iter()
                .map(Saved::Block)
                .collect()
        },
        |authority| vec![Saved::Authority(authority)],
    )
}

/// An entry of the log, as the undoing names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSave {
    /// Its place in the log.
    pub save: i64,
    /// When, `YYYY-MM-DDTHH:MM:SSZ` in UTC; `None` before the log kept times.
    pub at: Option<String>,
    /// The login of the staff account; `None` without one.
    pub by: Option<String>,
    /// What it changed and is still as it left it, with the name each has now: a title, an
    /// Item's barcode or number, a heading. Empty when nothing can go back.
    pub kept: Vec<(Saved, String)>,
    /// The merge of records it is, when that merge stands and can be undone
    /// (docs/specs/catalog/record-merge.md, section 9).
    pub merge: Option<crate::record_merge::KeptMerge>,
}

/// What undoing a save did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Undone {
    /// The save.
    pub save: i64,
    /// The blocks that went back.
    pub blocks: Vec<EntityRef>,
    /// The authority that has its earlier heading again (item 17).
    pub authority: Option<LinkedAuthority>,
    /// The records of the Items that went back.
    pub records: Vec<InstanceId>,
    /// The Hubs that a Work left or went back to (moving.md, item 38).
    pub hubs: Vec<HubId>,
    /// The blocks that stay as they are (item 10).
    pub left: Vec<Left>,
    /// The Items the save created, which stay (item 11).
    pub created: Vec<ItemId>,
    /// What of the earlier state no longer fits (item 12).
    pub unfit: Vec<Unfit>,
}

/// A block of the save that stays as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    /// The block.
    pub block: EntityRef,
    /// Why.
    pub why: LeftWhy,
}

/// Why a block stays as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftWhy {
    /// Another command changed since what the save wrote: its audit entry, when the
    /// history of the block has one.
    Changed(Option<i64>),
    /// It is no longer in the catalog.
    Gone,
    /// Another Item has now the barcode it had.
    BarcodeTaken(String),
    /// The branch or policy it had is gone.
    PlaceMissing(MissingPlace),
    /// A course keeps the Item in a location or a collection of the branch it is at now
    /// (course-reserves.md, item 24).
    InCourse,
    /// The Item is in another place of the branch it is at now for some days
    /// (temporary-places.md, item 6).
    TakenSomewhere,
    /// Another authority of its kind has now the heading it had.
    HeadingTaken {
        /// The heading.
        heading: String,
        /// The authority that has it.
        other: LinkedAuthority,
    },
}

/// Why nothing was undone (item 15).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UndoRefusal {
    /// The number is not of a save, or the save changed nothing.
    #[error("nothing is kept of save {0}")]
    NothingKept(i64),
    /// No block of the save can go back.
    #[error("no block of the save can go back: {0:?}")]
    AllLeft(Vec<Left>),
    /// The authority the save renamed keeps its heading (item 21).
    #[error("{authority:?} keeps its heading: {why:?}")]
    Authority {
        /// The authority.
        authority: LinkedAuthority,
        /// Why.
        why: LeftWhy,
    },
}

/// The authority a command renames (item 17).
#[must_use]
pub const fn renamed_authority(command: &CatalogCommand) -> Option<LinkedAuthority> {
    match command {
        CatalogCommand::UpdateAgent(update) => Some(LinkedAuthority::Agent(update.agent)),
        CatalogCommand::UpdateSubject(update) => Some(LinkedAuthority::Subject(update.subject)),
        _ => None,
    }
}

/// The name of an authority: what a renaming changes (item 18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityName {
    /// The authorized heading.
    pub heading: String,
    /// Where the parts of the name start in the heading.
    pub parts: Vec<NamePart>,
    /// The variant forms, in order.
    pub variants: Vec<String>,
    /// The search-only terms, in order (authorities.md, item 56).
    #[serde(default)]
    pub search_terms: Vec<String>,
    /// Its own identifiers, in order (authorities.md, item 65).
    #[serde(default)]
    pub identifiers: Vec<AuthorityLink>,
}

/// The name with the format of the images, as it is kept.
#[derive(Serialize, Deserialize)]
struct KeptName<Name> {
    format: u32,
    name: Name,
}

impl AuthorityName {
    /// The name as it is kept.
    ///
    /// # Errors
    /// When it cannot be written as JSON.
    pub fn encode(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&KeptName {
            format: FORMAT,
            name: self,
        })
    }

    /// The name `text` holds.
    ///
    /// # Errors
    /// [`ImageError`].
    pub fn decode(text: &str) -> Result<Self, ImageError> {
        let damaged = |error: serde_json::Error| ImageError::Damaged(error.to_string());
        let KeptName { format, name } =
            serde_json::from_str::<KeptName<serde_json::Value>>(text).map_err(damaged)?;
        if format > FORMAT {
            return Err(ImageError::Newer { found: format });
        }
        serde_json::from_value(name).map_err(damaged)
    }
}

/// The name an authority has after a renaming is undone: `None` when its heading is no
/// longer the one the renaming gave it (item 19). Of the variant forms, only what the
/// renaming did is undone, so a form that came since stays (item 20).
#[must_use]
pub fn name_to_undo(
    before: &AuthorityName,
    after: &AuthorityName,
    now: &AuthorityName,
) -> Option<AuthorityName> {
    if now.heading != after.heading {
        return None;
    }
    let mut variants = list_to_undo(&before.variants, &after.variants, &now.variants);
    variants.retain(|form| *form != before.heading);
    Some(AuthorityName {
        heading: before.heading.clone(),
        parts: before.parts.clone(),
        variants,
        search_terms: list_to_undo(&before.search_terms, &after.search_terms, &now.search_terms),
        identifiers: list_to_undo(&before.identifiers, &after.identifiers, &now.identifiers),
    })
}

/// `now` without what a save put in a list and with what it took out, in its place. What
/// came since stays.
fn list_to_undo<T: Clone + PartialEq>(before: &[T], after: &[T], now: &[T]) -> Vec<T> {
    if now == after {
        return before.to_vec();
    }
    let mut list: Vec<T> = now
        .iter()
        .filter(|entry| before.contains(entry) || !after.contains(entry))
        .cloned()
        .collect();
    for (position, entry) in before.iter().enumerate() {
        if !after.contains(entry) && !list.contains(entry) {
            list.insert(position.min(list.len()), entry.clone());
        }
    }
    list
}

const fn block(entity: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity, id }
}

/// The blocks a save writes, or `None` when the command is not a save of blocks (items 2
/// and 5). Undoing is a save too, of the blocks of the save it names: the caller, which has
/// the log, follows it.
#[must_use]
pub fn saved_blocks(command: &CatalogCommand) -> Option<Vec<EntityRef>> {
    use EntityKind::{Instance, Item, Work};
    let blocks = match command {
        CatalogCommand::UpdateWork(update) => vec![block(Work, update.work.0)],
        CatalogCommand::UpdateInstance(update) => vec![block(Instance, update.instance.0)],
        CatalogCommand::SetStatements(update) => vec![update.subject],
        CatalogCommand::EditStatements(edit) => vec![edit.subject],
        CatalogCommand::ConfirmIdentifier(change) => vec![block(Instance, change.instance.0)],
        CatalogCommand::ConfirmIdentifiers(changes) => changes
            .iter()
            .map(|change| block(Instance, change.instance.0))
            .collect(),
        CatalogCommand::LinkAuthority(link) => {
            let mut blocks = vec![block(Work, link.work.0)];
            if let AuthorityRole::PublicationPlace { instance, .. }
            | AuthorityRole::EditionContribution { instance, .. } = &link.role
            {
                blocks.push(block(Instance, instance.0));
            }
            blocks
        }
        CatalogCommand::UnlinkAuthority(unlink) => unlink
            .works
            .iter()
            .map(|unlinked| block(Work, unlinked.work.0))
            .chain(
                unlink
                    .editions
                    .iter()
                    .map(|unlinked| block(Instance, unlinked.instance.0)),
            )
            .collect(),
        CatalogCommand::MoveWork(movement) => vec![block(Work, movement.work.0)],
        CatalogCommand::NameInWork(change) => vec![block(Work, change.work.work.0)],
        CatalogCommand::SaveItems(update) => update
            .rows
            .iter()
            .filter_map(|row| row.id)
            .map(|item| block(Item, item.0))
            .collect(),
        _ => return None,
    };
    Some(blocks)
}

/// A part of a Work a save changes whole (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkPart {
    /// The title.
    Title,
    /// The classification number and its scheme.
    Classification,
    /// The summary.
    Summary,
    /// The intended audience.
    Audience,
    /// The languages.
    Languages,
    /// The contributions.
    Contributions,
    /// The subjects.
    Subjects,
    /// The relations to other Works.
    Relations,
    /// The classes and statements.
    Description,
    /// Its Hub (moving.md, item 38).
    Hub,
}

/// A part of an Instance a save changes whole (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstancePart {
    /// The title.
    Title,
    /// The edition statement.
    Edition,
    /// The place of publication.
    Place,
    /// The publisher.
    Publisher,
    /// The date of publication.
    Date,
    /// The physical description.
    Extent,
    /// The series statement.
    Series,
    /// Whether the OPAC hides it.
    OpacHidden,
    /// The identifiers.
    Identifiers,
    /// The notes.
    Notes,
    /// The contributors of this Instance only (authorities.md, item 90).
    Contributions,
    /// Its places of publication (item 100).
    Places,
    /// The classes and statements.
    Description,
}

/// A part of an Item a save changes whole (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemPart {
    /// The barcode.
    Barcode,
    /// The accession number.
    InventoryNumber,
    /// The home branch, with the shelving place and the collection, which are its own.
    Shelf,
    /// The branch it is at.
    HoldingBranch,
    /// The circulation policy.
    Policy,
    /// The call number.
    CallNumber,
    /// The copy number.
    CopyNumber,
    /// What it cost.
    Price,
    /// What a loss charges for it.
    ReplacementPrice,
    /// The classes and statements.
    Description,
}

/// The parts of a block that two images tell apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parts {
    /// The classes and statements of a Hub, its only part.
    Hub(Vec<()>),
    /// Of a Work.
    Work(Vec<WorkPart>),
    /// Of an Instance.
    Instance(Vec<InstancePart>),
    /// Of an Item.
    Item(Vec<ItemPart>),
}

impl Parts {
    /// Whether nothing differs.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        match self {
            Self::Hub(parts) => parts.is_empty(),
            Self::Work(parts) => parts.is_empty(),
            Self::Instance(parts) => parts.is_empty(),
            Self::Item(parts) => parts.is_empty(),
        }
    }
}

/// The parts among `parts` whose flag says that they differ.
fn differing<P: Copy>(parts: &[(P, bool)]) -> Vec<P> {
    parts
        .iter()
        .filter(|(_, differs)| *differs)
        .map(|(part, _)| *part)
        .collect()
}

/// A contribution without what a renaming of its agent changes (item 9).
fn contribution_key(
    contribution: &ContributionImage,
) -> (
    i64,
    &Option<String>,
    &Option<String>,
    bool,
    &[AuthorityLink],
) {
    (
        contribution.agent.id.0,
        &contribution.role,
        &contribution.role_term,
        contribution.primary,
        &contribution.identifiers,
    )
}

/// A subject without what a renaming of it changes (item 9).
fn subject_key(subject: &SubjectImage) -> (i64, &[AuthorityLink]) {
    (subject.id.0, &subject.identifiers)
}

/// The parts in which two images of a Work differ, other than its Hub, which a merge moves by
/// a rule of its own.
#[must_use]
pub fn work_parts(one: &WorkImage, other: &WorkImage) -> Vec<WorkPart> {
    differing(&[
        (
            WorkPart::Title,
            (&one.title, one.nonsort) != (&other.title, other.nonsort),
        ),
        (
            WorkPart::Classification,
            (&one.classification, &one.classification_scheme)
                != (&other.classification, &other.classification_scheme),
        ),
        (WorkPart::Summary, one.summary != other.summary),
        (WorkPart::Audience, one.audience != other.audience),
        (WorkPart::Languages, one.languages != other.languages),
        (
            WorkPart::Contributions,
            !one.contributions
                .iter()
                .map(contribution_key)
                .eq(other.contributions.iter().map(contribution_key)),
        ),
        (
            WorkPart::Subjects,
            !one.subjects
                .iter()
                .map(subject_key)
                .eq(other.subjects.iter().map(subject_key)),
        ),
        (WorkPart::Relations, one.relations != other.relations),
        (WorkPart::Description, one.description != other.description),
    ])
}

/// The parts in which two images of an Instance differ.
#[must_use]
pub fn instance_parts(one: &InstanceImage, other: &InstanceImage) -> Vec<InstancePart> {
    differing(&[
        (
            InstancePart::Title,
            (&one.title, one.nonsort) != (&other.title, other.nonsort),
        ),
        (InstancePart::Edition, one.edition != other.edition),
        (InstancePart::Place, one.place != other.place),
        (InstancePart::Publisher, one.publisher != other.publisher),
        (InstancePart::Date, one.date != other.date),
        (InstancePart::Extent, one.extent != other.extent),
        (InstancePart::Series, one.series != other.series),
        (
            InstancePart::OpacHidden,
            one.opac_hidden != other.opac_hidden,
        ),
        (
            InstancePart::Identifiers,
            one.identifiers != other.identifiers,
        ),
        (InstancePart::Notes, one.notes != other.notes),
        (
            InstancePart::Contributions,
            !one.contributions
                .iter()
                .map(contribution_key)
                .eq(other.contributions.iter().map(contribution_key)),
        ),
        (
            InstancePart::Places,
            !one.places
                .iter()
                .map(subject_key)
                .eq(other.places.iter().map(subject_key)),
        ),
        (
            InstancePart::Description,
            one.description != other.description,
        ),
    ])
}

/// The parts in which two images of an Item differ.
#[must_use]
pub fn item_parts(one: &ItemImage, other: &ItemImage) -> Vec<ItemPart> {
    let shelf = |item: &ItemImage| {
        (
            item.home_branch.id,
            item.sublocation.as_ref().map(|named| named.id),
            item.collection.as_ref().map(|named| named.id),
        )
    };
    differing(&[
        (ItemPart::Barcode, one.barcode != other.barcode),
        (
            ItemPart::InventoryNumber,
            one.inventory_number != other.inventory_number,
        ),
        (ItemPart::Shelf, shelf(one) != shelf(other)),
        (
            ItemPart::HoldingBranch,
            one.holding_branch.id != other.holding_branch.id,
        ),
        (ItemPart::Policy, one.policy.id != other.policy.id),
        (ItemPart::CallNumber, one.call_number != other.call_number),
        (ItemPart::CopyNumber, one.copy_number != other.copy_number),
        (ItemPart::Price, one.price != other.price),
        (
            ItemPart::ReplacementPrice,
            one.replacement_price != other.replacement_price,
        ),
        (ItemPart::Description, one.description != other.description),
    ])
}

fn hub_parts(one: &HubImage, other: &HubImage) -> Vec<()> {
    differing(&[((), one.description != other.description)])
}

/// The parts in which two images of one block differ; `None` for images of different
/// kinds.
#[must_use]
pub fn parts(one: &EntityImage, other: &EntityImage) -> Option<Parts> {
    Some(match (one, other) {
        (EntityImage::Hub(one), EntityImage::Hub(other)) => Parts::Hub(hub_parts(one, other)),
        (EntityImage::Work(one), EntityImage::Work(other)) => {
            let mut parts = work_parts(one, other);
            if one.hub != other.hub {
                parts.push(WorkPart::Hub);
            }
            Parts::Work(parts)
        }
        (EntityImage::Instance(one), EntityImage::Instance(other)) => {
            Parts::Instance(instance_parts(one, other))
        }
        (EntityImage::Item(one), EntityImage::Item(other)) => Parts::Item(item_parts(one, other)),
        _ => return None,
    })
}

/// What undoing a save writes in a block that is now as `now` says: the parts the save
/// changed; `None` when one of them has changed since (items 8 and 9).
#[must_use]
pub fn to_undo(before: &EntityImage, after: &EntityImage, now: &EntityImage) -> Option<Parts> {
    /// `changed`, when none of it is in `since`.
    fn apart<P: PartialEq>(changed: Vec<P>, since: &[P]) -> Option<Vec<P>> {
        (!changed.iter().any(|part| since.contains(part))).then_some(changed)
    }
    Some(match (parts(before, after)?, parts(after, now)?) {
        (Parts::Hub(changed), Parts::Hub(since)) => Parts::Hub(apart(changed, &since)?),
        (Parts::Work(changed), Parts::Work(since)) => Parts::Work(apart(changed, &since)?),
        (Parts::Instance(changed), Parts::Instance(since)) => {
            Parts::Instance(apart(changed, &since)?)
        }
        (Parts::Item(mut changed), Parts::Item(since)) => {
            // Where the desk has taken the Item since is where it is (item 8).
            if since.contains(&ItemPart::HoldingBranch) {
                changed.retain(|part| *part != ItemPart::HoldingBranch);
                if changed.is_empty() {
                    return None;
                }
            }
            Parts::Item(apart(changed, &since)?)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{BranchId, PolicyId};
    use elzevir_domain::statement::Description;

    use super::*;
    use crate::catalog::ItemStatus;
    use crate::entity_image::Named;
    use crate::items::{ItemFields, ItemRow, ItemsUpdate};

    fn named<Id>(id: Id) -> Named<Id> {
        Named {
            id,
            name: String::new(),
        }
    }

    fn item(call_number: &str, holding: i64) -> EntityImage {
        EntityImage::Item(Box::new(ItemImage {
            id: ItemId(4),
            row_version: 1,
            instance: InstanceId(3),
            barcode: None,
            inventory_number: None,
            home_branch: named(BranchId(1)),
            holding_branch: named(BranchId(holding)),
            policy: named(PolicyId(1)),
            call_number: Some(call_number.to_owned()),
            copy_number: None,
            sublocation: None,
            passing: None,
            collection: None,
            status: ItemStatus::default(),
            lost_on: None,
            damaged_on: None,
            withdrawn_on: None,
            price: None,
            replacement_price: None,
            acquired_on: None,
            came_from: None,
            replacement_price_on: None,
            last_seen: None,
            numbering: None,
            description: Description::default(),
            identities: Vec::new(),
            issue: None,
            order_line: None,
            label_batches: Vec::new(),
            course_rules: Vec::new(),
            taken: Vec::new(),
            source: None,
        }))
    }

    #[test]
    fn only_what_the_save_changed_goes_back_and_only_while_it_is_as_the_save_left_it() {
        let (before, after) = (item("1", 1), item("2", 1));
        let undo = |now: &EntityImage| to_undo(&before, &after, now);
        assert_eq!(undo(&after), Some(Parts::Item(vec![ItemPart::CallNumber])));
        // The desk moved the Item: not a part the save wrote.
        assert_eq!(
            undo(&item("2", 9)),
            Some(Parts::Item(vec![ItemPart::CallNumber]))
        );
        assert_eq!(undo(&item("3", 1)), None);
    }

    #[test]
    fn where_the_desk_took_the_item_is_where_it_stays() {
        let (before, after) = (item("1", 1), item("2", 2));
        assert_eq!(
            to_undo(&before, &after, &item("2", 9)),
            Some(Parts::Item(vec![ItemPart::CallNumber]))
        );
        // Nothing else to write back.
        let (before, after) = (item("1", 1), item("1", 2));
        assert_eq!(to_undo(&before, &after, &item("1", 9)), None);
        assert_eq!(
            to_undo(&before, &after, &after),
            Some(Parts::Item(vec![ItemPart::HoldingBranch]))
        );
    }

    #[test]
    fn a_grid_saves_its_items_and_a_command_that_is_no_save_has_no_blocks() {
        let fields = ItemFields {
            barcode: None,
            inventory_number: None,
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: None,
            location: None,
            collection: None,
            copy_number: None,
            price: None,
        };
        let row = |id: Option<i64>| ItemRow {
            id: id.map(ItemId),
            fields: fields.clone(),
            replacement_price: crate::items::ReplacementPrice::Kept,
        };
        let grid = CatalogCommand::SaveItems(Box::new(ItemsUpdate {
            instance: InstanceId(3),
            row_version: 1,
            rows: vec![row(Some(4)), row(None)],
            automatic: None,
        }));
        assert_eq!(saved_blocks(&grid), Some(vec![block(EntityKind::Item, 4)]));
        let hub = CatalogCommand::CreateHub {
            title: "Dom Casmurro".to_owned(),
        };
        assert_eq!(saved_blocks(&hub), None);
    }

    fn name(heading: &str, variants: &[&str]) -> AuthorityName {
        AuthorityName {
            heading: heading.to_owned(),
            parts: Vec::new(),
            variants: variants.iter().map(|form| (*form).to_owned()).collect(),
            search_terms: Vec::new(),
            identifiers: Vec::new(),
        }
    }

    #[test]
    fn undoing_gives_back_the_terms_and_identifiers_the_save_changed_and_no_other() {
        let terms = |terms: &[&str]| -> Vec<String> {
            terms.iter().map(|term| (*term).to_owned()).collect()
        };
        assert_eq!(
            list_to_undo(
                &terms(&["b", "a"]),
                &terms(&["a", "b"]),
                &terms(&["a", "b"])
            ),
            terms(&["b", "a"]),
            "the order it had"
        );
        assert_eq!(
            list_to_undo(
                &terms(&["taken", "a"]),
                &terms(&["a", "given"]),
                &terms(&["a", "given", "since"])
            ),
            terms(&["taken", "a", "since"])
        );
    }

    #[test]
    fn a_name_kept_before_there_were_terms_and_identifiers_is_read() {
        let text = format!(
            r#"{{"format":{FORMAT},"name":{{"heading":"Silva, Ana","parts":[],"variants":[]}}}}"#
        );
        assert_eq!(AuthorityName::decode(&text), Ok(name("Silva, Ana", &[])));
    }

    #[test]
    fn undoing_a_renaming_takes_back_the_variant_form_it_created_and_no_other() {
        let before = name("Silva, Ana", &["Silva, A."]);
        let after = name("Silva, Anna", &["Silva, A.", "Silva, Ana"]);
        assert_eq!(
            name_to_undo(&before, &after, &after),
            Some(before.clone()),
            "the heading it had is not a variant form of itself"
        );
        let now = name("Silva, Anna", &["Silva, A.", "Silva, Ana", "Sylva, Anna"]);
        assert_eq!(
            name_to_undo(&before, &after, &now),
            Some(name("Silva, Ana", &["Silva, A.", "Sylva, Anna"])),
            "a merge since gave it another form, which stays"
        );
    }

    #[test]
    fn undoing_a_renaming_to_a_variant_form_gives_the_form_back_in_its_place() {
        let before = name("Silva, Anna", &["Silva, Ana", "Silva, A."]);
        let after = name("Silva, Ana", &["Silva, A.", "Silva, Anna"]);
        assert_eq!(name_to_undo(&before, &after, &after), Some(before.clone()));
        let forgotten = name("Silva, Ana", &["Silva, A."]);
        assert_eq!(
            name_to_undo(&before, &forgotten, &forgotten),
            Some(before),
            "the correction may forget the old form"
        );
    }

    #[test]
    fn a_heading_that_changed_since_does_not_go_back() {
        let before = name("Silva, Ana", &[]);
        let after = name("Silva, Anna", &[]);
        assert_eq!(name_to_undo(&before, &after, &name("Silva, A.", &[])), None);
    }

    #[test]
    fn a_kept_name_of_a_newer_format_is_refused() {
        let kept = name("Silva, Ana", &["Silva, A."]);
        let text = kept.encode().unwrap();
        assert_eq!(AuthorityName::decode(&text), Ok(kept));
        let newer = text.replace(&format!("\"format\":{FORMAT}"), "\"format\":99");
        assert_eq!(
            AuthorityName::decode(&newer),
            Err(ImageError::Newer { found: 99 })
        );
    }
}
