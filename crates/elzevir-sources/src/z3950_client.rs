// SPDX-License-Identifier: GPL-3.0-or-later
//! The conversation with a Z39.50 server (docs/specs/catalog/z3950-client.md, items 15
//! to 24): connect, Init, Search, Present and Close, over a connection the binary opens.

use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use elzevir_app::drafts::{DraftField, FoundRecord, ReceivedRecord, is_unimarc};
use elzevir_app::server_test::TestStep;
use elzevir_app::source_health::Sign;
use elzevir_app::source_search::{NoAnswer, limit_of};
use elzevir_app::source_servers::{QuerySettings, RecordCharset, RecordSyntax, is_public};
use elzevir_app::unimarc::UnimarcCharset;
use elzevir_marc::{Field, Limits, Record, RecordRef, marc8_to_utf8};

use crate::ber::{BerError, Frame, Progress};
use crate::manner::{MOST_ATTEMPTS, Manner, Unknown};
use crate::z3950::{self, Diagnostic, Pdu, PresentRecord};
use crate::{Answer, Credentials, Page};

/// The Bib-1 diagnostic "temporary system error".
const TEMPORARY_ERROR: i64 = 2;

/// Bytes asked from the connection at a time.
const READ_CHUNK: usize = 64 * 1024;

/// One Z39.50 server of the institution, as a search asks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Z3950Server {
    /// Name shown in the origin, `z3950:<name>`.
    pub name: String,
    /// Host name or address, without scheme or port.
    pub host: String,
    /// TCP port.
    pub port: u16,
    /// The databases searched, at least one.
    pub databases: Vec<String>,
    /// The record syntax asked for.
    pub syntax: RecordSyntax,
    /// How the records' characters are read.
    pub charset: RecordCharset,
    /// The attributes it is asked with.
    pub query: QuerySettings,
    /// Whether it may be on the library's own network.
    pub own_network: bool,
    /// Who it is told is asking.
    pub credentials: Credentials,
    /// How long the whole conversation may take.
    pub timeout: Duration,
}

/// Opens byte streams to Z39.50 servers (item 23).
pub trait Dialer: Send + Sync {
    /// The connection.
    type Stream: Read + Write;

    /// The addresses of `host`, at least one, each with `port`.
    ///
    /// # Errors
    ///
    /// When the name has no address or `deadline` passes.
    fn resolve(&self, host: &str, port: u16, deadline: Instant) -> io::Result<Vec<SocketAddr>>;

    /// Connects to the first of `addresses` that answers, no later than `by`. Every read and
    /// write of the stream fails once `deadline` has passed.
    ///
    /// # Errors
    ///
    /// When every connection is refused or time runs out.
    fn connect(
        &self,
        addresses: &[SocketAddr],
        by: Instant,
        deadline: Instant,
    ) -> io::Result<Self::Stream>;
}

/// Why a conversation stopped before its answer.
pub(crate) enum Stop {
    /// The connection failed, closed early or ran out of time.
    Silent(io::ErrorKind),
    /// The server answered something this client cannot take.
    Refused(String),
    /// The same, from a server that says it cannot answer for now.
    Busy(String),
    /// The same, from a server that does not know something of the search.
    NotUnderstood(Unknown, String),
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Self::Silent(error.kind())
    }
}

impl From<BerError> for Stop {
    fn from(error: BerError) -> Self {
        Self::Refused(format!("unreadable Z39.50 message: {error}"))
    }
}

/// What `server` answers for page `page` of the filled `fields`, its records as they came
/// (items 18 to 22).
pub(crate) fn ask(
    dialer: &impl Dialer,
    server: &Z3950Server,
    fields: &[(DraftField, &str)],
    page: u32,
    manner: Manner,
) -> (Answer, Sign) {
    let started = Instant::now();
    let deadline = started.checked_add(server.timeout).unwrap_or(started);
    let mut stream = match dial(dialer, server, deadline) {
        Ok(stream) => stream,
        Err(why) => return (Answer::NoResponse(why), Sign::Silent(why)),
    };
    let answer = converse(&mut stream, server, fields, page, manner);
    if !matches!(answer, Err(Stop::Silent(_))) {
        close(&mut stream);
    }
    match answer {
        Ok((found, manner)) => (Answer::Found(found, manner), Sign::Answered),
        Err(Stop::Silent(kind)) => {
            let why = silent(TestStep::Search, kind, server.timeout);
            (Answer::NoResponse(why), Sign::Silent(why))
        }
        Err(Stop::Refused(message) | Stop::NotUnderstood(_, message)) => {
            (Answer::Refused(message), Sign::Answered)
        }
        Err(Stop::Busy(message)) => (Answer::Refused(message), Sign::AskedForLess(None)),
    }
}

/// The connection to `server`: its address and then the port, each in its own time
/// (docs/specs/catalog/copy-cataloging.md, item 14).
fn dial<D: Dialer>(
    dialer: &D,
    server: &Z3950Server,
    deadline: Instant,
) -> Result<D::Stream, NoAnswer> {
    let failed = |step| move |error: io::Error| silent(step, error.kind(), server.timeout);
    let addresses = dialer
        .resolve(&server.host, server.port, by(TestStep::Name, deadline))
        .map_err(failed(TestStep::Name))?;
    let addresses = allowed(addresses, server.own_network).ok_or(NoAnswer::NotPublic)?;
    dialer
        .connect(&addresses, by(TestStep::Connection, deadline), deadline)
        .map_err(failed(TestStep::Connection))
}

/// The `addresses` a server may be asked at: the public ones, or all of them for one that may
/// be on the library's own network (item 22). `None` when it has addresses and none of them
/// may be used.
pub(crate) fn allowed(addresses: Vec<SocketAddr>, own_network: bool) -> Option<Vec<SocketAddr>> {
    if own_network || addresses.is_empty() {
        return Some(addresses);
    }
    let public: Vec<SocketAddr> = addresses
        .into_iter()
        .filter(|address| is_public(address.ip()))
        .collect();
    (!public.is_empty()).then_some(public)
}

/// When `step`, starting now, has to end in a conversation that ends at `deadline`.
pub(crate) fn by(step: TestStep, deadline: Instant) -> Instant {
    let now = Instant::now();
    let left = deadline.saturating_duration_since(now);
    now.checked_add(limit_of(step, false, left))
        .unwrap_or(deadline)
}

/// Why a server with the time limit `own` went silent at `step`.
fn silent(step: TestStep, kind: io::ErrorKind, own: Duration) -> NoAnswer {
    match (kind, step) {
        // A socket whose time ran out says "would block" on Unix.
        (io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock, _) => NoAnswer::TimedOut {
            step,
            limit: limit_of(step, false, own),
        },
        (_, TestStep::Name) => NoAnswer::NoAddress,
        (io::ErrorKind::ConnectionRefused, _) => NoAnswer::NotListening,
        _ => NoAnswer::Broken,
    }
}

/// Says goodbye. The Close expects no answer (item 11).
pub(crate) fn close(stream: &mut impl Write) {
    // A server already gone changes nothing.
    stream.write_all(&z3950::close_request()).ok();
}

/// The greeting that starts the conversation.
pub(crate) fn init(stream: &mut (impl Read + Write), server: &Z3950Server) -> Result<(), Stop> {
    stream.write_all(&z3950::init_request(
        env!("CARGO_PKG_VERSION"),
        &server.credentials,
    ))?;
    match read_pdu(stream)? {
        Pdu::InitResponse { accepted: true } => Ok(()),
        Pdu::InitResponse { accepted: false } => Err(Stop::Refused("init refused".to_owned())),
        other => Err(unexpected(&other)),
    }
}

/// The search of the filled `fields`, with the attributes `settings` gives them: how many
/// records it found.
pub(crate) fn search(
    stream: &mut (impl Read + Write),
    server: &Z3950Server,
    fields: &[(DraftField, &str)],
    settings: &QuerySettings,
) -> Result<u64, Stop> {
    stream.write_all(&z3950::search_request_of(
        &server.databases,
        fields,
        settings,
    ))?;
    match read_pdu(stream)? {
        Pdu::SearchResponse {
            diagnostic: Some(diagnostic),
            ..
        } => Err(said(server, diagnostic)),
        Pdu::SearchResponse {
            succeeded: false, ..
        } => Err(Stop::Refused("search failed".to_owned())),
        Pdu::SearchResponse { total, .. } => Ok(total),
        other => Err(unexpected(&other)),
    }
}

/// A refusal in the words of the server, without the password it may have sent back.
fn said(server: &Z3950Server, diagnostic: Diagnostic) -> Stop {
    let addinfo = diagnostic
        .addinfo
        .map(|words| server.credentials.hidden_in(words));
    let shown = Diagnostic {
        addinfo,
        ..diagnostic
    };
    if let Some(unknown) = shown.unknown() {
        Stop::NotUnderstood(unknown, shown.message())
    } else if shown.condition == TEMPORARY_ERROR {
        Stop::Busy(shown.message())
    } else {
        Stop::Refused(shown.message())
    }
}

/// The search in the way `manner` says and, while the server does not understand it, more
/// simply: how many records it found, and the way it was understood (docs/specs/catalog/
/// copy-cataloging.md, item 16e).
fn understood(
    stream: &mut (impl Read + Write),
    server: &Z3950Server,
    fields: &[(DraftField, &str)],
    mut manner: Manner,
) -> Result<(u64, Manner), Stop> {
    let mut refusal = None;
    for _ in 0..MOST_ATTEMPTS {
        let simpler;
        let settings = if manner == Manner::default() {
            &server.query
        } else {
            simpler = server.query.simpler(manner.plain, &manner.in_any);
            &simpler
        };
        match search(stream, server, fields, settings) {
            Ok(total) => return Ok((total, manner)),
            Err(Stop::NotUnderstood(unknown, message)) => {
                let next = manner.simpler(&unknown, fields, |field| index_of(server, field));
                // The first refusal is the one of the search as it was set up.
                let first = refusal.get_or_insert(message).clone();
                let Some(next) = next else {
                    return Err(Stop::Refused(first));
                };
                manner = next;
            }
            // A server that leaves after its refusal did answer.
            Err(stop) => return Err(refusal.map_or(stop, Stop::Refused)),
        }
    }
    Err(Stop::Refused(refusal.unwrap_or_default()))
}

/// The index of `server` for `field`, as its refusal names it, unless it is the one for any
/// field.
fn index_of(server: &Z3950Server, field: DraftField) -> Option<String> {
    let index = |field| {
        let attributes = server.query.of(field);
        attributes
            .into_iter()
            .find_map(|(kind, value)| (kind == 1).then_some(value))
    };
    let own = index(field)?;
    (Some(own) != index(DraftField::Any)).then(|| own.to_string())
}

/// Init, Search and, while the page lacks records, Present.
fn converse(
    stream: &mut (impl Read + Write),
    server: &Z3950Server,
    fields: &[(DraftField, &str)],
    page: u32,
    manner: Manner,
) -> Result<(Page, Manner), Stop> {
    init(stream, server)?;
    let (total, manner) = understood(stream, server, fields, manner)?;
    let mut found = Page::new(page, total);
    // A page past the total asks for nothing more (item 20). A server sends only what fits
    // its message size, so the rest is asked for again (item 18a).
    while found.missing() > 0 {
        let batch = present(stream, server, found.next(), found.missing());
        match batch {
            Ok((records, skipped)) => {
                if !found.add(records, skipped) {
                    break;
                }
            }
            // What already came is worth more than the failure after it.
            Err(_) if found.received() > 0 => break,
            Err(stop) => return Err(stop),
        }
    }
    Ok((found, manner))
}

/// One Present of `count` records from position `start`: the readable ones and how many
/// were not.
pub(crate) fn present(
    stream: &mut (impl Read + Write),
    server: &Z3950Server,
    start: u64,
    count: u32,
) -> Result<(Vec<ReceivedRecord>, u32), Stop> {
    stream.write_all(&z3950::present_request(start, count, server.syntax))?;
    let records = match read_pdu(stream)? {
        Pdu::PresentResponse {
            records,
            diagnostic: Some(diagnostic),
        } if records.is_empty() => return Err(said(server, diagnostic)),
        Pdu::PresentResponse { records, .. } => records,
        other => return Err(unexpected(&other)),
    };
    let mut skipped = 0_u32;
    let readable = records
        .into_iter()
        .filter_map(|record| {
            let read = match record {
                PresentRecord::Marc(bytes) => marc_record(&bytes, false, server.charset),
                PresentRecord::Unimarc(bytes) => marc_record(&bytes, true, server.charset),
                PresentRecord::Unusable => None,
            };
            if read.is_none() {
                skipped = skipped.saturating_add(1);
            }
            read
        })
        .collect();
    Ok((readable, skipped))
}

/// The refusal for a message that does not answer the step (item 12).
fn unexpected(pdu: &Pdu) -> Stop {
    Stop::Refused(match pdu {
        Pdu::Close { reason } => format!("closed by the server (reason {reason})"),
        Pdu::Other(tag) => format!("unexpected Z39.50 message {tag}"),
        Pdu::InitResponse { .. } | Pdu::SearchResponse { .. } | Pdu::PresentResponse { .. } => {
            "unexpected Z39.50 message".to_owned()
        }
    })
}

/// Reads one whole message: its BER headers say how many bytes it has.
fn read_pdu(stream: &mut impl Read) -> Result<Pdu, Stop> {
    let mut message = Vec::new();
    let mut frame = Frame::default();
    let mut chunk = vec![0_u8; READ_CHUNK];
    loop {
        let wanted = match frame.advance(&message)? {
            Progress::Whole(_) => return Ok(z3950::parse(&message)?),
            // Never past the end of the message: nothing of a next one is taken.
            Progress::Needs(more) => more.min(READ_CHUNK),
        };
        let closed = Stop::Silent(io::ErrorKind::UnexpectedEof);
        let Some(buffer) = chunk.get_mut(..wanted) else {
            return Err(closed);
        };
        let read = stream.read(buffer)?;
        match buffer.get(..read) {
            Some(bytes) if read > 0 => message.extend_from_slice(bytes),
            _ => return Err(closed),
        }
    }
}

/// The ISO 2709 `bytes` as a record in UTF-8, or `None` when they are not valid MARC or do
/// not convert (items 21 to 22). A record is UNIMARC when the server says so (`unimarc`),
/// or when it is one under the name of MARC21.
fn marc_record(bytes: &[u8], unimarc: bool, charset: RecordCharset) -> Option<ReceivedRecord> {
    let read = RecordRef::parse(bytes, &Limits::default()).ok()?;
    let mut record = Record::from_ref(&read);
    if unimarc || is_unimarc(&record) {
        let charset = match charset {
            RecordCharset::Auto | RecordCharset::Marc8 => UnimarcCharset::Declared,
            RecordCharset::Utf8 => UnimarcCharset::Utf8,
            RecordCharset::Iso5426 => UnimarcCharset::Iso5426,
        };
        return ReceivedRecord::unimarc(&record, charset);
    }
    to_utf8(&mut record, charset).then_some(ReceivedRecord {
        record: FoundRecord::Marc(record),
        original: None,
    })
}

/// Brings `record` to UTF-8 from `charset` and sets leader position 09 to `a`; `false`,
/// with the record untouched, when a value does not convert.
///
/// Koha: `C4::Charset::MarcToUTF8Record` with the server's encoding, for MARC21; `Auto`
/// goes by leader position 09, which Koha reads only from the server's setting, and by the
/// bytes when they are UTF-8 all the same.
pub fn to_utf8(record: &mut Record, charset: RecordCharset) -> bool {
    let marc8 = match charset {
        // ISO 5426 is a UNIMARC setting; a MARC21 record among them says its own.
        RecordCharset::Auto | RecordCharset::Iso5426 => {
            record.leader.get(9) != Some(&b'a') && !utf8_all_the_same(record)
        }
        RecordCharset::Utf8 => false,
        RecordCharset::Marc8 => true,
    };
    let mut converted = record.clone();
    let mut fine = true;
    for field in &mut converted.fields {
        match field {
            Field::Control { value, .. } => fine &= std::str::from_utf8(value).is_ok(),
            Field::Data { subfields, .. } => {
                for subfield in subfields {
                    if marc8 {
                        let decoded = marc8_to_utf8(&subfield.value);
                        fine &= decoded.unmapped.is_empty();
                        subfield.value = decoded.text.into_owned().into_bytes();
                    } else {
                        fine &= std::str::from_utf8(&subfield.value).is_ok();
                    }
                }
            }
        }
        if !fine {
            return false;
        }
    }
    if let Some(position) = converted.leader.get_mut(9) {
        *position = b'a';
    }
    *record = converted;
    true
}

/// Whether `record` holds letters beyond ASCII and every one of them is UTF-8. MARC-8 writes
/// an accent as one byte before an ASCII letter, which UTF-8 never does.
fn utf8_all_the_same(record: &Record) -> bool {
    let mut values = record.fields.iter().flat_map(|field| match field {
        Field::Control { .. } => &[][..],
        Field::Data { subfields, .. } => subfields.as_slice(),
    });
    let mut beyond_ascii = false;
    values.all(|subfield| {
        beyond_ascii |= !subfield.value.is_ascii();
        std::str::from_utf8(&subfield.value).is_ok()
    }) && beyond_ascii
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(leader09: u8, value: &[u8]) -> Record {
        let mut leader = *b"00000nam a2200000 a 4500";
        if let Some(position) = leader.get_mut(9) {
            *position = leader09;
        }
        Record {
            leader,
            fields: vec![Field::Data {
                tag: elzevir_marc::Tag::new(*b"245"),
                indicators: *b"00",
                subfields: vec![elzevir_marc::Subfield {
                    code: b'a',
                    value: value.to_vec(),
                }],
            }],
        }
    }

    fn title(record: &Record) -> Vec<u8> {
        match record.fields.first().unwrap() {
            Field::Data { subfields, .. } => subfields.first().unwrap().value.clone(),
            Field::Control { value, .. } => value.clone(),
        }
    }

    #[test]
    fn the_leader_chooses_the_charset_unless_the_server_forces_one() {
        // MARC-8: acute accent (0xE2) before the letter.
        let mut marc8 = record(b' ', b"Jos\xE2e");
        assert!(to_utf8(&mut marc8, RecordCharset::Auto));
        // Combining marks stay decomposed, as MARC::Charset leaves them.
        assert_eq!(title(&marc8), "Jose\u{301}".as_bytes());
        assert_eq!(marc8.leader.get(9), Some(&b'a'));

        let mut utf8 = record(b'a', "José".as_bytes());
        assert!(to_utf8(&mut utf8, RecordCharset::Auto));
        assert_eq!(title(&utf8), "José".as_bytes());

        // The server says UTF-8 though the leader does not.
        let mut forced = record(b' ', "José".as_bytes());
        assert!(to_utf8(&mut forced, RecordCharset::Utf8));
        assert_eq!(title(&forced), "José".as_bytes());

        // Not UTF-8 after all: left untouched and refused.
        let mut broken = record(b'a', b"Jos\xE9");
        assert!(!to_utf8(&mut broken, RecordCharset::Auto));
        assert_eq!(broken.leader.get(9), Some(&b'a'));
        assert_eq!(title(&broken), b"Jos\xE9");

        let mut forced_marc8 = record(b'a', b"Jos\xE2e");
        assert!(to_utf8(&mut forced_marc8, RecordCharset::Marc8));
        assert_eq!(title(&forced_marc8), "Jose\u{301}".as_bytes());
    }

    #[test]
    fn utf8_under_a_leader_that_does_not_say_so_is_read_as_utf8() {
        for word in ["São Tomé: à margem", "Česká knihovna", "Библиотека"] {
            let mut silent = record(b' ', word.as_bytes());
            assert!(to_utf8(&mut silent, RecordCharset::Auto), "{word}");
            assert_eq!(title(&silent), word.as_bytes());
            assert_eq!(silent.leader.get(9), Some(&b'a'));
        }
        // The server's setting still wins.
        let mut forced = record(b' ', "Библиотека".as_bytes());
        assert!(!to_utf8(&mut forced, RecordCharset::Marc8));
    }
}
