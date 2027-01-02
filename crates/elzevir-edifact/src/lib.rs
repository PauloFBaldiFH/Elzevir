// SPDX-License-Identifier: GPL-3.0-or-later
//! EDIFACT at the boundary of Acquisitions (docs/specs/acquisitions/edifact.md; ADR 0045): the
//! codec that turns the bytes of an interchange into messages with their lines, and segments
//! back into text. It knows nothing of baskets, funds or records, and does no I/O.
#![forbid(unsafe_code)]

mod amount;
mod charset;
mod interchange;
mod line;
mod message;
mod order;
mod segment;
mod write;

pub use amount::Amount;
pub use interchange::{EdifactError, Interchange, MAX_BYTES, MAX_SEGMENTS, Party, Warning, read};
pub use line::{Copy, CopyFact, Line, Note, NoteSubject, Price, ProductId};
pub use message::{Charge, Message, MessageKind, NamedParty};
pub use order::{MAX_NUMBER, Order, OrderLine};
pub use segment::{MAX_PARTS, Marks, Segment};
pub use write::{Envelope, MessageWriter, interchange};
