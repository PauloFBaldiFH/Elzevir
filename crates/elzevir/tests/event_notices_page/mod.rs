// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices of a renewal and of a hold placed on the staff screens and on the patron's
//! account, through the running server
//! (docs/specs/circulation/renewal-and-hold-placed-notices.md).

use elzevir_app::circulation_rules::RuleChange;
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckoutRequest, RenewRequest};
use elzevir_app::notices::NoticeQueue;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_web_templates::I18n;
use jiff::Zoned;
use jiff::tz::TimeZone;

use super::*;

/// Saves the yes-or-no choice `key` at yes, from the version the page shows.
fn turn_on(address: SocketAddr, (session, csrf): (&str, &str), key: &str) {
    let page = request(address, "GET", CHOICES, session, "");
    let version = between(&page, "name=\"row_version\" value=\"", '"');
    let saved = request(
        address,
        "POST",
        CHOICES,
        &format!("{session}{FORM}"),
        &format!(
            "csrf={csrf}&row_version={version}&action=save&value=yes&choice=circulation.{key}"
        ),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
}

/// Items 1, 3 and 5: the choices name the preference of Koha, the one about the library says
/// how many branches would receive nothing, and the checkout message names the renewals only
/// while the library tells of them.
#[test]
fn the_library_turns_the_notices_on_and_the_checkout_message_says_so() {
    let data = tempfile::tempdir().unwrap();
    let Library { patron } = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let reader = patron_session(address);
    let edit = format!("/equipe/leitores/{}/editar", patron.0);
    let get = |path: &str, session: &str| {
        let page = request(address, "GET", path, session, "");
        assert!(page.starts_with("HTTP/1.0 200 "), "{path}: {page}");
        page
    };
    let page = get(CHOICES, &staff);
    for said in [
        "RenewalSendNotice",
        "EmailPatronWhenHoldIsPlaced",
        "emailLibrarianWhenHoldIsPlaced",
        "branches have no e-mail address, so they would receive nothing.",
    ] {
        assert!(page.contains(said), "{said}: {page}");
    }
    let named = || {
        [(edit.as_str(), &staff), ("/conta", &reader)].map(|(path, session)| {
            let page = get(path, session);
            assert!(page.contains("E-mail at each checkout"), "{path}");
            page.contains("E-mail at each checkout and renewal")
        })
    };
    assert_eq!(named(), [false, false]);
    turn_on(address, (&staff, &csrf), "renewal_notices.renewal_notice");
    assert_eq!(named(), [true, true]);
    for key in ["hold_placed_patron_email", "hold_placed_library_email"] {
        turn_on(address, (&staff, &csrf), &format!("hold_notices.{key}"));
    }
    drop(server);
}

/// What the desk does here, each through the same command the screens send: a loan renewed
/// and a hold placed on the record.
fn renewal_and_hold(data: &Path, patron: PatronId) {
    let sql = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    sql.execute_batch(
        "DELETE FROM holds;
         UPDATE patrons SET email = 'bia@example.org', expires = '2099-01-20';
         UPDATE branches SET email = 'balcao@example.org';
         UPDATE circulation_settings
            SET renewal_notice = 1, hold_placed_patron_email = 1, hold_placed_library_email = 1;",
    )
    .unwrap();
    let store = open(data);
    let at: Zoned = "2026-12-02T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    let rules = [
        ("maxissueqty", "5"),
        ("issuelength", "14"),
        ("renewalsallowed", "2"),
        ("renewalperiod", "14"),
        ("reservesallowed", "5"),
        ("holds_per_record", "5"),
        ("onshelfholds", "1"),
    ];
    let notices = DueNotices {
        checkout: Some(DueNotice::email(false)),
        ..DueNotices::default()
    };
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetDueNotices { patron, notices }),
    );
    let desk = BranchId(1);
    for command in [
        CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: rules
                .map(|(kind, value)| (kind.to_owned(), Some(value.to_owned())))
                .into(),
        }),
        CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: "90001".to_owned(),
            desk,
            on_site: false,
            confirmed: false,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            at: at.clone(),
            automatic_renewal: false,
        }),
        CirculationCommand::Renew(RenewRequest {
            barcode: "90001".to_owned(),
            override_limit: false,
            exception: None,
            desk: Some(desk),
            at: at.clone(),
            by_patron: None,
        }),
        CirculationCommand::PlaceHold(HoldRequest {
            patron,
            barcode: "90001".to_owned(),
            level: HoldLevel::Record,
            pickup: desk,
            at,
            by_patron: false,
            from: None,
            until: None,
            from: None,
            until: None,
            note: None,
            from: None,
            until: None,
            note: None,
            from: None,
            until: None,
            note: None,
            exception: None,
            from: None,
            until: None,
            note: None,
            exception: None,
            from: None,
            until: None,
            note: None,
            exception: None,
        }),
    ] {
        submit(&store, WriteCommand::Circulation(command));
    }
    store.shutdown().unwrap();
}

/// Items 2, 4, 5 and 8: the notice center names each message, and what each says when it
/// goes out.
#[test]
fn the_center_lists_the_notices_and_each_says_what_happened() {
    let data = tempfile::tempdir().unwrap();
    let Library { patron } = library(data.path());
    renewal_and_hold(data.path(), patron);
    let t = I18n::english().unwrap();
    let store = open(data.path());
    let mails: Vec<(String, String, String)> = store
        .pending_emails(10)
        .unwrap()
        .iter()
        .map(|notice| {
            let (subject, body) = elzevir_web::notice_text(&t, notice, &TimeZone::UTC);
            (notice.to.clone().unwrap(), subject, body)
        })
        .collect();
    store.shutdown().unwrap();
    assert_eq!(mails.len(), 4, "{mails:?}");
    let said = [
        (
            "bia@example.org",
            "Items renewed at Biblioteca Central",
            "Dom Casmurro",
        ),
        (
            "balcao@example.org",
            "New hold: Dom Casmurro",
            "Patron: Bia Souza, card 00012345\nPickup at: Biblioteca Central",
        ),
        (
            "bia@example.org",
            "Your hold at Biblioteca Central is confirmed",
            "We will tell you when it is ready for pickup at Biblioteca Central.",
        ),
    ];
    for ((to, subject, body), (address, title, text)) in mails[1..].iter().zip(said) {
        assert_eq!((to.as_str(), subject.as_str()), (address, title));
        assert!(body.contains(text) && !body.contains('{'), "{body}");
    }
    let (server, address) = start(data.path());
    let (staff, _) = sign_in(address, "ana", PASSWORD);
    let center = request(address, "GET", CENTER, &staff, "");
    for name in [
        "Renewal notice",
        "Confirmation of a new hold",
        "New hold, to the library",
    ] {
        assert!(center.contains(name), "{name}: {center}");
    }
    drop(server);
}
