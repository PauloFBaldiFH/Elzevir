// SPDX-License-Identifier: GPL-3.0-or-later
//! MARC reading and writing (ISO 2709, MARCXML and `MarcEdit`) with explicit input limits.
//!
//! Reading borrows instead of copying (docs/architecture/03-reconstruction-strategy.md, §2.2):
//! [`MarcReader`] reads one record at a time into a reused buffer, and the [`RecordRef`] it
//! hands out holds only slices of that buffer, valid until the next record is read. A record
//! is validated once, when it is read; after that, walking its fields cannot fail.
//!
//! The ISO reader uses [`Limits`] and resynchronizes on the next record terminator.
//! [`MarcXmlReader`] and [`MarcTextReader`] stop on structural errors in converted formats.

mod charset;
mod error;
mod iso2709_writer;
mod limits;
mod long_notes;
mod marc_text_reader;
mod marcxml;
mod marcxml_reader;
mod owned;
mod publish;
mod reader;
mod record;
mod tag;

pub use charset::{
    DetectedEncoding, Marc8Text, SourceCharset, iso5426_to_utf8, marc8_to_utf8, unusual_word,
};
pub use error::{ReadError, RecordError, WriteError};
pub use limits::Limits;
pub use long_notes::NoteBlock;
pub use marc_text_reader::{
    MAX_MRK_INPUT_BYTES, MAX_MRK_LINE_BYTES, MAX_MRK_LINES_PER_RECORD, MAX_MRK_RECORD_BYTES,
    MAX_MRK_RECORDS, MarcTextError, MarcTextReader, MrkLimits, MrkProblem,
};
pub use marcxml::{MARCXML_COLLECTION_FOOTER, MARCXML_COLLECTION_HEADER};
pub use marcxml_reader::{
    MARC21_SLIM, MARCXCHANGE, MAX_XML_DEPTH, MAX_XML_ELEMENT_BYTES, MAX_XML_ELEMENTS_PER_RECORD,
    MAX_XML_INPUT_BYTES, MAX_XML_RECORD_BYTES, MAX_XML_RECORDS, MarcXmlError, MarcXmlReader,
    XmlLimits, XmlProblem,
};
pub use owned::{Field, Record, Subfield};
pub use publish::publish_atomically;
pub use reader::MarcReader;
pub use record::{Encoding, FieldRef, RecordRef, Subfields};
pub use tag::Tag;

/// Length of the leader.
pub const LEADER_LEN: usize = 24;

/// ISO 2709 record terminator.
pub const RECORD_TERMINATOR: u8 = 0x1D;
/// ISO 2709 field terminator.
pub const FIELD_TERMINATOR: u8 = 0x1E;
/// ISO 2709 subfield delimiter.
pub const SUBFIELD_DELIMITER: u8 = 0x1F;
