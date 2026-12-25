// SPDX-License-Identifier: GPL-3.0-or-later
//! The fixed SQL dump grammar consumes ignored literals without collecting them.

use super::declared_keys::{self, DeclaredKeys, Names};
use super::koha_sql::MAX_SQL_COLUMNS;
use std::collections::{BTreeSet, VecDeque};
use std::io::{BufRead, Bytes};

use super::koha_sql::{DumpError, DumpProblem, MAX_SQL_DDL_DEPTH, MAX_SQL_IDENTIFIER_BYTES};
use super::koha_sql::{MAX_SQL_STATEMENT_BYTES, MAX_SQL_VALUE_BYTES};

/// Most text kept of one column or constraint, to read the key it declares.
const MAX_KEPT_DEFINITION: usize = 8 * 1024;

pub(super) struct Lexer<R> {
    input: Bytes<R>,
    ahead: VecDeque<u8>,
    max_bytes: u64,
    reject_conditional: bool,
    pub(super) offset: u64,
    pub(super) statement: Option<u64>,
    /// Most bytes kept of the value being read.
    value_limit: usize,
}

impl<R: BufRead> Lexer<R> {
    pub(super) fn new(input: R, max_bytes: u64) -> Self {
        Self {
            input: input.bytes(),
            ahead: VecDeque::with_capacity(3),
            max_bytes,
            reject_conditional: false,
            value_limit: MAX_SQL_VALUE_BYTES,
            offset: 0,
            statement: None,
        }
    }

    pub(super) fn reject_conditional_comments(&mut self) {
        self.reject_conditional = true;
    }

    pub(super) fn error(&self, problem: DumpProblem) -> DumpError {
        DumpError {
            offset: self.offset,
            problem,
        }
    }

    pub(super) fn syntax(&self, expected: &'static str) -> DumpError {
        self.error(DumpProblem::Syntax(expected))
    }

    fn peek(&mut self, position: usize) -> Result<Option<u8>, DumpError> {
        while self.ahead.len() <= position {
            match self.input.next() {
                Some(Ok(byte)) => self.ahead.push_back(byte),
                Some(Err(_)) => return Err(self.error(DumpProblem::Read)),
                None => return Ok(None),
            }
        }
        Ok(self.ahead.get(position).copied())
    }

    fn take(&mut self) -> Result<Option<u8>, DumpError> {
        if self.peek(0)?.is_none() {
            return Ok(None);
        }
        if self.offset == self.max_bytes {
            return Err(self.error(DumpProblem::Limit("input bytes")));
        }
        if self
            .statement
            .is_some_and(|start| self.offset - start == MAX_SQL_STATEMENT_BYTES)
        {
            return Err(self.error(DumpProblem::Limit("statement bytes")));
        }
        self.offset += 1;
        Ok(self.ahead.pop_front())
    }

    pub(super) fn bom(&mut self) -> Result<(), DumpError> {
        if self.peek(0)? == Some(0xef) && self.peek(1)? == Some(0xbb) && self.peek(2)? == Some(0xbf)
        {
            self.take()?;
            self.take()?;
            self.take()?;
        }
        Ok(())
    }

    pub(super) fn head(&mut self) -> Result<Option<u8>, DumpError> {
        self.skip_space(false)
    }

    /// Leave executable comments visible only between complete snapshot statements.
    pub(super) fn snapshot_head(&mut self) -> Result<Option<u8>, DumpError> {
        self.skip_space(true)
    }

    fn skip_space(&mut self, boundary: bool) -> Result<Option<u8>, DumpError> {
        loop {
            match self.peek(0)? {
                Some(byte) if byte.is_ascii_whitespace() => {
                    self.take()?;
                }
                Some(b'#') => self.line_comment()?,
                Some(b'-')
                    if self.peek(1)? == Some(b'-')
                        && self.peek(2)?.is_none_or(|byte| {
                            byte.is_ascii_whitespace() || byte.is_ascii_control()
                        }) =>
                {
                    self.line_comment()?;
                }
                Some(b'/') if self.peek(1)? == Some(b'*') => {
                    if boundary
                        && (self.peek(2)? == Some(b'!')
                            || self.peek(2)? == Some(b'M') && self.peek(3)? == Some(b'!'))
                    {
                        return Ok(Some(b'/'));
                    }
                    self.block_comment()?;
                }
                next => return Ok(next),
            }
        }
    }

    /// Consume bounded ASCII metadata at a statement boundary. The caller validates
    /// the entire returned body before allowing another statement.
    pub(super) fn snapshot_control(&mut self, comment: bool) -> Result<String, DumpError> {
        let mut body = String::new();
        loop {
            if comment && self.peek(0)? == Some(b'*') && self.peek(1)? == Some(b'/') {
                self.take()?;
                self.take()?;
                return Ok(body);
            }
            if !comment && self.peek(0)? == Some(b';') {
                return Ok(body);
            }
            let byte = self
                .take()?
                .filter(u8::is_ascii)
                .ok_or_else(|| self.syntax("invalid snapshot directive"))?;
            if body.len() >= 256 {
                return Err(self.error(DumpProblem::Limit("snapshot directive")));
            }
            body.push(char::from(byte));
        }
    }

    fn line_comment(&mut self) -> Result<(), DumpError> {
        while self
            .take()?
            .is_some_and(|byte| !matches!(byte, b'\n' | b'\r'))
        {}
        Ok(())
    }

    fn block_comment(&mut self) -> Result<(), DumpError> {
        self.take()?;
        self.take()?;
        if self.reject_conditional
            && (self.peek(0)? == Some(b'!')
                || (self.peek(0)? == Some(b'M') && self.peek(1)? == Some(b'!')))
        {
            return Err(self.syntax("conditional SQL comment needs review"));
        }
        loop {
            match self.take()? {
                Some(b'*') if self.peek(0)? == Some(b'/') => {
                    self.take()?;
                    return Ok(());
                }
                Some(_) => {}
                None => return Err(self.syntax("unterminated comment")),
            }
        }
    }

    pub(super) fn accept(&mut self, byte: u8) -> Result<bool, DumpError> {
        if self.head()? == Some(byte) {
            self.take()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub(super) fn expect(&mut self, byte: u8, expected: &'static str) -> Result<(), DumpError> {
        self.accept(byte)?
            .then_some(())
            .ok_or_else(|| self.syntax(expected))
    }

    pub(super) fn name(&mut self, identifiers: bool) -> Result<String, DumpError> {
        let quoted = identifiers && self.accept(b'`')?;
        if !quoted {
            self.head()?;
        }
        let mut name = String::new();
        while let Some(byte) = self
            .peek(0)?
            .filter(|byte| byte.is_ascii_alphanumeric() || b"_$".contains(byte))
        {
            if name.len() == MAX_SQL_IDENTIFIER_BYTES {
                return Err(self.error(DumpProblem::Limit("identifier bytes")));
            }
            self.take()?;
            name.push(char::from(byte));
        }
        if name.is_empty() || quoted && self.take()? != Some(b'`') {
            return Err(self.syntax("expected an ASCII SQL identifier"));
        }
        Ok(name)
    }

    pub(super) fn keyword(&mut self) -> Result<String, DumpError> {
        let mut word = self.name(false)?;
        word.make_ascii_lowercase();
        Ok(word)
    }

    pub(super) fn word(&mut self, word: &'static str) -> Result<(), DumpError> {
        if !self.name(false)?.eq_ignore_ascii_case(word) {
            return Err(self.syntax(word));
        }
        Ok(())
    }

    /// [`Self::literal`], keeping up to `limit` bytes of it.
    pub(super) fn literal_within(
        &mut self,
        keep: bool,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, DumpError> {
        self.value_limit = limit;
        let value = self.literal(keep);
        self.value_limit = MAX_SQL_VALUE_BYTES;
        value
    }

    pub(super) fn literal(&mut self, keep: bool) -> Result<Option<Vec<u8>>, DumpError> {
        let mut value = keep.then(Vec::new);
        match self.head()? {
            Some(quote @ (b'\'' | b'"')) => self.quoted(quote, &mut value)?,
            Some(b'n' | b'N') => {
                // A fixed word keeps arbitrary bytes from ignored values out of errors and memory.
                for letter in b"NULL" {
                    if !self
                        .take()?
                        .is_some_and(|byte| byte.eq_ignore_ascii_case(letter))
                    {
                        return Err(self.syntax("expected NULL"));
                    }
                }
                return Ok(None);
            }
            Some(b'x' | b'X') if self.peek(1)? == Some(b'\'') => {
                self.take()?;
                self.hex_string(&mut value)?;
            }
            Some(b'_') => {
                // A character set introducer, as `_binary 'bytes'`.
                self.name(false)?;
                match self.head()? {
                    Some(quote @ (b'\'' | b'"')) => self.quoted(quote, &mut value)?,
                    _ => return Err(self.syntax("expected a string after the introducer")),
                }
            }
            Some(b'0') if matches!(self.peek(1)?, Some(b'x' | b'X')) => {
                self.take()?;
                self.take()?;
                self.hex_digits(&mut value, None)?;
            }
            Some(b'0'..=b'9' | b'+' | b'-') => self.decimal(&mut value)?,
            _ => return Err(self.syntax("expected a literal SQL value")),
        }
        Ok(value)
    }

    /// Skips the rest of a statement this reader does not interpret.
    pub(super) fn rest(&mut self) -> Result<(), DumpError> {
        loop {
            match self.head()? {
                Some(b';') | None => return Ok(()),
                Some(quote @ (b'\'' | b'"' | b'`')) => self.quoted(quote, &mut None)?,
                Some(_) => {
                    self.take()?;
                }
            }
        }
    }

    fn hex_string(&mut self, value: &mut Option<Vec<u8>>) -> Result<(), DumpError> {
        self.take()?;
        self.hex_digits(value, Some(b'\''))?;
        if self.take()? == Some(b'\'') {
            Ok(())
        } else {
            Err(self.syntax("unterminated hexadecimal string"))
        }
    }

    /// Hexadecimal digits up to `end`, or to the first other byte; kept as the bytes they spell.
    fn hex_digits(
        &mut self,
        value: &mut Option<Vec<u8>>,
        end: Option<u8>,
    ) -> Result<(), DumpError> {
        let mut high = None;
        loop {
            let next = self.peek(0)?;
            let Some(digit) = next.and_then(|byte| char::from(byte).to_digit(16)) else {
                if high.is_some() || end.is_some_and(|end| next != Some(end)) {
                    return Err(self.syntax("expected hexadecimal digits"));
                }
                return Ok(());
            };
            self.take()?;
            // `to_digit(16)` is below 16, so both fit in a byte.
            let digit = u8::try_from(digit).unwrap_or_default();
            match high.take() {
                None => high = Some(digit),
                Some(high) => self.collect(value, high << 4 | digit)?,
            }
        }
    }

    fn decimal(&mut self, value: &mut Option<Vec<u8>>) -> Result<(), DumpError> {
        if let Some(sign @ (b'+' | b'-')) = self.peek(0)? {
            self.take()?;
            self.collect(value, sign)?;
        }
        self.digits(value)?;
        if self.peek(0)? == Some(b'.') {
            self.take()?;
            self.collect(value, b'.')?;
            self.digits(value)?;
        }
        if let Some(letter @ (b'e' | b'E')) = self.peek(0)? {
            self.take()?;
            self.collect(value, letter)?;
            if let Some(sign @ (b'+' | b'-')) = self.peek(0)? {
                self.take()?;
                self.collect(value, sign)?;
            }
            self.digits(value)?;
        }
        Ok(())
    }

    fn digits(&mut self, value: &mut Option<Vec<u8>>) -> Result<(), DumpError> {
        if !self.peek(0)?.is_some_and(|byte| byte.is_ascii_digit()) {
            return Err(self.syntax("expected decimal digits"));
        }
        while let Some(byte @ b'0'..=b'9') = self.peek(0)? {
            self.take()?;
            self.collect(value, byte)?;
        }
        Ok(())
    }

    fn quoted(&mut self, quote: u8, value: &mut Option<Vec<u8>>) -> Result<(), DumpError> {
        self.take()?;
        loop {
            let byte = match self.take()? {
                None => return Err(self.syntax("unterminated SQL quote")),
                Some(byte) if byte == quote => {
                    if self.peek(0)? != Some(quote) {
                        return Ok(());
                    }
                    self.take()?;
                    quote
                }
                Some(b'\\') if quote != b'`' => self.escape(value)?,
                Some(byte) => byte,
            };
            self.collect(value, byte)?;
        }
    }

    fn escape(&mut self, value: &mut Option<Vec<u8>>) -> Result<u8, DumpError> {
        let byte = match self.take()? {
            Some(b'0') => 0,
            Some(b'b') => 8,
            Some(b'n') => b'\n',
            Some(b'r') => b'\r',
            Some(b't') => b'\t',
            Some(b'Z') => 26,
            Some(byte @ (b'\\' | b'\'' | b'"')) => byte,
            Some(byte @ (b'%' | b'_')) => {
                self.collect(value, b'\\')?;
                byte
            }
            // `mysqldump` also puts a backslash before a byte of a binary column, such as a
            // cover, that could start a character and does not; it stands for the byte.
            Some(byte) if !byte.is_ascii() => byte,
            _ => return Err(self.syntax("unsupported MySQL escape")),
        };
        Ok(byte)
    }

    fn collect(&self, value: &mut Option<Vec<u8>>, byte: u8) -> Result<(), DumpError> {
        if let Some(value) = value {
            if value.len() >= self.value_limit {
                return Err(self.error(DumpProblem::Limit("retained value bytes")));
            }
            value.push(byte);
        }
        Ok(())
    }

    /// Goes to the end of a definition and gives its text for the key it may
    /// declare, with its literals empty and cut at [`MAX_KEPT_DEFINITION`].
    fn definition_end(&mut self) -> Result<String, DumpError> {
        let mut depth = 0;
        let mut kept = String::new();
        let mut keep = |text: &str| {
            if kept.len() < MAX_KEPT_DEFINITION {
                kept.push_str(text);
            }
        };
        loop {
            let start = self.offset;
            let head = self.head()?;
            if self.offset != start {
                keep(" ");
            }
            match head {
                Some(b',' | b')') if depth == 0 => return Ok(kept),
                Some(b'`') => {
                    let mut name = Some(Vec::new());
                    self.quoted(b'`', &mut name)?;
                    keep("`");
                    keep(&String::from_utf8_lossy(&name.unwrap_or_default()));
                    keep("`");
                }
                Some(quote @ (b'\'' | b'"')) => {
                    self.quoted(quote, &mut None)?;
                    keep("''");
                }
                Some(b'(') => {
                    depth += 1;
                    if depth > MAX_SQL_DDL_DEPTH {
                        return Err(self.error(DumpProblem::Limit("DDL depth")));
                    }
                    self.take()?;
                    keep("(");
                }
                Some(b')') => {
                    depth -= 1;
                    self.take()?;
                    keep(")");
                }
                None | Some(b';') => return Err(self.syntax("unterminated table definition")),
                Some(byte) => {
                    self.take()?;
                    keep(char::from(byte).encode_utf8(&mut [0; 4]));
                }
            }
        }
    }
}

impl<R: BufRead> Lexer<R> {
    pub(super) fn column_names(&mut self, definitions: bool) -> Result<Vec<String>, DumpError> {
        Ok(self.columns(definitions)?.0)
    }

    /// The columns of a `CREATE TABLE` and the keys it declares.
    pub(super) fn table_definition(&mut self) -> Result<(Vec<String>, DeclaredKeys), DumpError> {
        self.columns(true)
    }

    fn columns(&mut self, definitions: bool) -> Result<(Vec<String>, DeclaredKeys), DumpError> {
        let mut keys = DeclaredKeys::default();
        let mut columns = Vec::new();
        let mut found = BTreeSet::new();
        loop {
            let quoted = self.head()? == Some(b'`');
            let mut name = self.name(true)?;
            name.make_ascii_lowercase();
            let constraint = definitions
                && !quoted
                && matches!(
                    name.as_str(),
                    "primary"
                        | "foreign"
                        | "constraint"
                        | "unique"
                        | "key"
                        | "index"
                        | "check"
                        | "fulltext"
                        | "spatial"
                );
            if constraint {
                let definition = self.definition_end()?;
                if matches!(name.as_str(), "primary" | "foreign" | "constraint")
                    && let Some(key) =
                        declared_keys::constraint(&format!("{name} {definition}"), Names::MySql)
                {
                    keys.add(key);
                }
            } else {
                if columns.len() == MAX_SQL_COLUMNS {
                    return Err(self.error(DumpProblem::Limit("columns")));
                }
                if !found.insert(name.clone()) {
                    return Err(self.error(DumpProblem::Duplicate("column")));
                }
                if definitions {
                    self.name(false)?;
                    if declared_keys::is_primary(&self.definition_end()?) {
                        keys.primary = Some(vec![name.clone()]);
                    }
                }
                columns.push(name);
            }
            if !self.accept(b',')? {
                break;
            }
        }
        self.expect(b')', "expected the end of the column list")?;
        if columns.is_empty() {
            return Err(self.syntax("the table has no columns"));
        }
        Ok((columns, keys))
    }

    pub(super) fn options(&mut self, quoted_options: bool) -> Result<(), DumpError> {
        while self.head()? != Some(b';') {
            let mut option = self.keyword()?;
            if option == "default" {
                option = self.keyword()?;
            }
            match option.as_str() {
                "character" => self.word("set")?,
                "charset" | "collate" | "engine" | "auto_increment" | "row_format" | "comment" => {}
                _ => return Err(self.syntax("unsupported table option")),
            }
            self.accept(b'=')?;
            if option == "comment" || quoted_options && matches!(self.head()?, Some(b'\'' | b'"')) {
                self.literal(false)?;
            } else {
                self.name(true)?;
            }
        }
        Ok(())
    }
}
