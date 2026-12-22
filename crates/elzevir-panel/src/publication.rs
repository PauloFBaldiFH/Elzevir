// SPDX-License-Identifier: GPL-3.0-or-later
//! Publishing on the internet: what the server reports, what the operator asks and the card
//! that explains both (docs/specs/operations/publishing.md and tunnel.md).

use crate::sections::{Body, Card, Command, Side, emphasis, fact, note};
use crate::{
    Messages, Panel, StaffAccess,
    backup_center::sample,
    dashboard::text,
    overview::Endpoint,
    ui::{Variant, page::ready, theme},
};
use ratatui::text::Line;

/// The port visitors always use.
pub(crate) const HTTPS_PORT: u16 = 443;
/// The port suggested where 443 needs rights that a personal account does not have.
const PERSONAL_PORT: u16 = 7443;
/// The port suggested for the tunnel, which only programs of this computer reach.
const TUNNEL_PORT: u16 = 7480;

/// How visits reach the library.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PublicationRoute {
    /// Straight to this computer, through the router.
    #[default]
    Direct,
    /// Through a tunnel in the library's own Cloudflare account.
    Tunnel,
}

impl PublicationRoute {
    const fn value(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Tunnel => "tunnel",
        }
    }
}

/// The code of a tunnel, never shown nor written to logs.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct TunnelCode(zeroize::Zeroizing<String>);

impl TunnelCode {
    /// Keeps what the operator pasted.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self(zeroize::Zeroizing::new(text.to_owned()))
    }

    /// The pasted text, for the server.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for TunnelCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("TunnelCode(..)")
    }
}

/// Where the publication stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PublicationPhase {
    /// Not published.
    #[default]
    Off,
    /// Asking for the certificate.
    Obtaining,
    /// The authority reached the library and the certificate is in use.
    Published,
    /// The last attempt failed; the server tries again by itself.
    Waiting,
    /// Another program uses the port.
    PortBusy,
    /// The system does not let this account use the port.
    PortRefused,
}

/// What stopped the last attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicationProblem {
    /// The name does not lead to any address yet.
    NameNotFound,
    /// The visit of the authority did not arrive.
    NotReached,
    /// Another program answered at the name.
    AnotherAnswer,
    /// The owner of the name allows only other authorities.
    NameForbids,
    /// The authority does not certify this name.
    NameRefused,
    /// Too many requests to the authority.
    TooMany,
    /// The authority could not be reached from this computer.
    NoAuthority,
    /// Any other refusal.
    Refused,
    /// The certificate could not be kept on this computer.
    CannotSave,
    /// The saved choice cannot be read.
    Damaged,
    /// Cloudflare's program is missing from this computer, or was changed.
    NoConnector,
    /// Cloudflare does not know the code of the tunnel.
    CodeRefused,
    /// Cloudflare could not be reached from this computer.
    NoTunnel,
    /// The name does not lead through the tunnel to this library.
    WrongRoute,
    /// The tunnel works, but the visit to the address did not end here.
    NotConfirmed,
}

impl PublicationProblem {
    /// Translation keys of the reason and of what the operator can do about it.
    const fn keys(self) -> (&'static str, &'static str) {
        match self {
            Self::NameNotFound => ("publish-no-name", "publish-no-name-help"),
            Self::NotReached => ("publish-not-reached", "publish-not-reached-help"),
            Self::AnotherAnswer => ("publish-another", "publish-another-help"),
            Self::NameForbids => ("publish-forbids", "publish-forbids-help"),
            Self::NameRefused => ("publish-name-refused", "publish-name-refused-help"),
            Self::TooMany => ("publish-too-many", "publish-too-many-help"),
            Self::NoAuthority => ("publish-no-authority", "publish-no-authority-help"),
            Self::Refused => ("publish-refused", "publish-refused-help"),
            Self::CannotSave => ("publish-cannot-save", "publish-cannot-save-help"),
            Self::Damaged => ("publish-damaged", "publish-damaged-help"),
            Self::NoConnector => ("publish-no-program", "publish-no-program-help"),
            Self::CodeRefused => ("publish-code-refused", "publish-code-refused-help"),
            Self::NoTunnel => ("publish-no-tunnel", "publish-no-tunnel-help"),
            Self::WrongRoute => ("publish-wrong-route", "publish-wrong-route-help"),
            Self::NotConfirmed => ("publish-not-confirmed", "publish-not-confirmed-help"),
        }
    }
}

/// The publication as the running server reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Publication {
    /// Where it stands.
    pub phase: PublicationPhase,
    /// The published name, when there is one.
    pub name: Option<String>,
    /// The address visitors type, `https://` and the name.
    pub address: Option<String>,
    /// Port of this computer that receives the visits.
    pub port: u16,
    /// Whether the staff area answers on the internet too.
    pub staff: bool,
    /// Host of an authority other than Let's Encrypt.
    pub authority: Option<String>,
    /// Why the last attempt failed; a certificate may still be in use.
    pub problem: Option<PublicationProblem>,
    /// UTC time of the next attempt after a failure.
    pub next: Option<String>,
    /// UTC end of the validity of the certificate in use.
    pub until: Option<String>,
    /// Address of this computer on the local network, when a router stands before it.
    pub computer: Option<String>,
    /// How visits reach the library.
    pub route: PublicationRoute,
    /// Version of Cloudflare's program in use.
    pub connector: Option<String>,
    /// Whether that program is already on this computer.
    pub has_connector: bool,
}

impl Publication {
    const fn tunnel(&self) -> bool {
        matches!(self.route, PublicationRoute::Tunnel)
    }

    const fn active(&self) -> bool {
        !matches!(self.phase, PublicationPhase::Off) || self.problem.is_some()
    }

    /// Whether the operator can bring the next attempt forward.
    const fn waiting(&self) -> bool {
        matches!(
            self.phase,
            PublicationPhase::Waiting | PublicationPhase::PortBusy | PublicationPhase::PortRefused
        ) && self.name.is_some()
            || (self.problem.is_some() && self.name.is_some())
    }

    /// The state in words and whether it is good, bad or on the way.
    const fn state(&self) -> (&'static str, Option<bool>) {
        match self.phase {
            PublicationPhase::Off if self.problem.is_none() => ("publish-off", None),
            PublicationPhase::Obtaining if self.tunnel() => ("publish-connecting", None),
            PublicationPhase::Obtaining => ("publish-obtaining", None),
            PublicationPhase::Published => ("publish-on", Some(true)),
            PublicationPhase::Off | PublicationPhase::Waiting => ("publish-waiting", Some(false)),
            PublicationPhase::PortBusy => ("publish-port-busy", Some(false)),
            PublicationPhase::PortRefused => ("publish-port-refused", Some(false)),
        }
    }

    /// The router's part, with the numbers to type there.
    fn router(&self, port: &str, m: &Messages) -> Line<'static> {
        Line::from(self.computer.as_ref().map_or_else(
            || m.values("publish-firewall", &[("port", port.to_owned())]),
            |computer| {
                m.values(
                    "publish-router",
                    &[("computer", text(computer)), ("port", port.to_owned())],
                )
            },
        ))
    }
}

/// What the operator typed, before and after the review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationDraft {
    /// How visits reach the library.
    pub route: PublicationRoute,
    /// The code of the tunnel; empty keeps the one in use.
    pub code: TunnelCode,
    /// The port suggested for the other route, should the operator choose it.
    pub other_port: String,
    /// Name on the internet.
    pub name: String,
    /// Port of this computer.
    pub port: String,
    /// Whether to publish the staff area; `None` when this installation cannot.
    pub staff: Option<bool>,
}

/// A request about the publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicationAction {
    /// The form; it asks nothing from the server.
    Edit(PublicationDraft),
    /// The review of the form, confirmed by the operator.
    Publish(PublicationDraft),
    /// Leave the internet.
    Stop,
    /// Try again now.
    Retry,
    /// Replace Cloudflare's program with its latest version.
    UpdateConnector,
}

/// The field that decides, always shown on "Back" first.
pub(crate) const DECISION: &str = "publish-decision";
/// The field that chooses what becomes public.
pub(crate) const REACH: &str = "publish-reach";
/// The field that chooses how visits arrive.
pub(crate) const ROUTE: &str = "publish-route";
/// The field with the code of the tunnel, masked.
pub(crate) const CODE: &str = "publish-code";

impl PublicationAction {
    pub(crate) const fn key(&self) -> &'static str {
        match self {
            Self::Edit(_) => "op-publish",
            Self::Publish(_) => "op-publish-review",
            Self::Stop => "op-publish-stop",
            Self::Retry => "op-publish-retry",
            Self::UpdateConnector => "op-publish-program",
        }
    }

    pub(crate) fn fields(&self) -> (Vec<&'static str>, Vec<String>) {
        match self {
            Self::Edit(draft) => {
                let mut labels = vec![ROUTE, "publish-name"];
                let mut values = vec![draft.route.value().to_owned(), draft.name.clone()];
                if draft.route == PublicationRoute::Tunnel {
                    labels.push(CODE);
                    values.push(draft.code.expose().to_owned());
                }
                labels.push(if draft.route == PublicationRoute::Tunnel {
                    "publish-tunnel-port"
                } else {
                    "publish-port"
                });
                values.push(draft.port.clone());
                if let Some(staff) = draft.staff {
                    labels.push(REACH);
                    values.push(if staff { "all" } else { "catalog" }.to_owned());
                }
                (labels, values)
            }
            Self::Publish(_) => (vec![DECISION], vec!["back".to_owned()]),
            Self::Stop | Self::Retry | Self::UpdateConnector => (vec![], vec![]),
        }
    }

    /// The request to send; the form alone sends nothing.
    pub(crate) fn finish(self, values: &[String]) -> Option<Self> {
        match self {
            Self::Edit(_) => None,
            Self::Publish(_) if values.first().is_none_or(|value| value != "publish") => None,
            action => Some(action),
        }
    }
}

/// Accepts the name also as people copy it, with `https://` and a final slash.
fn clean(name: &str) -> String {
    let name = name.trim();
    let name = name
        .strip_prefix("https://")
        .or_else(|| name.strip_prefix("http://"))
        .unwrap_or(name);
    name.trim_end_matches(['/', '.']).to_lowercase()
}

/// The part of a pasted command that is the code of a tunnel. The server checks it whole.
pub(crate) fn code(pasted: &str) -> Option<&str> {
    pasted
        .split_whitespace()
        .find(|word| word.len() >= 40 && word.starts_with("eyJ"))
}

/// The same form for the other route, when the first field asks for it.
pub(crate) fn follow_route(
    before: &PublicationDraft,
    values: &[String],
) -> Option<PublicationDraft> {
    let route = match values.first().map(String::as_str) {
        Some("tunnel") => PublicationRoute::Tunnel,
        _ => PublicationRoute::Direct,
    };
    if route == before.route {
        return None;
    }
    let last = values.last();
    Some(PublicationDraft {
        route,
        name: values.get(1).cloned().unwrap_or_default(),
        port: before.other_port.clone(),
        other_port: before.port.clone(),
        staff: before
            .staff
            .map(|_| last.is_some_and(|value| value == "all")),
        code: TunnelCode::default(),
    })
}

/// The draft of a filled form, or the field that needs attention and why. `code_kept` tells
/// that the server already has the code of a tunnel.
pub(crate) fn review(
    before: &PublicationDraft,
    values: &[String],
    code_kept: bool,
) -> Result<PublicationDraft, (usize, &'static str)> {
    let value = |index: usize| values.get(index).map(String::as_str).unwrap_or_default();
    let tunnel = before.route == PublicationRoute::Tunnel;
    let name = clean(value(1));
    if !name.contains('.')
        || name
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '/' | ':' | '*' | '@' | '_'))
    {
        return Err((1, "publish-name-invalid"));
    }
    let pasted = if tunnel { value(2) } else { "" };
    if tunnel && code(pasted).is_none() && !(code_kept && pasted.trim().is_empty()) {
        return Err((2, "publish-code-invalid"));
    }
    let next = if tunnel { 3 } else { 2 };
    let port = value(next).trim();
    if !port
        .parse::<u16>()
        .is_ok_and(|port| (port == HTTPS_PORT && !tunnel) || port >= crate::MIN_PORT)
    {
        return Err((
            next,
            if tunnel {
                "publish-tunnel-port-invalid"
            } else {
                "publish-port-invalid"
            },
        ));
    }
    Ok(PublicationDraft {
        route: before.route,
        code: TunnelCode::new(code(pasted).unwrap_or_default()),
        other_port: before.other_port.clone(),
        name,
        port: port.to_owned(),
        staff: before.staff.map(|_| value(next + 1) == "all"),
    })
}

fn observed(panel: &Panel) -> Option<&Publication> {
    sample(panel)?.operations.publication.as_ref()
}

/// The form for the present state: the publication in force, or the usual choices.
fn draft(panel: &Panel) -> Option<PublicationDraft> {
    let publication = observed(panel)?;
    let mode = sample(panel)?.addresses.observed_mode.as_ref();
    let staff = !matches!(mode, Some(StaffAccess::SeparateListener { .. }));
    let suggested = match mode {
        Some(StaffAccess::Hostname { catalog_host, .. }) => catalog_host.clone(),
        _ => String::new(),
    };
    let direct = if panel.managed() || cfg!(windows) {
        HTTPS_PORT
    } else {
        PERSONAL_PORT
    };
    let (usual, other) = match publication.route {
        PublicationRoute::Direct => (direct, TUNNEL_PORT),
        PublicationRoute::Tunnel => (TUNNEL_PORT, direct),
    };
    let port = if publication.name.is_some() {
        publication.port
    } else {
        usual
    };
    Some(PublicationDraft {
        route: publication.route,
        code: TunnelCode::default(),
        other_port: other.to_string(),
        name: publication.name.clone().unwrap_or(suggested),
        port: port.to_string(),
        staff: staff.then_some(publication.staff),
    })
}

/// Whether the server already has the code of the library's tunnel.
pub(crate) fn code_kept(panel: &Panel) -> bool {
    observed(panel).is_some_and(|publication| publication.tunnel() && publication.name.is_some())
}

/// The request behind a key of the Access section, when the present state allows it.
pub(crate) fn shortcut(panel: &Panel, key: char) -> Option<PublicationAction> {
    let publication = observed(panel)?;
    match key {
        'i' => draft(panel).map(PublicationAction::Edit),
        'p' if publication.active() => Some(PublicationAction::Stop),
        't' if publication.waiting() => Some(PublicationAction::Retry),
        _ => None,
    }
}

/// The section's title line while the library is, or tries to be, on the internet.
pub(crate) fn heading(panel: &Panel, m: &Messages) -> Option<(String, ratatui::style::Color)> {
    let publication = observed(panel).filter(|publication| publication.active())?;
    Some(match publication.state().1 {
        Some(true) => (m.get("access-internet-on"), theme::SUCCESS),
        Some(false) => (m.get("access-internet-problem"), theme::WARNING),
        None => (m.get("access-internet-going"), theme::TEXT),
    })
}

/// One line for Home while the library is, or tries to be, on the internet.
pub(crate) fn summary(panel: &Panel, m: &Messages) -> Option<(String, ratatui::style::Color)> {
    let publication = observed(panel).filter(|publication| publication.active())?;
    let (state, good) = publication.state();
    let (key, color) = match publication.problem {
        Some(problem) => (problem.keys().0, theme::WARNING),
        None => (
            state,
            match good {
                Some(true) => theme::SUCCESS,
                Some(false) => theme::WARNING,
                None => theme::TEXT,
            },
        ),
    };
    Some((m.values("home-internet", &[("value", m.get(key))]), color))
}

/// Whether the section opens with the publication and not with the local addresses.
pub(crate) fn leads(panel: &Panel) -> bool {
    observed(panel).is_some_and(Publication::active)
}

/// Whether the library is, or tries to be, on the internet through its own tunnel.
pub(crate) fn uses_tunnel(panel: &Panel) -> bool {
    observed(panel).is_some_and(|publication| publication.active() && publication.tunnel())
}

pub(crate) fn waits(panel: &Panel) -> bool {
    observed(panel).is_some_and(Publication::waiting)
}

pub(crate) fn commands(panel: &Panel) -> Vec<Command> {
    let pending = panel.diagnostics.pending;
    let publication = observed(panel);
    let active = publication.is_some_and(Publication::active);
    let mut commands = Vec::new();
    if publication.is_some_and(Publication::waiting) {
        commands.push(Command::new(
            "publish-retry",
            't',
            Variant::Primary,
            ready(true, pending),
        ));
    }
    commands.push(Command::new(
        if active {
            "publish-change"
        } else {
            "publish-start"
        },
        'i',
        Variant::Secondary,
        ready(publication.is_some(), pending),
    ));
    if active {
        commands.push(Command::new(
            "publish-stop",
            'p',
            Variant::Danger,
            ready(true, pending),
        ));
    }
    commands
}

/// The publication in the operator's words: address, reach, protection, problem and next step.
pub(crate) fn card(panel: &Panel, m: &Messages, ascii: bool) -> Card {
    const TITLE: &str = "access-internet";
    let Some(publication) = observed(panel) else {
        return Card::new(TITLE, Side::Full, vec![note(m, "publish-unknown")]);
    };
    if !publication.active() {
        return Card::new(
            TITLE,
            Side::Full,
            vec![
                crate::sections::state(
                    m,
                    "publish-state",
                    (m.get("publish-off"), theme::MUTED),
                    ascii,
                ),
                note(m, "publish-off-help"),
            ],
        );
    }
    let (state, good) = publication.state();
    let mut lines = vec![crate::sections::state(
        m,
        "publish-state",
        (
            m.get(state),
            match good {
                Some(true) => theme::SUCCESS,
                Some(false) => theme::WARNING,
                None => theme::ACCENT,
            },
        ),
        ascii,
    )];
    if publication.name.is_some() {
        lines.push(fact(
            m,
            "publish-open",
            Some(m.get(if publication.staff {
                "publish-reach-all"
            } else {
                "publish-reach-catalog"
            })),
        ));
    }
    if publication.tunnel() {
        lines.push(fact(m, "publish-way", Some(m.get("publish-way-tunnel"))));
        if publication.phase == PublicationPhase::Published {
            lines.push(fact(
                m,
                "publish-https",
                Some(m.get("publish-valid-tunnel")),
            ));
        }
        if let Some(version) = &publication.connector {
            lines.push(fact(m, "publish-program", Some(text(version))));
        }
    }
    if let Some(until) = &publication.until {
        lines.push(fact(
            m,
            "publish-https",
            Some(m.values("publish-valid", &[("value", m.time(until))])),
        ));
    }
    problem(publication, &mut lines, m);
    if publication.phase == PublicationPhase::Published && publication.problem.is_none() {
        lines.push(note(m, "publish-check-outside"));
    }
    Card {
        title: TITLE,
        side: Side::Full,
        body: if publication.address.is_some() {
            Body::Addresses(&[Endpoint::Internet], lines)
        } else {
            Body::Lines(lines)
        },
    }
}

/// What is wrong, what to do and when the server tries again.
fn problem(publication: &Publication, lines: &mut Vec<Line<'static>>, m: &Messages) {
    let port = publication.port.to_string();
    let keys = match publication.phase {
        PublicationPhase::PortBusy => Some(("publish-busy-reason", "publish-busy-help")),
        PublicationPhase::PortRefused => Some(("publish-denied-reason", "publish-denied-help")),
        _ => publication.problem.map(PublicationProblem::keys),
    };
    if let Some((reason, help)) = keys {
        lines.push(Line::default());
        lines.push(emphasis(
            m.values(reason, &[("port", port.clone())]),
            theme::WARNING,
        ));
        lines.push(Line::from(m.values(help, &[("port", port.clone())])));
        if let Some(next) = &publication.next {
            lines.push(fact(m, "publish-next", Some(m.time(next))));
        }
    }
    if publication.tunnel() {
        if publication.phase == PublicationPhase::Obtaining {
            lines.push(Line::from(
                m.values("publish-service", &[("port", port.clone())]),
            ));
        }
        return;
    }
    let reaching = publication.phase == PublicationPhase::Obtaining
        || matches!(
            publication.problem,
            Some(
                PublicationProblem::NameNotFound
                    | PublicationProblem::NotReached
                    | PublicationProblem::AnotherAnswer
            )
        );
    if reaching {
        lines.push(publication.router(&port, m));
    }
}

/// The text above the form's fields: what to type, or what is about to happen.
pub(crate) fn form_header(
    panel: &Panel,
    form: &crate::Form,
    action: &PublicationAction,
    m: &Messages,
    header: &mut Vec<Line<'static>>,
) {
    match action {
        PublicationAction::Edit(draft) => {
            let help = m.get(form.notice.unwrap_or(match draft.route {
                PublicationRoute::Direct => "publish-name-help",
                PublicationRoute::Tunnel if code_kept(panel) => "publish-tunnel-kept",
                PublicationRoute::Tunnel => "publish-tunnel-help",
            }));
            header.push(if form.notice.is_some() {
                emphasis(help, theme::WARNING)
            } else {
                Line::from(help)
            });
        }
        PublicationAction::Publish(draft) => {
            header.push(emphasis(
                format!("https://{}", text(&draft.name)),
                theme::ACCENT,
            ));
            header.push(if draft.staff == Some(true) {
                emphasis(m.get("publish-review-all"), theme::WARNING)
            } else {
                Line::from(m.get("publish-review-catalog"))
            });
            let publication = observed(panel);
            if draft.route == PublicationRoute::Tunnel {
                header.push(Line::from(
                    m.values("publish-service", &[("port", draft.port.clone())]),
                ));
                header.push(emphasis(m.get("publish-review-cloudflare"), theme::WARNING));
                if publication.is_none_or(|publication| !publication.has_connector) {
                    header.push(Line::from(m.get("publish-review-program")));
                }
                return;
            }
            header.push(Line::from(m.get("publish-review-record")));
            header.push(Line::from(
                publication
                    .and_then(|publication| publication.authority.as_ref())
                    .map_or_else(
                        || m.get("publish-review-terms"),
                        |authority| {
                            m.values("publish-review-authority", &[("value", text(authority))])
                        },
                    ),
            ));
            if let Some(publication) = publication {
                header.push(publication.router(&draft.port, m));
            }
        }
        PublicationAction::Stop => {
            header.push(Line::from(m.get("publish-stop-help")));
            if code_kept(panel) {
                header.push(Line::from(m.get("publish-stop-code")));
            }
        }
        PublicationAction::UpdateConnector => {
            header.push(Line::from(m.get("publish-program-help")));
        }
        PublicationAction::Retry => {}
    }
}
