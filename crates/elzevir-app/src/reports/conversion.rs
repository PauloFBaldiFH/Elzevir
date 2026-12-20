// SPDX-License-Identifier: GPL-3.0-or-later
//! Lossless import of the canonical inventory block SQL subset.
//! Other valid SQL remains in the SQL editor and can still be run.

use super::catalog::{
    Aggregation, ColumnAggregate, Field, FieldComparison, INTEGER_AGGREGATES, InventorySource,
    Membership, MembershipOperand,
};
use super::studio::{Definition, Predicate};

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
    /// Unsupported aggregates and grouping require SQL mode.
    #[error("aggregation requires SQL mode")]
    Aggregation,
    /// Grouped counts must project, group and sort on the same ordered fields.
    #[error("expected matching grouping and ordering fields")]
    Grouping,
    /// The source must be a supported inventory relation without joins.
    #[error("expected a single versioned inventory source")]
    Source,
    /// The filter cannot be represented by the supported predicate blocks.
    #[error("unsupported block filter")]
    Filter,
    /// The comparison needs a bound parameter or a supported flag value.
    #[error("expected :value or a supported flag value")]
    Parameter,
    /// Rows must be ordered by ascending source row ID.
    #[error("expected ascending source row ID order")]
    Order,
    /// An additional clause or statement follows the supported query.
    #[error("additional SQL clause or statement")]
    ExtraClause,
}

/// Position in the displayed SQL draft, after normalizing line endings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SqlPosition {
    /// One-based line number.
    pub line: usize,
    /// One-based column number.
    pub column: usize,
    /// Caret offset from the start of the draft. The preceding text is ASCII.
    pub offset: usize,
}

/// Block conversion refusal and, when applicable, its source location.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct ConversionDiagnostic {
    /// Reason the block editor cannot represent the draft.
    pub reason: ConversionError,
    /// Location of the reported construct, or the insertion point for missing input.
    pub position: Option<SqlPosition>,
}

impl ConversionDiagnostic {
    fn new(reason: ConversionError, prefix: Option<&str>) -> Self {
        let position = prefix.map(|prefix| SqlPosition {
            line: prefix.bytes().filter(|&byte| byte == b'\n').count() + 1,
            column: prefix.rsplit('\n').next().unwrap_or_default().len() + 1,
            offset: prefix.len(),
        });
        Self { reason, position }
    }
}

impl Definition {
    /// Recognizes ordered rows or counts with optional grouping fields and their block filters. Rejects the entire input on mismatch.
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
        Self::diagnose_sql(sql).map_err(|diagnostic| diagnostic.reason)
    }

    /// Converts SQL to blocks, retaining a source location for editor diagnostics.
    ///
    /// # Errors
    /// Returns a diagnostic at the unsupported token, at end of input for an
    /// incomplete query, or without a position for whole-draft size limits.
    pub fn diagnose_sql(sql: &str) -> Result<Self, ConversionDiagnostic> {
        if sql.len() > 4096 {
            return Err(ConversionDiagnostic::new(ConversionError::Limit, None));
        }
        // HTML form submissions use CRLF, while textarea caret offsets use LF.
        let sql = sql.replace("\r\n", "\n").replace('\r', "\n");
        if let Some(offset) = sql.find(|ch: char| !ch.is_ascii()) {
            return Err(ConversionDiagnostic::new(
                ConversionError::Statement,
                sql.get(..offset),
            ));
        }
        if let Some((offset, _)) = sql.match_indices(':').find(|(offset, _)| {
            sql.get(*offset..)
                .is_some_and(|tail| !tail.starts_with(":value"))
        }) {
            return Err(ConversionDiagnostic::new(
                ConversionError::Parameter,
                sql.get(..offset),
            ));
        }
        let sql = sql.to_ascii_lowercase();
        let mut tokens = Tokens(&sql);
        Self::parse_tokens(&mut tokens).map_err(|reason| {
            let offset = sql.len() - tokens.0.trim_ascii_start().len();
            let prefix = if reason == ConversionError::Limit {
                None
            } else {
                sql.get(..offset)
            };
            ConversionDiagnostic::new(reason, prefix)
        })
    }

    fn parse_tokens(tokens: &mut Tokens<'_>) -> Result<Self, ConversionError> {
        tokens.require("select", ConversionError::Statement)?;
        // The projection precedes FROM. Look ahead so a field refusal keeps its
        // location even when the identifier exists in a different source.
        let mut scan = *tokens;
        let source = loop {
            match scan.next() {
                Some("from") => break scan.next().and_then(InventorySource::from_name),
                None => break None,
                Some(_) => {}
            }
        }
        .unwrap_or(InventorySource::Inventory);
        let group_by = tokens.group_keys(source);
        let (columns, count) = tokens.projection(source)?;
        tokens.require("from", ConversionError::Columns)?;
        tokens.require(source.name(), ConversionError::Source)?;
        let filter = if tokens.consume("where") {
            Some(tokens.expression(source, 0)?)
        } else {
            None
        };
        if !group_by.is_empty() {
            tokens.keys("group", &group_by, ConversionError::Grouping)?;
            tokens.keys("order", &group_by, ConversionError::Grouping)?;
            if !matches!(tokens.peek(), None | Some(";")) {
                return Err(ConversionError::Grouping);
            }
        }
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
        if count.is_none() {
            tokens.keys("order", source.row_key(), ConversionError::Order)?;
            if matches!(tokens.peek(), Some("desc" | "," | "collate" | "nulls")) {
                return Err(ConversionError::Order);
            }
        } else if tokens.peek() == Some("order") {
            return Err(ConversionError::Aggregation);
        }
        tokens.consume(";");
        if tokens.peek().is_some() {
            return Err(ConversionError::ExtraClause);
        }
        let definition = Self {
            count,
            group_by,
            version: source as u8,
            columns,
            filter,
        };
        definition.sql().ok_or(ConversionError::Limit)?;
        Ok(definition)
    }
}

// Keep the unconsumed suffix of the ASCII query so refusals point into the draft.
#[derive(Clone, Copy)]
struct Tokens<'a>(&'a str);

impl<'a> Tokens<'a> {
    fn next(&mut self) -> Option<&'a str> {
        let rest = self.0.trim_ascii_start();
        let first = *rest.as_bytes().first()?;
        let punctuation = |byte: u8| b",()=><!;".contains(&byte);
        let len = if punctuation(first) {
            match rest.as_bytes() {
                [b'<' | b'>' | b'!', b'=', ..] | [b'<', b'>', ..] => 2,
                _ => 1,
            }
        } else {
            rest.bytes()
                .position(|b| b.is_ascii_whitespace() || punctuation(b))
                .unwrap_or(rest.len())
        };
        let (token, remaining) = rest.split_at(len);
        self.0 = remaining;
        Some(token)
    }
    fn peek(mut self) -> Option<&'a str> {
        self.next()
    }
    fn consume(&mut self, word: &str) -> bool {
        let mut copy = *self;
        if copy.next() != Some(word) {
            return false;
        }
        *self = copy;
        true
    }
    fn require(&mut self, word: &str, error: ConversionError) -> Result<(), ConversionError> {
        self.consume(word).then_some(()).ok_or(error)
    }
    fn peek_field(self, source: InventorySource) -> Option<Field> {
        source.field(self.peek()?)
    }

    // Commit the leading fields only when followed by an aggregate. Keep the
    // original diagnostic offsets for ordinary projections.
    fn group_keys(&mut self, source: InventorySource) -> Vec<Field> {
        let mut probe = *self;
        let mut keys = Vec::new();
        while let Some(key) = probe.peek_field(source) {
            probe.next();
            if !probe.consume(",") || keys.contains(&key) {
                break;
            }
            keys.push(key);
            if probe
                .peek()
                .is_some_and(|name| INTEGER_AGGREGATES.contains(&name))
            {
                *self = probe;
                return keys;
            }
        }
        Vec::new()
    }

    fn keys(
        &mut self,
        clause: &str,
        fields: &[Field],
        error: ConversionError,
    ) -> Result<(), ConversionError> {
        self.require(clause, error)?;
        self.require("by", error)?;
        for (i, key) in fields.iter().enumerate() {
            if i > 0 {
                self.require(",", error)?;
            }
            self.require(key.name(), error)?;
            if clause == "order" {
                self.consume("asc");
            }
        }
        Ok(())
    }

    fn projection(
        &mut self,
        source: InventorySource,
    ) -> Result<(Vec<Field>, Option<Aggregation>), ConversionError> {
        let mut columns = Vec::new();
        let mut operations = Vec::new();
        loop {
            let mut arg = *self;
            let operation =
                if let Some(name) = arg.peek().filter(|name| INTEGER_AGGREGATES.contains(name)) {
                    arg.next();
                    arg.require("(", ConversionError::Aggregation)?;
                    if arg.peek() == Some("*") {
                        return Err(ConversionError::Aggregation);
                    }
                    Some(match name {
                        "count" if arg.consume("distinct") => ColumnAggregate::Distinct,
                        "count" => ColumnAggregate::Present,
                        "sum" => ColumnAggregate::Sum,
                        "avg" => ColumnAggregate::Avg,
                        "min" => ColumnAggregate::Min,
                        "max" => ColumnAggregate::Max,
                        _ => return Err(ConversionError::Aggregation),
                    })
                } else {
                    None
                };
            if !columns.is_empty() && operations.is_empty() != operation.is_none() {
                return Err(ConversionError::Aggregation);
            }

            *self = arg;
            let field = self.peek_field(source).ok_or_else(|| {
                let mut lookahead = *self;
                if lookahead.next().is_some_and(|name| {
                    INTEGER_AGGREGATES.contains(&name) || matches!(name, "total" | "group_concat")
                }) && lookahead.peek() == Some("(")
                {
                    ConversionError::Aggregation
                } else {
                    ConversionError::Columns
                }
            })?;
            if operation.is_some_and(|op| !op.accepts(field)) {
                return Err(ConversionError::Aggregation);
            }
            if let Some(op) = operation {
                if columns
                    .iter()
                    .zip(&operations)
                    .any(|(&f, &other)| f == field && other == op)
                {
                    return Err(ConversionError::Columns);
                }
                operations.push(op);
            } else if columns.contains(&field) {
                return Err(ConversionError::Columns);
            }
            self.next();
            if operation.is_some() {
                self.require(")", ConversionError::Aggregation)?;
            }
            columns.push(field);
            if !self.consume(",") {
                break;
            }
        }
        let count = match operations.first() {
            None => None,
            Some(&first) if operations.iter().all(|&op| op == first) => {
                Some(Aggregation::Uniform(first))
            }
            Some(_) => Some(Aggregation::ByColumn(operations)),
        };
        Ok((columns, count))
    }

    // Each OR operand is a complete AND group. Explicit parentheses restart
    // the grammar, and the compiler checks the resulting tree's size and depth.
    fn expression(
        &mut self,
        source: InventorySource,
        depth: usize,
    ) -> Result<Predicate, ConversionError> {
        let mut left = self.conjunction(source, depth)?;
        while self.consume("or") {
            left = Predicate::Or(Box::new([left, self.conjunction(source, depth)?]));
        }
        Ok(left)
    }

    fn conjunction(
        &mut self,
        source: InventorySource,
        depth: usize,
    ) -> Result<Predicate, ConversionError> {
        let mut left = self.atom(source, depth)?;
        while self.consume("and") {
            left = Predicate::And(Box::new([left, self.atom(source, depth)?]));
        }
        Ok(left)
    }

    fn atom(
        &mut self,
        source: InventorySource,
        depth: usize,
    ) -> Result<Predicate, ConversionError> {
        if depth > 16 {
            return Err(ConversionError::Limit);
        }
        if self.consume("not") {
            return Ok(Predicate::Not(Box::new(self.atom(source, depth + 1)?)));
        }
        if self.consume("(") {
            let child = self.expression(source, depth + 1)?;
            self.require(")", ConversionError::Filter)?;
            return Ok(child);
        }
        if let Some(relation) = self.peek().and_then(Membership::from_name) {
            self.next();
            if !source.allows_membership(relation) {
                return Err(ConversionError::Filter);
            }
            self.require("(", ConversionError::Filter)?;
            self.require(relation.parent().name(), ConversionError::Filter)?;
            self.require(",", ConversionError::Filter)?;
            let (list, rest) = self.0.split_once(')').ok_or(ConversionError::Filter)?;
            MembershipOperand::parse(list).ok_or(ConversionError::Filter)?;
            self.0 = rest;
            return relation
                .predicate(list.trim().to_owned())
                .ok_or(ConversionError::Filter);
        }
        let field = self.peek_field(source).ok_or(ConversionError::Filter)?;
        self.next();
        if source.nullable(field) && self.consume("is") {
            let op = if self.consume("not") {
                FieldComparison::IS_NOT_NULL
            } else {
                FieldComparison::IS_NULL
            };
            self.require("null", ConversionError::Filter)?;
            return Ok((op.build)(field));
        }
        let op = self.peek().ok_or(ConversionError::Filter)?;
        let predicate = FieldComparison::parse(op, source, field).ok_or(ConversionError::Filter)?;
        self.next();
        if op == "=" && FieldComparison::IS_YES.accepts(source, field) {
            if self.consume("1") {
                return Ok((FieldComparison::IS_YES.build)(field));
            }
            if self.consume("0") {
                return Ok((FieldComparison::IS_NO.build)(field));
            }
        }
        self.require(":value", ConversionError::Parameter)?;
        Ok(predicate)
    }
}

#[cfg(test)]
mod tests {
    use super::{ConversionError, Definition};

    #[test]
    fn counts_round_trip_for_all_catalog_fields_and_refuse_mixed_projections() {
        use crate::reports::catalog::InventorySource;
        for source in InventorySource::ALL {
            for field in source.fields() {
                for modifier in ["", "DISTINCT "] {
                    let sql = format!(
                        "SELECT COUNT({modifier}{})\nFROM {}",
                        field.name(),
                        source.name()
                    );
                    assert_eq!(Definition::try_from_sql(&sql).unwrap().sql().unwrap(), sql);
                }
            }
        }
        for sql in [
            "SELECT COUNT(item_id), withdrawn FROM inventory_v1",
            "SELECT item_id, COUNT(withdrawn) FROM inventory_v1",
            "SELECT COUNT(item_id), COUNT(DISTINCT withdrawn), COUNT(item_id) FROM inventory_v1",
            "SELECT COUNT(item_id), COUNT(item_id) FROM inventory_v1",
            "SELECT COUNT(DISTINCT *) FROM inventory_v1",
            "SELECT COUNT(work_id) FROM inventory_v1",
            "SELECT COUNT(item_id) FROM inventory_v1 ORDER BY item_id",
            "SELECT COUNT(item_id) FROM inventory_v1 GROUP BY withdrawn",
            "SELECT COUNT(item_id) FROM inventory_v1; SELECT 1",
        ] {
            assert!(Definition::from_sql(sql).is_none(), "{sql}");
        }
    }

    #[test]
    fn grouping_requires_the_same_published_key_in_all_three_clauses() {
        use crate::reports::catalog::InventorySource;
        for source in InventorySource::ALL {
            for field in source.fields() {
                let key = field.name();
                let sql = format!(
                    "SELECT {key}, COUNT(DISTINCT {key})\nFROM {}\nGROUP BY {key}\nORDER BY {key}",
                    source.name()
                );
                assert_eq!(Definition::try_from_sql(&sql).unwrap().sql().unwrap(), sql);
            }
        }
        for tail in [
            "",
            "GROUP BY withdrawn ORDER BY home_branch_id",
            "GROUP BY home_branch_id",
            "GROUP BY home_branch_id, withdrawn ORDER BY home_branch_id",
            "GROUP BY home_branch_id HAVING count(item_id) > :value ORDER BY home_branch_id",
            "GROUP BY home_branch_id ORDER BY item_id",
            "GROUP BY home_branch_id ORDER BY home_branch_id DESC",
            "GROUP BY home_branch_id ORDER BY home_branch_id, item_id",
        ] {
            let sql = format!("SELECT home_branch_id, COUNT(item_id) FROM inventory_v1 {tail}");
            assert_eq!(
                Definition::try_from_sql(&sql).unwrap_err(),
                ConversionError::Grouping,
                "{sql}"
            );
        }
    }

    #[test]
    fn grouped_counts_require_exact_ordered_keys_and_preserve_old_revisions() {
        use crate::reports::catalog::Field;
        let single = r#"{"version":1,"count":"present","group_by":"withdrawn","columns":["item_id"],"filter":null}"#;
        let mut definition: Definition = serde_json::from_str(single).unwrap();
        assert_eq!(serde_json::to_string(&definition).unwrap(), single);
        definition.group_by.push(Field::Withdrawn);
        assert!(definition.sql().is_none());
        let select = "SELECT withdrawn, item_id, COUNT(item_id) FROM inventory_v1";
        for tail in [
            "GROUP BY item_id, withdrawn ORDER BY withdrawn, item_id",
            "GROUP BY withdrawn ORDER BY withdrawn, item_id",
            "GROUP BY withdrawn, item_id ORDER BY item_id, withdrawn",
            "GROUP BY withdrawn, item_id ORDER BY withdrawn",
            "GROUP BY withdrawn, item_id ORDER BY withdrawn ASC, item_id DESC",
            "GROUP BY withdrawn, item_id ORDER BY withdrawn, item_id, instance_id",
        ] {
            assert_eq!(
                Definition::try_from_sql(&format!("{select} {tail}")).unwrap_err(),
                ConversionError::Grouping
            );
        }
        assert!(Definition::try_from_sql("SELECT item_id, item_id, COUNT(item_id) FROM inventory_v1 GROUP BY item_id, item_id ORDER BY item_id, item_id").is_err());
    }

    #[test]
    fn counts_are_opt_in_and_exclude_scoped_sources() {
        use crate::reports::catalog::{BlockSource, BranchSource, ColumnAggregate, Field};
        let detail = r#"{"version":1,"columns":["item_id"],"filter":null}"#;
        let mut blocks: Definition = serde_json::from_str(detail).unwrap();
        assert_eq!(serde_json::to_string(&blocks).unwrap(), detail);
        blocks.group_by = vec![Field::ItemId];
        assert!(blocks.sql().is_none());
        blocks.count = Some(super::Aggregation::Uniform(ColumnAggregate::Distinct));
        blocks.group_by.push(Field::WorkId);
        assert!(blocks.sql().is_none());
        blocks.group_by.clear();
        blocks.version = BlockSource::FUND_VERSION;
        blocks.columns = vec![Field::FundCode];
        assert!(blocks.fund_sql().is_none());
        blocks.version = BranchSource::Circulation as u8;
        blocks.columns = vec![Field::Checkouts];
        assert!(blocks.branch_sql().is_none());
    }

    #[test]
    fn presence_filters_follow_each_sources_dictionary_in_both_directions() {
        use crate::reports::catalog::InventorySource;

        for source in InventorySource::ALL {
            let key = source.key_sql();
            for (block, symbol) in [("is_null", "IS NULL"), ("is_not_null", "IS NOT NULL")] {
                for field in source.fields() {
                    let name = field.name();
                    let sql = format!(
                        "SELECT {key} FROM {} WHERE {name} {symbol} ORDER BY {key}",
                        source.name()
                    );
                    let definition = Definition {
                        count: None,
                        group_by: Vec::new(),
                        version: source as u8,
                        columns: source.row_key().to_vec(),
                        filter: Some(
                            serde_json::from_value(serde_json::json!({block: name})).unwrap(),
                        ),
                    };
                    if source.nullable(*field) {
                        let canonical = definition.sql().unwrap();
                        assert_eq!(
                            Definition::try_from_sql(&sql).unwrap().sql().unwrap(),
                            canonical
                        );
                        assert!(canonical.contains(&format!("WHERE {name} {symbol}\n")));
                    } else {
                        assert!(definition.sql().is_none());
                        assert_eq!(
                            Definition::try_from_sql(&sql).unwrap_err(),
                            ConversionError::Filter
                        );
                    }
                }
            }
        }
        for condition in [
            "hub_id IS :value",
            "hub_id IS NOT",
            "hub_id IS NULL :value",
            "hub_id = NULL",
            "role_id IS NULL",
        ] {
            let sql = format!("SELECT work_id FROM works_v1 WHERE {condition} ORDER BY work_id");
            assert!(Definition::from_sql(&sql).is_none(), "{sql}");
        }
    }

    #[test]
    fn fixed_choices_round_trip_only_on_published_flags() {
        use crate::reports::catalog::InventorySource;

        for source in InventorySource::ALL {
            let key = source.key_sql();
            for field in source.fields() {
                let name = field.name();
                let flag = matches!(
                    name,
                    "withdrawn"
                        | "has_items"
                        | "has_works"
                        | "has_contributions"
                        | "has_assignments"
                        | "is_primary"
                        | "is_uncontrolled"
                        | "is_first"
                        | "related_has_items"
                );
                for (op, value) in [("is_no", 0), ("is_yes", 1)] {
                    let sql = format!(
                        "SELECT {key} FROM {} WHERE {name}={value} ORDER BY {key}",
                        source.name()
                    );
                    let filter = serde_json::json!({op:name});
                    let definition: Definition = serde_json::from_value(serde_json::json!({
                        "version": source as u8, "columns":source.row_key(), "filter":filter
                    }))
                    .unwrap();
                    if flag {
                        let parsed = Definition::try_from_sql(&sql).unwrap();
                        assert_eq!(serde_json::to_value(&parsed.filter).unwrap(), filter);
                        let canonical = definition.sql().unwrap();
                        assert!(canonical.contains(&format!("WHERE {name} = {value}\n")));
                        assert_eq!(parsed.sql().unwrap(), canonical);
                    } else {
                        assert!(definition.sql().is_none(), "{sql}");
                        assert!(Definition::from_sql(&sql).is_none(), "{sql}");
                    }
                }
            }
        }
    }

    #[test]
    fn fixed_choices_reject_other_literals_operators_and_fields() {
        for condition in [
            "item_id = 1",
            "withdrawn = 01",
            "withdrawn = -1",
            "withdrawn = 1.0",
            "withdrawn > 0",
            "withdrawn != 1",
            "withdrawn = 0 :value",
        ] {
            let sql =
                format!("SELECT item_id FROM inventory_v1 WHERE {condition} ORDER BY item_id");
            assert!(Definition::from_sql(&sql).is_none(), "{sql}");
        }
        let sql = "SELECT item_id FROM inventory_v1 WHERE withdrawn = 2 ORDER BY item_id";
        let err = Definition::diagnose_sql(sql).unwrap_err();
        assert_eq!(err.reason, ConversionError::Parameter);
        assert_eq!(err.position.unwrap().offset, sql.find('2').unwrap());
        for (version, field, op) in [
            (1, "item_id", "has_items"),
            (101, "checkouts", "checkouts"),
            (102, "active", "active"),
            (103, "ordered_amount", "ordered_amount"),
        ] {
            let forged: Definition = serde_json::from_value(serde_json::json!({
                "version":version, "columns":[field], "filter":{"is_yes":op}
            }))
            .unwrap();
            assert!(
                forged.sql().is_none()
                    && forged.branch_sql().is_none()
                    && forged.fund_sql().is_none()
            );
        }
    }

    #[test]
    fn chained_filters_keep_editor_limits_and_diagnostics() {
        let query = |filter: &str| {
            format!("SELECT item_id FROM inventory_v1 WHERE {filter} ORDER BY item_id")
        };
        let term = "item_id = :value";
        for op in [" AND ", " OR "] {
            let sql = query(&[term; 8].join(op));
            let generated = Definition::try_from_sql(&sql).unwrap().sql().unwrap();
            assert_eq!(
                Definition::try_from_sql(&generated).unwrap().sql().unwrap(),
                generated
            );
            assert_eq!(
                Definition::try_from_sql(&query(&[term; 9].join(op))).unwrap_err(),
                ConversionError::Limit
            );
        }
        let nested = format!("{}{}", "NOT ".repeat(100), term);
        assert_eq!(
            Definition::try_from_sql(&query(&nested)).unwrap_err(),
            ConversionError::Limit
        );

        for (suffix, invalid) in [("AND OR", "OR"), ("OR NOT", "ORDER"), ("AND NOT ()", ")")] {
            let sql = query(&format!("{term} OR {term} {suffix}"));
            let diagnostic = Definition::diagnose_sql(&sql).unwrap_err();
            assert_eq!(diagnostic.reason, ConversionError::Filter);
            let rest = sql.get(diagnostic.position.unwrap().offset..).unwrap();
            assert_eq!(rest.split_ascii_whitespace().next(), Some(invalid));
        }
    }

    #[test]
    fn points_into_the_original_draft() {
        for (sql, reason, line, column, offset) in [
            (
                "SELECT item_id,\r\n  item_id FROM inventory_v1",
                ConversionError::Columns,
                2,
                3,
                18,
            ),
            (
                "SELECT item_id FROM inventory_v1\rWHERE withdrawn LIKE :value",
                ConversionError::Filter,
                2,
                17,
                49,
            ),
            (
                "\nSELECT item_id FROM inventory_v1\nORDER BY ",
                ConversionError::Order,
                3,
                10,
                43,
            ),
            (
                "SELECT item_id\r\nFROM inventory_v1 WHERE item_id=:VALUE",
                ConversionError::Parameter,
                2,
                33,
                47,
            ),
            ("SELECT\n  é", ConversionError::Statement, 2, 3, 9),
        ] {
            let error = Definition::diagnose_sql(sql).unwrap_err();
            assert_eq!(error.reason, reason);
            assert_eq!(
                error.position,
                Some(super::SqlPosition {
                    line,
                    column,
                    offset
                }),
                "{sql}"
            );
        }
        assert!(
            Definition::diagnose_sql(&"a".repeat(4097))
                .unwrap_err()
                .position
                .is_none()
        );
    }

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
                "SELECT item_id FROM inventory_v1 WHERE withdrawn = 2 ORDER BY item_id",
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
