// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library expects of a record, on SQLite (docs/specs/catalog/quality-rules.md):
//! the set of rules, and the rules each record misses, kept by the transaction that writes
//! the record.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::desk_record::WaitingDeskRecords;
use elzevir_app::quality_rules::{
    Incomplete, QualityPreview, QualityRules, QualityRulesCommand, QualityRulesError,
    QualityRulesRefusal, QualityRulesStore, RuleInForce, TitlesToCatalog,
};
use elzevir_app::search::REINDEX_INSTANCE;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::EntityKind;
use rusqlite::{Connection, params, params_from_iter};

use crate::cached::CachedStatements;
use crate::statements::{kind_number, kind_of};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// Instances one command reads for the rules that did not read them yet (item 8).
const SLICE: i64 = 10_000;

/// Where the model keeps `property` of `entity` in a place of its own, as a condition over
/// the row `w` of a Work, `i` of an Instance or `t` of an Item. `None` when it is kept only
/// as a statement.
pub(crate) fn own_place(entity: EntityKind, property: &str) -> Option<&'static str> {
    Some(match (entity, property) {
        (EntityKind::Work, "contribution") => {
            "EXISTS (SELECT 1 FROM contributions x WHERE x.work_id = w.id)"
        }
        (EntityKind::Work, "subject") => {
            "EXISTS (SELECT 1 FROM work_subjects x WHERE x.work_id = w.id)"
        }
        (EntityKind::Work, "language") => {
            "EXISTS (SELECT 1 FROM work_languages x WHERE x.work_id = w.id)"
        }
        (EntityKind::Work, "classification") => "trim(coalesce(w.classification, '')) <> ''",
        (EntityKind::Work, "summary") => "trim(coalesce(w.summary, '')) <> ''",
        (EntityKind::Work, "intendedAudience") => "trim(coalesce(w.audience, '')) <> ''",
        (EntityKind::Work, "translationOf") => {
            "EXISTS (SELECT 1 FROM work_relations x WHERE x.work_id = w.id AND x.kind = 1)"
        }
        (EntityKind::Work, "derivativeOf") => {
            "EXISTS (SELECT 1 FROM work_relations x WHERE x.work_id = w.id AND x.kind = 2)"
        }
        (EntityKind::Work, "partOf") => {
            "EXISTS (SELECT 1 FROM work_relations x WHERE x.work_id = w.id AND x.kind = 3)"
        }
        (EntityKind::Work, "supplementTo") => {
            "EXISTS (SELECT 1 FROM work_relations x WHERE x.work_id = w.id AND x.kind = 4)"
        }
        (EntityKind::Work, "continues") => {
            "EXISTS (SELECT 1 FROM work_relations x WHERE x.work_id = w.id AND x.kind = 5)"
        }
        (EntityKind::Instance, "hasItem") => {
            "EXISTS (SELECT 1 FROM items x WHERE x.instance_id = i.id)"
        }
        (EntityKind::Instance, "editionStatement") => "trim(coalesce(i.edition, '')) <> ''",
        (EntityKind::Instance, "provisionActivity.place") => "trim(coalesce(i.place, '')) <> ''",
        (EntityKind::Instance, "provisionActivity.agent") => {
            "trim(coalesce(i.publisher, '')) <> ''"
        }
        (EntityKind::Instance, "provisionActivity.date") => "trim(coalesce(i.date, '')) <> ''",
        (EntityKind::Instance, "extent") => "trim(coalesce(i.extent, '')) <> ''",
        (EntityKind::Instance, "seriesStatement") => "trim(coalesce(i.series, '')) <> ''",
        (EntityKind::Instance, "identifiedBy") => {
            "EXISTS (SELECT 1 FROM instance_identifiers x WHERE x.instance_id = i.id)"
        }
        (EntityKind::Instance, "note") => {
            "EXISTS (SELECT 1 FROM instance_notes x WHERE x.instance_id = i.id AND x.kind <> 2)"
        }
        // The "Contained in" field: a relation of its own, described in the part.
        (EntityKind::Instance, "partOf") => {
            "EXISTS (SELECT 1 FROM statements e
                     JOIN statements k ON k.parent = e.id
                     JOIN lc_concepts c ON c.id = k.concept
                         AND c.scheme = 'relationship' AND c.code = 'partof'
                     WHERE e.subject_kind = 3 AND e.subject_id = i.id AND e.parent IS NULL
                         AND e.property = (SELECT id FROM ontology_names WHERE name = 'relation'))"
        }
        (EntityKind::Instance, "tableOfContents") => {
            "EXISTS (SELECT 1 FROM instance_notes x WHERE x.instance_id = i.id AND x.kind = 2)"
        }
        (EntityKind::Item, "identifiedBy") => {
            "trim(coalesce(t.barcode, '') || coalesce(t.inventory_number, '')
                 || coalesce(t.copy_number, '')) <> ''"
        }
        (EntityKind::Item, "shelfMark") => "trim(coalesce(t.call_number, '')) <> ''",
        (EntityKind::Item, "sublocation") => {
            "(t.sublocation_id IS NOT NULL OR t.collection_id IS NOT NULL)"
        }
        (EntityKind::Item, "immediateAcquisition") => "trim(coalesce(t.acquired_on, '')) <> ''",
        (EntityKind::Item, "enumerationAndChronology") => {
            "EXISTS (SELECT 1 FROM item_issues x WHERE x.item_id = t.id
                 AND trim(coalesce(x.enumeration, '') || coalesce(x.chronology, '')
                          || coalesce(x.statement, '')) <> '')"
        }
        _ => return None,
    })
}

/// The condition that the Instance `i` misses `rule`, with the property it names in
/// parameter `name`. The parts of the publication are no name of the ontology, so they
/// count only in their own fields (item 5). Every text here is this program's own: what a rule names chooses
/// among them and goes in as a parameter.
fn missed(rule: &QualityRule, name: usize) -> String {
    let (row, subject) = match rule.entity() {
        EntityKind::Work => ("w.id", 2),
        EntityKind::Item => ("t.id", 4),
        EntityKind::Hub | EntityKind::Instance => ("i.id", 3),
    };
    let own = own_place(rule.entity(), rule.property()).unwrap_or("0");
    let absent = format!(
        "NOT ({own} OR EXISTS (
             SELECT 1 FROM statements s
             WHERE s.subject_kind = {subject} AND s.subject_id = {row}
                 AND s.parent IS NULL AND trim(coalesce(s.literal, 'value')) <> ''
                 AND s.property = (SELECT id FROM ontology_names WHERE name = ?{name})))"
    );
    let missed = if rule.entity() == EntityKind::Item {
        format!("EXISTS (SELECT 1 FROM items t WHERE t.instance_id = i.id AND {absent})")
    } else {
        absent
    };
    // The book of a partner is not ours to catalogue (interlibrary-loan.md, item 33).
    format!(
        "({missed} AND NOT EXISTS (SELECT 1 FROM interlibrary_arrivals a
                                   WHERE a.instance_id = i.id))"
    )
}

/// The template whose demands hold for the Instance `i` of the Work `w`, as a query of one
/// row (record-templates.md, item 8a): the one chosen for it while it is on, or the one
/// that is for its kinds by more of them than any other. It says the same as
/// `elzevir_app::form_demands::in_force`.
const TEMPLATE_IN_FORCE: &str = "coalesce(
    (SELECT c.template_id FROM instance_form_templates c
     JOIN form_templates f ON f.id = c.template_id AND f.is_on
     WHERE c.instance_id = i.id),
    (SELECT CASE WHEN count(*) = 1 THEN min(fitting.id) END FROM (
         SELECT fits.id, fits.kinds, max(fits.kinds) OVER () AS most FROM (
             SELECT f.id, count(DISTINCT u.kind) AS kinds
             FROM form_templates f JOIN form_template_uses u ON u.template_id = f.id
             WHERE f.is_on AND CASE u.kind
                 WHEN 1 THEN EXISTS (
                     SELECT 1 FROM entity_classes c JOIN ontology_names n ON n.id = c.class
                     WHERE c.subject_kind = 2 AND c.subject_id = w.id AND n.name = u.code)
                 ELSE EXISTS (
                     SELECT 1 FROM statements s JOIN lc_concepts k ON k.id = s.concept
                     WHERE s.subject_kind = u.kind AND s.parent IS NULL AND k.code = u.code
                         AND s.subject_id = CASE u.kind WHEN 2 THEN w.id ELSE i.id END
                         AND k.scheme = CASE u.kind WHEN 2 THEN 'contentTypes' ELSE 'issuance' END
                         AND s.property = (SELECT id FROM ontology_names WHERE name =
                             CASE u.kind WHEN 2 THEN 'content' ELSE 'issuance' END))
             END
             GROUP BY f.id) fits) fitting
     WHERE fitting.kinds = fitting.most))";

/// The condition that nobody asks for anything of the Instance `q.instance_id`: the library
/// has no rule for every record, and the template in force demands nothing.
pub(crate) fn expects_nothing() -> String {
    format!(
        "NOT EXISTS (SELECT 1 FROM quality_rules WHERE for_all)
         AND NOT EXISTS (
             SELECT 1 FROM instances i JOIN works w ON w.id = i.work_id
             JOIN form_template_fields d ON d.template_id = {TEMPLATE_IN_FORCE}
                 AND d.demand IN ('required', 'recommended')
             JOIN quality_rules r ON r.entity = d.entity AND r.property = d.property
             WHERE i.id = q.instance_id)"
    )
}

/// The condition that the rule `kept` asks for something of the Instance `i`: always for one
/// the library wrote, and for one of the templates when the template in force demands it.
fn asked_of(kept: &Stored) -> String {
    if kept.for_all {
        return "1".to_owned();
    }
    format!(
        "EXISTS (SELECT 1 FROM quality_rules r
                 JOIN form_template_fields d ON d.entity = r.entity AND d.property = r.property
                 WHERE r.id = {} AND d.demand IN ('required', 'recommended')
                     AND d.template_id = {TEMPLATE_IN_FORCE})",
        kept.id
    )
}

/// A rule as stored.
struct Stored {
    id: i64,
    rule: QualityRule,
    /// Whether the library expects it of every record, or only templates ask for it.
    for_all: bool,
    measured_through: Option<i64>,
}

fn stored(connection: &Connection) -> Result<Vec<Stored>, StoreError> {
    let rows = connection
        .prepare_cached(
            "SELECT id, entity, property, measured_through, for_all FROM quality_rules",
        )?
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(id, entity, property, measured_through, for_all)| {
            let rule = QualityRule::new(kind_of(entity)?, &property)
                .map_err(|unknown| StoreError::Sqlite(unknown.to_string()))?;
            Ok(Stored {
                id,
                rule,
                for_all,
                measured_through,
            })
        })
        .collect()
}

/// Applies a quality rules command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &QualityRulesCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    if let QualityRulesCommand::Save { rules, row_version } = command {
        let changed = connection
            .execute(
                "UPDATE quality_settings SET row_version = row_version + 1
                 WHERE id = 1 AND row_version = ?1",
                [row_version],
            )
            .map_err(StoreError::from)?;
        if changed == 0 {
            return Err(CommandFailed::Rejected(WriteRefusal::QualityRules(
                QualityRulesRefusal::Stale,
            )));
        }
        replace(connection, rules)?;
    }
    measure(connection)?;
    Ok(WriteOutput::QualityRules)
}

/// Leaves `rules` in force: the ones that stay keep their marks, the ones that go take
/// theirs, and the new ones have the whole catalog to read.
fn replace(connection: &Connection, rules: &[QualityRule]) -> Result<(), StoreError> {
    let wanted: BTreeSet<&QualityRule> = rules.iter().collect();
    for kept in stored(connection)? {
        let wanted = wanted.contains(&kept.rule);
        if kept.for_all && !wanted {
            connection.execute("DELETE FROM quality_rules WHERE id = ?1", [kept.id])?;
        } else if !kept.for_all && wanted {
            // From the records of some templates to every record.
            from_the_start(connection, kept.id)?;
            connection.execute(
                "UPDATE quality_rules SET for_all = 1 WHERE id = ?1",
                [kept.id],
            )?;
        }
    }
    for rule in wanted {
        connection.execute(
            "INSERT OR IGNORE INTO quality_rules (entity, property, measured_through)
             VALUES (?1, ?2, 0)",
            params![kind_number(rule.entity()), rule.property()],
        )?;
    }
    // A template may still ask for what the library expects no more of every record.
    add_demands(connection)
}

/// Drops the marks of a rule, which reads the whole catalog again.
fn from_the_start(connection: &Connection, rule: i64) -> Result<(), StoreError> {
    connection.execute("DELETE FROM quality_misses WHERE rule_id = ?1", [rule])?;
    connection.execute(
        "UPDATE quality_rules SET measured_through = 0 WHERE id = ?1",
        [rule],
    )?;
    Ok(())
}

/// Adds the rules that the templates that are on ask for and no rule has (item 9a of
/// record-templates.md). What takes no rule is left out, and so are the Items.
fn add_demands(connection: &Connection) -> Result<(), StoreError> {
    let demands = connection
        .prepare_cached(
            "SELECT DISTINCT d.entity, d.property FROM form_template_fields d
             JOIN form_templates f ON f.id = d.template_id AND f.is_on
             WHERE d.demand IN ('required', 'recommended') AND d.entity <> 4",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<(i64, String)>, _>>()?;
    for (entity, property) in demands {
        if let Ok(rule) = QualityRule::new(kind_of(entity)?, &property) {
            connection.execute(
                "INSERT OR IGNORE INTO quality_rules (entity, property, measured_through, for_all)
                 VALUES (?1, ?2, 0, 0)",
                params![entity, rule.property()],
            )?;
        }
    }
    Ok(())
}

/// Reads again what the templates ask for, after one changed: which records a template is
/// for may have changed for all of them.
pub(crate) fn demands_changed(connection: &Connection) -> Result<(), StoreError> {
    // The marks go with the rule.
    connection.execute("DELETE FROM quality_rules WHERE NOT for_all", [])?;
    add_demands(connection)?;
    measure(connection)
}

/// Reads the next slice for each rule that did not read the whole catalog.
fn measure(connection: &Connection) -> Result<(), StoreError> {
    for kept in stored(connection)? {
        let Some(from) = kept.measured_through else {
            continue;
        };
        // The last Instance of a full slice; none when this slice ends the catalog.
        let through: Option<i64> = connection.query_row(
            "SELECT (SELECT id FROM instances WHERE id > ?1 ORDER BY id LIMIT 1 OFFSET ?2)",
            params![from, SLICE - 1],
            |row| row.get(0),
        )?;
        connection.execute(
            &format!(
                "INSERT OR IGNORE INTO quality_misses (instance_id, rule_id)
                 SELECT i.id, ?1 FROM instances i JOIN works w ON w.id = i.work_id
                 WHERE i.id > ?2 AND i.id <= ?3 AND {} AND {}",
                missed(&kept.rule, 4),
                asked_of(&kept)
            ),
            params![
                kept.id,
                from,
                through.unwrap_or(i64::MAX),
                kept.rule.property()
            ],
        )?;
        connection.execute(
            "UPDATE quality_rules SET measured_through = ?2 WHERE id = ?1",
            params![kept.id, through],
        )?;
    }
    Ok(())
}

/// Reads the rules again for every record this command announced as changed (item 7).
///
/// # Errors
///
/// Fails if the marks cannot be written.
pub(crate) fn refresh(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    let rules = stored(connection)?;
    if rules.is_empty() {
        return Ok(());
    }
    for instance in announced(tx)? {
        read_one(connection, &rules, instance)?;
    }
    Ok(())
}

/// Reads the rules again for the record `instance`, which another template is for now.
pub(crate) fn reread(connection: &Connection, instance: i64) -> Result<(), StoreError> {
    read_one(connection, &stored(connection)?, instance)
}

fn read_one(connection: &Connection, rules: &[Stored], instance: i64) -> Result<(), StoreError> {
    connection.execute_cached(
        "DELETE FROM quality_misses WHERE instance_id = ?1",
        [instance],
    )?;
    for kept in rules {
        connection.execute_cached(
            &format!(
                "INSERT INTO quality_misses (instance_id, rule_id)
                 SELECT i.id, ?1 FROM instances i JOIN works w ON w.id = i.work_id
                 WHERE i.id = ?2 AND {} AND {}",
                missed(&kept.rule, 3),
                asked_of(kept)
            ),
            params![kept.id, instance, kept.rule.property()],
        )?;
    }
    Ok(())
}

/// The Instances with a reindex effect of this command: the last effects of the outbox.
fn announced(tx: &WriteTx<'_>) -> Result<BTreeSet<i64>, StoreError> {
    let mut effects = tx.connection().prepare_cached(
        "SELECT audit_seq, kind, payload ->> 'instance' FROM effect_outbox ORDER BY id DESC",
    )?;
    let mut rows = effects.query([])?;
    let mut instances = BTreeSet::new();
    while let Some(row) = rows.next()? {
        if row.get::<_, i64>(0)? != tx.audit_seq() {
            break;
        }
        if row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)? == REINDEX_INSTANCE {
            instances.insert(row.get(2)?);
        }
    }
    Ok(instances)
}

/// A `count(*)`, never negative.
pub(crate) fn counted(count: i64) -> u64 {
    u64::try_from(count).unwrap_or(0)
}

fn read(connection: &Connection) -> Result<QualityRules, StoreError> {
    let mut rules = stored(connection)?
        .into_iter()
        .map(|kept| {
            let missing = connection.query_row_cached(
                "SELECT count(*) FROM quality_misses WHERE rule_id = ?1",
                [kept.id],
                |row| row.get(0),
            )?;
            Ok(RuleInForce {
                rule: kept.rule,
                for_all: kept.for_all,
                missing: counted(missing),
                measured: kept.measured_through.is_none(),
            })
        })
        .collect::<Result<Vec<_>, StoreError>>()?;
    rules.sort_by(|a, b| a.rule.cmp(&b.rule));
    Ok(connection.query_row(
        "SELECT (SELECT count(DISTINCT instance_id) FROM quality_misses), row_version
         FROM quality_settings WHERE id = 1",
        [],
        |row| {
            Ok(QualityRules {
                rules,
                incomplete: counted(row.get(0)?),
                row_version: row.get(1)?,
            })
        },
    )?)
}

/// What `rules` would find (item 13), by the conditions [`measure`] writes the marks with.
fn preview(connection: &Connection, rules: &[QualityRule]) -> Result<QualityPreview, StoreError> {
    if rules.is_empty() {
        let records =
            connection.query_row("SELECT count(*) FROM instances", [], |row| row.get(0))?;
        return Ok(QualityPreview {
            records: counted(records),
            ..QualityPreview::default()
        });
    }
    let columns = |text: &dyn Fn(usize, &QualityRule) -> String, between: &str| {
        let columns: Vec<_> = rules.iter().zip(1..).map(|(r, n)| text(n, r)).collect();
        columns.join(between)
    };
    let sql = format!(
        "SELECT count(*), total(max({})), {} FROM (
             SELECT {} FROM instances i JOIN works w ON w.id = i.work_id)",
        // `max` of one value is the aggregate: a second one keeps it the plain function.
        columns(&|n, _| format!("m{n}"), ", ") + ", 0",
        columns(&|n, _| format!("total(m{n})"), ", "),
        columns(&|n, rule| format!("{} AS m{n}", missed(rule, n)), ", "),
    );
    Ok(connection.query_row(
        &sql,
        params_from_iter(rules.iter().map(QualityRule::property)),
        |row| {
            // `total` answers a whole number as a real one, exact far past any catalog.
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a count of rows of this catalog"
            )]
            let whole = |column: usize| -> rusqlite::Result<u64> {
                Ok(counted(row.get::<_, f64>(column)? as i64))
            };
            Ok(QualityPreview {
                records: counted(row.get(0)?),
                incomplete: whole(1)?,
                missing: (0..rules.len())
                    .map(|n| whole(n + 2))
                    .collect::<Result<_, _>>()?,
            })
        },
    )?)
}

/// The records that miss `rule`, or any rule in force (items 19 to 21).
fn incomplete(
    connection: &Connection,
    rule: Option<&QualityRule>,
) -> Result<Option<Incomplete>, StoreError> {
    let mut asked = stored(connection)?;
    if let Some(rule) = rule {
        asked.retain(|kept| kept.rule == *rule);
    }
    if asked.is_empty() {
        return Ok(None);
    }
    let one = rule.and_then(|_| asked.first()).map(|kept| kept.id);
    let sql = if one.is_some() {
        "SELECT instance_id FROM quality_misses WHERE rule_id = ?1 ORDER BY instance_id"
    } else {
        "SELECT DISTINCT instance_id FROM quality_misses WHERE ?1 IS NULL ORDER BY instance_id"
    };
    let instances = connection
        .prepare_cached(sql)?
        .query_map([one], |row| row.get(0).map(InstanceId))?
        .collect::<Result<_, _>>()?;
    Ok(Some(Incomplete {
        instances,
        measured: asked.iter().all(|kept| kept.measured_through.is_none()),
    }))
}

/// The rules each of `instances` misses (item 16).
pub(crate) fn missing_of(
    connection: &Connection,
    instances: &[InstanceId],
) -> Result<BTreeMap<InstanceId, Vec<QualityRule>>, StoreError> {
    let rules: BTreeMap<i64, QualityRule> = stored(connection)?
        .into_iter()
        .map(|kept| (kept.id, kept.rule))
        .collect();
    let mut missing = BTreeMap::new();
    if rules.is_empty() {
        return Ok(missing);
    }
    let mut read =
        connection.prepare_cached("SELECT rule_id FROM quality_misses WHERE instance_id = ?1")?;
    for instance in instances {
        let mut missed = read
            .query_map([instance.0], |row| row.get::<_, i64>(0))?
            .map(|rule| Ok(rules.get(&rule?).cloned()))
            .filter_map(Result::transpose)
            .collect::<Result<Vec<_>, rusqlite::Error>>()?;
        if !missed.is_empty() {
            missed.sort();
            missing.insert(*instance, missed);
        }
    }
    Ok(missing)
}

impl ElzevirStore {
    /// Reads one more slice of the catalog for the rules that did not read it whole
    /// (item 8), and says whether any had a slice to read. Must not be called from async
    /// code: it waits for the writer.
    ///
    /// # Errors
    ///
    /// [`QualityRulesError`] when storage fails or the writer has stopped.
    pub fn measure_quality_rules(&self) -> Result<bool, QualityRulesError> {
        let pending: bool = self
            .readers()
            .read(|c| {
                c.query_row_cached(
                    "SELECT EXISTS (SELECT 1 FROM quality_rules WHERE measured_through IS NOT NULL)",
                    [],
                    |row| row.get(0),
                )
            })
            .map_err(|error: rusqlite::Error| QualityRulesError::Unavailable(error.to_string()))?;
        if pending {
            self.submit_waiting(WriteCommand::QualityRules(QualityRulesCommand::Measure))
                .map_err(|error| QualityRulesError::Unavailable(error.to_string()))?
                .wait()
                .map_err(|error| QualityRulesError::Unavailable(error.to_string()))?;
        }
        Ok(pending)
    }
}

impl QualityRulesStore for ElzevirStore {
    fn quality_rules(&self) -> Result<QualityRules, QualityRulesError> {
        self.readers()
            .read(read)
            .map_err(|error| QualityRulesError::Unavailable(error.to_string()))
    }

    fn incomplete(
        &self,
        rule: Option<&QualityRule>,
    ) -> Result<Option<Incomplete>, QualityRulesError> {
        self.readers()
            .read(|c| incomplete(c, rule))
            .map_err(|error| QualityRulesError::Unavailable(error.to_string()))
    }

    fn missing_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, Vec<QualityRule>>, QualityRulesError> {
        self.readers()
            .read(|c| missing_of(c, instances))
            .map_err(|error| QualityRulesError::Unavailable(error.to_string()))
    }

    fn titles_to_catalog(&self, page: usize) -> Result<TitlesToCatalog, QualityRulesError> {
        crate::titles_to_catalog::read(self, page)
    }

    fn desk_records(&self, page: usize) -> Result<WaitingDeskRecords, QualityRulesError> {
        crate::desk_records::read(self, page)
    }

    fn quality_preview(&self, rules: &[QualityRule]) -> Result<QualityPreview, QualityRulesError> {
        self.readers()
            .read(|c| preview(c, rules))
            .map_err(|error| QualityRulesError::Unavailable(error.to_string()))
    }

    fn save_quality_rules(
        &self,
        actor: StaffId,
        rules: Vec<QualityRule>,
        row_version: i64,
    ) -> Result<(), QualityRulesError> {
        let command = QualityRulesCommand::Save { rules, row_version };
        let pending = self
            .submit_as(actor.0, WriteCommand::QualityRules(command))
            .map_err(|error| match error {
                SubmitError::Busy => QualityRulesError::Busy,
                SubmitError::Closed => QualityRulesError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::QualityRules(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(QualityRulesError::Denied)
            }
            Err(failure) => Err(QualityRulesError::Unavailable(failure.to_string())),
        }
    }
}
