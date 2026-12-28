// SPDX-License-Identifier: GPL-3.0-or-later
//! Partner libraries asked by their own systems, from the page to the message
//! (docs/specs/circulation/interlibrary-loan.md, section 15). The network is one of the
//! test: nothing leaves the machine, and every library is fictional.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;

use elzevir::partner_systems::Posted;
use elzevir_app::commands::WriteOutput;
use elzevir_app::interlibrary::partner_system::{
    CodeState, PartnerSystem, PartnerSystems as _, SecurityCode, Symbol, SymbolList, SystemAnswer,
    SystemAsk, SystemField, SystemProblem, SystemRefusal,
};
use elzevir_app::interlibrary::partners::{PartnerError, PartnerId, PartnerRefusal};
use elzevir_app::interlibrary::requests::{Act, RequestId};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronId};

use super::*;

mod answers;
mod told;

/// A network that keeps what goes and gives back the answers it was given.
#[derive(Clone, Default)]
pub(super) struct Line(Arc<Mutex<Wire>>);

#[derive(Default)]
struct Wire {
    sent: Vec<(String, bool, String)>,
    answers: VecDeque<Posted>,
}

impl elzevir::partner_systems::Line for Line {
    fn post(&self, address: &str, own_network: bool, message: &str) -> Posted {
        let mut wire = self.0.lock().unwrap();
        let sent = (address.to_owned(), own_network, message.to_owned());
        wire.sent.push(sent);
        wire.answers.pop_front().unwrap_or(Posted::NotSent)
    }
}

impl Line {
    fn answers(&self, answers: impl IntoIterator<Item = Posted>) {
        self.0.lock().unwrap().answers.extend(answers);
    }

    /// The messages that went since the last time.
    fn sent(&self) -> Vec<(String, bool, String)> {
        std::mem::take(&mut self.0.lock().unwrap().sent)
    }
}

pub(super) fn directory(
    store: &Arc<ElzevirStore>,
    folder: &Path,
    line: &Line,
) -> Arc<PartnerDirectory> {
    let line = Box::new(line.clone());
    let store = Arc::clone(store) as _;
    Arc::new(PartnerDirectory::open(store, folder.to_owned(), line))
}

const ADDRESS: &str = "https://ill.example.org/iso18626";
/// The partner that every library of these tests has.
const PARTNER: PartnerId = PartnerId(1);
const CODE: &str = "fictional-code";

fn answered(status: u16, body: &str) -> Posted {
    let body = body.as_bytes().to_vec();
    Posted::Answered { status, body }
}

/// A confirmation with `rest`, as the standard writes it.
fn confirmation(outcome: &str, rest: &str) -> String {
    format!(
        "<ISO18626Message xmlns=\"http://illtransactions.org/2013/iso18626\">\
         <requestConfirmation><confirmationHeader><messageStatus>{outcome}</messageStatus>\
         </confirmationHeader>{rest}</requestConfirmation></ISO18626Message>"
    )
}

fn system() -> PartnerSystem {
    let symbol = |value: &str| Symbol {
        list: SymbolList::Isil,
        value: value.to_owned(),
    };
    PartnerSystem {
        address: ADDRESS.to_owned(),
        ours: symbol("XX-REQ"),
        theirs: symbol("XX-SUP"),
        account: "conta".to_owned(),
        ..PartnerSystem::default()
    }
}

fn ask() -> SystemAsk {
    SystemAsk {
        kind: RequestKind::Loan,
        work: WorkAsked {
            title: "Fictional book".to_owned(),
            ..WorkAsked::default()
        },
        needed_before: None,
        branch: "Central".to_owned(),
        note: String::new(),
    }
}

/// A patron who may ask, with the card 000777.
fn reader(store: &ElzevirStore, branch: BranchId) -> PatronId {
    let done = |command| {
        let sent = store.submit(WriteCommand::Patrons(command));
        sent.unwrap().wait().unwrap()
    };
    let category = done(PatronCommand::ChangeCategory(CategoryChange::Create {
        name: "Adult".to_owned(),
        enrolment: Enrolment::Months(12),
    }));
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = category else {
        panic!("expected a category, got {category:?}")
    };
    let fields = PatronFields {
        cardnumber: "000777".to_owned(),
        surname: "Fictional".to_owned(),
        first_name: Some("Reader".to_owned()),
        preferred_name: None,
        cpf: None,
        external_id: None,
        date_of_birth: None,
        email: None,
        second_email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch,
        category,
        enrolled: jiff::civil::date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::Kept,
        extra: Vec::new(),
    };
    match done(PatronCommand::Add(Box::new(fields))) {
        WriteOutput::Patrons(PatronOutput::Added(patron)) => patron,
        other => panic!("expected a patron, got {other:?}"),
    }
}

/// The names of the files with a code.
fn files(site: &Site) -> Vec<String> {
    let folder = site.dir.path().join("partner-codes");
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let name = |entry: std::io::Result<std::fs::DirEntry>| entry.unwrap().file_name();
    entries
        .map(|entry| name(entry).to_string_lossy().into_owned())
        .collect()
}

impl Site {
    fn version(&self) -> i64 {
        let partner = self.store.partner(PARTNER).unwrap().unwrap();
        partner.row_version
    }

    fn save(&self, system: PartnerSystem, code: Option<&str>) -> Result<(), PartnerRefusal> {
        let code = code.map(|code| SecurityCode::new(code).unwrap());
        let actor = self.store.by_login("fictional-admin").unwrap().unwrap().id;
        let read = (PARTNER, self.version());
        let saved = self
            .partners
            .save_system(actor, read, system, code.as_ref());
        match saved {
            Ok(()) => Ok(()),
            Err(PartnerError::Refused(refusal)) => Err(refusal),
            Err(failed) => panic!("not written: {failed:?}"),
        }
    }

    fn kept(&self) -> Option<PartnerSystem> {
        let systems = self.partners.systems().unwrap();
        systems.into_iter().next().map(|(_, system)| system)
    }
}

const NO_CODE: PartnerRefusal = PartnerRefusal::System(SystemProblem::Missing(SystemField::Code));

#[test]
fn a_code_is_kept_apart_for_its_address_while_its_system_is_there() {
    let site = built();
    assert_eq!(site.save(system(), None), Err(NO_CODE));
    assert!(files(&site).is_empty());
    site.save(system(), Some(CODE)).unwrap();
    let first = files(&site);
    assert_eq!(first.len(), 1);
    // The database has the name of its file alone.
    let bytes = std::fs::read(site.dir.path().join("elzevir.db")).unwrap();
    let log = std::fs::read(site.dir.path().join("elzevir.db-wal")).unwrap_or_default();
    for bytes in [bytes, log] {
        assert!(
            !bytes
                .windows(CODE.len())
                .any(|part| part == CODE.as_bytes())
        );
    }

    // With nothing typed it stays, but only for the address it was typed for.
    let other_account = PartnerSystem {
        account: "outra".to_owned(),
        ..system()
    };
    site.save(other_account, None).unwrap();
    assert_eq!(files(&site), first);
    let elsewhere = PartnerSystem {
        address: "https://other.example.org/".to_owned(),
        ..system()
    };
    assert_eq!(site.save(elsewhere.clone(), None), Err(NO_CODE));
    assert_eq!(site.kept().unwrap().account, "outra");
    // A new code takes the place of the one before.
    site.save(elsewhere, Some("another")).unwrap();
    assert_eq!(files(&site).len(), 1);
    assert_ne!(files(&site), first);

    // After a backup is restored the file is not there: the code is asked for again.
    std::fs::remove_dir_all(site.dir.path().join("partner-codes")).unwrap();
    assert_eq!(site.kept().unwrap().code, CodeState::Needed);
    assert_eq!(site.save(system(), None), Err(NO_CODE));
    let asked = site.partners.ask_system(PARTNER, RequestId(1), &ask());
    assert_eq!(asked, SystemAnswer::NotReached);
    assert!(site.line.sent().is_empty());

    // It goes with its system, and one left without a system goes at the next start.
    site.save(system(), Some(CODE)).unwrap();
    let actor = site.store.by_login("fictional-admin").unwrap().unwrap().id;
    let read = (PARTNER, site.version());
    site.partners.remove_system(actor, read).unwrap();
    assert!(site.kept().is_none());
    assert!(files(&site).is_empty());
    site.save(system(), Some(CODE)).unwrap();
    let remove = PartnerCommand::RemoveSystem {
        partner: PARTNER,
        row_version: site.version(),
    };
    site.store.change_partner(actor, remove).unwrap();
    assert_eq!(files(&site).len(), 1);
    drop(directory(&site.store, site.dir.path(), &site.line));
    assert!(files(&site).is_empty());
}

#[test]
fn each_answer_of_a_system_is_told_apart() {
    let site = built();
    let own = PartnerSystem {
        own_network: true,
        ..system()
    };
    site.save(own, Some(CODE)).unwrap();
    let refusal = "<errorData><errorType>UnrecognisedDataValue</errorType>\
                   <errorValue>XX-REQ</errorValue></errorData>";
    let refused = |why, said: &str| SystemAnswer::Refused {
        why,
        said: said.to_owned(),
    };
    let unknown = confirmation("ERROR", refusal);
    for (posted, expected) in [
        (Posted::NotSent, SystemAnswer::NotReached),
        (Posted::Unanswered, SystemAnswer::Unconfirmed),
        (answered(200, "<html>"), SystemAnswer::Unconfirmed),
        (answered(502, "<html>"), SystemAnswer::Unconfirmed),
        (answered(302, ""), refused(SystemRefusal::Status(302), "")),
        (answered(404, ""), refused(SystemRefusal::Status(404), "")),
        (
            answered(400, &unknown),
            refused(SystemRefusal::Value, "XX-REQ"),
        ),
    ] {
        site.line.answers([posted.clone()]);
        let answer = site.partners.ask_system(PARTNER, RequestId(7), &ask());
        assert_eq!(answer, expected, "{posted:?}");
    }
    let sent = site.line.sent();
    assert_eq!(sent.len(), 7);
    let (address, own_network, message) = sent.first().unwrap();
    assert_eq!((address.as_str(), *own_network), (ADDRESS, true));
    assert!(message.contains(&format!("<securityCode>{CODE}</securityCode>")));

    // Each time it goes by another number, of the request and of nobody else's guess.
    let mut numbers = Vec::new();
    for _ in 0..2 {
        site.line.answers([answered(201, &confirmation("OK", ""))]);
        let answer = site.partners.ask_system(PARTNER, RequestId(7), &ask());
        let SystemAnswer::Confirmed { number } = answer else {
            panic!("not confirmed: {answer:?}")
        };
        let (_, _, message) = site.line.sent().remove(0);
        assert!(message.contains(&format!(">{number}<")));
        assert!(number.starts_with("7-") && number.len() == 14, "{number}");
        numbers.push(number);
    }
    assert_ne!(numbers.first(), numbers.last());
}

const SYSTEM_PAGE: &str = "/equipe/circulacao/parceiras/1/sistema";
const REQUEST: &str = "/equipe/circulacao/emprestimo-entre-bibliotecas/2";
const ASK_PAGE: &str = "/equipe/circulacao/emprestimo-entre-bibliotecas/2/pedir-pelo-sistema";

impl Site {
    /// Sends the form at `path`, over the version its page shows.
    async fn form(&self, path: &str, rest: &str) -> Answer {
        let page = self.get(path).await.body;
        let value = |name: &str| {
            let after = page
                .split_once(&format!("name=\"{name}\" value=\""))
                .unwrap();
            after.1.split_once('"').unwrap().0.to_owned()
        };
        let form = format!("csrf={}&versao={}&{rest}", value("csrf"), value("versao"));
        self.send("POST", path, &self.admin, &form).await
    }

    /// The page `answer` goes to, with what became of the form.
    async fn after(&self, answer: &Answer) -> String {
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
        let find = |name: &str| {
            let found = answer.headers.iter().find(|(header, _)| header == name);
            found.map(|(_, value)| value.split(';').next().unwrap().to_owned())
        };
        let cookies = [Some(self.admin.clone()), find("set-cookie")];
        let cookies: Vec<_> = cookies.into_iter().flatten().collect();
        let (there, cookies) = (find("location").unwrap(), cookies.join("; "));
        self.send("GET", &there, &cookies, "").await.body
    }

    /// Request 2, of a patron, for a book that partner 1 lends.
    fn ask_of_a_patron(&self) {
        let actor = self.store.by_login("fictional-admin").unwrap().unwrap().id;
        let details = PartnerDetails {
            name: "Fictional partner".to_owned(),
            code: "XX-SUP".to_owned(),
            lends_books: true,
            in_use: true,
            ..PartnerDetails::default()
        };
        let edit = PartnerCommand::Change {
            partner: PARTNER,
            row_version: self.version(),
            details,
        };
        self.store.change_partner(actor, edit).unwrap();
        let branch = self.store.codes().unwrap().branches.first().unwrap().id;
        let patron = reader(&self.store, branch);
        let asked = RequestCommand::Create {
            asker: Asker::Patron(Some(patron)),
            kind: RequestKind::Loan,
            details: RequestDetails {
                work: ask().work,
                branch,
                needed_by: Some(jiff::civil::date(2999, 12, 31)),
                note: "By the window".to_owned(),
            },
            on: jiff::civil::date(2026, 12, 1),
            past_limit: false,
            terms: None,
        };
        assert_eq!(self.store.write_request(actor, asked).unwrap().0, 2);
    }
}

fn says(page: &str, texts: &[&str]) {
    for text in texts {
        assert!(page.contains(text), "no {text:?} in {page}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_partner_is_asked_by_its_system_from_the_page_of_the_request() {
    let site = site().await;
    tokio::task::block_in_place(|| site.ask_of_a_patron());
    // Without a system there is nobody to ask here, and its page proposes its code.
    assert!(!site.get(REQUEST).await.body.contains("pedir-pelo-sistema"));
    assert_eq!(site.get(ASK_PAGE).await.status, StatusCode::SEE_OTHER);
    let partner = site.get("/equipe/circulacao/parceiras/1").await.body;
    says(&partner, &["ADDRESS/sistema\""]);
    says(
        &site.get(SYSTEM_PAGE).await.body,
        &["name=\"dela\" value=\"XX-SUP\""],
    );

    // What is wrong stays to correct, and the code never comes back.
    let fields = "acao=salvar&lista_nossa=ISIL&nosso=XX-REQ&lista_dela=ISIL&dela=XX-SUP\
                  &conta=conta&codigo=fictional-code";
    let bad = format!("{fields}&endereco=http://ill.example.org/");
    let page = site.form(SYSTEM_PAGE, &bad).await;
    assert_eq!(page.status, StatusCode::UNPROCESSABLE_ENTITY);
    says(
        &page.body,
        &[
            "has to start with https",
            "value=\"http://ill.example.org/\"",
        ],
    );
    assert!(!page.body.contains(CODE));
    let good = format!("{fields}&endereco={ADDRESS}");
    let saved = site.form(SYSTEM_PAGE, &good).await;
    let page = site.after(&saved).await;
    says(&page, &["System saved", "A code is kept", ADDRESS]);
    assert!(!page.contains(CODE));

    // The page says all that goes, and the message never has who asked nor the note of ours.
    says(
        &site.get(REQUEST).await.body,
        &["ADDRESS/pedir-pelo-sistema"],
    );
    says(
        &site.get(ASK_PAGE).await.body,
        &["Fictional book", "Fictional partner"],
    );
    site.line.answers([answered(404, "")]);
    let form = "parceira=1&nota=Careful+with+it";
    let page = site.form(ASK_PAGE, form).await;
    assert_eq!(page.status, StatusCode::UNPROCESSABLE_ENTITY);
    says(
        &page.body,
        &["answer 404", "Careful with it</textarea>", "checked"],
    );
    let (_, _, message) = site.line.sent().remove(0);
    says(
        &message,
        &["Careful with it", "Fictional book", "2999-12-31T23:59:59"],
    );
    for hidden in ["000777", "Reader", "By the window"] {
        assert!(!message.contains(hidden), "{hidden} in {message}");
    }

    site.line.answers([answered(201, &confirmation("OK", ""))]);
    let asked = site.form(ASK_PAGE, form).await;
    let page = site.after(&asked).await;
    says(
        &page,
        &[
            "confirmed that it received",
            "by its system, with the number 2-",
        ],
    );
    // It waits for an answer now, so it is not asked again.
    let page = site.get(ASK_PAGE).await;
    assert!(!page.body.contains("name=\"parceira\""), "{}", page.body);

    let removed = site.form(SYSTEM_PAGE, "acao=tirar").await;
    says(&site.after(&removed).await, &["System taken off"]);
    assert!(files(&site).is_empty());
    let history = site.get("/equipe/circulacao/parceiras/1/historico").await;
    says(
        &history.body,
        &[
            "System saved with a new security code, at https",
            "System taken off",
        ],
    );
}

/// Partner 1 with a system, so that the address of its answers is there.
pub(super) fn with_system(site: &Site) {
    site.save(system(), Some(CODE)).unwrap();
}
