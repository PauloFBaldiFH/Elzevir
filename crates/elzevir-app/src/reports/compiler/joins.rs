// SPDX-License-Identifier: GPL-3.0-or-later
//! Tables of a statement, each under an alias, and the rows a relation leads to.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::totals::FundValues;
use jiff::civil::Date;

use super::{Access, Bound, CompileError, Filled, Given, Rules, Statement};
use crate::reports::definition::Question;
use crate::reports::model::{
    Entity, EntityId, Exposure, Field, Link, Many, Relation, Scope, Stored,
};

/// What the parts of one statement share: its values and the numbers of its aliases.
pub(super) struct Builder<'a> {
    questions: &'a [Question],
    answers: &'a [Vec<Given>],
    pub(super) today: Date,
    values: Vec<Bound>,
    aliases: usize,
    access: Access<'a>,
    rules: Rules,
    /// The parameter with the branches of the account, once something is limited by them.
    branches: Option<String>,
    /// The parameter with the funds the account may use, once something is limited by them.
    funds: Option<String>,
    /// How the library sums its funds.
    pub(super) fund_values: FundValues,
    /// The parameter with the day of the run, once a field counts from it.
    day_of_run: Option<String>,
    /// The personal fields used, by name.
    personal: Vec<&'static str>,
    /// Whether each line also says which patrons are behind its personal fields.
    pub(super) traces: bool,
    /// Whether a personal field was read where a line cannot say of whom.
    untraced: bool,
    refused: Option<CompileError>,
}

/// The tables one `SELECT` reads.
pub(super) struct From {
    root: Reached,
    /// What keeps the rows of the entity itself to those the account may read.
    within: Option<String>,
    /// The table of the entity and each join, in order.
    tables: Vec<String>,
    /// Each relation followed so far, by the names that lead to it. It is joined once,
    /// however many fields use it.
    reached: Vec<(Vec<&'static str>, Reached)>,
    /// The number of the patron behind each personal field read of these rows.
    patrons: Vec<String>,
}

/// One row of an entity under its alias.
#[derive(Clone)]
pub(super) struct Reached {
    pub(super) entity: &'static Entity,
    pub(super) alias: String,
    /// Whether there can be no row.
    pub(super) optional: bool,
}

impl Reached {
    /// The column that identifies the row.
    pub(super) fn key(&self) -> String {
        format!("{}.{}", self.alias, self.entity.identifier())
    }
}

impl From {
    /// The columns that identify a row, in order.
    pub(super) fn key(&self) -> impl Iterator<Item = String> + '_ {
        let Reached { entity, alias, .. } = &self.root;
        entity
            .key
            .iter()
            .map(move |column| format!("{alias}.{column}"))
    }

    /// Notes that something personal was read of this row.
    fn read_of(&mut self, patron: String) {
        if !self.patrons.contains(&patron) {
            self.patrons.push(patron);
        }
    }

    /// The patrons noted so far.
    pub(super) fn patrons(&self) -> &[String] {
        &self.patrons
    }

    /// Those of `rows`, set down as columns of `alias`.
    pub(super) fn patrons_from(&mut self, rows: &Self, alias: &str) {
        for at in 1..=rows.patrons.len() {
            self.read_of(format!("{alias}.p{at}"));
        }
    }

    pub(super) fn within(&self) -> Option<String> {
        self.within.clone()
    }

    /// Starts from the rows of `alias`, which holds the key of the entity in its columns `k1`
    /// on, instead of from all of them.
    pub(super) fn led_by(&mut self, alias: &str) {
        let same: Vec<_> = (self.key().enumerate())
            .map(|(at, column)| format!("{column} = {alias}.k{}", at + 1))
            .collect();
        if let Some(first) = self.tables.first_mut() {
            *first = format!("{alias} JOIN {first} ON {}", same.join(" AND "));
        }
    }

    pub(super) fn sql(&self) -> String {
        self.tables.join("\n")
    }
}

impl<'a> Builder<'a> {
    pub(super) fn new(filled: Filled<'a>, access: Access<'a>, rules: Rules) -> Self {
        let Filled {
            report,
            answers,
            today,
            funds,
        } = filled;
        Self {
            questions: &report.definition().questions,
            answers,
            ..Self::bare(access, rules, today, funds)
        }
    }

    /// For a statement that is of no report, so it asks nothing.
    pub(super) fn bare(
        access: Access<'a>,
        rules: Rules,
        today: Date,
        fund_values: FundValues,
    ) -> Self {
        Self {
            questions: &[],
            answers: &[],
            today,
            values: Vec::new(),
            aliases: 0,
            access,
            rules,
            branches: None,
            funds: None,
            fund_values,
            day_of_run: None,
            personal: Vec::new(),
            traces: false,
            untraced: false,
            refused: None,
        }
    }

    /// The statement, unless a field in it is not for this account.
    pub(super) fn finish(self, sql: &str) -> Result<Statement, CompileError> {
        // Asking only whether a value is there does not read what was bound to work it out, and
        // the database refuses more values than the statement has parameters.
        let (sql, values) = only_read(sql, self.values);
        self.refused.map_or(Ok(Statement { sql, values }), Err)
    }

    /// Notes a field the statement uses, shown or not: a filter tells about it as well.
    pub(super) fn expose(&mut self, field: &'static Field) {
        let exposure = (self.rules.exposure)(field);
        if matches!(exposure, Exposure::Personal(_)) && !self.personal.contains(&field.name) {
            self.personal.push(field.name);
        }
        if let Exposure::Restricted(permission) | Exposure::Personal(permission) = exposure
            && !self.access.permissions.contains(&permission)
        {
            self.refused.get_or_insert(CompileError::Forbidden {
                field: field.label,
                permission,
            });
        }
    }

    /// Notes whose personal field was read.
    pub(super) fn trace(&mut self, from: &mut From, row: &Reached, field: &'static Field) {
        if matches!((self.rules.exposure)(field), Exposure::Personal(_)) {
            match row.entity.person() {
                Some(column) => from.read_of(format!("{}.{column}", row.alias)),
                None => self.untraced = true,
            }
        }
    }

    /// Notes that nothing will say which patrons were read in the rows of this list.
    pub(super) fn lose(&mut self, rows: &From) {
        self.untraced |= !rows.patrons.is_empty();
    }

    /// Whether there are patrons no line names.
    pub(super) const fn untraced(&self) -> bool {
        self.untraced
    }

    /// Whether something read so far is limited by the branches of the account.
    pub(super) const fn limited(&self) -> bool {
        self.branches.is_some()
    }

    /// Whether something read so far is limited by the funds of the account.
    pub(super) const fn limited_to_funds(&self) -> bool {
        self.funds.is_some()
    }

    /// The personal fields used so far, in no order that matters.
    pub(super) fn personal(&self) -> Vec<&'static str> {
        self.personal.clone()
    }

    /// Notes an entity the account may not open.
    fn open(&mut self, entity: &'static Entity) {
        let needs = (self.rules.needs)(entity);
        let held = |permission| self.access.permissions.contains(permission);
        if let [permission, ..] = *needs
            && !needs.iter().any(held)
        {
            self.refused.get_or_insert(CompileError::Closed {
                entity: entity.label,
                permission,
            });
        }
    }

    /// What keeps the rows under this alias to those the account may read, if anything does.
    pub(super) fn scope(&mut self, entity: &'static Entity, alias: &str) -> Option<String> {
        self.open(entity);
        let columns = match (self.rules.scope)(entity) {
            Scope::Institution => return None,
            Scope::GrantedBranch(columns) => columns,
            Scope::PartOf(whole) => return Some(self.part_of(entity, alias, whole)),
            Scope::NamedFund(column) => return Some(self.named_fund(alias, column)),
        };
        let of: Vec<_> = (columns.iter())
            .map(|column| self.of_granted(&format!("{alias}.{column}")))
            .collect();
        Some(match of.as_slice() {
            [one] => one.clone(),
            several => format!("({})", several.join(" OR ")),
        })
    }

    /// Whether this is the number of a branch granted to the account for reports.
    fn of_granted(&mut self, branch: &str) -> String {
        let branches = if let Some(known) = &self.branches {
            known.clone()
        } else {
            let list: serde_json::Value = self.access.branches.iter().map(|id| id.0).collect();
            let list = self.bind(Bound::Text(list.to_string()));
            self.branches.insert(list).clone()
        };
        format!("{branch} IN (SELECT value FROM json_each({branches}))")
    }

    /// The same, as a value of its own.
    pub(super) fn granted(&mut self, branch: &str) -> String {
        format!("({})", self.of_granted(branch))
    }

    /// What keeps rows to those of the funds the account may use.
    fn named_fund(&mut self, alias: &str, column: &str) -> String {
        let funds = if let Some(known) = &self.funds {
            known.clone()
        } else {
            let list: serde_json::Value = self.access.funds.iter().map(|id| id.0).collect();
            let list = self.bind(Bound::Text(list.to_string()));
            self.funds.insert(list).clone()
        };
        format!("{alias}.{column} IN (SELECT value FROM json_each({funds}))")
    }

    /// What keeps rows to those that are part of a row the account may read.
    fn part_of(&mut self, entity: &'static Entity, alias: &str, whole: &str) -> String {
        // The test of the model finds every relation declared so.
        let Some((relation, Link::Column(column))) =
            (entity.relation(whole)).map(|relation| (relation, relation.link))
        else {
            return "0".to_owned();
        };
        let target = relation.target.entity();
        let whole = self.alias();
        let within = self
            .scope(target, &whole)
            .map_or_else(String::new, |scope| format!(" AND {scope}"));
        format!(
            "(EXISTS (SELECT 1 FROM {table} {whole} WHERE {whole}.{key} = {alias}.{column}{within}))",
            table = rows(target, None),
            key = target.identifier(),
        )
    }

    /// Binds a value and returns its parameter.
    pub(super) fn bind(&mut self, value: Bound) -> String {
        self.values.push(value);
        format!("?{}", self.values.len())
    }

    /// The parameter with the day of the run. A field read twice has it once.
    pub(super) fn day_of_run(&mut self) -> String {
        if let Some(bound) = &self.day_of_run {
            return bound.clone();
        }
        let bound = self.bind(Bound::Text(self.today.to_string()));
        self.day_of_run.insert(bound).clone()
    }

    /// The answers to a question. The check that made the report declared every question, and
    /// `fit` gave each its answers.
    pub(super) fn answers(&self, name: &str) -> &'a [Given] {
        self.questions
            .iter()
            .zip(self.answers)
            .find(|(question, _)| question.name == name)
            .map_or(&[], |(_, given)| given)
    }

    pub(super) fn alias(&mut self) -> String {
        self.aliases += 1;
        format!("t{}", self.aliases)
    }

    pub(super) fn from(&mut self, entity: EntityId) -> From {
        self.rows_of(entity, None)
    }

    /// The rows of a list that belong to this row.
    pub(super) fn list(&mut self, many: &Many, row: &Reached) -> From {
        self.rows_of(many.target, Some((many.column, &row.key())))
    }

    fn rows_of(&mut self, entity: EntityId, of: Option<(&str, &str)>) -> From {
        let entity = entity.entity();
        let alias = self.alias();
        let belongs = match (entity.stored, of) {
            (Stored::Table(_), Some((column, key))) => Some(format!("{alias}.{column} = {key}")),
            _ => None,
        };
        let scope = match (of, (self.rules.scope)(entity)) {
            // Whoever reads the row of the list reads what is part of it.
            (Some(_), Scope::PartOf(_)) => {
                self.open(entity);
                None
            }
            _ => self.scope(entity, &alias),
        };
        let ours = of.is_none().then(|| ours(entity, &alias)).flatten();
        let covered = covered(entity, &alias);
        let within = belongs.into_iter().chain(scope).chain(ours).chain(covered);
        From {
            within: within.reduce(|belongs, scope| format!("{belongs} AND {scope}")),
            tables: vec![format!("{} {alias}", rows(entity, of))],
            root: Reached {
                entity,
                alias,
                optional: false,
            },
            reached: Vec::new(),
            patrons: Vec::new(),
        }
    }

    /// The row these relations lead to, joined if it is not yet.
    pub(super) fn follow(&mut self, from: &mut From, steps: &[&'static Relation]) -> Reached {
        let mut names = Vec::new();
        let mut row = from.root.clone();
        for step in steps {
            names.push(step.name);
            if let Some((_, known)) = from.reached.iter().find(|(path, _)| *path == names) {
                row = known.clone();
                continue;
            }
            row = self.join(from, &row, step);
            from.reached.push((names.clone(), row.clone()));
        }
        row
    }

    fn join(&mut self, from: &mut From, row: &Reached, step: &Relation) -> Reached {
        let entity = step.target.entity();
        let alias = self.alias();
        let target = match step.link {
            Link::Column(column) => format!("{}.{column}", row.alias),
            Link::First(first) => {
                let list = self.alias();
                format!(
                    "(SELECT {list}.{to} FROM {table} {list} WHERE {list}.{of} = {key} \
                     AND {list}.{flag} <> 0 ORDER BY {list}.{order} LIMIT 1)",
                    to = first.to,
                    table = first.table,
                    of = first.from,
                    key = row.key(),
                    flag = first.flag,
                    order = first.order,
                )
            }
        };
        // A row that leads nowhere, or to a row that is not for this account, stays in the
        // report, so what is beyond it may be missing.
        let scope = if step.whole {
            self.open(entity);
            None
        } else {
            self.scope(entity, &alias)
        };
        let optional = row.optional || step.optional || scope.is_some();
        let within = scope
            .map(|scope| format!(" AND {scope}"))
            .unwrap_or_default();
        let join = match from.root.entity.stored {
            _ if optional => "LEFT JOIN",
            Stored::Table(_) => "JOIN",
            // There is no index on rows of several tables, so they are read first and lead to
            // the others. Left to choose, SQLite can build one for each run.
            Stored::Arms(_) => "CROSS JOIN",
        };
        let reached = Reached {
            entity,
            alias,
            optional,
        };
        from.tables.push(format!(
            "{join} {table} {alias} ON {key} = {target}{within}",
            table = rows(entity, None),
            alias = reached.alias,
            key = reached.key(),
        ));
        reached
    }
}

/// What keeps the rows of the collection to what is of the library: the book a partner lent
/// is in the catalog only to be lent (docs/specs/circulation/interlibrary-loan.md, item 33).
/// Its loans are read as any other.
fn ours(entity: &Entity, alias: &str) -> Option<String> {
    let lent = match entity.stored.table()? {
        // A copy from our own shelves is a request with a report and a permission of its own
        // (docs/specs/circulation/article-copies.md, item 22).
        "interlibrary_requests" => "SELECT request_id FROM article_copies",
        "items" => "SELECT item_id FROM interlibrary_arrivals WHERE item_id IS NOT NULL",
        "instances" => {
            "SELECT instance_id FROM interlibrary_arrivals WHERE instance_id IS NOT NULL"
        }
        "works" => {
            "SELECT i.work_id FROM interlibrary_arrivals a JOIN instances i ON i.id = a.instance_id \
             WHERE NOT EXISTS (SELECT 1 FROM instances o WHERE o.work_id = i.work_id AND o.id <> i.id)"
        }
        _ => return None,
    };
    Some(format!("{alias}.id NOT IN ({lent})"))
}

/// Sensitive data is a list of its own, which asks for its permission: the other one never has
/// it (docs/specs/circulation/patron-attributes.md, item 30).
fn covered(entity: &Entity, alias: &str) -> Option<String> {
    let which = match entity.name {
        "patron_field_value" => "NOT EXISTS",
        "patron_sensitive_value" => "EXISTS",
        _ => return None,
    };
    Some(format!(
        "{which} (SELECT 1 FROM patron_fields marked
         WHERE marked.id = {alias}.field_id AND marked.purpose IS NOT NULL)"
    ))
}

/// Where the rows of an entity are read, all of them or those of a list, whose column has this
/// key. In several tables, each looks for the key in an index of its own: a condition on what
/// they are together would read all of them for every key.
pub(super) fn rows(entity: &Entity, of: Option<(&str, &str)>) -> String {
    let arms = match entity.stored {
        Stored::Table(table) => return table.to_owned(),
        Stored::Arms(arms) => arms,
    };
    let arms: Vec<_> = arms
        .iter()
        .map(|arm| {
            let columns: Vec<_> = (arm.columns.iter())
                .map(|(name, is)| format!("{is} AS {name}"))
                .collect();
            let of = of
                .and_then(|(column, key)| Some((arm.column(column)?, key)))
                .map_or_else(String::new, |(is, key)| format!(" WHERE {is} = {key}"));
            format!("SELECT {} FROM {}{of}", columns.join(", "), arm.table)
        })
        .collect();
    format!("({})", arms.join(" UNION ALL "))
}

/// The statement with only the values it reads, each under its new number. Texts from outside
/// are always values, so no other question mark is in it.
fn only_read(sql: &str, values: Vec<Bound>) -> (String, Vec<Bound>) {
    // Each piece after the first starts with the number of a parameter.
    let mut pieces = sql.split('?');
    let mut text = pieces.next().unwrap_or_default().to_owned();
    let pieces: Vec<(usize, &str)> = pieces
        .filter_map(|piece| {
            let end = piece.find(|next: char| !next.is_ascii_digit());
            let (number, rest) = piece.split_at(end.unwrap_or(piece.len()));
            Some((number.parse().ok()?, rest))
        })
        .collect();
    let read: BTreeSet<_> = pieces.iter().map(|(number, _)| *number).collect();
    for (number, rest) in pieces {
        text.push('?');
        text.push_str(&read.range(..=number).count().to_string());
        text.push_str(rest);
    }
    let values = (1..).zip(values);
    let values = values.filter_map(|(number, value)| read.contains(&number).then_some(value));
    (text, values.collect())
}
