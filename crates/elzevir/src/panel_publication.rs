// SPDX-License-Identifier: GPL-3.0-or-later
//! The publication on the internet between the panel and the running server.

use crate::{
    managed_tools::{self, Tool},
    publishing::{Phase, Problem, Refusal, Settings, Token, Via, View},
    runtime_info::{self, RuntimeInfo},
};
use elzevir_panel::{
    Operation, Publication, PublicationAction, PublicationDraft, PublicationPhase,
    PublicationProblem, PublicationRoute,
};
use std::{net::Ipv4Addr, path::Path};

/// What the running server says; `None` when it does not answer or is of an earlier version.
pub(super) fn observe(info: &RuntimeInfo, directory: &Path) -> Option<Publication> {
    Some(Publication {
        has_connector: managed_tools::present_for_server(Tool::Cloudflared, directory),
        ..present(&crate::admin::publication(info).ok()?, behind_router())
    })
}

fn time(seconds: Option<i64>) -> Option<String> {
    Some(jiff::Timestamp::from_second(seconds?).ok()?.to_string())
}

fn present(view: &View, computer: Option<Ipv4Addr>) -> Publication {
    let settings = view.settings.as_ref();
    Publication {
        phase: match view.phase {
            Phase::Off => PublicationPhase::Off,
            Phase::Obtaining => PublicationPhase::Obtaining,
            Phase::Published => PublicationPhase::Published,
            Phase::Waiting => PublicationPhase::Waiting,
            Phase::PortBusy => PublicationPhase::PortBusy,
            Phase::PortRefused => PublicationPhase::PortRefused,
        },
        name: settings.map(|settings| settings.name.clone()),
        address: settings.map(|settings| format!("https://{}", settings.name)),
        port: settings.map_or(0, |settings| settings.port),
        staff: settings.is_some_and(|settings| settings.staff),
        authority: settings
            .and_then(|settings| url::Url::parse(settings.authority.as_deref()?).ok())
            .and_then(|address| address.host_str().map(str::to_owned)),
        problem: view.problem.map(|problem| match problem {
            Problem::NameNotFound => PublicationProblem::NameNotFound,
            Problem::NotReached => PublicationProblem::NotReached,
            Problem::AnotherAnswer => PublicationProblem::AnotherAnswer,
            Problem::NameForbids => PublicationProblem::NameForbids,
            Problem::NameRefused => PublicationProblem::NameRefused,
            Problem::TooMany => PublicationProblem::TooMany,
            Problem::NoAuthority => PublicationProblem::NoAuthority,
            Problem::Refused => PublicationProblem::Refused,
            Problem::CannotSave => PublicationProblem::CannotSave,
            Problem::Damaged => PublicationProblem::Damaged,
            Problem::NoConnector => PublicationProblem::NoConnector,
            Problem::TokenRefused => PublicationProblem::CodeRefused,
            Problem::NoTunnel => PublicationProblem::NoTunnel,
            Problem::WrongRoute => PublicationProblem::WrongRoute,
            Problem::NotConfirmed => PublicationProblem::NotConfirmed,
        }),
        next: time(view.next),
        until: time(view.until),
        computer: computer.map(|address| address.to_string()),
        route: match settings.map(|settings| settings.via) {
            Some(Via::Tunnel) => PublicationRoute::Tunnel,
            Some(Via::Direct) | None => PublicationRoute::Direct,
        },
        connector: view.connector.clone(),
        has_connector: false,
    }
}

/// This computer's address on the network of its router. `None` when the computer has a
/// public address, and so no router to set up, or no network.
///
/// Connecting a UDP socket only asks the system which address it would use; nothing is sent.
/// The destination is an address reserved for documentation.
fn behind_router() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 443)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(address) if local_network(address) => Some(address),
        _ => None,
    }
}

/// Private addresses, and those a provider shares among customers (RFC 6598).
const fn local_network(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    address.is_private() || (first == 100 && second & 0xc0 == 64)
}

pub(super) fn request(directory: &Path, action: &PublicationAction) -> Result<(), String> {
    let info = runtime_info::read(&directory.join(runtime_info::NAME))?;
    match action {
        // The form asks nothing: only its review does.
        PublicationAction::Edit(_) => return Err("the publication was not reviewed".to_owned()),
        PublicationAction::Publish(draft) => {
            let current = crate::admin::publication(&info)?.settings;
            let mut settings = settings(draft, current)?;
            settings
                .validate(&info.staff.clone().unwrap_or_default())
                .map_err(|refusal| reason(refusal).to_owned())?;
            let token = match draft.code.expose() {
                "" => None,
                code => Some(Token::find(code).ok_or("publish-code-invalid")?),
            };
            if settings.via == Via::Tunnel
                && !managed_tools::present_for_server(Tool::Cloudflared, directory)
            {
                managed_tools::install_for_server(Tool::Cloudflared, directory)
                    .map_err(|_| "publish-program-failed")?;
            }
            crate::admin::publish(&info, Some(settings), token)?;
        }
        PublicationAction::Stop => {
            crate::admin::publish(&info, None, None)?;
        }
        PublicationAction::Retry => {
            crate::admin::retry_publication(&info).map_err(|_| "publish-not-retried")?;
        }
        PublicationAction::UpdateConnector => {
            update_connector(&info, directory).map_err(|_| "publish-program-failed")?;
        }
    }
    Ok(())
}

/// Replaces Cloudflare's program while the server leaves it for a moment.
pub(crate) fn update_connector(info: &RuntimeInfo, directory: &Path) -> Result<String, String> {
    crate::admin::release_connector(info)?;
    let installed = managed_tools::install_for_server(Tool::Cloudflared, directory);
    // Whatever happened to the new version, the library goes back to the internet now. When
    // this fails, the server does it by itself a few minutes later.
    drop(crate::admin::retry_publication(info));
    installed.map(|installed| installed.version)
}

/// The reviewed form over the choice in force, whose authority the form does not ask.
fn settings(draft: &PublicationDraft, current: Option<Settings>) -> Result<Settings, String> {
    let via = match draft.route {
        PublicationRoute::Direct => Via::Direct,
        PublicationRoute::Tunnel => Via::Tunnel,
    };
    let (authority, authority_root) = current
        .filter(|current| current.via == Via::Direct && via == Via::Direct)
        .map_or((None, None), |current| {
            (current.authority, current.authority_root)
        });
    Ok(Settings {
        name: draft.name.clone(),
        port: draft.port.parse().map_err(|_| "publish-port-invalid")?,
        via,
        staff: draft.staff == Some(true),
        authority,
        authority_root,
    })
}

const fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Name => "publish-name-invalid",
        Refusal::Port => "publish-port-invalid",
        Refusal::CatalogName => "publish-catalog-name",
        Refusal::StaffListener | Refusal::Authority => "op-refused",
    }
}

/// The message of a refusal; anything unexpected gets the general one.
pub(super) fn refusal(error: &str) -> &'static str {
    [
        "publish-name-invalid",
        "publish-port-invalid",
        "publish-catalog-name",
        "publish-not-retried",
        "publish-code-invalid",
        "publish-program-failed",
    ]
    .into_iter()
    .find(|known| *known == error)
    .unwrap_or("op-refused")
}

pub(super) const fn accepted(operation: &Operation) -> Option<&'static str> {
    match operation {
        Operation::Publication(PublicationAction::Publish(_)) => Some("publish-requested"),
        Operation::Publication(PublicationAction::Stop) => Some("publish-stopped"),
        Operation::Publication(PublicationAction::Retry) => Some("publish-retried"),
        Operation::Publication(PublicationAction::UpdateConnector) => {
            Some("publish-program-updated")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str) -> PublicationDraft {
        PublicationDraft {
            route: PublicationRoute::Direct,
            code: elzevir_panel::TunnelCode::default(),
            other_port: "7480".to_owned(),
            name: name.to_owned(),
            port: "7443".to_owned(),
            staff: Some(false),
        }
    }

    #[test]
    fn the_form_keeps_the_authority_chosen_on_the_command_line() {
        let current = Settings {
            name: "old.example.org".to_owned(),
            port: 443,
            via: Via::Direct,
            staff: true,
            authority: Some("https://acme.example.org/directory".to_owned()),
            authority_root: None,
        };
        let changed = settings(&draft("new.example.org"), Some(current.clone())).unwrap();
        assert_eq!(changed.authority, current.authority);
        assert_eq!((changed.port, changed.staff), (7443, false));
        let tunnel = PublicationDraft {
            route: PublicationRoute::Tunnel,
            ..draft("new.example.org")
        };
        let tunnel = settings(&tunnel, Some(current.clone())).unwrap();
        assert_eq!((tunnel.via, tunnel.authority), (Via::Tunnel, None));
        let shown = present(
            &View {
                settings: Some(changed),
                phase: Phase::Published,
                until: Some(1_800_000_000),
                ..View::default()
            },
            None,
        );
        assert_eq!(shown.address.as_deref(), Some("https://new.example.org"));
        assert_eq!(shown.authority.as_deref(), Some("acme.example.org"));
        assert_eq!(shown.until.as_deref(), Some("2027-01-15T08:00:00Z"));
    }

    #[test]
    fn a_form_without_its_review_never_reaches_the_server() {
        let nowhere = Path::new("/nonexistent");
        assert!(request(nowhere, &PublicationAction::Edit(draft("a.example.org"))).is_err());
        assert!(
            settings(
                &PublicationDraft {
                    port: "x".to_owned(),
                    ..draft("a.example.org")
                },
                None
            )
            .is_err()
        );
    }

    #[test]
    fn the_router_is_mentioned_only_behind_one() {
        for behind in ["192.168.0.10", "10.1.2.3", "172.16.0.9", "100.64.0.1"] {
            assert!(local_network(behind.parse().unwrap()), "{behind}");
        }
        for public in ["203.0.113.7", "100.128.0.1", "127.0.0.1"] {
            assert!(!local_network(public.parse().unwrap()), "{public}");
        }
    }
}
