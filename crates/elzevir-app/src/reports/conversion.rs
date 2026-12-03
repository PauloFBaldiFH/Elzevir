// SPDX-License-Identifier: GPL-3.0-or-later
//! Lossless import of the canonical inventory block SQL subset.
//! Other valid SQL remains in the SQL editor and can still be run.

use super::studio::{Definition, Field, Predicate};

/// Why a SQL draft cannot be represented by the inventory block editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConversionError {
    /// The input is outside the single ASCII SELECT syntax.
    #[error("expected one ASCII SELECT statement")]
    Statement,
    /// The SQL text or filter tree exceeds the editor budget.
    #[error("query exceeds the block editor limits")]
    Limit,
    /// The projection must consist of distinct inventory fields.
    #[error("expected unique inventory fields")]
    Columns,
    /// Aggregate functions and grouping require SQL mode.
    #[error("aggregation requires SQL mode")]
    Aggregation,
    /// The source must be `inventory_v1` without joins.
    #[error("expected a single inventory_v1 source")]
    Source,
    /// The filter cannot be represented by the supported predicate blocks.
    #[error("unsupported block filter")]
    Filter,
    /// Each comparison must use the bound integer parameter.
    #[error("expected the :value parameter")]
    Parameter,
    /// Rows must be ordered by ascending item ID.
    #[error("expected ascending item ID order")]
    Order,
    /// An additional clause or statement follows the supported query.
    #[error("additional SQL clause or statement")]
    ExtraClause,
}

impl Definition {
    /// Recognizes the projected fields, parameter predicates and deterministic order
    /// that version one blocks can reproduce. Rejects the entire input on mismatch.
    #[must_use]
    pub fn from_sql(sql: &str) -> Option<Self> {
        // Callers checking only representability use the original optional result.
        Self::try_from_sql(sql).ok()
    }

    /// Parses a block-compatible query and identifies unsupported constructs.
    ///
    /// # Errors
    /// Returns the reason the editor cannot reproduce the entire query.
    pub fn try_from_sql(sql: &str) -> Result<Self, ConversionError> {
        if sql.len() > 4096 {
            return Err(ConversionError::Limit);
        }
        if !sql.is_ascii() {
            return Err(ConversionError::Statement);
        }
        if sql
            .split(':')
            .skip(1)
            .any(|tail| !tail.starts_with("value"))
        {
            return Err(ConversionError::Parameter);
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
        tokens.require("select", ConversionError::Statement)?;
        let mut columns = Vec::new();
        loop {
            if matches!(
                tokens.0.as_slice(),
                [
                    ..,
                    "(",
                    "count" | "sum" | "avg" | "min" | "max" | "total" | "group_concat"
                ]
            ) {
                return Err(ConversionError::Aggregation);
            }
            let field = tokens.field().ok_or(ConversionError::Columns)?;
            if columns.contains(&field) {
                return Err(ConversionError::Columns);
            }
            columns.push(field);
            if !tokens.consume(",") {
                break;
            }
        }
        tokens.require("from", ConversionError::Columns)?;
        tokens.require("inventory_v1", ConversionError::Source)?;
        let filter = if tokens.consume("where") {
            Some(tokens.expression(0)?)
        } else {
            None
        };
        match tokens.peek() {
            Some("group" | "having") => return Err(ConversionError::Aggregation),
            Some(
                "as" | "join" | "natural" | "inner" | "left" | "right" | "full" | "cross" | ",",
            ) => {
                return Err(ConversionError::Source);
            }
            Some("limit" | "offset" | "union" | "except" | "intersect" | "window") => {
                return Err(ConversionError::ExtraClause);
            }
            None | Some("order" | ";") => {}
            Some(_) if filter.is_some() => return Err(ConversionError::Filter),
            Some(_) => return Err(ConversionError::Source),
        }
        tokens.require("order", ConversionError::Order)?;
        tokens.require("by", ConversionError::Order)?;
        tokens.require("item_id", ConversionError::Order)?;
        tokens.consume("asc");
        if matches!(tokens.peek(), Some("desc" | "," | "collate" | "nulls")) {
            return Err(ConversionError::Order);
        }
        tokens.consume(";");
        if !tokens.0.is_empty() {
            return Err(ConversionError::ExtraClause);
        }
        let definition = Self {
            version: 1,
            columns,
            filter,
        };
        definition.sql().ok_or(ConversionError::Limit)?;
        Ok(definition)
    }
}

struct Tokens<'a>(Vec<&'a str>);

impl<'a> Tokens<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.0.last().copied()
    }
    fn consume(&mut self, word: &str) -> bool {
        self.0.pop_if(|token| *token == word).is_some()
    }
    fn require(&mut self, word: &str, error: ConversionError) -> Result<(), ConversionError> {
        self.consume(word).then_some(()).ok_or(error)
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
    fn expression(&mut self, depth: usize) -> Result<Predicate, ConversionError> {
        if depth > 16 {
            return Err(ConversionError::Limit);
        }
        let left = self.atom(depth)?;
        let Some(op @ ("and" | "or")) = self.peek() else {
            return Ok(left);
        };
        self.consume(op);
        let pair = Box::new([left, self.atom(depth)?]);
        Ok(if op == "and" {
            Predicate::And(pair)
        } else {
            Predicate::Or(pair)
        })
    }
    fn atom(&mut self, depth: usize) -> Result<Predicate, ConversionError> {
        if self.consume("not") {
            self.require("(", ConversionError::Filter)?;
            let child = self.expression(depth + 1)?;
            self.require(")", ConversionError::Filter)?;
            return Ok(Predicate::Not(Box::new(child)));
        }
        if self.consume("(") {
            let child = self.expression(depth + 1)?;
            self.require(")", ConversionError::Filter)?;
            return Ok(child);
        }
        let field = self.field().ok_or(ConversionError::Filter)?;
        let op = self.0.pop().ok_or(ConversionError::Filter)?;
        let predicate = match op {
            "=" => Predicate::Equal(field),
            ">" => Predicate::Greater(field),
            "!=" | "<>" => Predicate::NotEqual(field),
            "<" => Predicate::Less(field),
            "<=" => Predicate::LessOrEqual(field),
            ">=" => Predicate::GreaterOrEqual(field),
            _ => return Err(ConversionError::Filter),
        };
        self.require(":value", ConversionError::Parameter)?;
        Ok(predicate)
    }
}

#[cfg(test)]
mod tests {
    use super::{ConversionError, Definition};

    #[test]
    fn identifies_the_construct_that_prevents_conversion() {
        use ConversionError::{
            Aggregation, Columns, ExtraClause, Filter, Limit, Order, Parameter, Source, Statement,
        };

        for (sql, error) in [
            ("VALUES (1)", Statement),
            (
                "SELECT item_id, item_id FROM inventory_v1 ORDER BY item_id",
                Columns,
            ),
            (
                "SELECT home_branch_id, COUNT(*) FROM inventory_v1 GROUP BY home_branch_id",
                Aggregation,
            ),
            (
                "SELECT home_branch_id FROM inventory_v1 GROUP BY home_branch_id",
                Aggregation,
            ),
            ("SELECT item_id FROM other_view ORDER BY item_id", Source),
            (
                "SELECT item_id FROM inventory_v1 LEFT JOIN other_view",
                Source,
            ),
            (
                "SELECT item_id FROM inventory_v1 WHERE withdrawn IS NULL ORDER BY item_id",
                Filter,
            ),
            (
                "SELECT item_id FROM inventory_v1 WHERE withdrawn = 0 ORDER BY item_id",
                Parameter,
            ),
            (
                "SELECT item_id FROM inventory_v1 WHERE withdrawn = :VALUE ORDER BY item_id",
                Parameter,
            ),
            (
                "SELECT item_id FROM inventory_v1 ORDER BY item_id DESC",
                Order,
            ),
            (
                "SELECT item_id FROM inventory_v1 ORDER BY item_id LIMIT 1",
                ExtraClause,
            ),
            (
                "SELECT item_id FROM inventory_v1 i ORDER BY item_id",
                Source,
            ),
            (
                "SELECT item_id FROM inventory_v1 WHERE item_id = :value + 1 ORDER BY item_id",
                Filter,
            ),
        ] {
            assert_eq!(Definition::try_from_sql(sql).unwrap_err(), error, "{sql}");
        }
        assert_eq!(
            Definition::try_from_sql(&" ".repeat(4097)).unwrap_err(),
            Limit
        );
    }
}
