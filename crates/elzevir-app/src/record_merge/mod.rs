// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging two records of the same resource, and undoing it
//! (docs/specs/catalog/record-merge.md; ADR 0026, decisions 7 to 12): the union of what the
//! two say, what the person decides, and what is kept to undo it.

mod kept;
mod preview;
mod titles;

use elzevir_domain::catalog::{BatchId, HubId, InstanceId, WorkId};
use elzevir_domain::statement::{
    Description, EntityKind, EntityRef, Statement, Value, check_description,
};
use serde::{Deserialize, Serialize};

use crate::block_deletion::{EmptiedAbove, Neighbor};
use crate::entity_image::{ExternalIdentity, InstanceImage, MatchKeyImage};
use crate::record_bin::Unfit;
use crate::undo::{InstancePart, WorkPart};

pub use kept::KeptMerge;
pub use preview::{Compared, Hindrance, MergePreview, Moves, Pair};
pub use titles::{
    HubManifest, HubMerge, LeftPlace, ListPlaces, RelatedBy, WorkConflict, WorkManifest, WorkMerge,
    hub_union, relations_renamed, work_conflicts, work_union,
};

/// `catalog.merge_instances`: the absorbed Instance goes into the kept one (item 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceMerge {
    /// The Instance that stays.
    pub kept: ReadInstance,
    /// The one that goes.
    pub absorbed: ReadInstance,
    /// The answer for each part in conflict (item 3).
    #[serde(default)]
    pub decisions: Vec<Decision>,
    /// What becomes of the Work left empty, and of its Hub; `None` when nobody was asked
    /// (item 4).
    #[serde(default)]
    pub emptied: Option<EmptiedAbove>,
}

/// A block and the version the person read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read<Id> {
    /// The block.
    pub id: Id,
    /// Its `row_version`.
    pub version: i64,
}

/// An Instance and the version the person read.
pub type ReadInstance = Read<InstanceId>;

impl Read<InstanceId> {
    /// The Instance, among the entities.
    #[must_use]
    pub const fn entity(&self) -> EntityRef {
        entity(EntityKind::Instance, self.id.0)
    }
}

impl Read<WorkId> {
    /// The Work, among the entities.
    #[must_use]
    pub const fn entity(&self) -> EntityRef {
        entity(EntityKind::Work, self.id.0)
    }
}

impl Read<HubId> {
    /// The Hub, among the entities.
    #[must_use]
    pub const fn entity(&self) -> EntityRef {
        entity(EntityKind::Hub, self.id.0)
    }
}

const fn entity(entity: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity, id }
}

/// Which of the two has the value that stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The record that stays.
    Kept,
    /// The record that goes.
    Absorbed,
}

/// The answer for one part in conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision<Part = InstancePart> {
    /// The part.
    pub part: Part,
    /// Whose value stays.
    pub side: Side,
}

/// `catalog.undo_merge`: the merge of this batch is undone, whole (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoMerge {
    /// The batch of the merge.
    pub batch: BatchId,
}

/// The property that describes the record and not the resource: the kept record's stays
/// alone (item 2).
const OF_THE_RECORD: &str = "adminMetadata";

/// The parts that hold one value and in which the two say different things (item 2).
#[must_use]
pub fn conflicts(kept: &InstanceImage, absorbed: &InstanceImage) -> Vec<InstancePart> {
    let apart = |one: &Option<String>, other: &Option<String>| {
        one.is_some() && other.is_some() && one != other
    };
    [
        (InstancePart::Title, kept.title != absorbed.title),
        (
            InstancePart::Edition,
            apart(&kept.edition, &absorbed.edition),
        ),
        (InstancePart::Place, apart(&kept.place, &absorbed.place)),
        (
            InstancePart::Publisher,
            apart(&kept.publisher, &absorbed.publisher),
        ),
        (InstancePart::Date, apart(&kept.date, &absorbed.date)),
        (InstancePart::Extent, apart(&kept.extent, &absorbed.extent)),
        (InstancePart::Series, apart(&kept.series, &absorbed.series)),
        (
            InstancePart::OpacHidden,
            kept.opac_hidden != absorbed.opac_hidden,
        ),
    ]
    .into_iter()
    .filter_map(|(part, differs)| differs.then_some(part))
    .collect()
}

/// The kept Instance with what the absorbed one adds to its description (items 2 and 3).
///
/// # Errors
/// [`MergeRefusal::Undecided`] with every conflict without an answer, and
/// [`MergeRefusal::TooMuch`] when the union is more than one record holds.
pub fn union(
    kept: &InstanceImage,
    absorbed: &InstanceImage,
    decisions: &[Decision],
) -> Result<InstanceImage, MergeRefusal> {
    let answer = |part| {
        decisions
            .iter()
            .find(|decision| decision.part == part)
            .map(|decision| decision.side)
    };
    let conflicts = conflicts(kept, absorbed);
    let undecided: Vec<InstancePart> = conflicts
        .iter()
        .copied()
        .filter(|part| answer(*part).is_none())
        .collect();
    if !undecided.is_empty() {
        return Err(MergeRefusal::Undecided(undecided));
    }
    let takes = |part| conflicts.contains(&part) && answer(part) == Some(Side::Absorbed);
    let one = |part, kept: &Option<String>, absorbed: &Option<String>| {
        if takes(part) || kept.is_none() {
            absorbed.clone()
        } else {
            kept.clone()
        }
    };
    let mut merged = kept.clone();
    if takes(InstancePart::Title) {
        merged.title.clone_from(&absorbed.title);
        merged.nonsort = absorbed.nonsort;
    } else if kept.title == absorbed.title {
        merged.nonsort = kept.nonsort.or(absorbed.nonsort);
    }
    merged.edition = one(InstancePart::Edition, &kept.edition, &absorbed.edition);
    merged.place = one(InstancePart::Place, &kept.place, &absorbed.place);
    merged.publisher = one(
        InstancePart::Publisher,
        &kept.publisher,
        &absorbed.publisher,
    );
    merged.date = one(InstancePart::Date, &kept.date, &absorbed.date);
    merged.extent = one(InstancePart::Extent, &kept.extent, &absorbed.extent);
    merged.series = one(InstancePart::Series, &kept.series, &absorbed.series);
    if takes(InstancePart::OpacHidden) {
        merged.opac_hidden = absorbed.opac_hidden;
    }
    add(
        &mut merged.identifiers,
        &absorbed.identifiers,
        |one, other| one.kind == other.kind && one.value == other.value,
    );
    add(&mut merged.notes, &absorbed.notes, |one, other| {
        one.kind == other.kind && one.text == other.text
    });
    add(
        &mut merged.contributions,
        &absorbed.contributions,
        |one, other| {
            (one.agent.id, &one.role, &one.role_term)
                == (other.agent.id, &other.role, &other.role_term)
        },
    );
    add(&mut merged.places, &absorbed.places, |one, other| {
        one.id == other.id
    });
    // What it said of itself it says of the one that stays.
    let of_itself = renamed(
        &absorbed.description,
        entity(EntityKind::Instance, absorbed.id.0),
        entity(EntityKind::Instance, kept.id.0),
    );
    merged.description = described(
        &kept.description,
        of_itself.as_ref().unwrap_or(&absorbed.description),
    );
    let subject = EntityKind::Instance;
    let fits = check_description(subject, &merged.description).is_ok();
    // What each of the two holds was checked when it was written: only the sum can fail.
    if fits {
        Ok(merged)
    } else {
        Err(MergeRefusal::TooMuch)
    }
}

fn add<T: Clone>(into: &mut Vec<T>, from: &[T], same: impl Fn(&T, &T) -> bool) {
    for value in from {
        if !into.iter().any(|has| same(has, value)) {
            into.push(value.clone());
        }
    }
}

fn described(kept: &Description, absorbed: &Description) -> Description {
    let mut merged = kept.clone();
    add(&mut merged.classes, &absorbed.classes, PartialEq::eq);
    let of_the_resource: Vec<Statement> = absorbed
        .statements
        .iter()
        .filter(|statement| statement.property != OF_THE_RECORD)
        .cloned()
        .collect();
    add(&mut merged.statements, &of_the_resource, PartialEq::eq);
    merged
}

/// `description` naming `to` where it named `from`, each statement once (item 5); `None`
/// when it did not name it.
#[must_use]
pub fn renamed(description: &Description, from: EntityRef, to: EntityRef) -> Option<Description> {
    fn level(statements: &[Statement], from: EntityRef, to: EntityRef) -> (Vec<Statement>, bool) {
        let mut out: Vec<Statement> = Vec::with_capacity(statements.len());
        let mut found = false;
        for statement in statements {
            let mut statement = statement.clone();
            let mut here = false;
            match &mut statement.value {
                Value::Entity(named) if *named == from => {
                    *named = to;
                    here = true;
                }
                Value::Resource(resource) => {
                    let (inner, changed) = level(&resource.statements, from, to);
                    resource.statements = inner;
                    here = changed;
                }
                _ => {}
            }
            found |= here;
            // One that already said it stays, and this one is not said twice.
            if here && (out.contains(&statement) || statements.contains(&statement)) {
                continue;
            }
            out.push(statement);
        }
        (out, found)
    }
    let (statements, found) = level(&description.statements, from, to);
    found.then(|| Description {
        classes: description.classes.clone(),
        statements,
    })
}

/// The number of the format of a manifest this build writes, as [`crate::entity_image::FORMAT`].
pub const FORMAT: u32 = 1;

/// What a merge changed, kept to undo it (item 13). Holds are named by number only: there
/// is nothing of a patron here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The format.
    pub format: u32,
    /// The kept Instance before the merge.
    pub before: InstanceImage,
    /// The kept Instance after it.
    pub after: InstanceImage,
    /// The rows that moved.
    pub moved: Moved,
    /// The hold queue of the two records as it was.
    pub queue: Vec<QueuedHold>,
    /// The other entities that named the absorbed record.
    pub named: Vec<NamedBy>,
}

/// The rows a merge moved from the absorbed Instance to the kept one, by number.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    /// Items.
    pub items: Vec<i64>,
    /// Subscriptions.
    pub subscriptions: Vec<i64>,
    /// Order lines, cancelled ones too.
    pub order_lines: Vec<i64>,
    /// Purchase suggestions.
    pub suggestions: Vec<i64>,
    /// Mistakes the public reported (docs/specs/opac/record-reports.md, item 9).
    #[serde(default)]
    pub reports: Vec<i64>,
    /// Titles of gifts and exchanges. A merge made before they existed moved none.
    #[serde(default)]
    pub gift_titles: Vec<i64>,
    /// Titles of packages of electronic resources. A merge made before they existed moved
    /// none.
    #[serde(default)]
    pub online_titles: Vec<i64>,
    /// Requests for the copy of an article. A merge made before they existed moved none.
    #[serde(default)]
    pub article_copies: Vec<i64>,
    /// Places in lists.
    pub list_entries: Vec<i64>,
    /// Entries of reading lists. A merge made before they existed moved none.
    #[serde(default)]
    pub reading_entries: Vec<i64>,
    /// Covers.
    pub covers: Vec<i64>,
    /// Whether the link to a cover moved.
    pub cover_link: bool,
    /// The deposit in the repository.
    pub deposit: Option<String>,
    /// The numbers it had in other systems.
    pub identities: Vec<ExternalIdentity>,
    /// The rows of the files it came from.
    pub source_rows: Vec<ExternalIdentity>,
    /// The match keys the kept one gained.
    pub match_keys: Vec<MatchKeyImage>,
    /// The origins of import the kept one gained.
    pub origins: Vec<String>,
}

/// A hold of one of the two records, as it was in its queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedHold {
    /// Its number.
    pub hold: i64,
    /// Whose it was.
    pub of: Side,
    /// Its place, 0 when it was out of the count.
    pub priority: i64,
}

/// Another entity whose statements named the absorbed record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedBy {
    /// The entity.
    pub subject: EntityRef,
    /// Its description before the merge.
    pub before: Description,
    /// Its description after it.
    pub after: Description,
}

/// What a merge did, for the answer and for who counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    /// The batch, by which it is undone.
    pub batch: BatchId,
    /// Its place in the log, by which the screens name it.
    pub entry: i64,
    /// The record that stayed.
    pub kept: EntityRef,
    /// The record that went.
    pub absorbed: EntityRef,
    /// The block the record that went was in: the Work of an Instance, the Hub of a Work.
    pub above: Option<EntityRef>,
    /// What was in it and moved: Items, Instances or Works.
    pub moved: Vec<EntityRef>,
    /// How many holds moved.
    pub holds: usize,
    /// The blocks above that went, left empty.
    pub emptied: Vec<EntityRef>,
    /// The other entities whose statements or relations name the kept record now.
    pub named: Vec<EntityRef>,
}

impl Merged {
    /// The entities whose History has the merge, but the Items (item 19).
    #[must_use]
    pub fn entities(&self) -> Vec<EntityRef> {
        let blocks = [self.kept, self.absorbed].into_iter().chain(self.above);
        in_history(blocks, [&self.moved, &self.emptied, &self.named])
    }
}

/// The Items among what moved.
#[must_use]
pub fn items(moved: &[EntityRef]) -> Vec<i64> {
    moved
        .iter()
        .filter(|entity| entity.entity == EntityKind::Item)
        .map(|entity| entity.id)
        .collect()
}

/// `blocks` and `others`, each once, but the Items.
fn in_history(
    blocks: impl Iterator<Item = EntityRef>,
    others: [&Vec<EntityRef>; 3],
) -> Vec<EntityRef> {
    let mut entities = Vec::new();
    for entity in blocks.chain(others.into_iter().flatten().copied()) {
        if entity.entity != EntityKind::Item && !entities.contains(&entity) {
            entities.push(entity);
        }
    }
    entities
}

/// What undoing a merge did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmerged {
    /// The batch.
    pub batch: BatchId,
    /// The record that had stayed.
    pub kept: EntityRef,
    /// The record that is back.
    pub absorbed: EntityRef,
    /// The block it is in.
    pub above: Option<EntityRef>,
    /// What is in it: Items, Instances or Works.
    pub moved: Vec<EntityRef>,
    /// The blocks above that are back.
    pub restored: Vec<EntityRef>,
    /// The other entities that name it again.
    pub named: Vec<EntityRef>,
    /// What the two said of something that is not in the catalog any more.
    pub unfit: Vec<Unfit>,
}

impl Unmerged {
    /// The entities whose History has the undoing, but the Items (item 19).
    #[must_use]
    pub fn entities(&self) -> Vec<EntityRef> {
        let blocks = [self.kept, self.absorbed].into_iter().chain(self.above);
        in_history(blocks, [&self.moved, &self.restored, &self.named])
    }
}

/// Why two records were not merged (items 3, 4 and 8 to 11).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MergeRefusal {
    /// It is the same record.
    #[error("a record is not merged with itself")]
    Same,
    /// These parts have two values and no answer.
    #[error("{} parts in conflict have no answer", .0.len())]
    Undecided(Vec<InstancePart>),
    /// These parts of two Works have two values and no answer.
    #[error("{} parts in conflict have no answer", .0.len())]
    UndecidedWork(Vec<WorkConflict>),
    /// The titles of two Hubs differ and nobody said which stays.
    #[error("the title in conflict has no answer")]
    UndecidedHub,
    /// The union has more classes or statements than one record holds.
    #[error("the two records have too many statements for one")]
    TooMuch,
    /// "Not the same" names more records than one command takes.
    #[error("more than {limit} records to tell apart at once")]
    TooManyApart {
        /// The most it takes.
        limit: usize,
    },
    /// One is the host or a part of the other, or names it.
    #[error("one of the records refers to the other")]
    Related,
    /// Both have a deposit in the repository.
    #[error("both records have a deposit in the repository")]
    BothDeposited,
    /// One of them has a book of a partner library (docs/specs/circulation/
    /// interlibrary-loan.md, item 33).
    #[error("one of the records is of a book of a partner library")]
    OfPartner,
    /// This Work, or Hub, would be left empty and nobody said what becomes of it.
    #[error("{:?} {} would be left empty", .0.entity, .0.id)]
    Emptied(EntityRef),
    /// The Work or Hub left empty cannot go: this block names it.
    #[error("the emptied block is named by another one")]
    EmptiedKept(Neighbor),
}

/// Why a merge was not undone (item 17).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UnmergeRefusal {
    /// There is no such merge.
    #[error("batch {} is not a merge", .0.0)]
    Unknown(BatchId),
    /// It was undone already.
    #[error("the merge of batch {} was undone already", .0.0)]
    Undone(BatchId),
    /// What it takes to undo it was deleted for good.
    #[error("the manifest of batch {} was deleted for good", .0.0)]
    Purged(BatchId),
    /// These stand in the way.
    #[error("{} things keep the merge", .0.len())]
    Kept(Vec<Standing>),
}

/// Something that stands in the way of undoing a merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// A part the merge changed has changed since.
    Changed(Vec<InstancePart>),
    /// A part of the kept Work the merge changed has changed since.
    WorkChanged(Vec<WorkPart>),
    /// The kept Work is in another Hub now.
    HubChanged,
    /// The title or the statements of the kept Hub have changed since.
    HubEdited,
    /// The kept record is not in the catalog.
    KeptGone(EntityRef),
    /// The kept record was absorbed by another, in this batch.
    KeptAbsorbed(BatchId),
    /// This Item, Instance or Work is in a third block.
    Elsewhere(EntityRef),
    /// This Item, Instance or Work is in the bin.
    InBin(EntityRef),
    /// This subscription is with a third record.
    Subscription(i64),
    /// This order line is with a third record.
    OrderLine(i64),
    /// This purchase suggestion is with a third record.
    Suggestion(i64),
    /// This title of a gift or an exchange is with a third record.
    GiftTitle(i64),
    /// The deposit is with a third record.
    Deposit,
    /// This hold waits for pickup, or is in transit, with an Item of the other record.
    Hold(i64),
    /// The statements or relations of this entity have changed since.
    Named(EntityRef),
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{IdentifierKind, NoteKind, WorkId};
    use elzevir_domain::statement::Resource;

    use super::*;
    use crate::catalog::{NewIdentifier, NewNote};

    fn image(id: i64, title: &str) -> InstanceImage {
        InstanceImage {
            id: InstanceId(id),
            row_version: 1,
            work: WorkId(1),
            title: title.to_owned(),
            nonsort: None,
            edition: None,
            place: None,
            publisher: None,
            date: None,
            extent: None,
            series: None,
            opac_hidden: false,
            identifiers: Vec::new(),
            notes: Vec::new(),
            contributions: Vec::new(),
            places: Vec::new(),
            description: Description::default(),
            linking_entries_read: true,
            match_keys: Vec::new(),
            origins: Vec::new(),
            identities: Vec::new(),
            source_rows: Vec::new(),
            source_record: None,
            original_record: None,
            covers: Vec::new(),
            cover_link: None,
            cover_lookup: None,
            cover_search: None,
            lists: Vec::new(),
            suggestions: Vec::new(),
            reading_entries: Vec::new(),
            online_titles: Vec::new(),
        }
    }

    fn literal(property: &str, text: &str) -> Statement {
        Statement {
            property: property.to_owned(),
            value: Value::Literal {
                text: text.to_owned(),
                language: None,
            },
        }
    }

    fn identifier(value: &str) -> NewIdentifier {
        NewIdentifier {
            kind: IdentifierKind::Isbn,
            value: value.to_owned(),
            qualifier: None,
        }
    }

    fn note(text: &str) -> NewNote {
        NewNote {
            visibility: None,
            kind: NoteKind::General,
            text: text.to_owned(),
        }
    }

    #[test]
    fn what_only_one_says_stays_and_what_repeats_is_said_once() {
        let mut kept = image(1, "Farol");
        kept.publisher = Some("Editora Fictícia".to_owned());
        kept.identifiers = vec![identifier("9786500000009")];
        kept.notes = vec![note("Inclui índice")];
        kept.description.classes = vec!["Print".to_owned()];
        kept.description.statements = vec![literal("dimensions", "21 cm")];
        let mut absorbed = image(2, "Farol");
        absorbed.publisher = Some("Editora Fictícia".to_owned());
        absorbed.date = Some("2020".to_owned());
        absorbed.identifiers = vec![identifier("9786500000009"), identifier("6500000001")];
        absorbed.notes = vec![note("Inclui índice"), note("Capa dura")];
        absorbed.description.classes = vec!["Print".to_owned(), "Tactile".to_owned()];
        absorbed.description.statements = vec![
            literal("dimensions", "21 cm"),
            literal("dimensions", "21 x 14 cm"),
        ];

        let merged = union(&kept, &absorbed, &[]).unwrap();
        assert_eq!(merged.id, InstanceId(1));
        assert_eq!(merged.date.as_deref(), Some("2020"));
        assert_eq!(merged.identifiers, absorbed.identifiers);
        assert_eq!(merged.notes, absorbed.notes);
        assert_eq!(merged.description, absorbed.description);
        assert_eq!(merged.publisher, kept.publisher);
    }

    #[test]
    fn a_conflict_waits_for_the_person_and_every_one_is_named() {
        let mut kept = image(1, "Farol");
        kept.date = Some("2019".to_owned());
        kept.edition = Some("2. ed.".to_owned());
        let mut absorbed = image(2, "O farol");
        absorbed.nonsort = Some(2);
        absorbed.date = Some("2020".to_owned());
        absorbed.opac_hidden = true;
        let all = vec![
            InstancePart::Title,
            InstancePart::Date,
            InstancePart::OpacHidden,
        ];
        assert_eq!(conflicts(&kept, &absorbed), all);
        assert_eq!(
            union(&kept, &absorbed, &[]),
            Err(MergeRefusal::Undecided(all))
        );
        let say = |part, side| Decision { part, side };
        let some = [
            say(InstancePart::Title, Side::Absorbed),
            say(InstancePart::Date, Side::Kept),
        ];
        assert_eq!(
            union(&kept, &absorbed, &some),
            Err(MergeRefusal::Undecided(vec![InstancePart::OpacHidden]))
        );
        let every = [some[0], some[1], say(InstancePart::OpacHidden, Side::Kept)];
        let merged = union(&kept, &absorbed, &every).unwrap();
        assert_eq!(
            (merged.title.as_str(), merged.nonsort),
            ("O farol", Some(2))
        );
        assert_eq!(merged.date.as_deref(), Some("2019"));
        assert_eq!(merged.edition.as_deref(), Some("2. ed."));
        assert!(!merged.opac_hidden);
    }

    #[test]
    fn the_record_s_own_metadata_is_not_added() {
        let admin = |number: &str| Statement {
            property: "adminMetadata".to_owned(),
            value: Value::Resource(Resource {
                class: "AdminMetadata".to_owned(),
                label: Some(number.to_owned()),
                statements: Vec::new(),
            }),
        };
        let mut kept = image(1, "Farol");
        kept.description.statements = vec![admin("1")];
        let mut absorbed = image(2, "Farol");
        absorbed.description.statements = vec![admin("2")];
        let merged = union(&kept, &absorbed, &[]).unwrap();
        assert_eq!(merged.description, kept.description);
    }

    #[test]
    fn a_statement_names_the_record_that_stayed_once() {
        let instance = |id| EntityRef {
            entity: EntityKind::Instance,
            id,
        };
        let names = |id| Statement {
            property: "references".to_owned(),
            value: Value::Entity(instance(id)),
        };
        let nested = |id| Statement {
            property: "relation".to_owned(),
            value: Value::Resource(Resource {
                class: "Relation".to_owned(),
                label: None,
                statements: vec![names(id)],
            }),
        };
        let description = |statements| Description {
            classes: Vec::new(),
            statements,
        };
        let one = renamed(
            &description(vec![names(2), nested(2), names(3)]),
            instance(2),
            instance(1),
        );
        assert_eq!(one, Some(description(vec![names(1), nested(1), names(3)])));
        for both in [vec![names(1), names(2)], vec![names(2), names(1)]] {
            let one = renamed(&description(both), instance(2), instance(1));
            assert_eq!(one, Some(description(vec![names(1)])));
        }
        assert_eq!(
            renamed(&description(vec![names(3)]), instance(2), instance(1)),
            None
        );
    }
}
