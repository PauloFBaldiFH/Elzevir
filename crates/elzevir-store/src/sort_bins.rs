// SPDX-License-Identifier: GPL-3.0-or-later
//! The bins of a sorter, on SQLite (docs/specs/circulation/sip2.md, items 49 to 52).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{KohaSortRule, KohaTest};
use elzevir_app::sip_terminals::{TerminalId, TerminalOutput, TerminalRefusal};
use elzevir_app::sort_bins::{
    ClassEnd, ClassNumber, KeptSortRule, MAX_SORT_RULES, SortRule, SortRuleCommand, SortRuleId,
    SortRuleRefusal, SortScope, SortTests, SortedItem, Test, bin_of,
};
use elzevir_domain::catalog::{BranchId, CollectionId, ItemId, PolicyId, SublocationId};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, named_params};

use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// What [`rule`] reads, in the order the rules are followed.
const SELECT: &str = "SELECT id, row_version, branch_id, terminal_id, bin, policy_is, policy_id,
        collection_is, collection_id, location_is, sublocation_id, home_is, home_branch,
        from_number, from_included, to_number, to_included
     FROM sip_sort_rules";

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const fn refused(refusal: TerminalRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::SipTerminals(refusal))
}

/// Applies a change of the rules.
pub(crate) fn apply(db: &Connection, command: &SortRuleCommand) -> Result<TerminalOutput, Failed> {
    match command {
        SortRuleCommand::Add(rule) => {
            let rule = checked(db, rule)?;
            let kept: i64 = db
                .query_row("SELECT count(*) FROM sip_sort_rules", [], |row| row.get(0))
                .map_err(storage)?;
            if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_SORT_RULES) {
                return Err(refused(TerminalRefusal::SortRule(SortRuleRefusal::TooMany)));
            }
            write(db, None, &rule).map_err(storage)?;
        }
        SortRuleCommand::Change {
            id,
            row_version,
            rule,
        } => {
            at_version(db, *id, *row_version)?;
            let rule = checked(db, rule)?;
            write(db, Some(*id), &rule).map_err(storage)?;
        }
        SortRuleCommand::Raise {
            id, row_version, ..
        } => {
            at_version(db, *id, *row_version)?;
            raise(db, *id).map_err(storage)?;
        }
        SortRuleCommand::Remove {
            id, row_version, ..
        } => {
            at_version(db, *id, *row_version)?;
            db.execute("DELETE FROM sip_sort_rules WHERE id = ?1", [id.0])
                .map_err(storage)?;
        }
    }
    Ok(TerminalOutput::SortRulesChanged)
}

fn at_version(db: &Connection, id: SortRuleId, expected: i64) -> Result<(), Failed> {
    let current: Option<i64> = db
        .query_row(
            "SELECT row_version FROM sip_sort_rules WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match current {
        None => Err(refused(TerminalRefusal::Gone)),
        Some(current) if current != expected => Err(refused(TerminalRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// `rule` as it is kept, when everything it names is still there.
fn checked(db: &Connection, rule: &SortRule) -> Result<SortRule, Failed> {
    let rule = rule.checked().map_err(refused)?;
    let (branch, terminal) = scope(rule.scope);
    let tests = &rule.tests;
    let named = [
        ("SELECT 1 FROM branches WHERE id = ?1", branch),
        ("SELECT 1 FROM sip_terminals WHERE id = ?1", terminal),
        (
            "SELECT 1 FROM circulation_policies WHERE id = ?1",
            tests.policy.map(|test| test.value.0),
        ),
        (
            "SELECT 1 FROM collections WHERE id = ?1",
            tests.collection.map(|test| test.value.0),
        ),
        (
            "SELECT 1 FROM sublocations WHERE id = ?1",
            tests.location.map(|test| test.value.0),
        ),
        (
            "SELECT 1 FROM branches WHERE id = ?1",
            tests.home.map(|test| test.value.0),
        ),
    ];
    for (sql, id) in named {
        let Some(id) = id else { continue };
        let found = db.query_row(sql, [id], |_| Ok(())).optional();
        if found.map_err(storage)?.is_none() {
            let gone = SortRuleRefusal::NamesGone;
            return Err(refused(TerminalRefusal::SortRule(gone)));
        }
    }
    Ok(rule)
}

const fn scope(scope: SortScope) -> (Option<i64>, Option<i64>) {
    match scope {
        SortScope::Branch(branch) => (Some(branch.0), None),
        SortScope::Terminal(terminal) => (None, Some(terminal.0)),
    }
}

/// Writes `rule` over `id`, in its place, or after the others.
fn write(db: &Connection, id: Option<SortRuleId>, rule: &SortRule) -> rusqlite::Result<()> {
    let (branch, terminal) = scope(rule.scope);
    let tests = &rule.tests;
    let number = |end: &Option<ClassEnd>| end.as_ref().map(|end| end.number.to_string());
    let included = |end: &Option<ClassEnd>| end.as_ref().map(|end| end.included);
    db.execute(
        "INSERT INTO sip_sort_rules (id, position, branch_id, terminal_id, bin, policy_is,
             policy_id, collection_is, collection_id, location_is, sublocation_id, home_is,
             home_branch, from_number, from_included, to_number, to_included)
         VALUES (:id, (SELECT coalesce(max(position), 0) + 1 FROM sip_sort_rules), :branch,
             :terminal, :bin, :policy_is, :policy, :collection_is, :collection, :location_is,
             :location, :home_is, :home, :from, :from_included, :to, :to_included)
         ON CONFLICT (id) DO UPDATE SET row_version = row_version + 1,
             branch_id = excluded.branch_id, terminal_id = excluded.terminal_id,
             bin = excluded.bin, policy_is = excluded.policy_is, policy_id = excluded.policy_id,
             collection_is = excluded.collection_is, collection_id = excluded.collection_id,
             location_is = excluded.location_is, sublocation_id = excluded.sublocation_id,
             home_is = excluded.home_is, home_branch = excluded.home_branch,
             from_number = excluded.from_number, from_included = excluded.from_included,
             to_number = excluded.to_number, to_included = excluded.to_included",
        named_params! {
            ":id": id.map(|id| id.0),
            ":branch": branch,
            ":terminal": terminal,
            ":bin": rule.bin,
            ":policy_is": tests.policy.map(|test| test.is),
            ":policy": tests.policy.map(|test| test.value.0),
            ":collection_is": tests.collection.map(|test| test.is),
            ":collection": tests.collection.map(|test| test.value.0),
            ":location_is": tests.location.map(|test| test.is),
            ":location": tests.location.map(|test| test.value.0),
            ":home_is": tests.home.map(|test| test.is),
            ":home": tests.home.map(|test| test.value.0),
            ":from": number(&tests.from),
            ":from_included": included(&tests.from),
            ":to": number(&tests.to),
            ":to_included": included(&tests.to),
        },
    )?;
    Ok(())
}

/// Changes places with the rule of the same terminals that comes before, if any.
fn raise(db: &Connection, id: SortRuleId) -> rusqlite::Result<()> {
    let before: Option<(i64, i64, i64)> = db
        .query_row(
            "SELECT before.id, before.position, this.position
             FROM sip_sort_rules this JOIN sip_sort_rules before
                 ON before.branch_id IS this.branch_id
                AND before.terminal_id IS this.terminal_id
                AND before.position < this.position
             WHERE this.id = ?1 ORDER BY before.position DESC LIMIT 1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if let Some((before, first, second)) = before {
        let mut put = db.prepare(
            "UPDATE sip_sort_rules SET position = ?2, row_version = row_version + 1
             WHERE id = ?1",
        )?;
        put.execute([before, second])?;
        put.execute([id.0, first])?;
    }
    Ok(())
}

fn rule(row: &Row<'_>) -> rusqlite::Result<KeptSortRule> {
    let end = |column: usize| -> rusqlite::Result<Option<ClassEnd>> {
        let Some(written) = row.get::<_, Option<String>>(column)? else {
            return Ok(None);
        };
        let number = ClassNumber::parse(&written).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
        })?;
        let included = row.get(column + 1)?;
        Ok(Some(ClassEnd { number, included }))
    };
    let scope = match row.get::<_, Option<i64>>(3)? {
        Some(terminal) => SortScope::Terminal(TerminalId(terminal)),
        None => SortScope::Branch(BranchId(row.get(2)?)),
    };
    Ok(KeptSortRule {
        id: SortRuleId(row.get(0)?),
        row_version: row.get(1)?,
        rule: SortRule {
            scope,
            bin: row.get(4)?,
            tests: SortTests {
                policy: test(row, 5, PolicyId)?,
                collection: test(row, 7, CollectionId)?,
                location: test(row, 9, SublocationId)?,
                home: test(row, 11, BranchId)?,
                from: end(13)?,
                to: end(15)?,
            },
        },
    })
}

fn test<T>(
    row: &Row<'_>,
    column: usize,
    id: impl Fn(i64) -> T,
) -> rusqlite::Result<Option<Test<T>>> {
    let is: Option<bool> = row.get(column)?;
    let value: Option<i64> = row.get(column + 1)?;
    Ok(is.zip(value).map(|(is, value)| Test {
        is,
        value: id(value),
    }))
}

/// Every rule, in the order they are followed.
pub(crate) fn rules(db: &Connection) -> rusqlite::Result<Vec<KeptSortRule>> {
    db.prepare_cached(&format!("{SELECT} ORDER BY position, id"))?
        .query_map([], rule)?
        .collect()
}

/// The bin of the sorter of `terminal`, at `branch`, that `item` falls in. The rules of the
/// terminal count alone when it has some.
pub(crate) fn bin(
    db: &Connection,
    (terminal, branch): (TerminalId, BranchId),
    item: ItemId,
) -> rusqlite::Result<Option<String>> {
    let read = |sql: &str, id: i64| -> rusqlite::Result<Vec<(String, SortTests)>> {
        db.prepare_cached(sql)?
            .query_map([id], |row| {
                rule(row).map(|kept| (kept.rule.bin, kept.rule.tests))
            })?
            .collect()
    };
    let order = "ORDER BY position, id";
    let mut rules = read(
        &format!("{SELECT} WHERE terminal_id = ?1 {order}"),
        terminal.0,
    )?;
    if rules.is_empty() {
        rules = read(&format!("{SELECT} WHERE branch_id = ?1 {order}"), branch.0)?;
    }
    if rules.is_empty() {
        return Ok(None);
    }
    let sorted = sorted_item(db, item)?;
    Ok(sorted.and_then(|item| bin_of(&rules, &item).map(str::to_owned)))
}

/// `item` as the rules see it. A location and a collection belong to a branch, so those of
/// the same name in the others count as the same: the Item may be of any branch.
fn sorted_item(db: &Connection, item: ItemId) -> rusqlite::Result<Option<SortedItem>> {
    let found = db
        .prepare_cached(
            "SELECT i.policy_id, i.home_branch, i.call_number, i.collection_id,
                 CASE WHEN p.item_id IS NULL THEN i.sublocation_id ELSE p.own_sublocation END
             FROM items i
             LEFT JOIN items_in_passing p
                    ON p.item_id = i.id AND p.at_sublocation = i.sublocation_id
             WHERE i.id = ?1",
        )?
        .query_row([item.0], |row| {
            let call_number: Option<String> = row.get(2)?;
            let ids = (row.get(3)?, row.get(4)?);
            let item = SortedItem {
                policy: row.get::<_, Option<i64>>(0)?.map(PolicyId),
                collections: Vec::new(),
                locations: Vec::new(),
                home: BranchId(row.get(1)?),
                class: call_number.as_deref().and_then(ClassNumber::of),
            };
            Ok((item, ids))
        })
        .optional()?;
    let Some((mut sorted, (collection, location))) = found else {
        return Ok(None);
    };
    let same_name = |sql: &str, id: Option<i64>| -> rusqlite::Result<Vec<i64>> {
        let Some(id) = id else { return Ok(Vec::new()) };
        db.prepare_cached(sql)?
            .query_map([id], |row| row.get(0))?
            .collect()
    };
    sorted.collections = same_name(
        "SELECT id FROM collections WHERE name = (SELECT name FROM collections WHERE id = ?1)",
        collection,
    )?
    .into_iter()
    .map(CollectionId)
    .collect();
    sorted.locations = same_name(
        "SELECT id FROM sublocations WHERE name = (SELECT name FROM sublocations WHERE id = ?1)",
        location,
    )?
    .into_iter()
    .map(SublocationId)
    .collect();
    Ok(Some(sorted))
}

/// Writes a rule of Koha after those kept, unless it is there already. `false` when it names
/// a code the library does not have.
pub(crate) fn write_koha(db: &Connection, koha: &KohaSortRule) -> Result<bool, StoreError> {
    let named =
        |coded, asked: &Option<KohaTest>| -> Result<Option<Option<Test<i64>>>, StoreError> {
            let Some((is, code)) = asked else {
                return Ok(Some(None));
            };
            Ok(by_code(db, coded, code)?.map(|value| Some(Test { is: *is, value })))
        };
    let (Some(branch), Some(policy), Some(collection), Some(location), Some(home)) = (
        by_code(db, Coded::Branch, &koha.branch)?,
        named(Coded::Policy, &koha.item_type)?,
        named(Coded::Collection, &koha.collection)?,
        named(Coded::Sublocation, &koha.location)?,
        named(Coded::Branch, &koha.home)?,
    ) else {
        return Ok(false);
    };
    let new = SortRule {
        scope: SortScope::Branch(BranchId(branch)),
        bin: koha.bin.clone(),
        tests: SortTests {
            policy: policy.map(|test| with(test, PolicyId)),
            collection: collection.map(|test| with(test, CollectionId)),
            location: location.map(|test| with(test, SublocationId)),
            home: home.map(|test| with(test, BranchId)),
            from: koha.from.clone(),
            to: koha.to.clone(),
        },
    };
    // An empty range, or a bin with a character SIP2 cannot carry, never worked in Koha.
    let Ok(new) = new.checked() else {
        return Ok(false);
    };
    let kept = rules(db)?;
    if kept.len() < MAX_SORT_RULES && kept.iter().all(|kept| kept.rule != new) {
        write(db, None, &new)?;
    }
    Ok(kept.len() < MAX_SORT_RULES)
}

fn with<T>(test: Test<i64>, id: impl Fn(i64) -> T) -> Test<T> {
    Test {
        is: test.is,
        value: id(test.value),
    }
}
