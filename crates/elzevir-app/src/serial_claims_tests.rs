// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::acquisitions::vendor::{Contact, Vendor};
use elzevir_domain::serial::frequency::Count;
use elzevir_domain::serial::receiving::{IssueState, Missing};
use jiff::civil::date;

use super::*;
use crate::serial_issues::Issue;

fn contact(name: &str, email: &str, primary: bool) -> Contact {
    Contact {
        name: name.into(),
        email: email.into(),
        serial_claims: true,
        serials_primary: primary,
        ..Contact::default()
    }
}

fn vendor(contacts: Vec<Contact>) -> StoredVendor {
    StoredVendor {
        id: VendorId(4),
        row_version: 1,
        vendor: Vendor {
            name: "Agência Fictícia de Periódicos".into(),
            active: true,
            notes: String::new(),
            contacts,
            purchasing: elzevir_domain::acquisitions::purchasing::Purchasing::default(),
        },
    }
}

fn line(id: i64, state: IssueState, planned: Option<Date>) -> ClaimLine {
    ClaimLine {
        issue: Issue {
            id: IssueId(id),
            state,
            planned,
            published: planned,
            in_unit: Count::ONE,
            values: [id, 0, 0],
            number: None,
            published_on: None,
            note: None,
            row_version: 1,
            items: 0,
        },
        subscription: SubscriptionId(1),
        pattern: PatternId(1),
        language: None,
        first_issue: date(2027, 1, 10),
        title: "Revista Fictícia".into(),
        issns: vec!["0000-0019".into()],
        branch: "Central".into(),
        claims: 0,
        claimed_on: None,
    }
}

fn refusal(result: Result<PreparedClaim, IssuesError>) -> IssueRefusal {
    match result {
        Err(IssuesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_prepared_claim_names_its_recipients_and_issues_in_order() {
    let today = date(2027, 3, 10);
    let lines = [
        line(1, IssueState::Late, Some(date(2027, 1, 10))),
        line(2, IssueState::Missing(Missing::Lost), None),
        line(3, IssueState::Expected, Some(today)),
    ];
    let stored = vendor(vec![
        contact("Ana", "ana@example.org", false),
        contact("Bia", "bia@example.org", true),
    ]);
    let claim = prepare_claim(Some(&stored), &lines, &[IssueId(3), IssueId(1)], today).unwrap();
    assert_eq!(claim.vendor, VendorId(4));
    assert_eq!(claim.vendor_name, "Agência Fictícia de Periódicos");
    assert_eq!(
        claim.to,
        Recipient {
            name: "Bia".into(),
            email: "bia@example.org".into()
        }
    );
    assert_eq!(claim.copies.len(), 1);
    let ids: Vec<IssueId> = claim.lines.iter().map(|line| line.issue.id).collect();
    assert_eq!(ids, [IssueId(3), IssueId(1)]);
}

#[test]
fn a_claim_that_cannot_go_is_refused_with_its_reason() {
    let today = date(2027, 3, 10);
    let lines = [
        line(1, IssueState::Late, None),
        line(2, IssueState::Expected, Some(date(2027, 3, 11))),
    ];
    let stored = vendor(vec![contact("Ana", "ana@example.org", false)]);
    assert_eq!(
        refusal(prepare_claim(None, &lines, &[IssueId(1)], today)),
        IssueRefusal::Claim(ClaimRefusal::UnknownVendor)
    );
    assert_eq!(
        refusal(prepare_claim(Some(&stored), &lines, &[], today)),
        IssueRefusal::Empty
    );
    let without = vendor(vec![Contact {
        serial_claims: false,
        ..contact("Ana", "ana@example.org", true)
    }]);
    assert_eq!(
        refusal(prepare_claim(Some(&without), &lines, &[IssueId(1)], today)),
        IssueRefusal::Claim(ClaimRefusal::NoClaimsContact)
    );
    assert_eq!(
        refusal(prepare_claim(
            Some(&stored),
            &lines,
            &[IssueId(1), IssueId(1)],
            today
        )),
        IssueRefusal::Repeated(IssueId(1))
    );
    // Not among the vendor's claimable issues, or expected only tomorrow.
    assert_eq!(
        refusal(prepare_claim(Some(&stored), &lines, &[IssueId(9)], today)),
        IssueRefusal::Claim(ClaimRefusal::NotClaimable(IssueId(9)))
    );
    assert_eq!(
        refusal(prepare_claim(Some(&stored), &lines, &[IssueId(2)], today)),
        IssueRefusal::Claim(ClaimRefusal::NotClaimable(IssueId(2)))
    );
    let many: Vec<IssueId> = (0..=i64::try_from(MAX_CLAIMED).unwrap())
        .map(IssueId)
        .collect();
    assert_eq!(
        refusal(prepare_claim(Some(&stored), &lines, &many, today)),
        IssueRefusal::Claim(ClaimRefusal::TooMany)
    );
}

#[test]
fn every_claim_refusal_has_a_message() {
    for refusal in [
        ClaimRefusal::UnknownVendor,
        ClaimRefusal::NoClaimsContact,
        ClaimRefusal::OtherVendor(IssueId(1)),
        ClaimRefusal::NotClaimable(IssueId(1)),
        ClaimRefusal::TooMany,
    ] {
        assert!(refusal.message_key().starts_with("claim-error-"));
        assert_eq!(
            IssueRefusal::Claim(refusal.clone()).message_key(),
            refusal.message_key()
        );
    }
}

#[test]
fn the_message_fills_the_text_and_takes_names_as_they_are() {
    let today = date(2027, 3, 10);
    let lines = [line(1, IssueState::Late, Some(date(2027, 1, 10)))];
    let stored = vendor(vec![contact("Rita {vendor}", "rita@example.org", true)]);
    let claim = prepare_claim(Some(&stored), &lines, &[IssueId(1)], today).unwrap();
    let text = NoticeText {
        subject: "Reclamação: {vendor}".into(),
        body: "Prezada {contact},\n{issues}\nFim".into(),
    };
    let message = claim.message(&text, &["Revista, nº 1".into(), "Revista, nº 2".into()]);
    assert_eq!(
        message.subject,
        "Reclamação: Agência Fictícia de Periódicos"
    );
    assert_eq!(
        message.body,
        "Prezada Rita {vendor},\nRevista, nº 1\nRevista, nº 2\nFim"
    );
    assert_eq!(message.to.email, "rita@example.org");
    assert!(message.copies.is_empty());
}
