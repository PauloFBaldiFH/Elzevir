// SPDX-License-Identifier: GPL-3.0-or-later
//! The SIP2 server on the circulation desk (docs/specs/circulation/sip2.md, items 16 to
//! 30): one connection, from the login to the last message.
//!
//! Koha: `C4::SIP::SIPServer::raw_transport`, `sip_protocol_loop`,
//! `C4::SIP::Sip::MsgType::handle_*`.

use std::io::{self, ErrorKind, Read, Write};
use std::sync::Arc;
use std::time::Instant;

use elzevir_app::card_tries::Attempts;
use elzevir_app::identity::{IdentityProvider, LocalIdentities, Proof};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_account::PatronAccounts;
use elzevir_app::patron_messages::PatronMessages;
use elzevir_app::patrons::PatronDesk;
use elzevir_app::policy::CirculationPolicies;
use elzevir_app::self_check::SelfCheck;
use elzevir_app::sign_in_guard::{Origin, SignInGuard};
use elzevir_app::sip_terminals::{SipTerminal, SipTerminals, TerminalId, TerminalWays, Terminator};
use elzevir_app::staff::{LoginRefused, Permission, StaffAccount, StaffDirectory, StaffIdentity};
use elzevir_app::terminal_board::{Connected, LastMessage, Outcome, TerminalBoard};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;

use crate::channel::{Channel, Received};
use crate::frame::Framer;
use crate::request::{Login, Request};
use crate::response::{AcsStatus, EndSessionResponse, Response};

mod circulation;
mod hold;
mod patron;
mod payment;

/// The terminal of a connection, as the register had it when it signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Terminal {
    /// Which terminal it is.
    pub(crate) id: TerminalId,
    /// The version it was at.
    row_version: i64,
    /// The staff login it signs in with.
    pub(crate) login: String,
    /// The branch of its desk.
    pub(crate) unit: BranchId,
    /// The branch's name: the institution of its responses.
    pub(crate) institution: String,
    /// How its responses end and become bytes, and how it takes payments.
    pub(crate) ways: TerminalWays,
}

impl From<SipTerminal> for Terminal {
    fn from(terminal: SipTerminal) -> Self {
        Self {
            id: terminal.id,
            row_version: terminal.row_version,
            login: terminal.login,
            unit: terminal.entry.branch,
            institution: terminal.branch_name,
            ways: terminal.entry.ways,
        }
    }
}

/// One message a terminal sent, for the log: no passwords, cards or barcodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SipEvent {
    /// The terminal's login, once signed in.
    pub terminal: Option<String>,
    /// The message code.
    pub message: String,
    /// What came of it.
    pub outcome: Outcome,
}

/// What the server answers with: the circulation ports, the settings and the clock.
#[derive(Clone)]
pub struct Desk {
    /// Staff accounts, for the login.
    pub staff: Arc<dyn StaffDirectory>,
    /// Patron records.
    pub patrons: Arc<dyn PatronDesk>,
    /// The messages the library left for its patrons.
    pub messages: Arc<dyn PatronMessages>,
    /// Patron cards and passwords.
    pub accounts: Arc<dyn PatronAccounts>,
    /// The circulation desk.
    pub loans: Arc<dyn LoanDesk>,
    /// Items, holds and branches as a terminal reads them.
    pub self_check: Arc<dyn SelfCheck>,
    /// The circulation policy in force, asked at each request.
    pub policy: Arc<dyn CirculationPolicies>,
    /// The currency of `BH`.
    pub currency: Option<String>,
    /// The register of the terminals allowed to sign in.
    pub terminals: Arc<dyn SipTerminals>,
    /// The refused passwords, counted with those of the staff interface.
    pub sign_ins: Arc<SignInGuard>,
    /// The patrons' refused passwords, counted with those of the OPAC.
    pub attempts: Arc<Attempts>,
    /// Now, in the library's time zone.
    pub clock: Arc<dyn Fn() -> Zoned + Send + Sync>,
    /// What each terminal is doing, for the screen.
    pub board: Arc<TerminalBoard>,
    /// Where each message goes in the log.
    pub log: Arc<dyn Fn(SipEvent) + Send + Sync>,
}

impl Desk {
    /// The identity port the terminals' login asks (docs/specs/operations/identity.md).
    fn identities(&self) -> impl IdentityProvider + use<> {
        LocalIdentities::new(Arc::clone(&self.staff), Some(Arc::clone(&self.accounts)))
    }

    /// Says what came of a message in the log and, when its terminal is known, on the screen.
    fn heard(&self, from: Option<TerminalId>, event: SipEvent) {
        if let Some(terminal) = from {
            let last = LastMessage {
                code: event.message.clone(),
                outcome: event.outcome,
                at: (self.clock)().timestamp(),
            };
            self.board.heard(terminal, last);
        }
        (self.log)(event);
    }
}

/// The staff identity and terminal of a connection that signed in.
pub(crate) struct Session<'desk> {
    pub(crate) desk: &'desk Desk,
    pub(crate) terminal: Terminal,
    pub(crate) staff: StaffIdentity,
    /// The address the terminal is at, when it is known.
    pub(crate) address: Origin,
    /// The hash of the password it signed in with: another one ends the session.
    password_hash: String,
}

impl Session<'_> {
    /// The circulation policy in force now.
    pub(crate) fn policy(&self) -> Result<CirculationPolicy, Unavailable> {
        (self.desk.policy.circulation_policy()).map_err(|_| Unavailable)
    }
}

/// Storage failed: the server answers `96`.
pub(crate) struct Unavailable;

/// Serves one connection, which comes `from` an address, until the terminal closes it, a
/// read times out or the terminal breaks the protocol.
///
/// # Errors
///
/// When writing to the connection fails.
pub fn serve<S: Read + Write>(stream: &mut S, from: Origin, desk: &Desk) -> io::Result<()> {
    serve_telling(stream, from, desk, || {})
}

/// [`serve`], which says when the terminal signs in.
///
/// # Errors
///
/// When writing to the connection fails.
pub fn serve_telling<S: Read + Write>(
    stream: &mut S,
    from: Origin,
    desk: &Desk,
    mut signed_in: impl FnMut(),
) -> io::Result<()> {
    let mut framer = Framer::default();
    let mut channel = Channel::new(Terminator::CrLf);
    let mut session: Option<Session<'_>> = None;
    let mut seat: Option<Connected<'_>> = None;
    let mut buffer = [0_u8; 4096];
    loop {
        let read = match stream.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            // A timeout or a reset ends the connection, as Koha's alarm does.
            Err(_) => return Ok(()),
        };
        framer.push(buffer.get(..read).unwrap_or_default());
        while let Some(message) = framer.next_message() {
            let Ok(message) = message else {
                return Ok(());
            };
            let Some(bytes) = answer(&message, &mut channel, &mut session, (desk, from)) else {
                return Ok(());
            };
            let terminal = session.as_ref().map(|session| session.terminal.id);
            if seat.as_ref().map(Connected::terminal) != terminal {
                seat = terminal.map(|terminal| desk.board.connected(terminal));
                if seat.is_some() {
                    signed_in();
                }
            }
            stream.write_all(&bytes)?;
            stream.flush()?;
        }
    }
}

/// The bytes that answer `message`; `None` closes the connection.
fn answer<'desk>(
    message: &[u8],
    channel: &mut Channel,
    session: &mut Option<Session<'desk>>,
    (desk, address): (&'desk Desk, Origin),
) -> Option<Vec<u8>> {
    let code = String::from_utf8_lossy(message.get(..2).unwrap_or(message)).into_owned();
    let Some(before) = session.as_ref() else {
        return sign_in(message, channel, session, (desk, address), code);
    };
    let (from, terminal) = (
        Some(before.terminal.id),
        Some(before.terminal.login.clone()),
    );
    let signed_in = match still_in(before) {
        Ok(Some(now)) => &*session.insert(now),
        // What the terminal signed in with no longer stands: it signs in again.
        Ok(None) => {
            let outcome = Outcome::Closed;
            desk.heard(
                from,
                SipEvent {
                    terminal,
                    message: code,
                    outcome,
                },
            );
            return None;
        }
        Err(Unavailable) => {
            let outcome = Outcome::Unavailable;
            desk.heard(
                from,
                SipEvent {
                    terminal,
                    message: code,
                    outcome,
                },
            );
            return Some(channel.ask_again());
        }
    };
    let request = match channel.receive(message) {
        Received::Reply(bytes) => return Some(bytes),
        Received::Request(request) => *request,
    };
    let (outcome, bytes) = if let Request::Login(login) = &request {
        let signed = check_login(login, desk, address);
        let outcome = signed.outcome();
        // One that is refused leaves the terminal signed in as it was.
        let accepted = signed.session().map(|again| *session = Some(again));
        (outcome, channel.reply(&Response::Login(accepted.is_some())))
    } else {
        match respond(signed_in, &request) {
            Ok(Some(response)) => (Outcome::Answered, channel.reply(&response)),
            Ok(None) => (Outcome::Answered, channel.ask_again()),
            Err(Unavailable) => (Outcome::Unavailable, channel.ask_again()),
        }
    };
    desk.heard(
        from,
        SipEvent {
            terminal,
            message: code,
            outcome,
        },
    );
    Some(bytes)
}

/// Before the login: only `93` is read; anything else closes the connection.
fn sign_in<'desk>(
    message: &[u8],
    channel: &mut Channel,
    session: &mut Option<Session<'desk>>,
    (desk, address): (&'desk Desk, Origin),
    code: String,
) -> Option<Vec<u8>> {
    if !message.starts_with(b"93") {
        (desk.log)(SipEvent {
            terminal: None,
            message: code,
            outcome: Outcome::Closed,
        });
        return None;
    }
    let Received::Request(request) = channel.receive(message) else {
        // A checksum that fails before the login: Koha answers and gives up.
        return None;
    };
    let Request::Login(login) = *request else {
        return None;
    };
    let signed = check_login(&login, desk, address);
    let outcome = signed.outcome();
    let signed = signed.session();
    let ok = signed.is_some();
    if let Some(terminal) = signed.as_ref().map(|session| &session.terminal) {
        channel.set_terminator(terminal.ways.terminator);
        channel.set_encoding(terminal.ways.encoding);
    }
    // A terminal of the register that could not sign in says so on the screen.
    let from = match &signed {
        Some(session) => Some(session.terminal.id),
        None => named(&login, desk),
    };
    desk.heard(
        from,
        SipEvent {
            terminal: signed
                .as_ref()
                .map(|session| session.terminal.login.clone()),
            message: code,
            outcome,
        },
    );
    *session = signed;
    Some(channel.reply(&Response::Login(ok)))
}

/// The terminal of the register that `login` names, signed in or not.
fn named(login: &Login, desk: &Desk) -> Option<TerminalId> {
    let terminal = desk.terminals.terminal_of(login.user.as_deref()?);
    terminal.ok().flatten().map(|terminal| terminal.id)
}

/// What came of a login.
enum SignIn<'desk> {
    /// The terminal is in.
    In(Box<Session<'desk>>),
    /// The login, its password, or the terminal and the account as they are now.
    Refused,
    /// The password was not looked at, because too many wrong ones came before.
    Waiting,
}

impl<'desk> SignIn<'desk> {
    /// How the log and the screen say it.
    const fn outcome(&self) -> Outcome {
        match self {
            Self::In(_) => Outcome::Answered,
            Self::Refused => Outcome::Refused,
            Self::Waiting => Outcome::Waiting,
        }
    }

    fn session(self) -> Option<Session<'desk>> {
        match self {
            Self::In(session) => Some(*session),
            Self::Refused | Self::Waiting => None,
        }
    }
}

/// Checks a login that comes from `address`, after the waits that the wrong passwords before
/// it earned (spec, item 18a). The terminal hears the same `940` for each refusal.
///
/// Koha: `C4::SIP::Sip::MsgType::handle_login` and `login_core`, whose `C4::Auth::checkpw`
/// refuses an account locked by `FailedLoginAttempts`.
fn check_login<'desk>(login: &Login, desk: &'desk Desk, address: Origin) -> SignIn<'desk> {
    let plain = |algorithm: &str| algorithm.is_empty() || algorithm == "0";
    let Some(user) = login.user.as_deref() else {
        return SignIn::Refused;
    };
    if !plain(&login.user_algorithm) || !plain(&login.password_algorithm) {
        return SignIn::Refused;
    }
    let guard = &desk.sign_ins;
    // Every machine of the library comes back at once when the server or the network does.
    let _turn = guard.turn();
    if guard.attempt(user, address, Instant::now()).is_err() {
        return SignIn::Waiting;
    }
    let password = login.password.as_deref().unwrap_or_default();
    match admits(user, password, (desk, address)) {
        Ok(session) => {
            guard.signed_in(user, address, Instant::now());
            SignIn::In(Box::new(session))
        }
        Err(NotIn::Wrong) => SignIn::Refused,
        Err(NotIn::Closed) => {
            guard.not_refused(user, address, Instant::now());
            SignIn::Refused
        }
    }
}

/// Why a login is not in.
enum NotIn {
    /// The password is another: it counts.
    Wrong,
    /// The password was right or was not looked at: no terminal has the login, the terminal is
    /// off, its account may not operate the desk, or the storage did not answer. It does not
    /// count, so that a terminal turned on signs in at once.
    Closed,
}

/// The session of a login that names a terminal and a staff account allowed to circulate.
fn admits<'desk>(
    user: &str,
    password: &str,
    (desk, address): (&'desk Desk, Origin),
) -> Result<Session<'desk>, NotIn> {
    let terminal = desk.terminals.terminal_of(user);
    let terminal = terminal.map_err(|_| NotIn::Closed)?;
    let terminal = terminal.ok_or(NotIn::Closed)?;
    // Read before the password is checked: one changed in between ends the session.
    let account = desk.staff.by_login(user).map_err(|_| NotIn::Closed)?;
    let account = account.ok_or(NotIn::Closed)?;
    let proof = Proof::Password {
        name: user,
        password,
    };
    desk.identities()
        .staff(proof)
        .map_err(|refused| match refused {
            LoginRefused::InvalidCredentials => NotIn::Wrong,
            _ => NotIn::Closed,
        })?;
    admitted((desk, address), account, terminal).ok_or(NotIn::Closed)
}

/// The session of a terminal turned on whose account may operate the desk.
fn admitted(
    (desk, address): (&Desk, Origin),
    account: StaffAccount,
    terminal: SipTerminal,
) -> Option<Session<'_>> {
    let password_hash = account.password_hash.clone();
    let staff = account.admitted().ok()?;
    (terminal.entry.active && staff.can(Permission::OperateDesk)).then(|| Session {
        desk,
        terminal: terminal.into(),
        staff,
        address,
        password_hash,
    })
}

/// `session` as the register and the accounts are now; `None` when the terminal must sign in
/// again: its password changed, its account was disabled or may not operate the desk any
/// more, or somebody changed the terminal, turned it off or took it away (spec, item 39).
fn still_in<'desk>(session: &Session<'desk>) -> Result<Option<Session<'desk>>, Unavailable> {
    let (desk, was) = (session.desk, &session.terminal);
    let account = desk.staff.by_login(&was.login).map_err(|_| Unavailable)?;
    let terminal = desk
        .terminals
        .terminal_of(&was.login)
        .map_err(|_| Unavailable)?;
    Ok(match (account, terminal) {
        (Some(account), Some(terminal))
            if account.password_hash == session.password_hash
                && (terminal.id, terminal.row_version) == (was.id, was.row_version) =>
        {
            admitted((desk, session.address), account, terminal)
        }
        _ => None,
    })
}

/// The response to a request after the login; `None` asks the terminal to send again.
fn respond(session: &Session<'_>, request: &Request) -> Result<Option<Response>, Unavailable> {
    let now = (session.desk.clock)();
    Ok(Some(match request {
        Request::ScStatus(_) => Response::AcsStatus(acs_status(session, &now)),
        // A login is answered before it comes here.
        Request::Login(_) | Request::Resend => return Ok(None),
        Request::PatronStatus(asked) => patron::status(session, asked, &now)?,
        Request::PatronInformation(asked) => patron::information(session, asked, &now)?,
        Request::EndPatronSession(asked) => Response::EndPatronSession(EndSessionResponse {
            ended: true,
            now: now.datetime(),
            institution: session.terminal.institution.clone(),
            patron_id: asked.patron.clone().unwrap_or_default(),
            screen_message: Some("Thank you!".to_owned()),
            print_line: None,
        }),
        Request::ItemInformation(asked) => circulation::item_information(session, asked, &now)?,
        Request::Checkout(asked) => circulation::checkout(session, asked, &now)?,
        Request::Checkin(asked) => circulation::checkin(session, asked, &now)?,
        Request::Renew(asked) => circulation::renew(session, asked, &now)?,
        Request::Hold(asked) => hold::hold(session, asked, &now)?,
        Request::BlockPatron(asked) => patron::block(session, asked, &now)?,
        Request::PatronEnable(asked) => patron::enable(session, asked, &now)?,
        Request::ItemStatusUpdate(asked) => circulation::item_status_update(session, asked, &now)?,
        Request::FeePaid(asked) => payment::fee_paid(session, asked, &now)?,
        Request::RenewAll(asked) => circulation::renew_all(session, asked, &now)?,
    }))
}

/// The policy of Koha's example `SIPconfig.xml`.
fn acs_status(session: &Session<'_>, now: &Zoned) -> AcsStatus {
    AcsStatus {
        checkin_ok: true,
        checkout_ok: true,
        renewal_ok: true,
        status_update_ok: false,
        offline_ok: false,
        timeout: 100,
        retries: 5,
        now: now.datetime(),
        institution: session.terminal.institution.clone(),
        screen_message: None,
        print_line: None,
    }
}
