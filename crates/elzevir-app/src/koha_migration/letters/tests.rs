// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::notice_text::{NoticeText, NoticeTextError, NoticeTextKind};
use elzevir_domain::suggestion::SuggestionDecision;

use elzevir_domain::language::Language;

use super::{KohaLetter, LetterLeftOut, branch_letter, letter_text};
use crate::koha_migration::KohaPlan;

fn letter(module: &str, code: &str, title: &str, content: &str) -> KohaLetter {
    KohaLetter {
        id: 1,
        module: module.to_owned(),
        code: code.to_owned(),
        branch: String::new(),
        html: false,
        title: title.to_owned(),
        content: content.to_owned(),
        transport: "email".to_owned(),
        language: "default".to_owned(),
    }
}

fn text(subject: &str, body: &str) -> NoticeText {
    NoticeText {
        subject: subject.to_owned(),
        body: body.to_owned(),
    }
}

const ACCEPTED: NoticeTextKind = NoticeTextKind::Suggestion(SuggestionDecision::Accepted);

#[test]
fn the_letters_of_a_language_come_while_koha_translated_its_notices() {
    // docs/specs/opac/language.md, item 27.
    let mut letters = Vec::new();
    for (id, language) in [(1, "default"), (2, "en"), (3, "en-GB"), (4, "fr-FR")] {
        let mut row = letter("suggestions", "REJECTED", "Title", "<<suggestions.title>>");
        (row.id, row.language) = (id, language.to_owned());
        letters.push(row);
    }
    let mut plan = KohaPlan {
        letters,
        notices_by_language: true,
        ..KohaPlan::default()
    };
    let planned = plan.letters_plan();
    let rejected = NoticeTextKind::Suggestion(SuggestionDecision::Rejected);
    assert_eq!(planned.texts, [(1, rejected, text("Title", "{title}"))]);
    assert_eq!(
        planned.translations,
        [(2, rejected, Language::English, text("Title", "{title}"))]
    );
    let left = |plan: &KohaPlan| -> Vec<(u64, LetterLeftOut)> {
        let left = plan.letters_plan().left;
        left.into_iter().map(|(id, .., why)| (id, why)).collect()
    };
    let language = LetterLeftOut::Language;
    assert_eq!(left(&plan), [(3, language.clone()), (4, language.clone())]);
    plan.notices_by_language = false;
    assert_eq!(plan.letters_plan().translations, []);
    assert_eq!(left(&plan), [2, 3, 4].map(|id| (id, language.clone())));
}

#[test]
fn a_suggestion_letter_in_either_syntax_becomes_the_decision_s_text() {
    let template = letter(
        "suggestions",
        "ACCEPTED",
        "Sugestão aceita: [% suggestion.title %]",
        "Olá [% borrower.firstname %] [% borrower.surname %],\n\n\
         [%suggestion.title%] de [% suggestion.author %] será comprado.\n\n\
         [% branch.branchname %]",
    );
    assert_eq!(
        letter_text(&template),
        Ok((
            ACCEPTED,
            text(
                "Sugestão aceita: {title}",
                "Olá {name},\n\n{title} de {author} será comprado.\n\n{library}"
            )
        ))
    );
    let angles = letter(
        "suggestions",
        "REJECTED",
        "Recusada",
        "<<borrowers.firstname>>  <<borrowers.surname>>: <<suggestions.reason>>",
    );
    assert_eq!(
        letter_text(&angles),
        Ok((
            NoticeTextKind::Suggestion(SuggestionDecision::Rejected),
            text("Recusada", "{name}: {reason}")
        ))
    );
}

#[test]
fn the_branch_s_contact_and_address_have_a_counterpart() {
    // The copy's ACCEPTED, Koha's sample in Portuguese, names the branch's e-mail.
    let sample = letter(
        "suggestions",
        "ACCEPTED",
        "Sugestão de compra aceita",
        "Prezado(a) [% borrower.firstname %] [% borrower.surname %],\n\n\
         Se você tiver alguma dúvida, envie um email para [% branch.branchemail %].",
    );
    assert_eq!(
        letter_text(&sample).unwrap().1.body,
        "Prezado(a) {name},\n\nSe você tiver alguma dúvida, envie um email para {email}."
    );
    // The parts of the address are one text here.
    let address = letter(
        "suggestions",
        "REJECTED",
        "Recusada",
        "<<branches.branchname>>\n<<branches.branchaddress1>>, <<branches.branchaddress2>>\n\
         <<branches.branchcity>> - <<branches.branchzip>>\nTel. <<branches.branchphone>>",
    );
    assert_eq!(
        letter_text(&address).unwrap().1.body,
        "{library}\n{address}\nTel. {phone}"
    );
}

#[test]
fn a_placeholder_without_a_counterpart_leaves_the_letter_out_by_name() {
    let sample = letter(
        "suggestions",
        "ACCEPTED",
        "Aceita",
        "Fax: [% branch.branchfax %]",
    );
    assert_eq!(
        letter_text(&sample),
        Err(LetterLeftOut::Markup("[% branch.branchfax %]".to_owned()))
    );
    // The first name alone is not the patron's name.
    let first = letter(
        "suggestions",
        "ORDERED",
        "Pedido",
        "Oi <<borrowers.firstname>>",
    );
    assert_eq!(
        letter_text(&first),
        Err(LetterLeftOut::Markup("<<borrowers.firstname>>".to_owned()))
    );
    // Words between the two names make two placeholders, and the first has no counterpart.
    let apart = letter(
        "suggestions",
        "ORDERED",
        "Pedido",
        "[% borrower.firstname %] e [% borrower.surname %]",
    );
    assert_eq!(
        letter_text(&apart),
        Err(LetterLeftOut::Markup("[% borrower.firstname %]".to_owned()))
    );
    let directive = letter(
        "suggestions",
        "AVAILABLE",
        "Chegou",
        "[% IF suggestion.title %]{title}[% END %]",
    );
    assert_eq!(
        letter_text(&directive),
        Err(LetterLeftOut::Markup(
            "[% IF suggestion.title %]".to_owned()
        ))
    );
}

#[test]
fn the_order_block_becomes_the_lines_of_an_order_or_a_claim() {
    let order = letter(
        "orderacquisition",
        "ACQORDER",
        "Pedido <<aqbasket.basketname>>",
        "<<aqbooksellers.name>>\nA/C <<aqcontacts.name>>\n\nEncomende:\n\n\
         <order>Pedido <<aqorders.ordernumber>> (<<biblio.title>>)</order>\n\nObrigado",
    );
    assert_eq!(
        letter_text(&order),
        Ok((
            NoticeTextKind::Order,
            text(
                "Pedido {basket}",
                "{vendor}\nA/C {contact}\n\nEncomende:\n\n{lines}\n\nObrigado"
            )
        ))
    );
    let claim = letter(
        "claimacquisition",
        "ACQCLAIM",
        "Não recebido",
        "[% bookseller.name %]\n<order><<aqorders.quantity>> exemplares</order>",
    );
    assert_eq!(
        letter_text(&claim),
        Ok((
            NoticeTextKind::OrderClaim,
            text("Não recebido", "{vendor}\n{lines}")
        ))
    );
    // A claim has no basket, and the vendor's address has no counterpart.
    let basket = letter(
        "claimacquisition",
        "ACQCLAIM",
        "Cesta <<aqbasket.basketname>>",
        "<order>x</order>",
    );
    assert_eq!(
        letter_text(&basket),
        Err(LetterLeftOut::Markup("<<aqbasket.basketname>>".to_owned()))
    );
    let address = letter(
        "orderacquisition",
        "ACQORDER",
        "Pedido",
        "<<aqbooksellers.address1>>\n<order>x</order>",
    );
    assert_eq!(
        letter_text(&address),
        Err(LetterLeftOut::Markup(
            "<<aqbooksellers.address1>>".to_owned()
        ))
    );
    let open = letter("orderacquisition", "ACQORDER", "Pedido", "<order>sem fim");
    assert_eq!(
        letter_text(&open),
        Err(LetterLeftOut::Markup("<order>".to_owned()))
    );
    // In a suggestion's letter the tag is Koha's markup too.
    let tag = letter("suggestions", "ORDERED", "Pedido", "<order>x</order>");
    assert_eq!(
        letter_text(&tag),
        Err(LetterLeftOut::Markup("<order>".to_owned()))
    );
}

#[test]
fn letters_elzevir_keeps_no_text_for_are_left_out_with_why() {
    let mut branch = letter("suggestions", "ACCEPTED", "Aceita", "Sim");
    branch.branch = "CPL".to_owned();
    let own = branch_letter(&branch, None).unwrap();
    assert_eq!(
        (own.branch.as_str(), own.text.body.as_str()),
        ("CPL", "Sim")
    );
    let mut order = letter("orderacquisition", "ACQORDER", "Pedido", "Prezados");
    order.branch = "CPL".to_owned();
    assert_eq!(branch_letter(&order, None), Err(LetterLeftOut::Branch));
    let mut sms = letter("suggestions", "ACCEPTED", "Aceita", "Sim");
    sms.transport = "sms".to_owned();
    assert_eq!(letter_text(&sms), Err(LetterLeftOut::Transport));
    let mut english = letter("suggestions", "ACCEPTED", "Aceita", "Sim");
    english.language = "en".to_owned();
    assert_eq!(letter_text(&english), Err(LetterLeftOut::Language));
    let mut html = letter("suggestions", "ACCEPTED", "Aceita", "<p>Sim</p>");
    html.html = true;
    assert_eq!(letter_text(&html), Err(LetterLeftOut::Html));
    let process = letter("suggestions", "TO_PROCESS", "Nova", "Sim");
    assert_eq!(letter_text(&process), Err(LetterLeftOut::NoNotice));
    let receipt = letter("acquisition", "ACQ_NOTIF_ON_RECEIV", "Chegou", "Sim");
    assert_eq!(letter_text(&receipt), Err(LetterLeftOut::NoNotice));
}

#[test]
fn what_is_left_must_be_a_notice_text() {
    let brace = letter("suggestions", "ACCEPTED", "Aceita", "Custa {preço}");
    assert_eq!(
        letter_text(&brace),
        Err(LetterLeftOut::Text(NoticeTextError::UnknownPlaceholder(
            "{preço}".to_owned()
        )))
    );
    let empty = letter("suggestions", "ACCEPTED", "", "Sim");
    assert_eq!(
        letter_text(&empty),
        Err(LetterLeftOut::Text(NoticeTextError::Empty))
    );
    let long = letter("suggestions", "ACCEPTED", &"a".repeat(201), "Sim");
    assert_eq!(
        letter_text(&long),
        Err(LetterLeftOut::Text(NoticeTextError::TooLong))
    );
}

#[test]
fn the_letters_of_a_request_to_another_library_come_with_what_koha_says_in_them() {
    // docs/specs/circulation/interlibrary-loan.md, item 95.
    let request = |code: &str, content: &str| letter_text(&letter("ill", code, "Pedido", content));
    let whole = "[% borrower.firstname %] [% borrower.surname %], [% illrequest.illrequest_id %]: \
                 [% ill_bib_title %] - [% ill_bib_author %], <<branches.branchname>>";
    for (code, notice) in [
        ("ILL_PICKUP_READY", RequestNotice::Arrived),
        ("ILL_REQUEST_UNAVAIL", RequestNotice::Unavailable),
        ("ILL_REQUEST_UPDATE", RequestNotice::News),
    ] {
        assert_eq!(
            request(code, whole),
            Ok((
                NoticeTextKind::Request(notice),
                text("Pedido", "{name}, {number}: {title} - {author}, {library}")
            )),
            "{code}"
        );
    }
    assert_eq!(
        request("ILL_REQUEST_UPDATE", "[% additional_text %]").map(|(_, text)| text.body),
        Ok("{message}".to_owned())
    );
    assert_eq!(
        request("ILL_PARTNER_REQ", "[% ill_full_metadata %]").map(|(_, text)| text.body),
        Ok("{work}".to_owned())
    );
    assert_eq!(
        request(
            "ILL_REQUEST_MODIFIED",
            "[% borrower.cardnumber %]: [% illrequest.notesopac %]"
        )
        .map(|(_, text)| text.body),
        Ok("{card}: {note}".to_owned())
    );
}

#[test]
fn a_letter_never_says_who_asked_to_whom_does_not_read_it() {
    let markup = |code: &str, content: &str| {
        letter_text(&letter("ill", code, "Pedido", content)).map(|(_, text)| text.body)
    };
    let left = |written: &str| Err(LetterLeftOut::Markup(written.to_owned()));
    for code in ["ILL_PARTNER_REQ", "ILL_REQUEST_CANCEL"] {
        assert_eq!(
            markup(code, "[% borrower.firstname %] [% borrower.surname %]"),
            left("[% borrower.firstname %]"),
            "{code}"
        );
    }
    assert_eq!(
        markup("ILL_PARTNER_REQ", "[% borrower.cardnumber %]"),
        left("[% borrower.cardnumber %]")
    );
    // The branch signs with what Elzevir keeps of it. The samples of Koha also say its address
    // for requests, which has no placeholder, so a library that never wrote its own texts
    // keeps those of Elzevir.
    assert_eq!(
        markup(
            "ILL_PICKUP_READY",
            "[% branch.branchaddress1 %]\n[% branch.branchzip %]\n[% branch.branchphone %]\n\
             [% branch.branchemail %]"
        ),
        Ok("{address}\n{phone}\n{email}".to_owned())
    );
    assert_eq!(
        markup("ILL_PICKUP_READY", "[% branch.branchillemail %]"),
        left("[% branch.branchillemail %]")
    );
}
