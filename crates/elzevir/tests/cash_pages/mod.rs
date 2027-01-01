// SPDX-License-Identifier: GPL-3.0-or-later
//! The cash register on its staff pages and on the patron's record
//! (docs/specs/circulation/cash-register.md, items 31 to 39; evolution roadmap item W7-02).
//! Every patron and every amount is fictional.

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::{Server, assert_status, csrf, library, selected_desk, sign_in, start, value_of};
use crate::store_access::{open, submit};

mod sales;

const DESK: &str = "/equipe/circulacao/caixa";
const KEPT: &str = "/equipe/admin/caixas";
const METHODS: &str = "/equipe/circulacao/formas-de-pagamento";
const MODULES: &str = "/equipe/admin/modulos";
const REPORT: &str = "/equipe/relatorios?relatorio=caixas&de=2020-01-01&ate=2099-12-31";

/// A register of Koha with one cash-up, whose payments did not come.
const KOHA: &str = "\
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('CTR','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adult');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictional','CTR','ADU');
CREATE TABLE `cash_registers` (`id` int, `name` varchar(24), `description` longtext,
  `branch` varchar(10), `branch_default` tinyint(1), `starting_float` decimal(28,6),
  `archived` tinyint(1));
INSERT INTO `cash_registers` VALUES (1,'Desk','','CTR',1,20.000000,0);
CREATE TABLE `cash_register_actions` (`id` int, `code` varchar(24), `register_id` int,
  `manager_id` int, `amount` decimal(28,6), `timestamp` timestamp);
INSERT INTO `cash_register_actions` VALUES (1,'CASHUP',1,1,-12.500000,'2026-10-01 15:00:00');
";

/// Who uses the pages, with the session.
pub(super) struct Person {
    pub(super) address: SocketAddr,
    pub(super) session: String,
}

/// An answer, without the marks around the values in its texts.
pub(super) fn plain(answer: &str) -> String {
    answer.replace(['\u{2068}', '\u{2069}'], "")
}

impl Person {
    pub(super) fn get(&self, path: &str) -> String {
        plain(&super::send(self.address, "GET", path, &self.session, ""))
    }

    /// Sends the form and gives the first answer, before the page it sends the browser to.
    pub(super) fn post(&self, path: &str, body: &str) -> String {
        let form = "Content-Type: application/x-www-form-urlencoded\r\n";
        let headers = format!("{}{form}", self.session);
        plain(&super::send(self.address, "POST", path, &headers, body))
    }

    /// Sends the form, which is done, and gives the page the browser goes to.
    #[track_caller]
    pub(super) fn done(&self, path: &str, body: &str) -> String {
        let answer = self.post(path, body);
        assert_status(&answer, 303);
        self.get(&location(&answer))
    }

    pub(super) fn token(&self) -> String {
        csrf(&self.get(DESK_TOKEN)).to_owned()
    }

    fn switch(&self, on: bool) -> String {
        self.switch_module("cash", on)
    }

    pub(super) fn switch_module(&self, module: &str, on: bool) -> String {
        let page = self.get(&format!("{MODULES}?modulo={module}"));
        let body = format!(
            "csrf={}&modulo={module}&ligar={}&row_version={}",
            csrf(&page),
            if on { "sim" } else { "nao" },
            value_of(&page, "row_version")
        );
        self.post(MODULES, &body)
    }
}

/// Any page with the token of the session that every account of the desk opens.
const DESK_TOKEN: &str = "/equipe/circulacao/devolucao";

pub(super) fn location(answer: &str) -> String {
    let line = |line: &str| line.strip_prefix("location: ").map(str::to_owned);
    answer.lines().find_map(line).unwrap()
}

#[track_caller]
pub(super) fn says(page: &str, texts: &[&str]) {
    for text in texts {
        assert!(page.contains(text), "{text} is not in {page}");
    }
}

#[track_caller]
pub(super) fn never(page: &str, texts: &[&str]) {
    for text in texts {
        assert!(!page.contains(text), "{text} is in {page}");
    }
}

/// `all` may do everything, `desk` receives and counts, and `lends` only lends.
fn served(data: &Path) -> (Server, [Person; 3], i64) {
    let ana = library(data);
    let store = open(data);
    let desk = vec![
        Permission::OperateDesk,
        Permission::ReceivePayments,
        Permission::CashSessions,
    ];
    for (login, permissions) in [
        ("all", Permission::ALL.to_vec()),
        ("desk", desk),
        ("lends", vec![Permission::OperateDesk]),
    ] {
        let mut permissions = permissions;
        permissions.push(Permission::StaffInterface);
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions.into_iter().collect(),
            }),
        );
    }
    store.shutdown().unwrap();
    let (server, address) = start(data);
    let people = ["all", "desk", "lends"].map(|login| Person {
        address,
        session: sign_in(address, login),
    });
    (server, people, ana)
}

/// Switches the module on, with one register, the default of the branch, and cash.
fn with_a_register(all: &Person) {
    assert_status(&all.switch(true), 303);
    let token = all.token();
    let branch = value_of(&all.get(KEPT), "biblioteca");
    let kept = format!("csrf={token}&biblioteca={branch}");
    let page = all.done(
        KEPT,
        &format!("{kept}&acao=incluir&nome=Balc%C3%A3o&troco=20"),
    );
    says(
        &page,
        &[
            "Cash registers saved.",
            "value=\"Balcão\"",
            "value=\"20.00\"",
        ],
    );
    let page = all.post(METHODS, &format!("csrf={token}&name=Dinheiro"));
    assert_status(&page, 200);
    says(&page, &["Does not go into the drawer", "Mark as cash"]);
    let page = all.post(METHODS, &format!("csrf={token}&id=1&cash=yes"));
    says(&page, &["Cash, goes into the drawer", "Not cash"]);
    assert_status(
        &all.post(METHODS, &format!("csrf={token}&id=1&cash=maybe")),
        400,
    );
}

/// Charges Ana `amount`, by hand.
fn charge(all: &Person, ana: i64, amount: &str) {
    let path = format!("/equipe/leitores/{ana}/conta/debito");
    let page = all.get(&path);
    let body = format!(
        "csrf={}&desk={}&send={}&amount={amount}&reason=Capa",
        csrf(&page),
        selected_desk(&page),
        value_of(&page, "send")
    );
    assert_status(&all.post(&path, &body), 200);
}

/// Pays `amount` of what Ana owes, with the fields `more`.
fn pay(person: &Person, ana: i64, (amount, more): (&str, &str)) -> String {
    let page = person.get(&format!("/equipe/leitores/{ana}?secao=conta"));
    let body = format!(
        "csrf={}&desk={}&send={}&op=pay&amount={amount}{more}",
        csrf(&page),
        selected_desk(&page),
        value_of(&page, "send")
    );
    let path = format!("/equipe/leitores/{ana}/conta");
    let answer = person.post(&path, &body);
    if answer.starts_with("HTTP/1.0 303") {
        person.get(&location(&answer))
    } else {
        answer
    }
}

#[test]
fn the_registers_are_kept_by_who_may_and_only_while_the_module_is_on() {
    let data = tempfile::tempdir().unwrap();
    let (_server, [all, desk, lends], ana) = served(data.path());
    let record = format!("/equipe/leitores/{ana}?secao=conta");
    // Off, as every library starts: nothing is there, and nothing speaks of it.
    for path in [DESK, KEPT, "/equipe/circulacao/caixa/1"] {
        assert_status(&all.get(path), 404);
    }
    charge(&all, ana, "5");
    never(&all.get(&record), &["name=\"register\""]);
    never(&all.get("/equipe/modulo/circulacao"), &[DESK]);
    never(&all.get("/equipe/admin/perfis"), &["cash_sessions"]);
    never(&all.get(METHODS), &["Cash register"]);

    with_a_register(&all);
    says(&all.get("/equipe/modulo/circulacao"), &[DESK]);
    says(&all.get("/equipe/admin"), &[KEPT]);
    says(&all.get("/equipe/admin/perfis"), &["cash_sessions"]);
    for (person, desk_page, kept_page) in [(&all, 200, 200), (&desk, 200, 403), (&lends, 403, 403)]
    {
        assert_status(&person.get(DESK), desk_page);
        for path in ["", "/usos", "/historico"] {
            assert_status(&person.get(&format!("{DESK}/1{path}")), desk_page);
        }
        assert_status(&person.get(KEPT), kept_page);
    }
    for nobody in ["9", "sessoes/9"] {
        for path in ["", "/historico"] {
            assert_status(&all.get(&format!("{DESK}/{nobody}{path}")), 404);
        }
    }
    assert_status(&all.get(&format!("{DESK}/9/usos")), 404);
    assert_status(&all.get(&format!("{DESK}/sessoes/9/resumo")), 404);
    says(&all.get(KEPT), &["/equipe/circulacao/caixa/1/usos"]);

    // A refusal keeps what was typed; each change says what it did.
    let page = all.get(KEPT);
    let kept = format!(
        "csrf={}&biblioteca={}",
        csrf(&page),
        value_of(&page, "biblioteca")
    );
    let add = |more: &str| all.post(KEPT, &format!("{kept}&acao=incluir&{more}"));
    let refused = add("nome=Balc%C3%A3o&descricao=Segunda&troco=5");
    assert_status(&refused, 422);
    says(
        &refused,
        &[
            "has this name",
            "value=\"Segunda\"",
            "data-warn-unsaved=\"typed\"",
        ],
    );
    let refused = add("nome=Outra&troco=cinco");
    assert_status(&refused, 422);
    says(&refused, &["Write an amount", "value=\"cinco\""]);
    assert_status(&add("nome=Infantil"), 303);
    let change = |id: i64, version: i64, what: &str| {
        all.post(
            KEPT,
            &format!("{kept}&caixa={id}&versao={version}&acao={what}"),
        )
    };
    assert_status(&change(1, 1, "padrao"), 303);
    says(
        &all.get(KEPT),
        &["default of the branch", "Not the default"],
    );
    let stale = change(1, 1, "arquivar");
    assert_status(&stale, 422);
    says(&stale, &["changed this cash register meanwhile"]);
    never(&stale, &["Saved now:"]);
    // Two people changed the same register: the second keeps what they typed, beside what is saved.
    let stale = change(1, 1, "salvar&nome=Entrada&descricao=Porta&troco=7");
    assert_status(&stale, 422);
    says(
        &stale,
        &[
            "changed this cash register meanwhile",
            "value=\"Entrada\"",
            "value=\"Porta\"",
            "Saved now:",
            "data-warn-unsaved=\"typed\"",
        ],
    );
    assert_status(&change(2, 1, "arquivar"), 303);
    says(
        &all.get(KEPT),
        &["archived", "Bring back", "2 cash registers"],
    );
    never(&all.get(DESK), &["Infantil"]);
    assert_status(&change(2, 2, "restaurar"), 303);
    says(&all.get(DESK), &["Infantil", "Shut"]);
    assert_status(&change(1, 2, "outra"), 400);
    let forged = "csrf=x&biblioteca=1&acao=incluir&nome=Outra";
    assert_status(&all.post(KEPT, forged), 403);
    // The record offers both, starting with the default.
    says(
        &all.get(&record),
        &[
            "value=\"1\" selected>Balcão (shut)",
            "value=\"2\">Infantil (shut)",
        ],
    );
}

/// While the use takes money, nothing says what the count should find.
#[track_caller]
fn no_summary_yet(desk: &Person, (open, session): (&str, &str)) {
    never(open, &["Summary to print", "What the money was for"]);
    let early = desk.get(&format!("{session}/resumo"));
    assert_status(&early, 303);
    says(
        &desk.get(&location(&early)),
        &["exists only after the count"],
    );
}

/// The count that does not agree is on the list of the desk and in the hub.
#[track_caller]
fn waits_for_a_reason(desk: &Person, session: &str) {
    says(&desk.get(DESK), &["Shut", session]);
    says(
        &desk.get("/equipe/modulo/circulacao"),
        &["1 count of a cash register"],
    );
}

/// What stays of the closed use: the summary, the list, and both Histories.
#[track_caller]
fn told_afterwards(desk: &Person, (register, session): (&str, &str)) {
    // The summary to print: every figure of the page, and no patron.
    let summary = desk.get(&format!("{session}/resumo"));
    says(
        &summary,
        &[
            "This is not a fiscal document",
            "Expected in the drawer",
            "1.00 missing",
            "Troco errado",
            "Banco",
            "Dinheiro",
            "What the money was for",
            "Use 1 of Balcão",
        ],
    );
    never(
        &summary,
        &["Fict", "<form method=\"post\" action=\"/equipe/circ"],
    );
    // The uses, and what was done at each one and at the register.
    let uses = desk.get(&format!("{register}/usos"));
    says(
        &uses,
        &["Uses of Balcão", "1 use,", session, "24.00", "1.00 missing"],
    );
    let history = desk.get(&format!("{session}/historico"));
    says(
        &history,
        &[
            "Use 1 of Balcão",
            "Opened with 20.00",
            "5.00 taken out: Banco",
            "Counted 24.00",
            "Closed with the difference: Troco errado",
            "history-desk",
            session,
        ],
    );
    never(&history, &["Other change"]);
    let history = desk.get(&format!("{register}/historico"));
    says(
        &history,
        &[
            "Cash register Balcão",
            "Added as Balcão, with 20.00",
            "Opened with 20.00",
        ],
    );
    never(&history, &["Other change"]);
}

#[test]
fn a_day_at_the_register_is_opened_paid_into_counted_and_closed() {
    let data = tempfile::tempdir().unwrap();
    let (_server, [all, desk, lends], ana) = served(data.path());
    with_a_register(&all);
    charge(&all, ana, "30");
    let register = "/equipe/circulacao/caixa/1";
    let cash = "&method=1&register=1";

    let shut = pay(&desk, ana, ("10", cash));
    assert_status(&shut, 422);
    says(
        &shut,
        &["The cash register is not open", "Open the register"],
    );
    let none = pay(&desk, ana, ("10", "&method=1&register="));
    says(&none, &["none was chosen"]);
    assert_status(&pay(&desk, ana, ("10", "&method=1&register=x")), 400);

    let page = desk.get(register);
    says(&page, &["Open the register", "value=\"20.00\""]);
    let token = csrf(&page).to_owned();
    let act = |person: &Person, path: &str, what: &str| {
        let token = person.token();
        person.post(path, &format!("csrf={token}&{what}"))
    };
    let wrong = act(&desk, register, "acao=abrir&troco=vinte");
    assert_status(&wrong, 422);
    says(&wrong, &["Write an amount", "value=\"vinte\""]);
    let page = desk.done(register, &format!("csrf={token}&acao=abrir&troco=20"));
    says(&page, &["The register is open with 20.00.", "by desk"]);
    let again = act(&all, register, "acao=abrir&troco=20");
    says(&again, &["already open", "by desk"]);
    says(&desk.get(DESK), &["Open since", "by desk"]);

    says(
        &pay(&desk, ana, ("10", cash)),
        &["Paid 10.00", "Balcão (open)"],
    );
    let page = desk.get(register);
    says(&page, &["shown only after the count", "Count and close"]);
    never(&page, &["Expected in the drawer", "10.00", "30.00"]);
    let moved = |reason: &str| {
        format!(
            "csrf={token}&acao=mover&sessao=1&sentido=retirada&valor=5&motivo={reason}&send={}",
            value_of(&page, "send")
        )
    };
    let refused = desk.post(register, &moved(""));
    assert_status(&refused, 422);
    says(
        &refused,
        &[
            "Write a reason",
            "value=\"retirada\" checked",
            "value=\"5\"",
        ],
    );
    let page = desk.done(register, &moved("Banco"));
    says(
        &page,
        &["5.00 taken out of the drawer.", "Banco", "Taken out"],
    );

    // The module stays while money is being taken.
    let refused = all.switch(false);
    assert_status(&refused, 409);
    says(&refused, &["Registers open: 1.", "See the cash registers"]);

    let session = "/equipe/circulacao/caixa/sessoes/1";
    let open = desk.get(session);
    says(&open, &["Open: it takes payments"]);
    never(&open, &["Received and given back", "name=\"contado\""]);
    no_summary_yet(&desk, (&open, session));
    let page = desk.done(
        register,
        &format!("csrf={token}&acao=contar&sessao=1&contado=24"),
    );
    says(
        &page,
        &[
            "The count does not agree",
            "Expected in the drawer",
            "25.00",
            "1.00 missing",
            "Dinheiro",
            "name=\"depois\" value=\"1\"",
        ],
    );
    waits_for_a_reason(&desk, session);
    // Who opened it another time does not see it as over; the reason closes it.
    let stale = act(&desk, session, "acao=explicar&depois=0&motivo=Troco");
    assert_status(&stale, 422);
    says(&stale, &["Somebody counted meanwhile", ">Troco</textarea>"]);
    let wrong = act(&desk, session, "acao=contar&depois=1&contado=");
    says(&wrong, &["Write an amount"]);
    let answer = act(&desk, session, "acao=explicar&depois=1&motivo=Troco+errado");
    assert_status(&answer, 303);
    let page = desk.get(&location(&answer));
    says(
        &page,
        &["the register is closed", "Troco errado", "Closed on"],
    );
    never(&page, &["name=\"contado\""]);
    says(&page, &["What the money was for", "Manual"]);

    told_afterwards(&desk, (register, session));
    reported(&desk, &lends);
    gone_with_the_module(&all, session);
}

/// Without the module nothing of it is there, nor its report.
#[track_caller]
fn gone_with_the_module(all: &Person, session: &str) {
    assert_status(&all.switch(false), 303);
    assert_status(&all.get(&format!("{session}/resumo")), 404);
    assert_status(&all.get(DESK), 404);
    let gone = all.get(REPORT);
    assert_status(&gone, 422);
    says(&gone, &["There is no such report."]);
    never(&gone, &["value=\"caixas\""]);
}

/// The report of the uses, on the page and to download, for who operates the register.
#[track_caller]
fn reported(desk: &Person, lends: &Person) {
    let page = desk.get(REPORT);
    assert_status(&page, 200);
    says(
        &page,
        &[
            "Received by use of the cash register",
            "<td>10.00</td><td>0.00</td><td>0.00</td><td>25.00</td><td>24.00</td><td>1.00</td><td></td>",
        ],
    );
    let sheet = desk.get(&format!("{REPORT}&formato=csv"));
    says(
        &sheet,
        &[
            "relatorio-caixas.csv",
            ",Balcão,1,",
            "10.00,0.00,0.00,25.00,24.00,1.00,",
        ],
    );
    let refused = lends.get(REPORT);
    assert_status(&refused, 403);
    says(
        &refused,
        &["Only an account that operates the cash register"],
    );
    never(&refused, &["value=\"caixas\"", "24.00"]);
}

#[test]
fn a_cash_up_of_koha_says_that_nobody_counted() {
    let data = tempfile::tempdir().unwrap();
    let (server, _, _) = served(data.path());
    drop(server);
    let store = open(data.path());
    let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
    let day = jiff::civil::date(2026, 12, 1);
    let plan = elzevir_app::koha_migration::plan(KOHA.as_bytes(), day, &zone).unwrap();
    for batch in plan.batches() {
        let command = elzevir_app::patrons::PatronCommand::MigrateKoha(Box::new(batch));
        submit(&store, WriteCommand::Patrons(command));
    }
    for register in plan.cash_batches() {
        submit(&store, WriteCommand::BringKohaCash(Box::new(register)));
    }
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let all = Person {
        address,
        session: sign_in(address, "all"),
    };
    assert_status(&all.switch(true), 303);
    let session = "/equipe/circulacao/caixa/sessoes/1";
    for path in [session.to_owned(), format!("{session}/resumo")] {
        let page = all.get(&path);
        assert_status(&page, 200);
        says(
            &page,
            &[
                "Closed in Koha on",
                "not counted",
                "Written by Koha, with every payment method",
                "12.50",
            ],
        );
        never(
            &page,
            &["Expected in the drawer", "Difference", "Opened with"],
        );
    }
    let uses = all.get("/equipe/circulacao/caixa/1/usos");
    says(&uses, &["Closed in Koha on", session]);
    says(
        &all.get(REPORT),
        &["<td>0.00</td><td>0.00</td><td>0.00</td><td></td><td></td><td></td><td></td>"],
    );
}

#[test]
fn what_somebody_else_opened_and_money_given_back() {
    let data = tempfile::tempdir().unwrap();
    let (_server, [all, desk, _], ana) = served(data.path());
    with_a_register(&all);
    charge(&all, ana, "30");
    let register = "/equipe/circulacao/caixa/1";
    let (mine, theirs) = (all.token(), desk.token());
    all.done(register, &format!("csrf={mine}&acao=abrir&troco=0"));
    says(
        &pay(&all, ana, ("30", "&method=1&register=1")),
        &["Paid 30.00"],
    );

    // Handed back from the drawer: the form offers the register and the method.
    let refund = format!("/equipe/leitores/{ana}/conta/1/reembolso");
    let page = all.get(&refund);
    says(&page, &["How the money is given back", "Balcão (open)"]);
    let body = format!(
        "csrf={mine}&desk={}&send={}&amount=12&reason=Engano&to=patron&method=1&register=1",
        selected_desk(&page),
        value_of(&page, "send")
    );
    says(&all.post(&refund, &body), &["Refunded 12.00"]);

    let count = "acao=contar&sessao=1&contado=18";
    let other = desk.post(register, &format!("csrf={theirs}&{count}"));
    assert_status(&other, 422);
    says(
        &other,
        &[
            "all opened this register",
            "Close the cash register of others",
            "value=\"18\"",
        ],
    );
    let page = all.done(register, &format!("csrf={mine}&{count}"));
    says(&page, &["The count agrees", "30.00", "12.00", "18.00"]);
    let late = all.post(register, &format!("csrf={mine}&{count}"));
    says(&late, &["is closed and does not change"]);
}
