// SPDX-License-Identifier: GPL-3.0-or-later
//! The same loan is refused for the same reason on the four surfaces that renew: the
//! header's Renewal scope, the patron record, the patron's own account and a self-check
//! terminal (docs/specs/circulation/renewal.md, item 21; W2-17). The loan line tells from
//! when it renews (item 20).

use elzevir_app::circulation_settings::{MoneyLimit, OptionName};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, LoanDesk as _, RenewRequest};
use elzevir_app::patrons::PatronDesk as _;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;

use super::*;

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const PATRON_PASSWORD: &str = "synthetic-reading";

/// How each surface says one reason.
struct Reason {
    /// How the desk's line starts, on the record and in the header's strip.
    desk: &'static str,
    /// What the patron reads on their account.
    account: &'static str,
    /// The terminal's screen message.
    terminal: &'static str,
}

const ON_SITE: Reason = Reason {
    desk: "A loan inside the library is not renewed.",
    account: "A loan inside the library is not renewed.",
    terminal: "onsite_checkout",
};
const TOO_MANY: Reason = Reason {
    desk: "This loan was renewed 1 times; the rule allows 1.",
    account: "This loan has no renewals left.",
    terminal: "Item has reached maximum renewals",
};
const OVERDUE: Reason = Reason {
    desk: "An overdue loan blocks the renewal.",
    account: "Overdue loans block renewals; please return them.",
    terminal: "overdue",
};
const OWING: Reason = Reason {
    desk: "The patron owes",
    account: "You owe more than the limit for renewing; please pay at the library desk.",
    terminal: "too_much_owing",
};
const ON_HOLD: Reason = Reason {
    desk: "Someone is waiting for this item; it cannot be renewed.",
    account: "Someone else is waiting for this item, so it cannot be renewed.",
    terminal: "Item unavailable due to outstanding holds",
};
const TOO_SOON: Reason = Reason {
    desk: "It is too soon to renew this loan",
    account: "It is too soon to renew this loan.",
    terminal: "too_soon",
};

fn store(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn branch(store: &ElzevirStore) -> BranchId {
    store.codes().unwrap().branches.first().unwrap().id
}

fn circulate(store: &ElzevirStore, command: CirculationCommand) {
    submit(store, WriteCommand::Circulation(command));
}

fn lend(store: &ElzevirStore, patron: i64, barcode: &str, on_site: bool, at: &Zoned) {
    circulate(
        store,
        CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(patron),
            barcode: barcode.to_owned(),
            desk: branch(store),
            on_site,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            at: at.clone(),
            automatic_renewal: false,
        }),
    );
}

fn save(store: &ElzevirStore, choice: ChoiceKey, value: ChoiceValue) {
    let row_version = store.circulation_row().unwrap().row_version;
    submit(
        store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version,
            reason: Some("board decision".to_owned()),
        }),
    );
}

/// Four loans, each with its own reason not to renew: `0001` was renewed already, a
/// fictional patron waits for `0002`, `0003` is used on site, and it is too soon for
/// `0004`. The patron has a password, and the account `cir` works at a terminal.
fn four_reasons(data: &Path) -> i64 {
    let patron = library(data);
    several_loans(data, patron);
    std::fs::write(
        data.join("elzevir.toml"),
        "[sip2]\nlisten = \"127.0.0.1:0\"\n\n[[sip2.terminals]]\nlogin = \"cir\"\n\
         unit = \"Central\"\nterminator = \"cr\"\n",
    )
    .unwrap();
    set_rules(
        data,
        &[
            ("renewalsallowed", Some("1")),
            ("renewalperiod", Some("7")),
            ("reservesallowed", Some("5")),
            ("holds_per_record", Some("1")),
            ("fine", Some("3.00")),
            ("chargeperiod", Some("1")),
        ],
    );
    let library = store(data);
    // Long enough ago for a reading not to repeat the renewal (barcode-scan.md, item 30).
    let at = Zoned::now()
        .checked_sub(jiff::SignedDuration::from_mins(10))
        .unwrap();
    let desk = branch(&library);
    let mut other = library.patron(PatronId(patron)).unwrap().unwrap().fields;
    "W0002".clone_into(&mut other.cardnumber);
    "Espera".clone_into(&mut other.surname);
    let WriteOutput::Patrons(PatronOutput::Added(other)) = submit(
        &library,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(other))),
    ) else {
        panic!("no second patron");
    };
    submit(
        &library,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: PatronId(patron),
            password_hash: Some(hash_password(PATRON_PASSWORD).unwrap()),
        }),
    );
    for (barcode, on_site) in [
        ("0001", false),
        ("0002", false),
        ("0003", true),
        ("0004", false),
    ] {
        lend(&library, patron, barcode, on_site, &at);
    }
    circulate(
        &library,
        CirculationCommand::Renew(RenewRequest {
            barcode: "0001".to_owned(),
            override_limit: false,
            exception: None,
            desk: Some(desk),
            at: at.clone(),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        }),
    );
    circulate(
        &library,
        CirculationCommand::PlaceHold(HoldRequest {
            patron: other,
            barcode: "0002".to_owned(),
            level: HoldLevel::Item,
            pickup: desk,
            at,
            send: None,
            by_patron: false,
            from: None,
            until: None,
            note: None,
            exception: None,
        }),
    );
    library.shutdown().unwrap();
    set_rules(data, &[("norenewalbefore", Some("3"))]);
    patron
}

/// The desk account's session in the header, the patron's account and the terminal.
struct Surfaces {
    address: SocketAddr,
    terminal: SocketAddr,
    patron: i64,
    staff: String,
    token: String,
    account: String,
    account_token: String,
}

impl Surfaces {
    fn open(data: &Path, address: SocketAddr, patron: i64) -> Self {
        let staff = sign_in(address, "cir");
        let bar = request(address, "GET", "/equipe/barra?escopo=", &staff, "");
        let token = value_after(&bar, "name=\"csrf\" value=\"").to_owned();
        let form = request(address, "GET", "/conta/entrar", "", "");
        let signed = request(
            address,
            "POST",
            "/conta/entrar",
            &format!(
                "Cookie: {}\r\n{FORM}",
                session_cookie(&form, "elzevir_patron_csrf")
            ),
            &format!(
                "csrf={}&card=W0001&password={PATRON_PASSWORD}",
                value_after(&form, "name=\"csrf\" value=\"")
            ),
        );
        assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
        let account = format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_patron"));
        let page = request(address, "GET", "/conta", &account, "");
        let printed = std::fs::read_to_string(data.join("output.log")).unwrap();
        Self {
            address,
            terminal: printed
                .lines()
                .find_map(|line| line.strip_prefix("SIP2 on "))
                .unwrap()
                .parse()
                .unwrap(),
            patron,
            staff,
            token,
            account_token: value_after(&page, "name=\"csrf\" value=\"").to_owned(),
            account,
        }
    }

    /// The header's strip for one reading in the Renewal scope.
    fn bar(&self, barcode: &str) -> String {
        request(
            self.address,
            "POST",
            "/equipe/busca",
            &format!("{}HX-Request: true\r\n{FORM}", self.staff),
            &format!("csrf={}&escopo=renovacao&q={barcode}", self.token),
        )
    }

    /// The patron's account after its renewal button.
    fn own_account(&self, barcode: &str) -> String {
        let sent = request(
            self.address,
            "POST",
            "/conta/renovar",
            &format!("{}{FORM}", self.account),
            &format!("csrf={}&barcode={barcode}", self.account_token),
        );
        let to = sent
            .lines()
            .find_map(|line| line.strip_prefix("location: "))
            .unwrap()
            .split('#')
            .next()
            .unwrap();
        request(self.address, "GET", to, &self.account, "")
    }

    /// The terminal's answers to message `29` and then to `65`, which asks for all loans.
    fn terminal(&self, barcode: &str) -> String {
        let mut stream =
            TcpStream::connect_timeout(&self.terminal, Duration::from_secs(5)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            stream,
            "9300CNcir|COsynthetic-password|\r29NN20261126    143005                  \
             AOCentral|AAW0001|AB{barcode}|\r6520261126    143005AOCentral|AAW0001|\r"
        )
        .unwrap();
        let mut answered = Vec::new();
        let mut buffer = [0_u8; 512];
        while answered.split(|byte| *byte == b'\r').count() < 4 {
            let read = stream.read(&mut buffer).unwrap();
            assert!(read > 0, "closed: {answered:?}");
            answered.extend(buffer.iter().take(read));
        }
        String::from_utf8(answered).unwrap()
    }

    /// Asks the four surfaces to renew `barcode`; each refuses it for `reason`.
    fn refuse(&self, barcode: &str, reason: &Reason) {
        let record = desk(self.address, self.patron, "cir")(&format!("renew%3A{barcode}"), "");
        let on_record = lines(&record);
        let line = *on_record.first().unwrap();
        assert!(line.starts_with(reason.desk), "{barcode}: {line}");
        // The strip says the record's line, word for word.
        let bar = self.bar(barcode);
        assert!(
            bar.contains(&format!("Not renewed: {barcode}.")) && bar.contains(line),
            "{barcode}: {bar}"
        );
        let account = self.own_account(barcode);
        assert!(account.contains(reason.account), "{barcode}: {account}");
        let terminal = self.terminal(barcode);
        assert!(
            terminal.contains("\r300NUN") && terminal.contains(&format!("|AF{}|", reason.terminal)),
            "{barcode}: {terminal}"
        );
        // "Renew all" renews none of these loans, for the same reasons (sip2.md, item 28a).
        assert!(
            terminal.contains("\r6610000") && terminal.contains(&format!("|BN{barcode}|")),
            "{barcode}: {terminal}"
        );
    }
}

/// The renewals of each loan, by barcode.
fn renewals(data: &Path, patron: i64) -> Vec<(String, u32)> {
    let store = store(data);
    let mut loans: Vec<(String, u32)> = store
        .loans(PatronId(patron), None, date(2026, 11, 20))
        .unwrap()
        .into_iter()
        .map(|loan| (loan.barcode, loan.renewals))
        .collect();
    loans.sort();
    store.shutdown().unwrap();
    loans
}

#[test]
fn the_four_surfaces_refuse_a_loan_for_the_same_reason() {
    let data = tempfile::tempdir().unwrap();
    let patron = four_reasons(data.path());

    // The reasons of the loan itself.
    let (server, address) = start(data.path());
    let surfaces = Surfaces::open(data.path(), address, patron);
    for (barcode, reason) in [
        ("0001", &TOO_MANY),
        ("0002", &ON_HOLD),
        ("0003", &ON_SITE),
        ("0004", &TOO_SOON),
    ] {
        surfaces.refuse(barcode, reason);
    }
    // The line of the loan that is only too soon says from when, the same on the record
    // and on the patron's account; the others say nothing of it.
    let record = request(
        address,
        "GET",
        &format!("/equipe/leitores/{patron}"),
        &surfaces.staff,
        "",
    );
    let account = request(address, "GET", "/conta", &surfaces.account, "");
    let told = |page: &str| {
        let (_, after) = page.split_once("One renewal left, renews from ").unwrap();
        after.split(['<', '\n']).next().unwrap().to_owned()
    };
    assert_eq!(told(&record), told(&account));
    // It is the moment the refusal gives.
    let refused = desk(address, patron, "cir")("renew%3A0004", "");
    assert!(
        refused.contains(&format!("renewals open on {}.", told(&record))),
        "{refused}"
    );
    drop(server);

    // The reasons of the patron: a debt over the renewal limit, which comes before the
    // hold and the earliest date. The checkout limit is raised, so that the terminal does
    // not stop the patron before the rules are read (sip2.md, item 28).
    let library = store(data.path());
    let at = |day: &str| -> Zoned {
        format!("{day}T10:00:00-03:00[America/Sao_Paulo]")
            .parse()
            .unwrap()
    };
    lend(&library, patron, "0005", false, &at("2026-11-01"));
    circulate(
        &library,
        CirculationCommand::Checkin(CheckinRequest {
            barcode: "0005".to_owned(),
            desk: branch(&library),
            at: at("2026-11-10"),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        }),
    );
    for (choice, cents) in [
        (ChoiceKey::CheckoutDebtLimit, 100_000),
        (ChoiceKey::RenewalDebtLimit, 100),
    ] {
        save(
            &library,
            choice,
            ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(cents))),
        );
    }
    library.shutdown().unwrap();
    let (server, address) = start(data.path());
    let surfaces = Surfaces::open(data.path(), address, patron);
    surfaces.refuse("0002", &OWING);
    surfaces.refuse("0004", &OWING);
    drop(server);

    // An overdue loan, which comes before the debt.
    let library = store(data.path());
    lend(&library, patron, "0005", false, &at("2026-11-12"));
    save(
        &library,
        ChoiceKey::OverduesBlockRenewing,
        ChoiceValue::Option(OptionName("block")),
    );
    library.shutdown().unwrap();
    let (server, address) = start(data.path());
    let surfaces = Surfaces::open(data.path(), address, patron);
    surfaces.refuse("0004", &OVERDUE);
    surfaces.refuse("0005", &OVERDUE);
    drop(server);

    // Nothing was renewed by any of the refusals.
    let kept: Vec<(String, u32)> = ["0001", "0002", "0003", "0004", "0005"]
        .into_iter()
        .map(|barcode| (barcode.to_owned(), u32::from(barcode == "0001")))
        .collect();
    assert_eq!(renewals(data.path(), patron), kept);
}
