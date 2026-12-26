// SPDX-License-Identifier: GPL-3.0-or-later
//! SIP2 for self-check machines (docs/specs/circulation/sip2.md): the codec that turns
//! the terminal's lines into typed requests and typed responses back into lines, as
//! Koha's SIP server writes them. The codec does no I/O.
#![forbid(unsafe_code)]

mod channel;
mod checksum;
pub mod codes;
mod frame;
mod request;
mod response;
mod server;
mod text;

pub use channel::{Channel, Encoding, Received, Terminator, Version};
pub use checksum::{checksum, verify_checksum};
pub use frame::{FrameTooLong, Framer, MAX_MESSAGE_BYTES, clean};
pub use request::{
    Checkin, Checkout, EndPatronSession, FeePaid, ItemInformation, Login, PatronInformation,
    PatronStatus, Renew, RenewAll, Request, ScStatus, SummaryKind,
};
pub use response::{
    AcsStatus, CheckedOut, CheckinItem, CheckinResponse, CheckoutRefused, CheckoutResponse,
    CirculationStatus, EndSessionResponse, Fee, FeePaidResponse, ItemInformationResponse,
    KnownItem, KnownPatron, PatronCounts, PatronDetails, PatronFlag, PatronFlags,
    PatronInformationResponse, PatronStatusResponse, RenewAllResponse, RenewRefused, RenewResponse,
    Renewed, RenewedAll, Response, SUPPORTED_MESSAGES, Summary,
};
pub use server::{Desk, SipEvent, Terminal, serve};
