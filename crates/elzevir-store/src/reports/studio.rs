// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff SQL is prepared only on a disposable, in-memory analytical database.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use elzevir_app::authority_search::AuthorityClass;
use elzevir_app::reports::catalog::{
    BlockSource, FieldType, FundOrder, HeadingChoice, HeadingLookup, HeadingPage,
    INTEGER_AGGREGATES, InventorySource, MAX_OPERANDS, Membership, MembershipKey,
    MembershipOperand, TermChoice,
};
use elzevir_app::reports::studio::{Cell, Definition, Field, PageCursor, Preview, PreviewError};
use elzevir_domain::acquisitions::{amount::Amount, totals::Balance};
use elzevir_domain::catalog::{IdentifierKind, Vocabulary, WorkRelationKind};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, Error, PrepFlags, Result};

type SourceRow = Vec<Value>;

pub(super) fn heading_choices(
    db: &Connection,
    class: AuthorityClass,
    lookup: HeadingLookup,
) -> Result<HeadingPage> {
    const PAGE: u16 = 8;
    fn choice(row: &rusqlite::Row<'_>) -> Result<HeadingChoice> {
        Ok(HeadingChoice {
            id: row.get::<_, i64>(0)?.to_string(),
            heading: row.get(1)?,
        })
    }
    // Only the authority class selects a table. All search values stay bound.
    let table = match class {
        AuthorityClass::Subject => "subjects",
        AuthorityClass::Agent => "agents",
    };
    let (prefix, after) = match lookup {
        HeadingLookup::Prefix { prefix, after } => (prefix, after),
        HeadingLookup::Selected(operands) => {
            let ids: Vec<_> = operands
                .into_iter()
                .take(MAX_OPERANDS)
                .filter_map(|op| match op {
                    MembershipOperand::Id(id) => Some(id),
                    MembershipOperand::Parameter => None,
                })
                .collect();
            let mut stmt = db.prepare_cached(&format!(
                "SELECT id,substr(heading,1,256) FROM {table}
                 WHERE id IN (SELECT value FROM json_each(?1))",
            ))?;
            let choices = stmt
                .query_map([serde_json::json!(ids).to_string()], choice)?
                .collect::<Result<_>>()?;
            return Ok(HeadingPage {
                choices,
                more: false,
            });
        }
    };

    // Seek into the class-specific heading index. Test the prefix in the projection so that
    // SQLite cannot restart a LIKE range scan at the first page on every request.
    // Under NOCASE the first nonmatching heading ends the contiguous range.
    let mut stmt = db.prepare_cached(&format!(
        "WITH cursor(first) AS (SELECT CASE WHEN ?2 IS NULL THEN ?1
             ELSE (SELECT heading FROM {table} WHERE id=?2) END)
         SELECT id,substr(heading,1,256),heading LIKE ?3 ESCAPE '\\'
         FROM {table}
         WHERE heading COLLATE NOCASE >= (SELECT first FROM cursor)
           AND (id>coalesce(?2,0) OR heading COLLATE NOCASE > (SELECT first FROM cursor))
         ORDER BY heading COLLATE NOCASE,id LIMIT ?4",
    ))?;
    let pattern = crate::suggestions::starts_with(&prefix);
    let mut rows = stmt.query(rusqlite::params![prefix, after, pattern, PAGE + 1])?;
    let mut choices = Vec::new();
    while let Some(row) = rows.next()? {
        if !row.get::<_, bool>(2)? {
            break;
        }
        if choices.len() == usize::from(PAGE) {
            return Ok(HeadingPage {
                choices,
                more: true,
            });
        }
        choices.push(choice(row)?);
    }
    Ok(HeadingPage {
        choices,
        more: false,
    })
}

/// The unique vocabulary/code index bounds the result to one ID per public code.
/// This fixed read never copies local labels or runs a staff query.
pub(super) fn term_choices(db: &Connection, vocabulary: Vocabulary) -> Result<Vec<TermChoice>> {
    let mut stmt = db.prepare_cached(
        "SELECT id, code FROM terms WHERE vocabulary=?1 AND id>0 AND octet_length(code)=3 ORDER BY code",
    )?;
    let mut rows = stmt.query([vocabulary.code()])?;
    let mut choices = Vec::new();
    while let Some(row) = rows.next()? {
        if let Ok(code) = row.get_ref(1)?.as_str()
            && let Some(choice) = TermChoice::from_term(vocabulary, row.get(0)?, code)
        {
            choices.push(choice);
        }
    }
    Ok(choices)
}

fn integer_at(row: &SourceRow, index: usize) -> Option<i64> {
    match row.get(index) {
        Some(Value::Integer(n)) => Some(*n),
        _ => None,
    }
}

const SOURCE_LIMIT: usize = 1000;
pub(super) const ROW_LIMIT: usize = 100;
const BYTE_LIMIT: usize = 128 * 1024;
const SCALAR_FUNCTIONS: [&str; 4] = ["coalesce", "nullif", "abs", "round"];

fn allowed_function(name: &str) -> bool {
    INTEGER_AGGREGATES
        .iter()
        .chain(&SCALAR_FUNCTIONS)
        .any(|allowed| name.eq_ignore_ascii_case(allowed))
}

fn sample_sql(source: InventorySource, has_cursor: bool) -> Result<String> {
    let mut group = "";
    let holdings;
    let projection = match source {
        InventorySource::Inventory => "SELECT e.id, e.instance_id, e.home_branch, e.holding_branch, e.withdrawn != 0 FROM items e",
        InventorySource::Bibliographic => "SELECT e.id, e.instance_id, e.home_branch, e.holding_branch, e.withdrawn != 0, n.work_id, w.hub_id
            FROM items e JOIN instances n ON n.id=e.instance_id JOIN works w ON w.id=n.work_id",
        InventorySource::HubHoldings | InventorySource::WorkHoldings | InventorySource::InstanceHoldings => {
            let (keys, path) = if source == InventorySource::HubHoldings {
                // Probe each parent level independently of the Item join.
                ("e.id, (SELECT count(*) FROM works w WHERE w.hub_id=e.id),
                    (SELECT count(*) FROM works w JOIN instances n ON n.work_id=w.id WHERE w.hub_id=e.id)",
                 "hubs e LEFT JOIN works w ON w.hub_id=e.id LEFT JOIN instances n ON n.work_id=w.id LEFT JOIN items i ON i.instance_id=n.id")
            } else if source == InventorySource::WorkHoldings {
                // Count Instances separately so multiple Items cannot inflate their total.
                ("e.id, e.hub_id, (SELECT count(*) FROM instances n WHERE n.work_id=e.id)",
                 "works e LEFT JOIN instances n ON n.work_id=e.id LEFT JOIN items i ON i.instance_id=n.id")
            } else {
                ("e.id, e.work_id, w.hub_id",
                 "instances e JOIN works w ON w.id=e.work_id LEFT JOIN items i ON i.instance_id=e.id")
            };
            group = " GROUP BY e.id";
            holdings = format!("SELECT {keys}, count(i.id),
                count(i.id) FILTER (WHERE i.withdrawn != 0), count(i.id)>0 FROM {path}");
            holdings.as_str()
        }
        InventorySource::Works => "SELECT e.id, e.hub_id, EXISTS(
            SELECT 1 FROM instances n JOIN items i ON i.instance_id=n.id WHERE n.work_id=e.id)
            FROM works e",
        InventorySource::Instances => "SELECT e.id, e.work_id, w.hub_id,
            EXISTS(SELECT 1 FROM items i WHERE i.instance_id=e.id)
            FROM instances e JOIN works w ON w.id=e.work_id",
        InventorySource::Hubs => "SELECT e.id,
            EXISTS(SELECT 1 FROM works w WHERE w.hub_id=e.id) FROM hubs e",
        InventorySource::Agents => "SELECT e.id, e.kind,
            EXISTS(SELECT 1 FROM contributions c WHERE c.agent_id=e.id) FROM agents e",
        InventorySource::Subjects => "SELECT e.id, e.kind, e.thesaurus, e.uncontrolled,
            EXISTS(SELECT 1 FROM work_subjects w WHERE w.subject_id=e.id) FROM subjects e",
        InventorySource::WorkSubjects => "SELECT e.work_id, e.position, e.subject_id, s.thesaurus, s.uncontrolled
            FROM work_subjects e JOIN subjects s ON s.id=e.subject_id",
        // Keep the original kind and also decode it into the public property name below.
        InventorySource::WorkRelations => "SELECT e.work_id, e.position, e.kind, e.related_work_id, e.kind,
            EXISTS(SELECT 1 FROM instances n JOIN items i ON i.instance_id=n.id WHERE n.work_id=e.related_work_id)
            FROM work_relations e",
        InventorySource::InstanceIdentifiers => "SELECT e.instance_id, e.position, n.work_id, e.kind, e.kind,
            NOT EXISTS(SELECT 1 FROM instance_identifiers earlier
                       WHERE earlier.instance_id=e.instance_id AND earlier.position<e.position)
            FROM instance_identifiers e JOIN instances n ON n.id=e.instance_id",
        InventorySource::WorkLanguages => "SELECT e.work_id, e.position, e.language,
            CASE WHEN octet_length(t.code)=3 THEN t.code END,
            NOT EXISTS(SELECT 1 FROM work_languages earlier
                       WHERE earlier.work_id=e.work_id AND earlier.position<e.position)
            FROM work_languages e LEFT JOIN terms t ON t.id=e.language AND t.vocabulary=?",
        InventorySource::Contributions => "SELECT e.work_id, e.position, e.agent_id, e.role, e.is_primary FROM contributions e",
    };
    let (order, seek) = match source.row_key() {
        [Field::InstanceId, _] => (
            "e.instance_id, e.position",
            " WHERE (e.instance_id, e.position) > (?, ?)",
        ),
        [Field::WorkId, _] => (
            "e.work_id, e.position",
            " WHERE (e.work_id, e.position) > (?, ?)",
        ),
        [_] => ("e.id", " WHERE e.id > ?"),
        _ => return Err(Error::InvalidQuery),
    };
    let range = if has_cursor { seek } else { "" };
    Ok(format!(
        "{projection}{range}{group} ORDER BY {order} LIMIT 1001"
    ))
}

/// One fixed read, complete before creating the isolated connection. The sentinel
/// distinguishes an exact 1,000-row population from a sample.
pub(super) fn sample_after(
    db: &Connection,
    source: InventorySource,
    after: Option<PageCursor>,
) -> Result<Vec<SourceRow>> {
    let mut stmt = db.prepare(&sample_sql(source, after.is_some())?)?;
    let cursor = after
        .into_iter()
        .flat_map(|cursor| std::iter::once(cursor.id).chain(cursor.position));
    let params = (source == InventorySource::WorkLanguages)
        .then_some(i64::from(Vocabulary::Language.code()))
        .into_iter()
        .chain(cursor);
    let fields = source.fields();
    stmt.query_map(rusqlite::params_from_iter(params), |row| {
        let mut values = Vec::with_capacity(fields.len());
        for (index, field) in fields.iter().enumerate() {
            values.push(match (field.field_type(), row.get_ref(index)?) {
                (_, ValueRef::Null) => Value::Null,
                (FieldType::Integer, ValueRef::Integer(n)) => Value::Integer(n),
                (FieldType::IdentifierClass, ValueRef::Integer(kind)) => u8::try_from(kind)
                    .ok()
                    .and_then(IdentifierKind::from_code)
                    .map_or(Value::Null, |kind| {
                        Value::Text(kind.bibframe_class().into())
                    }),
                (FieldType::RelationProperty, ValueRef::Integer(kind)) => u8::try_from(kind)
                    .ok()
                    .and_then(WorkRelationKind::from_code)
                    .map_or(Value::Null, |kind| {
                        Value::Text(kind.bibframe_property().into())
                    }),
                (FieldType::LanguageCode, value) => match value.as_str() {
                    Ok(code) if elzevir_app::editing::is_language_code(code) => {
                        Value::Text(code.into())
                    }
                    _ => Value::Null,
                },
                _ => return Err(Error::InvalidQuery),
            });
        }
        Ok(values)
    })?
    .collect()
}

fn distinct_parent_ids(rows: &[SourceRow], column: usize) -> String {
    let keys: BTreeSet<_> = rows
        .iter()
        .take(SOURCE_LIMIT)
        .filter_map(|row| integer_at(row, column))
        .collect();
    serde_json::json!(keys).to_string()
}

type MembershipMatches = HashMap<Membership, HashSet<(i64, MembershipKey<i64>)>>;

/// Only references in validated calls may cause relationships to be copied.
pub(super) struct QueryPlan {
    pub(super) source: InventorySource,
    operands: Vec<(Membership, MembershipKey<MembershipOperand>)>,
}

pub(super) struct Sample {
    rows: Vec<SourceRow>,
    matches: MembershipMatches,
}

impl QueryPlan {
    pub(super) fn sample(
        &self,
        db: &Connection,
        after: Option<PageCursor>,
        value: i64,
    ) -> Result<Sample> {
        // Parent IDs and membership must describe the same instant. Full exports
        // already hold a read transaction across every page.
        let tx = if !self.operands.is_empty() && db.is_autocommit() {
            Some(db.unchecked_transaction()?)
        } else {
            None
        };
        let rows = sample_after(db, self.source, after)?;
        let mut matches = MembershipMatches::new();
        if !self.operands.is_empty() && !rows.is_empty() {
            let mut parents = HashMap::new();
            for relation in self.source.memberships() {
                let ids: Vec<_> = self
                    .operands
                    .iter()
                    .filter(|(kind, _)| *kind == relation)
                    .map(|(_, key)| key.bind(value))
                    .collect();
                if ids.is_empty() {
                    continue;
                }
                // Predicates with the same parent share one bounded list of distinct IDs.
                let column = self
                    .source
                    .fields()
                    .iter()
                    .position(|f| *f == relation.parent())
                    .ok_or(Error::InvalidQuery)?;
                let parent_ids = parents
                    .entry(column)
                    .or_insert_with(|| distinct_parent_ids(&rows, column));
                let requested = serde_json::json!(ids).to_string();
                let language = Vocabulary::Language.code();
                let role = Vocabulary::Relator.code();
                let mut params: Vec<&dyn rusqlite::ToSql> = vec![parent_ids, &requested];
                // Across all relationships, at most 1,000 parents x 16 requested IDs.
                // Only fixed existence probes run on the catalog connection.
                let lookup = match relation {
                    Membership::Subject => {
                        "SELECT 1 FROM work_subjects
                        WHERE work_id=w.value AND subject_id=r.value"
                    }
                    Membership::Agent => {
                        "SELECT 1 FROM contributions
                        WHERE work_id=w.value AND agent_id=r.value"
                    }
                    Membership::PrimaryAgent => {
                        "SELECT 1 FROM contributions
                        WHERE work_id=w.value AND agent_id=r.value AND is_primary=1"
                    }
                    Membership::Role => {
                        params.push(&role);
                        "SELECT 1 FROM contributions c JOIN terms t ON t.id=c.role
                         WHERE c.work_id=w.value AND c.role=r.value AND t.vocabulary=?3"
                    }
                    Membership::Contribution => {
                        params.push(&role);
                        "SELECT 1 FROM contributions c JOIN terms t ON t.id=c.role
                         WHERE c.work_id=w.value AND c.agent_id=json_extract(r.value,'$[0]')
                         AND c.role=json_extract(r.value,'$[1]') AND t.vocabulary=?3"
                    }
                    Membership::WorkLink => {
                        "SELECT 1 FROM work_relations
                         WHERE work_id=w.value AND related_work_id=json_extract(r.value,'$[0]')
                         AND kind=json_extract(r.value,'$[1]')"
                    }
                    Membership::IdentifierKind => {
                        // Disqualify the global (kind, value) index. Both operands are
                        // integers and the primary key starts with the Instance ID.
                        "SELECT 1 FROM instance_identifiers WHERE instance_id=w.value AND +kind=r.value"
                    }
                    Membership::InstanceWithIdentifierKind => {
                        // Keep the Work's Instances outermost and probe their positions as above.
                        "SELECT 1 FROM instances n CROSS JOIN instance_identifiers i ON i.instance_id=n.id
                         WHERE n.work_id=w.value AND +i.kind=r.value"
                    }
                    Membership::RelationKind => {
                        "SELECT 1 FROM work_relations WHERE work_id=w.value AND kind=r.value"
                    }
                    Membership::RelatedWork => {
                        "SELECT 1 FROM work_relations
                         WHERE work_id=w.value AND related_work_id=r.value"
                    }
                    Membership::Language => {
                        params.push(&language);
                        "SELECT 1 FROM work_languages l JOIN terms t ON t.id=l.language
                         WHERE l.work_id=w.value AND l.language=r.value AND t.vocabulary=?3"
                    }
                };
                let mut stmt = db.prepare(&format!(
                    "SELECT w.value,r.key FROM json_each(?1) w CROSS JOIN json_each(?2) r
                     WHERE EXISTS({lookup})"
                ))?;
                // json_each returns the array index, preserving each requested key intact.
                let pairs = stmt.query_map(params.as_slice(), |row| {
                    let index = usize::from(row.get::<_, u8>(1)?);
                    let key = ids.get(index).ok_or(Error::InvalidQuery)?;
                    Ok((row.get(0)?, *key))
                })?;
                matches.insert(relation, pairs.collect::<Result<_>>()?);
            }
        }
        if let Some(tx) = tx {
            tx.commit()?;
        }
        Ok(Sample { rows, matches })
    }
}

/// Keep the WAL read transaction only while preparing the file. Dropping it on
/// any exit releases the snapshot, including when the visitor cancels the export.
pub(super) fn visit_snapshot(
    source: &mut Connection,
    definition: &Definition,
    value: i64,
    visit: &mut dyn FnMut(&Preview, bool) -> Result<(), PreviewError>,
) -> Result<(), PreviewError> {
    let sql = definition.sql().ok_or(PreviewError::Refused)?;
    let plan = query_plan(&sql).ok_or(PreviewError::Refused)?;
    let snapshot = source
        .transaction()
        .map_err(|_| PreviewError::Unavailable)?;
    let mut after = None;
    loop {
        let items = plan
            .sample(&snapshot, after, value)
            .map_err(|_| PreviewError::Unavailable)?;
        let (page, next) = matched_page(items, definition.clone(), value)?;
        visit(&page, next.is_none())?;
        if next.is_none() {
            return Ok(());
        }
        after = next;
    }
}

/// Carry the source row key even when the librarian projects only nonunique fields.
pub(super) fn matched_page(
    sample: Sample,
    mut definition: Definition,
    value: i64,
) -> Result<(Preview, Option<PageCursor>), PreviewError> {
    // A summary has no row cursor. Never sum independent page counts.
    if definition.count.is_some() || definition.columns.is_empty() {
        return Err(PreviewError::Refused);
    }
    let source = InventorySource::for_version(definition.version).ok_or(PreviewError::Refused)?;
    let visible = definition.columns.len();
    let mut key_indices = Vec::new();
    for field in source.row_key() {
        let index = definition
            .columns
            .iter()
            .position(|column| column == field)
            .unwrap_or_else(|| {
                definition.columns.push(*field);
                definition.columns.len() - 1
            });
        key_indices.push(index);
    }
    let query = definition.sql().ok_or(PreviewError::Refused)?;
    let items = &sample.rows;
    let mut result =
        execute(items, &query, value, source, sample.matches).map_err(|_| PreviewError::Refused)?;
    let next = if result.partial_result {
        let last = result.rows.last().ok_or(PreviewError::Unavailable)?;
        Some(page_cursor(source, |i| {
            match last.get(*key_indices.get(i)?)? {
                Some(Cell::Integer(value)) => Some(*value),
                _ => None,
            }
        })?)
    } else if result.partial_source {
        let last = items
            .get(SOURCE_LIMIT - 1)
            .ok_or(PreviewError::Unavailable)?;
        Some(page_cursor(source, |i| integer_at(last, i))?)
    } else {
        None
    };
    result.columns.truncate(visible);
    for row in &mut result.rows {
        row.truncate(visible);
    }
    Ok((result, next))
}

fn page_cursor(
    source: InventorySource,
    key: impl Fn(usize) -> Option<i64>,
) -> Result<PageCursor, PreviewError> {
    let id = key(0).ok_or(PreviewError::Unavailable)?;
    let position = if source.row_key().len() == 2 {
        Some(key(1).ok_or(PreviewError::Unavailable)?)
    } else {
        None
    };
    Ok(PageCursor { id, position })
}

fn authorize(source: BlockSource, ctx: AuthContext<'_>) -> Authorization {
    let allowed = match ctx.action {
        AuthAction::Select => true,
        AuthAction::Read {
            table_name,
            column_name,
        } if table_name == source.name() => {
            // SQLite uses an empty column for count(*).
            column_name.is_empty()
                || source
                    .fields()
                    .iter()
                    .any(|field| field.name().eq_ignore_ascii_case(column_name))
                || (!matches!(source, BlockSource::Inventory(_))
                    && column_name.eq_ignore_ascii_case("rowid"))
        }
        AuthAction::Function { function_name } => {
            allowed_function(function_name)
                || source
                    .memberships()
                    .any(|relation| relation.name().eq_ignore_ascii_case(function_name))
        }
        _ => false,
    };
    if allowed {
        Authorization::Allow
    } else {
        Authorization::Deny
    }
}

fn isolate(
    source: impl Into<BlockSource>,
    items: &[SourceRow],
    mut matches: MembershipMatches,
) -> Result<Connection> {
    let source = source.into();
    let mut db = Connection::open_in_memory()?;
    for relation in source.memberships() {
        let pairs = matches.remove(&relation).unwrap_or_default();
        db.create_scalar_function(
            relation.name(),
            if relation.requires_pair() { 3 } else { -1 },
            rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            move |ctx| {
                let parent: i64 = ctx.get(0)?;
                if relation.requires_pair() {
                    let key = MembershipKey::Pair([ctx.get(1)?, ctx.get(2)?]);
                    return Ok(pairs.contains(&(parent, key)));
                }
                for index in 1..ctx.len() {
                    if pairs.contains(&(parent, MembershipKey::Id(ctx.get(index)?))) {
                        return Ok(true);
                    }
                }
                Ok(false)
            },
        )?;
    }
    let name = source.name();
    let columns = source
        .fields()
        .iter()
        .copied()
        .map(|field| {
            let constraint = if source.nullable(field) {
                ""
            } else {
                "NOT NULL"
            };
            let storage = match field.field_type() {
                FieldType::Integer => "INTEGER",
                FieldType::Amount => "BLOB",
                FieldType::IdentifierClass
                | FieldType::LanguageCode
                | FieldType::RelationProperty
                | FieldType::Text => "TEXT",
            };
            format!("{} {storage} {constraint}", field.name())
        })
        .collect::<Vec<_>>()
        .join(", ");
    let key = match source {
        BlockSource::Inventory(source) => format!(", PRIMARY KEY ({})", source.key_sql()),
        BlockSource::Assigned(_) | BlockSource::FundOrders => String::new(),
    };
    db.execute_batch(&format!(
        "PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;
        CREATE TABLE {name}({columns}{key}) STRICT"
    ))?;
    {
        let tx = db.transaction()?;
        {
            let parameters = vec!["?"; source.fields().len()].join(",");
            let mut insert = tx.prepare(&format!("INSERT INTO {name} VALUES ({parameters})"))?;
            for row in items.iter().take(SOURCE_LIMIT) {
                insert.execute(rusqlite::params_from_iter(row))?;
            }
        }
        tx.commit()?;
    }
    db.execute_batch("PRAGMA query_only=ON")?;
    for (limit, n) in [
        (Limit::SQLITE_LIMIT_LENGTH, 4096),
        (Limit::SQLITE_LIMIT_SQL_LENGTH, 4096),
        (
            Limit::SQLITE_LIMIT_COLUMN,
            i32::from(elzevir_app::reports::catalog::MAX_PROJECTION),
        ),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 24),
        (Limit::SQLITE_LIMIT_COMPOUND_SELECT, 4),
        (Limit::SQLITE_LIMIT_VDBE_OP, 2000),
        (Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 1),
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_PARSER_DEPTH, 64),
    ] {
        db.set_limit(limit, n)?;
    }
    db.authorizer(Some(move |ctx: AuthContext<'_>| authorize(source, ctx)))?;
    let deadline = Instant::now() + Duration::from_millis(250);
    let mut ticks = 0;
    db.progress_handler(
        100,
        Some(move || {
            ticks += 1;
            ticks >= 1000 || Instant::now() >= deadline
        }),
    )?;
    Ok(db)
}

fn membership_arguments(
    relation: Membership,
    tail: &[u8],
) -> Option<(Vec<MembershipOperand>, &[u8])> {
    let suffix = std::str::from_utf8(tail)
        .ok()?
        .trim_ascii_start()
        .strip_prefix('(')?;
    let (args, rest) = suffix.split_once(')')?;
    let (field, list) = args.split_once(',')?;
    if !field
        .trim_ascii()
        .eq_ignore_ascii_case(relation.parent().name())
    {
        return None;
    }
    Some((MembershipOperand::parse(list)?, rest.as_bytes()))
}

// Accept one SELECT over exactly one versioned inventory source.
// This conservative vocabulary also caps preparation complexity before SQLite runs.
// SQLite validates the syntax and independently enforces the isolated read policy.
pub(super) fn query_plan(sql: &str) -> Option<QueryPlan> {
    if sql.len() > 4096 || !sql.is_ascii() || sql.contains("--") {
        return None;
    }
    let mut selects = 0;
    let mut source = None;
    let mut fields = Vec::new();
    let mut operands = Vec::new();
    let mut tokens = 0;
    let mut numeric_expression = false;
    let mut text_field = false;
    let mut mixed = false;
    let mut depth = 0_usize;
    let mut chars = sql.as_bytes();
    while let Some((&first, rest)) = chars.split_first() {
        if first.is_ascii_alphanumeric() || first == b'_' {
            let len = chars
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                .count();
            let (word, tail) = chars.split_at(len);
            let identifier = std::str::from_utf8(word).ok()?;
            // Keep a numeric WHERE or HAVING independent of a grouped code.
            if ["from", "where", "group", "having", "order", "limit"]
                .iter()
                .any(|clause| identifier.eq_ignore_ascii_case(clause))
            {
                numeric_expression = false;
                text_field = false;
            }
            numeric_expression |= word.iter().all(u8::is_ascii_digit)
                || ["sum", "avg", "abs", "round", "between", "value"]
                    .iter()
                    .any(|function| identifier.eq_ignore_ascii_case(function));
            if let Some(relation) = Membership::from_name(identifier) {
                let (parsed, rest) = membership_arguments(relation, tail)?;
                tokens += 4 + parsed.len() * 2;
                MembershipOperand::include(&mut operands, relation, &parsed)?;
                chars = rest;
                continue;
            }
            if identifier.eq_ignore_ascii_case("select") {
                selects += 1;
            } else if let Some(relation) = InventorySource::from_name(identifier) {
                if source.replace(relation).is_some() {
                    return None;
                }
            } else if let Some(field) = InventorySource::ALL
                .iter()
                .find_map(|s| s.field(identifier))
            {
                text_field |= field.field_type() != FieldType::Integer;
                fields.push(field);
            } else if !word.iter().all(u8::is_ascii_digit)
                && !allowed_function(identifier)
                && ![
                    "from", "where", "as", "order", "group", "by", "having", "asc", "desc", "and",
                    "or", "not", "is", "null", "limit", "distinct", "case", "when", "then", "else",
                    "end", "between", "value",
                ]
                .iter()
                .any(|allowed| identifier.eq_ignore_ascii_case(allowed))
            {
                return None;
            }
            chars = tail;
        } else {
            // Separate projection columns, but keep arguments of one function together.
            match first {
                b'(' => depth += 1,
                b')' => depth = depth.checked_sub(1)?,
                b',' if depth == 0 => (numeric_expression, text_field) = (false, false),
                _ => {}
            }
            numeric_expression |= b"+-=<>!".contains(&first)
                || (first == b'*' && !rest.trim_ascii_start().starts_with(b")"));
            if !first.is_ascii_whitespace() && !b"(),:=<>!+-*.;".contains(&first) {
                return None;
            }
            chars = rest;
        }
        mixed |= numeric_expression && text_field;
        if !first.is_ascii_whitespace() {
            tokens += 1;
        }
    }
    // SQLite would silently coerce codes to numbers. Mixed comparisons must
    // pass the same typed predicate checks as the block editor.
    if mixed && Definition::from_sql(sql).is_none() {
        return None;
    }
    source
        .filter(|relation| {
            selects == 1
                && tokens <= 256
                && fields.iter().all(|field| relation.fields().contains(field))
                && operands
                    .iter()
                    .all(|(kind, _)| relation.allows_membership(*kind))
        })
        .map(|source| QueryPlan { source, operands })
}

pub(super) fn accepts_sql(sql: &str) -> bool {
    query_plan(sql)
        .is_some_and(|plan| execute(&[], sql, 0, plan.source, MembershipMatches::new()).is_ok())
}

pub(super) fn run_sample(
    sample: Sample,
    sql: &str,
    value: i64,
    plan: &QueryPlan,
) -> Result<Preview> {
    execute(&sample.rows, sql, value, plan.source, sample.matches)
}

#[cfg(test)]
pub(super) fn preview(items: &[SourceRow], sql: &str, value: i64) -> Result<Preview> {
    let plan = query_plan(sql).ok_or(Error::InvalidQuery)?;
    execute(items, sql, value, plan.source, MembershipMatches::new())
}

#[cfg(test)]
pub(super) fn block_page(
    items: &[SourceRow],
    definition: Definition,
    value: i64,
) -> Result<(Preview, Option<PageCursor>), PreviewError> {
    matched_page(
        Sample {
            rows: items.to_vec(),
            matches: MembershipMatches::new(),
        },
        definition,
        value,
    )
}

pub(super) fn branch_preview<Row: elzevir_app::reports::BranchTotal>(
    lines: &[Row],
    definition: &Definition,
    value: i64,
) -> Result<Preview> {
    if definition.version != Row::SOURCE as u8 {
        return Err(Error::InvalidQuery);
    }
    let sql = definition.branch_sql().ok_or(Error::InvalidQuery)?;
    let source = BlockSource::Assigned(Row::SOURCE);
    let mut bytes = 0;
    let mut rows = Vec::new();
    for line in lines.iter().take(SOURCE_LIMIT + 1) {
        let (_, branch) = line.branch().ok_or(Error::InvalidQuery)?;
        bytes += branch.len() + Row::MEASURES.len() * 24;
        if bytes > BYTE_LIMIT {
            return Err(Error::InvalidQuery);
        }
        let mut row = vec![Value::Text(branch.to_owned())];
        for measure in Row::MEASURES {
            row.push(Value::Integer(
                i64::try_from((measure.value)(line)).map_err(|_| Error::InvalidQuery)?,
            ));
        }
        rows.push(row);
    }
    execute(&rows, &sql, value, source, MembershipMatches::new())
}

// SQLite compares blobs bytewise. Flip the sign bit and store big-endian so
// comparisons preserve the full signed i128 order, even above i64::MAX.
fn amount_key(millionths: i128) -> Value {
    Value::Blob((millionths ^ i128::MIN).to_be_bytes().to_vec())
}

fn read_amount(key: &[u8]) -> Result<Balance> {
    let units = i128::from_be_bytes(key.try_into().map_err(|_| Error::InvalidQuery)?) ^ i128::MIN;
    Ok(Balance::from_millionths(units))
}

pub(super) fn fund_preview(
    lines: Vec<FundOrder>,
    definition: &Definition,
    amount: Amount,
) -> Result<Preview> {
    let sql = definition.fund_sql().ok_or(Error::InvalidQuery)?;
    let mut bytes = 0;
    let mut rows = Vec::new();
    for line in lines {
        let mut row = Vec::new();
        for field in BlockSource::FundOrders.fields() {
            let cell = match field {
                Field::FundCode => Value::Text(line.code.clone()),
                Field::FundName => Value::Text(line.name.clone()),
                Field::AllocatedAmount => amount_key(line.allocated.millionths().into()),
                Field::OrderedAmount => amount_key(line.totals.ordered.millionths()),
                Field::SpentAmount => amount_key(line.totals.spent.millionths()),
                Field::AvailableAmount => {
                    amount_key(line.totals.available(line.allocated).millionths())
                }
                _ => return Err(Error::InvalidQuery),
            };
            bytes += match &cell {
                Value::Text(s) => s.len(),
                Value::Blob(b) => b.len(),
                _ => return Err(Error::InvalidQuery),
            };
            row.push(cell);
        }
        if rows.len() == ROW_LIMIT || bytes > BYTE_LIMIT {
            return Err(Error::InvalidQuery);
        }
        rows.push(row);
    }
    execute(
        &rows,
        &sql,
        amount_key(amount.millionths().into()),
        BlockSource::FundOrders,
        MembershipMatches::new(),
    )
}

fn execute(
    items: &[SourceRow],
    sql: &str,
    value: impl rusqlite::ToSql,
    source: impl Into<BlockSource>,
    matches: MembershipMatches,
) -> Result<Preview> {
    let source = source.into();
    let db = isolate(source, items, matches)?;
    let mut stmt = db.prepare_with_flags(sql.trim(), PrepFlags::SQLITE_PREPARE_NO_VTAB)?;
    if !stmt.readonly() || stmt.is_explain() != 0 || stmt.column_count() == 0 {
        return Err(Error::InvalidQuery);
    }
    if stmt.parameter_count() != 0 {
        if stmt.parameter_name(1) != Some(":value") {
            return Err(Error::InvalidQuery);
        }
        stmt.raw_bind_parameter(1, value)?;
    }
    let columns: Vec<_> = stmt.column_names().map(str::to_owned).collect();
    let mut bytes = columns.iter().map(String::len).sum::<usize>();
    let mut query = stmt.raw_query();
    let mut rows = Vec::new();
    let mut partial_result = false;
    while let Some(row) = query.next()? {
        if rows.len() == ROW_LIMIT {
            partial_result = true;
            break;
        }
        let mut cells = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            let cell = match row.get_ref(index)? {
                ValueRef::Null => None,
                ValueRef::Integer(number) => Some(Cell::Integer(number)),
                ValueRef::Real(number) if number.is_finite() => Some(Cell::Real(number)),

                ValueRef::Text(text) => Some(Cell::Text(
                    std::str::from_utf8(text)
                        .map_err(|_| Error::InvalidQuery)?
                        .to_owned(),
                )),
                ValueRef::Blob(key) if source == BlockSource::FundOrders => {
                    Some(Cell::Amount(read_amount(key)?))
                }
                ValueRef::Real(_) | ValueRef::Blob(_) => return Err(Error::InvalidQuery),
            };
            bytes += match &cell {
                Some(Cell::Text(s)) => s.len(),
                // At most 39 digits for i128, plus a sign and decimal point.
                Some(Cell::Amount(_)) => 41,
                Some(_) => 24,
                None => 0,
            };
            if bytes > BYTE_LIMIT {
                return Err(Error::InvalidQuery);
            }
            cells.push(cell);
        }
        rows.push(cells);
    }
    Ok(Preview {
        columns,
        rows,
        sampled: items.len().min(SOURCE_LIMIT),
        partial_source: items.len() > SOURCE_LIMIT,
        partial_result,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fund_blocks_keep_exact_order_and_exclude_staff_sql() {
        use elzevir_app::reports::studio::Predicate;
        use elzevir_domain::acquisitions::totals::Totals;
        let threshold = 999_999_999_999_999_998_i64;
        let amount = Amount::from_millionths(threshold).unwrap();
        let lines = || {
            [
                0,
                i128::from(threshold) - 1,
                threshold.into(),
                i128::from(threshold) + 1,
                i128::from(i64::MAX) + 1,
            ]
            .into_iter()
            .map(|n| FundOrder {
                code: n.to_string(),
                name: String::new(),
                allocated: Amount::ZERO,
                totals: Totals {
                    ordered: Balance::from_millionths(n),
                    spent: Balance::ZERO,
                },
            })
            .collect()
        };
        let field = Field::OrderedAmount;
        let mut definition = Definition {
            count: None,
            group_by: Vec::new(),
            version: BlockSource::FUND_VERSION,
            columns: vec![field],
            filter: None,
        };
        let sql = definition.fund_sql().unwrap();
        assert!(!accepts_sql(&sql));
        assert!(Definition::from_sql(&sql).is_none());
        assert!(definition.sql().is_none() && definition.branch_sql().is_none());
        let result = fund_preview(lines(), &definition, amount).unwrap();
        let values = result
            .rows
            .iter()
            .map(|r| r[0].as_ref().unwrap().to_string())
            .collect::<Vec<_>>();
        assert_eq!(
            values,
            [
                "0.000000",
                "999999999999.999997",
                "999999999999.999998",
                "999999999999.999999",
                "9223372036854.775808"
            ]
        );
        definition.columns = vec![Field::FundCode];
        for (predicate, count) in [
            (Predicate::Equal(field), 1),
            (Predicate::NotEqual(field), 4),
            (Predicate::Less(field), 2),
            (Predicate::LessOrEqual(field), 3),
            (Predicate::Greater(field), 2),
            (Predicate::GreaterOrEqual(field), 3),
        ] {
            definition.filter = Some(predicate);
            assert_eq!(
                fund_preview(lines(), &definition, amount)
                    .unwrap()
                    .rows
                    .len(),
                count
            );
        }
    }

    #[test]
    fn assigned_sources_share_the_fixed_reports_measures_and_exclude_staff_sql() {
        fn check_measures<R: elzevir_app::reports::BranchTotal>() {
            assert!(
                BlockSource::Assigned(R::SOURCE)
                    .fields()
                    .iter()
                    .skip(1)
                    .map(|f| f.dictionary_entry().1)
                    .eq(R::MEASURES.iter().map(|m| m.label))
            );
        }
        check_measures::<elzevir_app::reports::CirculationLine>();
        check_measures::<elzevir_app::reports::PatronsLine>();
        assert!(!accepts_sql("SELECT registered FROM branch_patrons_v1"));
        assert!(!accepts_sql("SELECT checkouts FROM branch_circulation_v1"));
    }

    #[test]
    fn patron_blocks_reject_category_rows_and_mismatched_sources() {
        use elzevir_app::reports::{PatronGroup, PatronsLine};
        let category = PatronsLine {
            branch: "East".into(),
            group: PatronGroup::Category("Adult".into()),
            patrons: 4,
            active: 2,
        };
        let mut blocks: Definition =
            serde_json::from_str(r#"{"version":102,"columns":["branch_name"],"filter":null}"#)
                .unwrap();
        assert!(branch_preview(&[category], &blocks, 0).is_err());
        blocks.version = 101;
        assert!(branch_preview::<PatronsLine>(&[], &blocks, 0).is_err());
    }

    #[test]
    fn circulation_blocks_use_only_the_scoped_totals_and_filter_before_projection() {
        use elzevir_app::reports::CirculationLine;
        use elzevir_domain::catalog::BranchId;
        let line = |id, checkouts, returns| CirculationLine {
            branch_id: BranchId(id),
            branch: "Same".into(),
            category: None,
            checkouts,
            returns,
            local_uses: 0,
        };
        let rows = [line(1, 0, 4), line(2, 2, 3), line(3, 1, 2)];
        let mut definition: Definition = serde_json::from_str(
            r#"{"version":101,"columns":["returns","branch_name"],"filter":{"greater":"checkouts"}}"#,
        ).unwrap();
        let preview = branch_preview(&rows, &definition, 0).unwrap();
        assert_eq!(preview.sampled, 3);
        assert_eq!(preview.columns, ["returns", "branch_name"]);
        assert_eq!(
            preview.rows,
            [
                vec![Some(Cell::Integer(3)), Some(Cell::Text("Same".into()))],
                vec![Some(Cell::Integer(2)), Some(Cell::Text("Same".into()))],
            ]
        );
        let many = (1..=1001).map(|id| line(id, 1, 0)).collect::<Vec<_>>();
        let capped = branch_preview(&many, &definition, 0).unwrap();
        assert_eq!((capped.sampled, capped.rows.len()), (1000, 100));
        assert!(capped.partial_source && capped.partial_result);
        assert!(definition.sql().is_none());
        definition.columns.push(Field::ItemId);
        assert!(branch_preview(&rows, &definition, 0).is_err());
    }

    #[test]
    fn connection_itself_enforces_the_boundary() {
        let db = isolate(
            InventorySource::Inventory,
            &[[1, 2, 3, 3, 0].map(Value::Integer).to_vec()],
            MembershipMatches::new(),
        )
        .unwrap();
        for statement in [
            "PRAGMA user_version",
            "SELECT name FROM sqlite_schema",
            "DELETE FROM inventory_v1",
            "BEGIN",
            "SELECT random()",
        ] {
            assert!(db.prepare(statement).is_err(), "{statement}");
        }
        let permitted = db
            .query_row("SELECT count(*) FROM inventory_v1", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        assert_eq!(permitted, 1);
    }

    #[test]
    fn computation_budget_interrupts_only_its_disposable_connection() {
        let rows: Vec<_> = (1..=1000)
            .map(|id| [id, 1, 1, 1, 0].map(Value::Integer).to_vec())
            .collect();
        let db = isolate(InventorySource::Inventory, &rows, MembershipMatches::new()).unwrap();
        // Drive the VM with trusted fixture SQL to test the inner execution budget
        // independently of the smaller vocabulary of the public editor.
        let result = db.query_row(
            "SELECT sum(a.withdrawn+b.withdrawn) FROM inventory_v1 a,inventory_v1 b",
            [],
            |r| r.get::<_, i64>(0),
        );
        assert!(
            matches!(result,Err(Error::SqliteFailure(err,_)) if err.code==rusqlite::ErrorCode::OperationInterrupted)
        );
        assert_eq!(
            preview(&rows, "SELECT count(*) FROM inventory_v1", 0)
                .unwrap()
                .rows
                .len(),
            1
        );
    }
}

#[cfg(test)]
mod paging_tests {
    use super::*;
    use elzevir_app::reports::studio::Predicate;

    #[test]
    fn full_export_keeps_one_snapshot_across_writes_and_releases_it_on_exit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("inventory.db");
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
             WITH RECURSIVE ids(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM ids WHERE n<202)
             INSERT INTO items SELECT n,17,2,2,0 FROM ids",
        ).unwrap();
        let pool = crate::ReadPool::open(&path, std::num::NonZeroUsize::MIN).unwrap();
        let mut reader = pool.export_reader().unwrap();
        let definition = Definition {
            count: None,
            group_by: Vec::new(),
            version: 1,
            columns: vec![Field::ItemId],
            filter: Some(Predicate::Equal(Field::Withdrawn)),
        };
        let mut ids = Vec::new();
        visit_snapshot(&mut reader, &definition, 0, &mut |page, last| {
            if ids.is_empty() {
                assert!(!last);
                writer
                    .execute_batch(
                        "BEGIN;
                     UPDATE items SET withdrawn=1 WHERE id=150;
                     DELETE FROM items WHERE id=201;
                     INSERT INTO items VALUES(203,17,2,2,0);
                     COMMIT;",
                    )
                    .unwrap();
                let flag: i64 = pool
                    .read(|db| {
                        db.query_row("SELECT withdrawn FROM items WHERE id=150", [], |r| r.get(0))
                    })
                    .unwrap();
                assert_eq!(flag, 1);
            }
            ids.extend(page.rows.iter().map(|row| row[0].clone()));
            Ok(())
        })
        .unwrap();
        let expected = |id| Some(Cell::Integer(id));
        assert_eq!(ids, (1..=202).map(expected).collect::<Vec<_>>());
        ids.clear();
        visit_snapshot(&mut reader, &definition, 0, &mut |page, _| {
            ids.extend(page.rows.iter().map(|row| row[0].clone()));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            ids,
            (1..=203)
                .filter(|id| ![150, 201].contains(id))
                .map(expected)
                .collect::<Vec<_>>()
        );
        let stopped = visit_snapshot(&mut reader, &definition, 0, &mut |_, last| {
            assert!(!last);
            Err(PreviewError::Refused)
        });
        assert!(matches!(stopped, Err(PreviewError::Refused)));
        assert!(reader.is_autocommit());
        let busy: i64 = writer
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))
            .unwrap();
        assert_eq!(busy, 0);
    }

    #[test]
    fn live_pages_cross_empty_chunks_and_keep_repeated_projection_values() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
            WITH RECURSIVE ids(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM ids WHERE n<1230)
            INSERT INTO items SELECT n*2,17,2,2,n>1000 FROM ids").unwrap();
        let definition = Definition {
            count: None,
            group_by: Vec::new(),
            version: 1,
            columns: vec![Field::InstanceId],
            filter: Some(Predicate::Equal(Field::Withdrawn)),
        };
        let mut after = None;
        for (size, expected_cursor) in [
            (0, Some(2000)),
            (100, Some(2200)),
            (100, Some(2400)),
            (30, None),
        ] {
            let items = sample_after(&db, InventorySource::Inventory, after).unwrap();
            let (page, next) = block_page(&items, definition.clone(), 1).unwrap();
            assert_eq!(page.columns, ["instance_id"]);
            assert_eq!(page.rows, vec![vec![Some(Cell::Integer(17))]; size]);
            assert_eq!(
                next,
                expected_cursor.map(|id| PageCursor { id, position: None })
            );
            after = next;
        }
    }
}
