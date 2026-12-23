// SPDX-License-Identifier: GPL-3.0-or-later
//! The correction of a name and the publication of digital files that the assistant
//! prepares and only the person's button does (docs/specs/interface/assistant.md, sections
//! 5.13 to 5.15 and 7).

use elzevir_app::repository::{
    DepositId, DeskEdit, FileAccess, FileDescription, FileId, FileRole, InstanceId, OperationId,
    Operator, Upload,
};
use elzevir_app::staff::{StaffDirectory as _, StaffIdentity};

use super::assistant_edits::cataloguer;
use super::assistant_site::files_desk::files_desk;
use super::*;

const DEPOSIT: DepositId = DepositId(9);

fn correct() -> Vec<Reply> {
    let correct = json!({ "name": "a1", "heading": "Prado, <Yolanda>" });
    vec![
        Reply::Calls("find_names", json!({ "words": "prado" })),
        Reply::Calls("prepare_name_correction", correct),
        Reply::Says("The name [a1] would change in 2 works."),
    ]
}

fn publish() -> Vec<Reply> {
    vec![
        Reply::Calls("prepare_publication", json!({ "record": "r1" })),
        Reply::Says("The button of the card does it. [s1]"),
    ]
}

/// The page without the hour, which changes.
fn without_hour(page: &str) -> String {
    let (card, until) = page.split_once("confirmed until ").unwrap();
    let (_, rest) = until.split_once('.').unwrap();
    format!("{card}confirmed until 10:00.{rest}")
}

impl Site {
    fn author(&self) -> String {
        let sql = "SELECT heading FROM agents WHERE heading LIKE 'Prado%'";
        let db = self.database();
        db.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    /// A deposit of the first record, ready to go public.
    fn ready_to_publish(&self) {
        let desk = files_desk(&self.store);
        // The writer asks the account itself for the permission too.
        let login = "fictional-shelver".to_owned();
        let id = self.store.by_login(&login).unwrap().unwrap().id;
        let actor = Operator::try_from(&StaffIdentity {
            id,
            login,
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
        })
        .unwrap();
        desk.draft(actor, DEPOSIT, InstanceId(1)).unwrap();
        for (id, label, role, access) in [
            (1, "Texto <completo>", FileRole::Primary, FileAccess::Public),
            (
                2,
                "Termo de autorização",
                FileRole::Administrative,
                FileAccess::Staff,
            ),
        ] {
            let file = FileDescription {
                id: FileId(id),
                label: label.to_owned(),
                role,
                access,
            };
            desk.change(actor, DEPOSIT, DeskEdit::File(file)).unwrap();
            let upload = Upload {
                operation: OperationId(id),
                deposit: DEPOSIT,
                file: FileId(id),
                expected_current_seq: None,
                display_name: "texto.pdf".to_owned(),
                media_type: "application/pdf".to_owned(),
            };
            desk.upload(actor, upload, &mut "%PDF-1.7".as_bytes())
                .unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_is_corrected_once_by_the_button_and_can_be_undone() {
    let site = site();
    let desk = cataloguer(&site).await;
    let number = site.proposed(&desk, correct()).await;
    let card = site.proposal(&desk, &number).await.body;
    holds(
        &card,
        &[
            "Now: Prado, Iolanda",
            "After: Prado, &#60;Yolanda&#62;",
            "Changes 2 works and 2 records.",
            "Endless porch",
            "The old form stays as a variant",
            "wrong in one work only",
            "Correct in 2 works",
        ],
    );
    kept(
        "assistant-name-en.html",
        &without_hour(&card),
        include_str!("../snapshots/assistant-name-en.html"),
    );
    site.provider
        .will([Reply::Says("Only the button does it.")]);
    site.talk(&desk, "yes, go ahead").await;
    assert_eq!(site.author(), "Prado, Iolanda");

    let done = site.press(&desk, &number, "").await.body;
    holds(&done, &["Confirmed.", "The name was corrected."]);
    assert_eq!(site.press(&desk, &number, "").await.body, done);
    assert_eq!(site.author(), "Prado, <Yolanda>");
    assert_eq!(site.audited("catalog.update_agent"), 1);
    let undo = done.split("/equipe/acervo/desfazer/").nth(1).unwrap();
    let path = format!(
        "/equipe/acervo/desfazer/{}",
        undo.split_once('"').unwrap().0
    );
    let form = format!("csrf={}", desk.csrf);
    let undone = site
        .send(&path, &desk.cookie, &desk.csrf, Some(&form))
        .await;
    assert_eq!(undone.status, StatusCode::OK, "{}", undone.body);
    assert_eq!(site.author(), "Prado, Iolanda");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_changed_after_it_was_shown_is_not_corrected() {
    let site = site();
    let desk = cataloguer(&site).await;
    let first = site.proposed(&desk, correct()).await;
    let second = site.proposed(&desk, correct()).await;
    holds(
        &site.press(&desk, &second, "").await.body,
        &["The name was corrected."],
    );
    holds(
        &site.press(&desk, &first, "").await.body,
        &["changed after it was shown, so nothing was changed"],
    );
    assert_eq!(site.audited("catalog.update_agent"), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deposit_is_started_by_the_button() {
    let site = site();
    let desk = cataloguer(&site).await;
    let number = site.proposed(&desk, publish()).await;
    let card = site.proposal(&desk, &number).await.body;
    holds(
        &card,
        &[
            "Start a digital deposit:",
            "a draft that only the staff see",
            "href=\"/equipe/acervo/instancia/1/deposito\"",
        ],
    );
    assert_eq!(site.audited("repository.draft"), 0);
    let done = site.press(&desk, &number, "").await.body;
    holds(&done, &["started as a draft"]);
    assert_eq!(site.press(&desk, &number, "").await.body, done);
    assert_eq!(site.audited("repository.draft"), 1);

    // It has no file yet, so there is nothing to confirm, and the answer leads to it.
    site.provider.will(publish());
    site.ask_about(&desk, "publish it", 1).await;
    let page = site.answer(&desk).await;
    let last = page.rsplit("assistant-question").next().unwrap();
    assert!(!last.contains("data-proposal-card"), "{last}");
    holds(last, &["href=\"/equipe/acervo/instancia/1/deposito\""]);
}

#[tokio::test(flavor = "multi_thread")]
async fn digital_files_go_public_only_by_the_button() {
    let site = site();
    tokio::task::block_in_place(|| site.ready_to_publish());
    // Without the permission nothing is prepared.
    let desk = site.sign_in("fictional-desk").await;
    site.provider.will(publish().into_iter().take(1));
    site.ask_about(&desk, "publish it", 1).await;
    let page = site.answer(&desk).await;
    holds(&page, &["only for people whose account may catalog"]);
    assert!(!page.contains("data-proposal-card"), "{page}");

    let desk = cataloguer(&site).await;
    let number = site.proposed(&desk, publish()).await;
    let card = site.proposal(&desk, &number).await.body;
    holds(
        &card,
        &[
            "Texto &#60;completo&#62;",
            "Anybody will be able to open it.",
            "Only the staff can open it.",
            "The address stays for good",
            "Publish the deposit",
        ],
    );
    kept(
        "assistant-deposit-en.html",
        &without_hour(&card),
        include_str!("../snapshots/assistant-deposit-en.html"),
    );
    assert_eq!(site.audited("repository.publish"), 0);
    let done = site.press(&desk, &number, "").await.body;
    holds(&done, &["The deposit is public."]);
    assert_eq!(site.press(&desk, &number, "").await.body, done);
    assert_eq!(site.audited("repository.publish"), 1);
}
