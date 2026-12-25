// SPDX-License-Identifier: GPL-3.0-or-later
//! A record read at its own address (docs/specs/catalog/copy-cataloging.md, items 34 to
//! 34d): BIBFRAME first, or MARCXML, with at most one address after another on the same host.

use std::time::{Duration, Instant};

use elzevir_app::drafts::ReceivedRecord;
use elzevir_app::record_address::{AtAddress, RdfPart, RecordAddress, Rest};
use elzevir_app::source_search::NoAnswer;
use elzevir_marc::{MarcXmlReader, XmlLimits};

use crate::{MAX_RESPONSE_BYTES, Transport, TransportError, no_answer};

/// What is asked for, in the order Elzevir prefers it: the forms that keep the Work and the
/// Instance apart, and then MARC.
pub const ACCEPTED: &str = "application/rdf+xml, text/turtle;q=0.9, \
                            application/marcxml+xml;q=0.8, application/xml;q=0.5";

/// The time all the addresses of one record have together.
pub const TIME_LIMIT: Duration = Duration::from_secs(20);

/// What is at `address`, and at the addresses of the same host that it says the rest is at.
#[must_use]
pub fn record_at(transport: &impl Transport, address: &RecordAddress) -> AtAddress {
    let started = Instant::now();
    let ask = |address: &RecordAddress| {
        let left = TIME_LIMIT.saturating_sub(started.elapsed());
        fetched(transport, address, left)
    };
    let body = match ask(address) {
        Ok(body) => body,
        Err(why) => return why,
    };
    let origin = address.origin();
    let draft = |received: ReceivedRecord| received.draft(&origin);
    let part = |address: &RecordAddress| RdfPart::read(address, ask(address).ok()?);
    let found: Vec<_> = match RdfPart::read(address, body.clone()) {
        Some(read) => match read.rest.clone() {
            Rest::Nothing => read.record(None).and_then(draft).into_iter().collect(),
            // Without its Work the Instance is still a record.
            Rest::Work(work) => {
                let work = part(&work);
                let record = read.record(work.as_ref());
                record.and_then(draft).into_iter().collect()
            }
            Rest::Instances(instances) => instances
                .iter()
                .filter_map(|instance| part(instance)?.record(Some(&read)))
                .filter_map(draft)
                .collect(),
        },
        None => marc(&body).and_then(draft).into_iter().collect(),
    };
    if found.is_empty() {
        AtAddress::NoRecord
    } else {
        AtAddress::Found(found)
    }
}

/// What `address` answers, or why there is nothing to read.
fn fetched(
    transport: &impl Transport,
    address: &RecordAddress,
    left: Duration,
) -> Result<Vec<u8>, AtAddress> {
    if left.is_zero() {
        return Err(AtAddress::NoResponse(NoAnswer::Broken));
    }
    match transport.get_as(address.as_str(), ACCEPTED, left) {
        Ok(answer) if (200..300).contains(&answer.status) => Ok(answer.body),
        Ok(answer) => Err(AtAddress::Status(answer.status)),
        Err(TransportError::TooLarge) => Err(AtAddress::NoRecord),
        Err(error) => {
            let secure = address.as_str().starts_with("https://");
            Err(AtAddress::NoResponse(no_answer(error, secure, left)))
        }
    }
}

/// The first MARC record of a MARCXML document.
fn marc(body: &[u8]) -> Option<ReceivedRecord> {
    let limits = XmlLimits {
        max_input_bytes: MAX_RESPONSE_BYTES,
        max_records: 1,
        marcxchange: true,
        ..XmlLimits::default()
    };
    let record = MarcXmlReader::new(body, limits).next()?.ok()?;
    ReceivedRecord::of_utf8(record)
}
