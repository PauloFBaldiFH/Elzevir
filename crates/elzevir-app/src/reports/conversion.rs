// SPDX-License-Identifier: GPL-3.0-or-later
//! Lossless import of the canonical inventory block SQL subset.
//! Other valid SQL remains in the SQL editor and can still be run.

use super::studio::{Definition, Field, Predicate};

impl Definition {
    /// Recognizes the projected fields, parameter predicates and deterministic order
    /// that version one blocks can reproduce. Rejects the entire input on mismatch.
    #[must_use]
    pub fn from_sql(sql: &str) -> Option<Self> {
        if sql.len() > 4096
            || !sql.is_ascii()
            || sql
                .split(':')
                .skip(1)
                .any(|tail| !tail.starts_with("value"))
        {
            return None;
        }
        let mut normalized = String::new();
        let mut chars = sql.chars().peekable();
        while let Some(ch) = chars.next() {
            if ",()=><!;".contains(ch) {
                normalized.push(' ');
                normalized.push(ch);
                if let Some(second) =
                    chars.next_if(|&next| matches!((ch, next), ('<' | '>' | '!', '=') | ('<', '>')))
                {
                    normalized.push(second);
                }
                normalized.push(' ');
            } else {
                normalized.push(ch.to_ascii_lowercase());
            }
        }
        let mut tokens = Tokens(normalized.split_ascii_whitespace().collect());
        tokens.0.reverse();
        tokens.take("select")?;
        let mut columns = vec![tokens.field()?];
        while tokens.peek() == Some(",") {
            tokens.take(",")?;
            columns.push(tokens.field()?);
        }
        tokens.take("from")?;
        tokens.take("inventory_v1")?;
        let filter = if tokens.peek() == Some("where") {
            tokens.take("where")?;
            Some(tokens.expression(0)?)
        } else {
            None
        };
        tokens.take("order")?;
        tokens.take("by")?;
        tokens.take("item_id")?;
        if tokens.peek() == Some("asc") {
            tokens.take("asc")?;
        }
        if tokens.peek() == Some(";") {
            tokens.take(";")?;
        }
        if !tokens.0.is_empty() {
            return None;
        }
        let definition = Self {
            version: 1,
            columns,
            filter,
        };
        definition.sql()?;
        Some(definition)
    }
}

struct Tokens<'a>(Vec<&'a str>);

impl<'a> Tokens<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.0.last().copied()
    }
    fn take(&mut self, word: &str) -> Option<()> {
        (self.0.pop()? == word).then_some(())
    }
    fn field(&mut self) -> Option<Field> {
        let name = self.0.pop()?;
        [
            Field::ItemId,
            Field::InstanceId,
            Field::HomeBranchId,
            Field::HoldingBranchId,
            Field::Withdrawn,
        ]
        .into_iter()
        .find(|f| f.name() == name)
    }
    // One binary group per level, with parenthesized children. This avoids imposing
    // one interpretation of an unparenthesized chain with mixed SQL precedence.
    fn expression(&mut self, depth: usize) -> Option<Predicate> {
        if depth > 16 {
            return None;
        }
        let left = self.atom(depth)?;
        let Some(op @ ("and" | "or")) = self.peek() else {
            return Some(left);
        };
        self.take(op)?;
        let pair = Box::new([left, self.atom(depth)?]);
        Some(if op == "and" {
            Predicate::And(pair)
        } else {
            Predicate::Or(pair)
        })
    }
    fn atom(&mut self, depth: usize) -> Option<Predicate> {
        if self.peek() == Some("not") {
            self.take("not")?;
            self.take("(")?;
            let child = self.expression(depth + 1)?;
            self.take(")")?;
            return Some(Predicate::Not(Box::new(child)));
        }
        if self.peek() == Some("(") {
            self.take("(")?;
            let child = self.expression(depth + 1)?;
            self.take(")")?;
            return Some(child);
        }
        let field = self.field()?;
        let op = self.0.pop()?;
        self.take(":value")?;
        match op {
            "=" => Some(Predicate::Equal(field)),
            ">" => Some(Predicate::Greater(field)),
            "!=" | "<>" => Some(Predicate::NotEqual(field)),
            "<" => Some(Predicate::Less(field)),
            "<=" => Some(Predicate::LessOrEqual(field)),
            ">=" => Some(Predicate::GreaterOrEqual(field)),
            _ => None,
        }
    }
}
