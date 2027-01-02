// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's stock rotation and its limits of Items by library, read for the migration
//! (docs/specs/circulation/rotation.md, items 25 and 26).

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::circulation::barcodes;
use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaItem, KohaPlan, number, text};
use crate::rotations::{MAX_ITEM_LIMIT, MAX_ROTATION_NAME, MAX_ROTATION_NOTE};

/// Most Items, or limits, in one write command.
pub const ROTATING_PER_COMMAND: usize = 500;

/// A stage (`stockrotationstages`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaStage {
    /// `branchcode_id`.
    pub branch: String,
    /// `duration`, between 1 and the most days of a stage.
    pub days: u16,
}

/// An Item on a rotation (`stockrotationitems`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRotatingItem {
    /// The Item.
    pub item: KohaItem,
    /// The place of its stage among those of the rotation, from zero.
    pub stage: usize,
    /// The day its last move by the rotation arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Date>,
    /// `indemand`.
    pub longer: bool,
}

/// A rotation (`stockrotationrotas`) with its stages and Items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRotation {
    /// `title`.
    pub name: String,
    /// `description`.
    pub note: String,
    /// `cyclical`.
    pub starts_again: bool,
    /// `active`.
    pub on: bool,
    /// The stages, in order.
    pub stages: Vec<KohaStage>,
    /// The Items.
    pub items: Vec<KohaRotatingItem>,
}

/// A limit of Items (`library_float_limits`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaItemLimit {
    /// `itemtype`, a policy in the Elzevir.
    pub item_type: String,
    /// `branchcode`.
    pub branch: String,
    /// `float_limit`.
    pub most: u32,
}

/// One write of rotations and limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRotationsBatch {
    /// The rotations, each with a part of its Items.
    pub rotations: Vec<KohaRotation>,
    /// The limits.
    pub limits: Vec<KohaItemLimit>,
    /// The day of the switch, when the days of an Item start that no move of Koha brought to
    /// where it stands.
    pub today: Date,
}

impl KohaRotationsBatch {
    /// How many rows it writes.
    #[must_use]
    pub fn len(&self) -> usize {
        let items: usize = self.rotations.iter().map(|one| one.items.len()).sum();
        self.rotations.len() + items + self.limits.len()
    }

    /// Whether it writes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What a write of them did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaRotationsMigrated {
    /// Rotations added.
    pub rotations: usize,
    /// Rotations left out: none of their stages is at a branch that came.
    pub rotations_left: usize,
    /// Stages left out: their branch did not come.
    pub stages_left: usize,
    /// Items added.
    pub items: usize,
    /// Items left out: they, or their stage, did not come.
    pub items_left: usize,
    /// Limits added.
    pub limits: usize,
    /// Limits left out: their item type or their branch did not come.
    pub limits_left: usize,
}

impl KohaRotationsMigrated {
    /// Adds what another write did.
    pub const fn add(&mut self, other: Self) {
        self.rotations += other.rotations;
        self.rotations_left += other.rotations_left;
        self.stages_left += other.stages_left;
        self.items += other.items;
        self.items_left += other.items_left;
        self.limits += other.limits;
        self.limits_left += other.limits_left;
    }
}

/// The rotations and the limits of a Koha.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaRotations {
    /// `StockRotation`.
    pub used: bool,
    /// The rotations, by number.
    pub rotations: Vec<KohaRotation>,
    /// The limits.
    pub limits: Vec<KohaItemLimit>,
}

/// Reads the rotations and the limits into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let arrived = arrivals(rows(Table::Transfers));
    let barcodes = barcodes(tables);
    let mut stages: BTreeMap<u64, Vec<(u64, u64, KohaStage)>> = BTreeMap::new();
    for row in rows(Table::RotationStages) {
        let Some((rotation, stage)) = stage(row) else {
            continue;
        };
        stages.entry(rotation).or_default().push(stage);
    }
    let mut places: BTreeMap<u64, (u64, usize)> = BTreeMap::new();
    for (rotation, stages) in &mut stages {
        stages.sort_by_key(|(place, id, _)| (*place, *id));
        for (at, (_, id, _)) in stages.iter().enumerate() {
            places.insert(*id, (*rotation, at));
        }
    }
    let mut items: BTreeMap<u64, Vec<KohaRotatingItem>> = BTreeMap::new();
    for row in rows(Table::RotationItems) {
        let named = |column| number(text(row, column).as_deref());
        let (Some(itemnumber), Some((rotation, stage))) = (
            named("itemnumber_id"),
            named("stage_id").and_then(|id| places.get(&id)),
        ) else {
            continue;
        };
        // One just put on the rotation goes to its first stage, whatever move an older
        // rotation made of it. Koha: Koha::StockRotationItem::advance.
        let fresh = is_on(row, "fresh");
        items.entry(*rotation).or_default().push(KohaRotatingItem {
            item: KohaItem {
                itemnumber,
                barcode: barcodes.get(&itemnumber).cloned(),
            },
            stage: if fresh { 0 } else { *stage },
            since: (arrived.get(&itemnumber).copied()).filter(|_| !fresh),
            longer: is_on(row, "indemand"),
        });
    }
    let rotations = rows(Table::Rotations)
        .iter()
        .filter_map(|row| {
            let id = number(text(row, "rota_id").as_deref())?;
            let stages = stages.remove(&id).unwrap_or_default();
            Some(KohaRotation {
                name: line(&text(row, "title")?, MAX_ROTATION_NAME),
                note: (text(row, "description").unwrap_or_default().trim())
                    .chars()
                    .take(MAX_ROTATION_NOTE)
                    .collect(),
                starts_again: is_on(row, "cyclical"),
                on: is_on(row, "active"),
                stages: stages.into_iter().map(|(_, _, stage)| stage).collect(),
                items: items.remove(&id).unwrap_or_default(),
            })
        })
        .filter(|rotation| !rotation.name.is_empty())
        .collect();
    plan.rotations = KohaRotations {
        used: preference(tables, "StockRotation").as_deref() == Some("1"),
        rotations,
        limits: rows(Table::ItemLimits).iter().filter_map(limit).collect(),
    };
}

fn is_on(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value != "0")
}

/// A name of one line, as long as it may be.
fn line(name: &str, most: usize) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").chars().take(most).collect()
}

/// The rotation of a stage, its place and number, and the stage.
fn stage(row: &Row) -> Option<(u64, (u64, u64, KohaStage))> {
    let named = |column| number(text(row, column).as_deref());
    let days = named("duration").unwrap_or(1).max(1);
    let most = elzevir_domain::rotation::MAX_STAGE_DAYS;
    Some((
        named("rota_id")?,
        (
            named("position").unwrap_or(0),
            named("stage_id")?,
            KohaStage {
                branch: text(row, "branchcode_id")?,
                days: u16::try_from(days).unwrap_or(most).min(most),
            },
        ),
    ))
}

/// The day each Item last arrived by its rotation.
///
/// Koha: `Koha::StockRotationItem::needs_advancing`
fn arrivals(rows: &[Row]) -> BTreeMap<u64, Date> {
    let mut latest: BTreeMap<u64, Date> = BTreeMap::new();
    for row in rows {
        let (Some(item), Some(day), Some("StockrotationAdvance")) = (
            number(text(row, "itemnumber").as_deref()),
            super::date(text(row, "datearrived").as_deref()),
            text(row, "reason").as_deref(),
        ) else {
            continue;
        };
        let kept = latest.entry(item).or_insert(day);
        *kept = day.max(*kept);
    }
    latest
}

/// A limit; one with no number is none, as in Koha, and zero is a limit.
fn limit(row: &Row) -> Option<KohaItemLimit> {
    let most: u64 = text(row, "float_limit")?.parse().ok()?;
    Some(KohaItemLimit {
        item_type: text(row, "itemtype")?,
        branch: text(row, "branchcode")?,
        most: u32::try_from(most)
            .unwrap_or(MAX_ITEM_LIMIT)
            .min(MAX_ITEM_LIMIT),
    })
}

impl KohaPlan {
    /// The writes of the rotations and of the limits, at most [`ROTATING_PER_COMMAND`] Items or
    /// limits each. A rotation goes with each part of its Items.
    #[must_use]
    pub fn rotation_batches(&self, today: Date) -> Vec<KohaRotationsBatch> {
        let batch = |rotations, limits| KohaRotationsBatch {
            rotations,
            limits,
            today,
        };
        let mut batches = Vec::new();
        for rotation in &self.rotations.rotations {
            let part = |items: &[KohaRotatingItem]| KohaRotation {
                items: items.to_vec(),
                ..rotation.clone()
            };
            let parts = rotation.items.chunks(ROTATING_PER_COMMAND);
            batches.extend(parts.map(|items| batch(vec![part(items)], Vec::new())));
            if rotation.items.is_empty() {
                batches.push(batch(vec![part(&[])], Vec::new()));
            }
        }
        let limits = self.rotations.limits.chunks(ROTATING_PER_COMMAND);
        batches.extend(limits.map(|limits| batch(Vec::new(), limits.to_vec())));
        batches
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;

    const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('StockRotation','1');
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20));
INSERT INTO `items` VALUES (100,1,'A100'),(101,1,'A101'),(103,1,'A103');
CREATE TABLE `stockrotationrotas` (`rota_id` int, `title` varchar(100), `description` text,
  `cyclical` tinyint(1), `active` tinyint(1));
INSERT INTO `stockrotationrotas` VALUES (1,'Large  print','Twice a year',1,1),(2,'Empty','',0,0);
CREATE TABLE `stockrotationstages` (`stage_id` int, `position` int, `rota_id` int,
  `branchcode_id` varchar(10), `duration` int);
INSERT INTO `stockrotationstages` VALUES (7,2,1,'NRT',0),(8,1,1,'CTR',90);
CREATE TABLE `stockrotationitems` (`itemnumber_id` int, `stage_id` int, `indemand` tinyint(1),
  `fresh` tinyint(1));
INSERT INTO `stockrotationitems` VALUES (100,8,1,0),(101,7,0,0),(102,99,0,0),(103,7,0,1);
CREATE TABLE `branchtransfers` (`branchtransfer_id` int, `itemnumber` int,
  `daterequested` timestamp, `datesent` datetime, `frombranch` varchar(10),
  `datearrived` datetime, `datecancelled` datetime, `tobranch` varchar(10), `reason` varchar(40));
INSERT INTO `branchtransfers` VALUES
  (1,100,'2026-10-01 12:00:00','2026-10-01 12:00:00','NRT','2026-10-02 12:00:00',NULL,'CTR',
   'StockrotationAdvance'),
  (2,100,'2026-10-05 12:00:00','2026-10-05 12:00:00','NRT','2026-10-06 12:00:00',NULL,'CTR',
   'Manual'),
  (3,103,'2026-09-05 12:00:00','2026-09-05 12:00:00','NRT','2026-09-06 12:00:00',NULL,'CTR',
   'StockrotationAdvance');
CREATE TABLE `library_float_limits` (`branchcode` varchar(10), `itemtype` varchar(10),
  `float_limit` int);
INSERT INTO `library_float_limits` VALUES ('CTR','BK',40),('NRT','BK',NULL),('NRT','DVD',0);
";

    fn plan() -> KohaPlan {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        super::super::plan(DUMP.as_bytes(), date(2026, 12, 1), &zone).unwrap()
    }

    #[test]
    fn a_rotation_comes_with_its_stages_in_order_and_its_items() {
        let read = plan().rotations;
        assert!(read.used);
        let [large, empty] = read.rotations.as_slice() else {
            panic!("{:?}", read.rotations);
        };
        assert_eq!(
            (large.name.as_str(), large.note.as_str()),
            ("Large print", "Twice a year")
        );
        assert!(large.starts_again && large.on && !empty.on);
        let stages: Vec<_> = (large.stages.iter())
            .map(|stage| (stage.branch.as_str(), stage.days))
            .collect();
        // A stage of no days would send the Item on at once, for ever: it has one.
        assert_eq!(stages, [("CTR", 90), ("NRT", 1)]);
        let items: Vec<_> = (large.items.iter())
            .map(|one| {
                (
                    one.item.barcode.as_deref(),
                    one.stage,
                    one.since,
                    one.longer,
                )
            })
            .collect();
        // Only the moves of the rotation count, and an Item at no stage is not on one. The
        // last was just put there, so it starts, whatever an older rotation did with it.
        assert_eq!(
            items,
            [
                (Some("A100"), 0, Some(date(2026, 10, 2)), true),
                (Some("A101"), 1, None, false),
                (Some("A103"), 0, None, false),
            ]
        );
    }

    #[test]
    fn a_limit_with_no_number_is_none() {
        let read = plan().rotations;
        let limits: Vec<_> = (read.limits.iter())
            .map(|one| (one.branch.as_str(), one.item_type.as_str(), one.most))
            .collect();
        assert_eq!(limits, [("CTR", "BK", 40), ("NRT", "DVD", 0)]);
    }

    #[test]
    fn many_items_are_written_in_parts() {
        let mut plan = plan();
        let one = plan.rotations.rotations[0].items[0].clone();
        plan.rotations.rotations[0].items = vec![one; ROTATING_PER_COMMAND + 1];
        let parts: Vec<_> = (plan.rotation_batches(date(2026, 12, 1)).iter())
            .map(KohaRotationsBatch::len)
            .collect();
        assert_eq!(parts, [ROTATING_PER_COMMAND + 1, 2, 1, 2]);
    }
}
