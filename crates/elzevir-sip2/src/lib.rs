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

pub use channel::{Channel, Received, Version};
pub use checksum::{checksum, verify_checksum};
pub use elzevir_app::sip_terminals::{Encoding, Terminator};
pub use frame::{FrameTooLong, Framer, MAX_MESSAGE_BYTES, clean};
pub use request::{
    BlockPatron, Checkin, Checkout, EndPatronSession, FeePaid, Hold, ItemInformation,
    ItemStatusUpdate, Login, PatronEnable, PatronInformation, PatronStatus, Renew, RenewAll,
    Request, ScStatus, SummaryKind,
};
pub use response::{
    AcsStatus, CheckedOut, CheckinItem, CheckinResponse, CheckoutRefused, CheckoutResponse,
    CirculationStatus, EndSessionResponse, Fee, FeePaidResponse, HeldItem, HoldResponse,
    ItemInformationResponse, ItemStatusUpdateResponse, KnownItem, KnownPatron, PatronCounts,
    PatronDetails, PatronEnableResponse, PatronFlag, PatronFlags, PatronInformationResponse,
    PatronStatusResponse, RenewAllResponse, RenewRefused, RenewResponse, Renewed, RenewedAll,
    Response, SUPPORTED_MESSAGES, Summary,
};
pub use server::{Desk, SipEvent, serve, serve_telling};
