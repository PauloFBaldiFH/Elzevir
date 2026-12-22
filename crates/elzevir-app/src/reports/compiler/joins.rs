// SPDX-License-Identifier: GPL-3.0-or-later
//! Tables of a statement, each under an alias, and the rows a relation leads to.

use super::{Bound, Given};
use crate::reports::definition::{Definition, Question, Reach, ReachMany};
use crate::reports::model::{Entity, EntityId, Link, Relation};

/// What the parts of one statement share: its values and the numbers of its aliases.
pub(super) struct Builder<'a> {
    questions: &'a [Question],
    answers: &'a [Vec<Given>],
    values: Vec<Bound>,
    aliases: usize,
}

/// The tables one `SELECT` reads.
pub(super) struct From {
    root: Reached,
    /// The table of the entity and each join, in order.
    tables: Vec<String>,
    /// Each relation followed so far, by the names that lead to it. It is joined once,
    /// however many fields use it.
    reached: Vec<(Vec<&'static str>, Reached)>,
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
    pub(super) fn alias(&self) -> &str {
        &self.root.alias
    }

    pub(super) fn sql(&self) -> String {
        self.tables.join("\n")
    }
}

impl<'a> Builder<'a> {
    pub(super) fn new(
        definition: &'a Definition<Reach, ReachMany>,
        answers: &'a [Vec<Given>],
    ) -> Self {
        Self {
            questions: &definition.questions,
            answers,
            values: Vec::new(),
            aliases: 0,
        }
    }

    pub(super) fn into_values(self) -> Vec<Bound> {
        self.values
    }

    /// Binds a value and returns its parameter.
    pub(super) fn bind(&mut self, value: Bound) -> String {
        self.values.push(value);
        format!("?{}", self.values.len())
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
        let entity = entity.entity();
        let alias = self.alias();
        From {
            tables: vec![format!("{} {alias}", entity.table)],
            root: Reached {
                entity,
                alias,
                optional: false,
            },
            reached: Vec::new(),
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
        // A row that leads nowhere stays in the report, so what is beyond it may be missing.
        let optional = row.optional || step.optional;
        let join = if optional { "LEFT JOIN" } else { "JOIN" };
        let reached = Reached {
            entity,
            alias,
            optional,
        };
        from.tables.push(format!(
            "{join} {table} {alias} ON {key} = {target}",
            table = entity.table,
            alias = reached.alias,
            key = reached.key(),
        ));
        reached
    }
}
