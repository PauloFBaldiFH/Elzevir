// SPDX-License-Identifier: GPL-3.0-or-later
//! Questions about a patron (docs/specs/interface/assistant.md, items 2.12 and 5.6), with a
//! fictional patron and a simulated provider that keeps all it is sent: what leaves the
//! library, who may ask, and where the consultation shows.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod assistant_renewals;
mod assistant_site;
mod fictional_catalog;
mod simulated_provider;

use std::collections::BTreeSet;
use std::sync::Arc;

use assistant_site::{Answer, NOWHERE, PANEL, Person, open};
use axum::http::StatusCode;
use elzevir_app::ai_center::AiChange;
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::Permission;
use elzevir_data::personal_data::PERSONAL_TABLES;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Cpf, Enrolment, PatronId};
use elzevir_web_templates::I18n;
use fictional_catalog::BOOKS;
use jiff::civil::date;
use jiff::{ToSpan as _, Zoned};
use serde_json::{Value, json};
use simulated_provider::{Reply, Simulated};
use tokio::sync::Notify;

const DESK: &str = "fictional-desk";

struct Site {
    site: assistant_site::Site<Simulated>,
    patron: PatronId,
}

fn sent(site: &assistant_site::Site<Simulated>, command: WriteCommand) -> WriteOutput {
    site.store.submit(command).unwrap().wait().unwrap()
}

fn checkout(patron: PatronId, desk: BranchId, barcode: &str, at: Zoned) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
        patron,
        barcode: barcode.to_owned(),
        desk,
        on_site: false,
        confirmed: true,
        exception: None,
        keep_loan_period: false,
        chosen_due: None,
        at,
        automatic_renewal: false,
        later_in_list: false,
    }))
}

fn hold(patron: PatronId, pickup: BranchId, at: Zoned) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
        patron,
        barcode: "FIC10".to_owned(),
        level: HoldLevel::Record,
        pickup,
        at,
        send: None,
        by_patron: false,
        from: None,
        until: None,
        note: None,
        exception: None,
    }))
}

/// A patron with something in every kind of personal field, one overdue loan, one that is
/// not, a hold and a debt.
fn enrol(site: &assistant_site::Site<Simulated>) -> PatronId {
    let db = site.database();
    let branch = "SELECT id FROM branches WHERE name = 'Biblioteca Fictícia'";
    let branch = BranchId(db.query_row(branch, [], |row| row.get(0)).unwrap());
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = sent(
        site,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Categoria Quimera".to_owned(),
            enrolment: Enrolment::Until(date(2099, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let fields = PatronFields {
        cardnumber: "CARTEIRA-77341".to_owned(),
        surname: "Quintanilha Fictícia".to_owned(),
        first_name: Some("Zuleica".to_owned()),
        preferred_name: None,
        external_id: None,
        cpf: Cpf::parse("529.982.247-25").ok(),
        date_of_birth: Some(date(1951, 4, 23)),
        email: Some("zuleica@example.org".to_owned()),
        second_email: None,
        phone: Some("+55 71 3333-0142".to_owned()),
        mobile_number: None,
        address: Some("Travessa Inventada, 9".to_owned()),
        branch,
        category,
        enrolled: date(2020, 1, 31),
        expires: None,
        staff_note: Some("Prefere letra grande".to_owned()),
        reading_history: ReadingHistory::Kept,
        extra: Vec::new(),
    };
    let add = WriteCommand::Patrons(PatronCommand::Add(Box::new(fields)));
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = sent(site, add) else {
        panic!("no patron");
    };
    let rules = [
        ("maxissueqty", "9"),
        ("issuelength", "14"),
        ("renewalsallowed", "2"),
        ("renewalperiod", "7"),
        ("reservesallowed", "9"),
        ("holds_per_record", "9"),
        ("onshelfholds", "1"),
    ];
    let values = rules
        .iter()
        .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
        .collect();
    let rules = RuleChange {
        scope: RuleScopeKey::default(),
        values,
    };
    sent(
        site,
        WriteCommand::Circulation(CirculationCommand::SetRules(rules)),
    );
    let now = Zoned::now();
    let long_ago = now.checked_sub(60.days()).unwrap();
    sent(site, checkout(patron, branch, "FIC00", long_ago));
    sent(site, checkout(patron, branch, "FIC01", now.clone()));
    sent(site, hold(patron, branch, now));
    db.execute(
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, branch_id,
                                    created_at, updated_at)
         VALUES (?1, 'MANUAL', 1847, 1847, ?2, '2026-12-01T10:00:00-03:00[America/Bahia]',
                 '2026-12-01T10:00:00-03:00[America/Bahia]')",
        [patron.0, branch.0],
    )
    .unwrap();
    db.execute(
        "INSERT INTO patron_messages (patron_id, audience, text, written_at)
         VALUES (?1, 'desk', 'Pediu para ligar para a vizinha', 0)",
        [patron.0],
    )
    .unwrap();
    db.execute(
        "INSERT INTO patron_restrictions (patron_id, kind, created_at, type_name, reason, patron_text)
         VALUES (?1, 'MANUAL', '2026-12-01T10:00:00-03:00[America/Bahia]', 'Tipo Quimera',
                 'Discutiu no balcão', 'Procure a coordenação')",
        [patron.0],
    )
    .unwrap();
    db.execute(
        "INSERT INTO patron_former_cards (patron_id, cardnumber, replaced_on)
         VALUES (?1, 'ANTIGA-20518', '2021-05-04')",
        [patron.0],
    )
    .unwrap();
    patron
}

impl Site {
    /// A library that accepts questions about patrons when `accepts`.
    fn new(accepts: bool) -> Self {
        let t = I18n::english().unwrap();
        let site = tokio::task::block_in_place(|| open(Simulated::default(), NOWHERE, t, &BOOKS));
        if accepts {
            site.change(AiChange::Patrons(true));
        }
        let patron = tokio::task::block_in_place(|| enrol(&site));
        site.grant(DESK, Permission::OperateDesk);
        Self { site, patron }
    }

    async fn ask(&self, who: &Person, question: &str) -> Answer {
        let to = self.site.destination(who).await;
        let question = question.replace(' ', "+");
        let form = format!("pergunta={question}&leitor={}&{to}", self.patron.0);
        self.site
            .send(PANEL, &who.cookie, &who.csrf, Some(&form))
            .await
    }

    async fn talk(&self, who: &Person, question: &str) -> String {
        let asked = self.ask(who, question).await;
        assert_eq!(asked.status, StatusCode::ACCEPTED, "{}", asked.body);
        self.site.answer(who).await
    }

    async fn find(&self, who: &Person, text: &str) -> Answer {
        let path = format!("{PANEL}/leitores");
        let form = format!("busca={}", text.replace(' ', "+"));
        self.site
            .send(&path, &who.cookie, &who.csrf, Some(&form))
            .await
    }

    async fn card(&self, who: &Person, number: &str) -> Answer {
        let path = format!("{PANEL}/leitor/{number}");
        self.site.get(who, &path).await
    }

    /// Everything the declared personal columns hold of any patron, as text.
    fn personal(&self) -> BTreeSet<String> {
        let db = self.site.database();
        let mut values = BTreeSet::new();
        for table in PERSONAL_TABLES.iter().filter(|t| !t.links.is_empty()) {
            for column in table.personal {
                // Both names come from the declaration, and none from data.
                let sql = format!("SELECT CAST({column} AS TEXT) FROM {}", table.table);
                let mut rows = db.prepare(&sql).unwrap();
                let rows = rows
                    .query_map([], |row| row.get::<_, Option<String>>(0))
                    .unwrap();
                values.extend(rows.filter_map(Result::unwrap));
            }
        }
        values.retain(|value| !value.is_empty());
        values
    }

    fn consultations(&self) -> Vec<(i64, String)> {
        let db = self.site.database();
        let sql = "SELECT actor, command FROM audit_log WHERE kind = 'patrons.consult'";
        let mut rows = db.prepare(sql).unwrap();
        let rows = rows
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap();
        rows.map(Result::unwrap).collect()
    }
}

fn situation(reference: &str) -> Reply {
    Reply::Calls("patron_situation", json!({ "patron": reference }))
}

#[track_caller]
fn holds(html: &str, parts: &[&str]) {
    for part in parts {
        assert!(html.contains(part), "{part} not in {html}");
    }
}

/// The number of the only card the conversation points to.
fn only_card(page: &str) -> String {
    let mut parts = page.split("data-patron-card=\"").skip(1);
    let card = parts.next().expect("a card");
    assert!(parts.next().is_none(), "one card: {page}");
    card.split_once('"').unwrap().0.to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_numbers_and_dates_of_a_patron_leave_the_library() {
    let library = Site::new(true);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    holds(
        &site.get(&desk, PANEL).await.body,
        &["Choose a patron", "only numbers and dates go"],
    );
    site.provider
        .will([situation("p1"), Reply::Says("One loan is overdue [p1].")]);
    let page = library.talk(&desk, "is anything overdue").await;
    holds(
        &page,
        &["About the patron you chose", "<p>One loan is overdue.</p>"],
    );

    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    let today = Zoned::now().date();
    let counts = [
        ("loans", 2),
        ("overdue", 1),
        ("loans_with_renewals_left", 2),
        ("loans_waited_for", 0),
        ("holds", 1),
        ("holds_ready", 0),
        ("open_charges", 1),
    ];
    for (name, count) in counts {
        assert_eq!(given[name], count, "{name} in {given}");
    }
    assert_eq!(given["patron"], "p1");
    assert!(given["stops_checkout"].as_u64().unwrap() > 0, "{given}");
    assert_eq!(given["enrolment_ends"], "2099-12-31");
    assert!(given["earliest_due"].as_str().unwrap() < given["next_due"].as_str().unwrap());
    // Every other value is a count or a date: the shape has no place for anything else.
    for (name, value) in given.as_object().unwrap() {
        let date = |text: &str| text.parse::<jiff::civil::Date>().is_ok();
        let fits = value.is_u64() || value.is_null() || value.as_str().is_some_and(date);
        assert!(fits || name == "patron", "{name}: {value}");
    }
    assert!(given["today"].as_str().unwrap() <= today.tomorrow().unwrap().to_string().as_str());

    let personal = library.personal();
    for known in [
        "Zuleica",
        "CARTEIRA-77341",
        "ANTIGA-20518",
        "1951-04-23",
        "Discutiu no balcão",
    ] {
        assert!(personal.contains(known), "{known} in {personal:?}");
    }
    let sent = site.provider.requests();
    assert_eq!(sent.len(), 2);
    let others = ["Varanda", "Serra", "18.47", "1847", "Quimera", "FIC0"].map(str::to_owned);
    for value in personal.iter().chain(&others) {
        for request in &sent {
            assert!(
                !request.contains(value.as_str()),
                "{value} left the library"
            );
        }
        // Nor is it in the conversation, which stands beside pages of the catalog.
        assert!(!page.contains(value.as_str()), "{value} in {page}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_card_says_who_and_why_and_the_consultation_is_on_record() {
    let library = Site::new(true);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    site.provider.will([
        situation("p1"),
        situation("p1"),
        Reply::Says("One is overdue."),
    ]);
    let page = library.talk(&desk, "how is this patron").await;
    let number = only_card(&page);
    let card = library.card(&desk, &number).await;
    assert_eq!(card.status, StatusCode::OK, "{}", card.body);
    holds(
        &card.body,
        &[
            "Quintanilha Fictícia, Zuleica",
            "CARTEIRA-77341",
            "Categoria Quimera",
            "2 loans, 1 overdue",
            "1 hold",
            "18.47",
            "Tipo Quimera",
            "Discutiu no balcão",
            &format!("href=\"/equipe/leitores/{}\"", library.patron.0),
        ],
    );
    assert!(!card.body.contains("Varanda"), "no titles: {}", card.body);

    // Two readings, two consultations, and showing the card again is none.
    let actor = "SELECT id FROM staff_accounts WHERE login = 'fictional-desk'";
    let actor: i64 = site
        .database()
        .query_row(actor, [], |row| row.get(0))
        .unwrap();
    let command = json!({ "Patrons": { "Consult": library.patron.0 } }).to_string();
    let expected = vec![(actor, command.clone()), (actor, command)];
    assert_eq!(library.consultations(), expected);
    library.card(&desk, &number).await;
    assert_eq!(library.consultations().len(), 2);
    let history = format!("/equipe/leitores/{}/historico", library.patron.0);
    holds(
        &site.get(&desk, &history).await.body,
        &["Asked about through the AI assistant"],
    );

    // Another person has another conversation, where this card is not.
    site.grant("fictional-system", Permission::Assistant);
    site.grant("fictional-system", Permission::OperateDesk);
    let other = site.sign_in("fictional-system").await;
    let refused = library.card(&other, &number).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND);
    // And it ends with the conversation.
    let path = format!("{PANEL}/nova");
    site.send(&path, &desk.cookie, &desk.csrf, Some("")).await;
    let gone = library.card(&desk, &number).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reference_holds_only_in_its_conversation() {
    let library = Site::new(true);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    site.provider
        .will([situation("p1"), Reply::Says("One is overdue.")]);
    library.talk(&desk, "is anything overdue").await;
    assert_eq!(library.consultations().len(), 1);
    let path = format!("{PANEL}/nova");
    site.send(&path, &desk.cookie, &desk.csrf, Some("")).await;
    for typed in ["p1", "Zuleica", "CARTEIRA-77341"] {
        site.provider
            .will([situation(typed), Reply::Says("Choose the patron first.")]);
        let page = site.talk(&desk, "and now").await;
        assert!(!page.contains("data-patron-card"), "{page}");
        holds(&site.provider.given(), &["Choose a patron"]);
    }
    assert_eq!(library.consultations().len(), 1, "nothing more was read");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_library_chooses_and_the_choice_starts_off() {
    let library = Site::new(false);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    let panel = site.get(&desk, PANEL).await.body;
    assert!(!panel.contains("Choose a patron"), "{panel}");
    for refused in [
        library.ask(&desk, "is anything overdue").await,
        library.find(&desk, "Zuleica").await,
    ] {
        assert_eq!(refused.status, StatusCode::CONFLICT);
        holds(&refused.body, &["does not accept questions about patrons"]);
    }
    site.provider.will([Reply::Says("I cannot answer that.")]);
    site.talk(&desk, "is anything overdue").await;
    let sent = site.provider.requests();
    assert!(!sent.last().unwrap().contains("patron_situation"));

    let system = site.sign_in("fictional-system").await;
    let center = "/equipe/admin/ia";
    let page = site.get(&system, center).await.body;
    holds(&page, &["Accept questions about patrons"]);
    let revision = assistant_site::value(&page, "revision");
    let form = format!("csrf={}&revision={revision}&offered=yes", system.csrf);
    let path = format!("{center}/leitores");
    let saved = site
        .send(&path, &system.cookie, &system.csrf, Some(&form))
        .await;
    assert_eq!(saved.status, StatusCode::SEE_OTHER, "{}", saved.body);
    holds(
        &site.get(&desk, PANEL).await.body,
        &["Choose a patron", "only numbers and dates go"],
    );
    let history = format!("{center}/historico");
    holds(
        &site.get(&system, &history).await.body,
        &["Questions about patrons accepted"],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_panel_finds_a_patron_without_the_model() {
    let library = Site::new(true);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    let by_name = library.find(&desk, "zuleica").await;
    assert_eq!(by_name.status, StatusCode::OK);
    holds(
        &by_name.body,
        &["Quintanilha Fictícia, Zuleica", "CARTEIRA-77341"],
    );
    assert!(!by_name.body.contains("data-only"), "{}", by_name.body);
    // A card or a document read whole chooses at once.
    for number in ["CARTEIRA-77341", "52998224725"] {
        let found = library.find(&desk, number).await.body;
        let chosen = format!("data-patron=\"{}\"", library.patron.0);
        holds(&found, &["data-only", &chosen]);
        assert!(!found.contains("52998224725"), "{found}");
    }
    let none = library.find(&desk, "ninguem").await;
    holds(&none.body, &["No patron found."]);
    assert!(site.provider.requests().is_empty());
    assert!(library.consultations().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_desk_the_refusal_says_what_is_missing() {
    let library = Site::new(true);
    let site = &library.site;
    site.grant("fictional-shelver", Permission::Assistant);
    let shelver = site.sign_in("fictional-shelver").await;
    let panel = site.get(&shelver, PANEL).await.body;
    assert!(!panel.contains("Choose a patron"), "{panel}");
    for refused in [
        library.ask(&shelver, "is anything overdue").await,
        library.find(&shelver, "Zuleica").await,
        library.card(&shelver, "1").await,
    ] {
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        holds(&refused.body, &["may operate the circulation desk"]);
    }

    // Taken while the model thinks: nothing is read and the answer says why.
    let desk = site.sign_in(DESK).await;
    let gate = Arc::new(Notify::new());
    let held = Reply::Waits(Arc::clone(&gate), Box::new(situation("p1")));
    site.provider.will([held]);
    let asked = library.ask(&desk, "is anything overdue").await;
    assert_eq!(asked.status, StatusCode::ACCEPTED, "{}", asked.body);
    let sql = "DELETE FROM staff_permissions WHERE permission = 'operate_desk'";
    assert_eq!(site.database().execute(sql, []).unwrap(), 1);
    gate.notify_one();
    let page = site.answer(&desk).await;
    holds(&page, &["may operate the circulation desk"]);
    assert!(library.consultations().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_item_on_loan_is_told_without_who_has_it() {
    let library = Site::new(false);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    let item = |barcode: &str| Reply::Calls("item_situation", json!({ "barcode": barcode }));
    site.provider
        .will([item("FIC01"), Reply::Says("It is on loan [r1].")]);
    let page = site.talk(&desk, "where is FIC01").await;
    holds(&page, &["<p>It is on loan.</p>"]);
    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    assert_eq!(given["can_be_lent"], false);
    assert_eq!(given["statuses"], json!(["on_loan"]));
    assert!(given["due"].is_string(), "{given}");
    // The queue only to whoever may open it, and only how many.
    assert!(given["holds_in_queue"]["not_shown"].is_string(), "{given}");
    site.grant(DESK, Permission::Holds);
    let desk = site.sign_in(DESK).await;
    site.provider
        .will([item("FIC10"), Reply::Says("One hold waits [r1].")]);
    let held = site.talk(&desk, "is FIC10 waited for").await;
    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    assert_eq!(given["holds_in_queue"], json!({ "of_the_title": 1 }));

    // `FIC` is what the person typed; nothing of the patron is anywhere.
    for value in &library.personal() {
        for sent in site.provider.requests().iter().chain([&page, &held]) {
            assert!(!sent.contains(value.as_str()), "{value} in {sent}");
        }
    }
    assert!(library.consultations().is_empty(), "no patron was read");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_counters_of_the_desk_follow_the_permission_of_each_list() {
    let library = Site::new(false);
    let site = &library.site;
    let count = || Reply::Calls("desk_counts", json!({}));
    let texts = |given: &Value| -> Vec<String> {
        let counters = given["counters"].as_array().unwrap();
        let text = |one: &Value| one["text"].as_str().unwrap().to_owned();
        counters.iter().map(text).collect()
    };
    let desk = site.sign_in(DESK).await;
    site.provider
        .will([count(), Reply::Says("One loan is overdue [s1].")]);
    let page = site.talk(&desk, "what is there to do").await;
    holds(&page, &["href=\"/equipe/circulacao/atrasados"]);
    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    let told = texts(&given);
    assert!(told.contains(&"1 loan overdue".to_owned()), "{given}");
    assert!(!told.iter().any(|text| text.contains("pull")), "{given}");
    assert_eq!(given["incomplete"], false, "{given}");
    assert!(!given.to_string().contains("/equipe"), "{given}");

    site.grant(DESK, Permission::CirculationBackOffice);
    let desk = site.sign_in(DESK).await;
    site.provider.will([count(), Reply::Says("Nothing else.")]);
    site.talk(&desk, "and to pull").await;
    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    assert!(texts(&given).len() > told.len(), "{given}");

    // Without any list of the desk, the answer is which permission opens one.
    site.grant("fictional-shelver", Permission::Assistant);
    let shelver = site.sign_in("fictional-shelver").await;
    site.provider
        .will([count(), Reply::Says("You need a permission.")]);
    site.talk(&shelver, "what is there to do").await;
    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    assert_eq!(given["counters"], json!([]));
    assert!(!given["needs_permission"].as_array().unwrap().is_empty());
}
