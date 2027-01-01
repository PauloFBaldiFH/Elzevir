// SPDX-License-Identifier: GPL-3.0-or-later
//! Streaming ISO 2709 reader over a reused buffer.

use std::io::{BufRead, Read};

use crate::{Limits, RECORD_TERMINATOR, ReadError, RecordError, RecordRef};

/// What may come before a record: space, NUL, line feed, carriage return and Ctrl-Z.
const SEPARATORS: [u8; 5] = [b' ', 0x00, b'\n', b'\r', 0x1a];

/// Reads ISO 2709 records one at a time from any buffered input.
///
/// Spaces, NUL, line breaks and the DOS end-of-file mark before a record are skipped, as many
/// programs write one record per line (docs/specs/catalog/import.md, item 2a).
///
/// Koha: `MARC::File::USMARC::_next`, `s/^[ \x00\x0a\x0d\x1a]+//`.
///
/// Memory use is bounded by [`Limits::max_record_len`]: the buffer is reused and never
/// grows past one record. Each [`RecordRef`] borrows that buffer, so it must be dropped
/// before the next call to [`MarcReader::next_record`].
///
/// ```
/// use elzevir_marc::{Limits, MarcReader};
///
/// let input: &[u8] = b"";
/// let mut reader = MarcReader::new(input, Limits::default());
/// while let Some(record) = reader.next_record() {
///     match record {
///         Ok(record) => { let _ = record.field_count(); }
///         Err(error) => eprintln!("skipped: {error}"),
///     }
/// }
/// ```
pub struct MarcReader<R> {
    input: R,
    buffer: Vec<u8>,
    limits: Limits,
    index: u64,
    offset: u64,
    record_start: u64,
}

impl<R: BufRead> MarcReader<R> {
    /// Wraps `input`.
    pub fn new(input: R, limits: Limits) -> Self {
        Self {
            input,
            buffer: Vec::new(),
            limits,
            index: 0,
            offset: 0,
            record_start: 0,
        }
    }

    /// Bytes consumed so far. Separators before the next record, if any, come after them;
    /// [`MarcReader::record_offset`] says where the last record began.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Byte offset of the record the last call of [`MarcReader::next_record`] read.
    #[must_use]
    pub const fn record_offset(&self) -> u64 {
        self.record_start
    }

    /// Reads the next record. `None` at the end of the input.
    ///
    /// A rejected record yields `Some(Err(ReadError::Record { .. }))` and the following
    /// call continues after it. An I/O error yields `Some(Err(ReadError::Io(_)))`; callers
    /// should stop there.
    pub fn next_record(&mut self) -> Option<Result<RecordRef<'_>, ReadError>> {
        self.buffer.clear();
        if let Err(error) = self.skip_separators() {
            return Some(Err(ReadError::Io(error)));
        }
        let index = self.index;
        let offset = self.offset;
        self.record_start = offset;
        let cap = u64::try_from(self.limits.max_record_len)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        let read = match (&mut self.input)
            .take(cap)
            .read_until(RECORD_TERMINATOR, &mut self.buffer)
        {
            Ok(read) => read,
            Err(error) => return Some(Err(ReadError::Io(error))),
        };
        if read == 0 {
            return None;
        }
        self.index = self.index.saturating_add(1);
        self.offset = self.offset.saturating_add(len_u64(read));

        let located = |error| ReadError::Record {
            index,
            offset,
            error,
        };
        if self.buffer.last() != Some(&RECORD_TERMINATOR) {
            if read > self.limits.max_record_len {
                return Some(match self.skip_past_terminator() {
                    Ok(()) => Err(located(RecordError::TooLong {
                        limit: self.limits.max_record_len,
                    })),
                    Err(error) => Err(ReadError::Io(error)),
                });
            }
            // End of input without a terminator. Trailing whitespace is not a record.
            if self.buffer.iter().all(u8::is_ascii_whitespace) {
                return None;
            }
            return Some(Err(located(RecordError::Truncated { len: read })));
        }
        Some(RecordRef::parse(&self.buffer, &self.limits).map_err(located))
    }

    /// Skips what some programs write between two records; no record begins with it.
    fn skip_separators(&mut self) -> std::io::Result<()> {
        loop {
            let available = self.input.fill_buf()?;
            let skipped = available
                .iter()
                .take_while(|byte| SEPARATORS.contains(byte))
                .count();
            let whole = skipped == available.len();
            self.input.consume(skipped);
            self.offset = self.offset.saturating_add(len_u64(skipped));
            if skipped == 0 || !whole {
                return Ok(());
            }
        }
    }

    /// Discards input up to and including the next record terminator.
    fn skip_past_terminator(&mut self) -> std::io::Result<()> {
        loop {
            let available = self.input.fill_buf()?;
            if available.is_empty() {
                return Ok(());
            }
            let (consumed, found) = match available.iter().position(|b| *b == RECORD_TERMINATOR) {
                Some(at) => (at.saturating_add(1), true),
                None => (available.len(), false),
            };
            self.input.consume(consumed);
            self.offset = self.offset.saturating_add(len_u64(consumed));
            if found {
                return Ok(());
            }
        }
    }
}

fn len_u64(len: usize) -> u64 {
    u64::try_from(len).unwrap_or(u64::MAX)
}
