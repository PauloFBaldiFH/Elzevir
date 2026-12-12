// SPDX-License-Identifier: GPL-3.0-or-later
//! Claims against Koha's own code (docs/specs/serials/late-issues.md, item 23, test 12):
//! `tools/koha-parity/serials_claims.pl` made fictional vendors, contacts and one
//! subscription per scenario on the oracle, moved each first issue to its state with
//! `ModSerialStatus`, and recorded what `serials/claims.pl` shows and does in
//! `data/koha-serial-claims-oracle.tsv`: the vendors offered with their counts, each
//! vendor's issues, the addresses of each claim's e-mail, and every issue after each
//! `updateClaim`. Elzevir makes the same vendors and subscriptions with its own commands
//! and must offer the same vendors and issues, apart from the closed subscription Koha
//! still lists (item 10), send to the same contacts and record the same claims.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions and lookups fail the test on error"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::serial_claims::{
    ClaimRecord, ClaimRecorded, ClaimRefusal, SerialClaims, prepare_claim,
};
use elzevir_app::serial_issues::{
    Issue, IssueAction, IssueChange, IssueCommand, IssueOutput, IssueRefusal, IssuesError,
    LanguageNumbering, LateNumbering, SerialIssues,
};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_app::vendors::{VendorId, Vendors};
use elzevir_domain::catalog::{BranchId, IdentifierKind, InstanceId};
use elzevir_domain::serial::names::NameTable;
use elzevir_domain::serial::numbering::{CalendarNames, FactoryPattern};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::Date;

const RECORDING: &str = include_str!("data/koha-serial-claims-oracle.tsv");
const LIBRARIAN: StaffId = StaffId(1);
const MONTHLY: FrequencyId = FrequencyId(7);
const NUMBER: PatternId = PatternId(1);
const FORMULA: &str = "No. {X}";

/// A fictional vendor and its contacts: name, e-mail, receives claims, serials primary.
struct KohaVendor {
    key: String,
    name: String,
    active: bool,
    contacts: Vec<(String, String, bool, bool)>,
}

/// One subscription of the recording, as the script made it.
struct KohaSubscription {
    name: String,
    vendor: String,
    title: String,
    issn: String,
    first: Date,
    state: IssueState,
    closed: bool,
    note: String,
}

/// One issue as Koha's `serial` row has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KohaIssue {
    number: i64,
    state: IssueState,
    planned: Option<Date>,
    published: Option<Date>,
    claims: u32,
    claimed_on: Option<Date>,
    note: String,
}

/// One line of `GetLateOrMissingIssues` for a vendor.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KohaLine {
    vendor: String,
    scenario: String,
    title: String,
    issn: String,
    number: i64,
    state: IssueState,
    planned: Option<Date>,
    claims: u32,
    claimed_on: Option<Date>,
}

/// The addresses of a claim's e-mail.
struct KohaMail {
    from: String,
    to: String,
    copies: Vec<String>,
    reply_to: String,
}

/// A claim the script sent: its vendor, scenarios and Koha's refusal, if any.
struct KohaClaim {
    stage: String,
    vendor: String,
    scenarios: Vec<String>,
    refusal: Option<String>,
}

#[derive(Default)]
struct Recording {
    today: Option<Date>,
    vendors: Vec<KohaVendor>,
    subscriptions: Vec<KohaSubscription>,
    issues: BTreeMap<(String, String), Vec<KohaIssue>>,
    missing: BTreeMap<(String, String), String>,
    offered: BTreeMap<String, Vec<(String, usize)>>,
    listed: BTreeMap<String, Vec<KohaLine>>,
    mails: BTreeMap<String, KohaMail>,
    claims: Vec<KohaClaim>,
}

fn date_of(text: &str) -> Option<Date> {
    (!text.is_empty()).then(|| text.parse().unwrap())
}

/// Koha's `serialseq` for the pattern "No. {X}".
fn number_of(serialseq: &str) -> i64 {
    serialseq.strip_prefix("No. ").unwrap().parse().unwrap()
}

fn state_of(status: &str) -> IssueState {
    IssueState::from_koha_code(status.parse().unwrap()).unwrap()
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn mail_of(from: &str, to: &str, copies: &str, reply_to: &str) -> KohaMail {
    KohaMail {
        from: from.to_owned(),
        to: to.to_owned(),
        copies: copies
            .split(", ")
            .filter(|copy| !copy.is_empty())
            .map(str::to_owned)
            .collect(),
        reply_to: reply_to.to_owned(),
    }
}

/// The lines that describe what the script made; false for any other line.
fn read_setup(recording: &mut Recording, fields: &[&str]) -> bool {
    let owned = |text: &str| text.to_owned();
    match fields {
        ["today", day] => recording.today = date_of(day),
        ["vendor", key, name, active] => recording.vendors.push(KohaVendor {
            key: owned(key),
            name: owned(name),
            active: *active == "1",
            contacts: Vec::new(),
        }),
        ["contact", key, name, email, claims, primary] => {
            let vendor = recording
                .vendors
                .iter_mut()
                .find(|v| v.key == *key)
                .unwrap();
            vendor
                .contacts
                .push((owned(name), owned(email), *claims == "1", *primary == "1"));
        }
        [
            "subscription",
            name,
            vendor,
            title,
            issn,
            first,
            state,
            closed,
            note,
        ] => {
            recording.subscriptions.push(KohaSubscription {
                name: owned(name),
                vendor: owned(vendor),
                title: owned(title),
                issn: owned(issn),
                first: date_of(first).unwrap(),
                state: state_of(state),
                closed: *closed == "1",
                note: owned(note),
            });
        }
        _ => return false,
    }
    true
}

fn read_line(recording: &mut Recording, fields: &[&str]) {
    let owned = |text: &str| text.to_owned();
    if read_setup(recording, fields) {
        return;
    }
    match fields {
        [
            "issue",
            stage,
            name,
            number,
            status,
            planned,
            published,
            claims,
            claimed_on,
            note,
        ] => {
            recording
                .issues
                .entry((owned(stage), owned(name)))
                .or_default()
                .push(KohaIssue {
                    number: number_of(number),
                    state: state_of(status),
                    planned: date_of(planned),
                    published: date_of(published),
                    claims: claims.parse().unwrap(),
                    claimed_on: date_of(claimed_on),
                    note: owned(note),
                });
        }
        ["missing", stage, name, list] => {
            recording
                .missing
                .insert((owned(stage), owned(name)), owned(list));
        }
        ["offered", stage, name, count] => recording
            .offered
            .entry(owned(stage))
            .or_default()
            .push((owned(name), count.parse().unwrap())),
        [
            "listed",
            stage,
            vendor,
            scenario,
            title,
            issn,
            _branch,
            number,
            status,
            planned,
            _published,
            claims,
            claimed_on,
            _note,
        ] => recording
            .listed
            .entry(owned(stage))
            .or_default()
            .push(KohaLine {
                vendor: owned(vendor),
                scenario: owned(scenario),
                title: owned(title),
                issn: owned(issn),
                number: number_of(number),
                state: state_of(status),
                planned: date_of(planned),
                claims: claims.parse().unwrap(),
                claimed_on: date_of(claimed_on),
            }),
        ["mail", stage, from, to, copies, reply_to, _subject] => {
            recording
                .mails
                .insert(owned(stage), mail_of(from, to, copies, reply_to));
        }
        ["mail-recipients", ..] => {}
        ["claimed", stage, vendor, names] => recording.claims.push(KohaClaim {
            stage: owned(stage),
            vendor: owned(vendor),
            scenarios: words(names),
            refusal: None,
        }),
        ["refused", stage, vendor, names, error] => recording.claims.push(KohaClaim {
            stage: owned(stage),
            vendor: owned(vendor),
            scenarios: words(names),
            refusal: Some(owned(error)),
        }),
        other => panic!("unexpected line {other:?}"),
    }
}

fn recording() -> Recording {
    let mut recording = Recording::default();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        read_line(&mut recording, &fields);
    }
    recording
}

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: rusqlite::Connection,
    vendors: BTreeMap<String, VendorId>,
    subscriptions: BTreeMap<String, SubscriptionId>,
}

/// The recording's vendors and contacts, in its order, and one Instance per subscription.
fn library(recording: &Recording) -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions'),
                                             (1, 'receive_issues'), (1, 'claim_issues');
         INSERT INTO branches (id, name) VALUES (1, 'Biblioteca Ficticia');",
    )
    .unwrap();
    let mut vendors = BTreeMap::new();
    for (index, vendor) in recording.vendors.iter().enumerate() {
        let id = i64::try_from(index).unwrap() + 1;
        db.execute(
            "INSERT INTO vendors (id, name, active, notes) VALUES (?1, ?2, ?3, '')",
            rusqlite::params![id, vendor.name, vendor.active],
        )
        .unwrap();
        for (place, (name, email, claims, primary)) in vendor.contacts.iter().enumerate() {
            db.execute(
                "INSERT INTO vendor_contacts VALUES (?1, ?2, ?3, '', '', '', ?4, '', ?5, ?6)",
                rusqlite::params![
                    id,
                    i64::try_from(place).unwrap(),
                    name,
                    email,
                    claims,
                    primary
                ],
            )
            .unwrap();
        }
        vendors.insert(vendor.key.clone(), VendorId(id));
    }
    for (index, subscription) in recording.subscriptions.iter().enumerate() {
        let id = i64::try_from(index).unwrap() + 1;
        db.execute(
            "INSERT INTO works (id, title) VALUES (?1, ?2)",
            rusqlite::params![id, subscription.title],
        )
        .unwrap();
        db.execute(
            "INSERT INTO instances (id, work_id, title) VALUES (?1, ?1, ?2)",
            rusqlite::params![id, subscription.title],
        )
        .unwrap();
        if !subscription.issn.is_empty() {
            db.execute(
                "INSERT INTO instance_identifiers (instance_id, position, kind, value)
                 VALUES (?1, 1, ?2, ?3)",
                rusqlite::params![
                    id,
                    i64::from(IdentifierKind::Issn.code()),
                    subscription.issn
                ],
            )
            .unwrap();
        }
    }
    Library {
        _dir: dir,
        store,
        db,
        vendors,
        subscriptions: BTreeMap::new(),
    }
}

/// The subscription Koha's `NewSubscription` made: monthly from its first issue, 24
/// issues long, numbered "No. {X}" from 1, at the fictional library.
fn subscribe(library: &Library, instance: i64, first: Date) -> SubscriptionId {
    let draft = SubscriptionDraft {
        instance: InstanceId(instance),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: MONTHLY,
        pattern: NUMBER,
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: Some(Length::Issues(NonZeroU16::new(24).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    match Subscriptions::change(&library.store, LIBRARIAN, command).unwrap() {
        SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

/// Moves the first issue to the scenario's state with its note, as the script's
/// `ModSerialStatus` did, and names the vendor and the closing as the script's SQL did
/// (an inactive vendor cannot be chosen for a new subscription, vendors.md, item 6).
fn prepare(library: &Library, id: SubscriptionId, subscription: &KohaSubscription) {
    let [first] = issues(library, id).try_into().unwrap();
    if subscription.state != IssueState::Expected || !subscription.note.is_empty() {
        let command = IssueCommand::Change {
            at: None,
            subscription: id,
            changes: vec![IssueChange {
                issue: first.id,
                row_version: first.row_version,
                action: IssueAction::Edit(IssueEdit {
                    number: "No. 1".to_owned(),
                    planned: first.planned,
                    published: first.published,
                    published_on: None,
                    note: (!subscription.note.is_empty()).then(|| subscription.note.clone()),
                    state: subscription.state,
                }),
            }],
            skipped: 0,
            carry_notes: true,
            added: None,
            items: ReceivedItems::default(),
        };
        SerialIssues::change(&library.store, LIBRARIAN, command).unwrap();
    }
    library
        .db
        .execute(
            "INSERT INTO subscription_vendors (subscription_id, vendor_id) VALUES (?1, ?2)",
            [id.0, library.vendors[&subscription.vendor].0],
        )
        .unwrap();
    if subscription.closed {
        library
            .db
            .execute("UPDATE subscriptions SET closed = 1 WHERE id = ?1", [id.0])
            .unwrap();
    }
}

/// The issues of `id` in the order they were made, as Koha's `serialid` orders them.
fn issues(library: &Library, id: SubscriptionId) -> Vec<Issue> {
    let mut issues = library.store.issues(id).unwrap();
    issues.sort_by_key(|issue| issue.id.0);
    issues
}

/// The issues of `id` as Koha's rows show them, with the claim columns.
fn shown(library: &Library, id: SubscriptionId) -> Vec<KohaIssue> {
    issues(library, id)
        .into_iter()
        .map(|issue| {
            let (claims, claimed_on): (u32, Option<String>) = library
                .db
                .query_row(
                    "SELECT claims, claimed_on FROM serial_issues WHERE id = ?1",
                    [issue.id.0],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            KohaIssue {
                number: issue.values[0],
                state: issue.state,
                planned: issue.planned,
                published: issue.published,
                claims,
                claimed_on: claimed_on.as_deref().and_then(date_of),
                note: issue.note.unwrap_or_default(),
            }
        })
        .collect()
}

/// Every subscription's issues and missing list match Koha's at `stage`.
fn assert_stage(library: &Library, recording: &Recording, stage: &str) {
    for (name, id) in &library.subscriptions {
        let key = (stage.to_owned(), name.clone());
        assert_eq!(
            shown(library, *id),
            recording.issues[&key],
            "{stage} {name}"
        );
        assert_eq!(
            library.store.history(*id).unwrap().missing,
            recording.missing[&key],
            "{stage} {name} missing list"
        );
    }
}

/// The scenario of each subscription Koha still lists although it is closed (item 10).
fn closed(recording: &Recording) -> BTreeSet<&str> {
    recording
        .subscriptions
        .iter()
        .filter(|subscription| subscription.closed)
        .map(|subscription| subscription.name.as_str())
        .collect()
}

/// What the claims page offers at `stage` matches Koha's `claims.pl`, apart from the
/// closed subscriptions' issues, which Koha counts and lists and Elzevir leaves out.
fn assert_offered(library: &Library, recording: &Recording, stage: &str, today: Date) {
    let closed = closed(recording);
    let koha_lines: Vec<&KohaLine> = recording.listed[stage]
        .iter()
        .filter(|line| !closed.contains(line.scenario.as_str()))
        .collect();
    let expected: Vec<(String, usize)> = recording.offered[stage]
        .iter()
        .map(|(name, count)| {
            let key = &recording
                .vendors
                .iter()
                .find(|v| v.name == *name)
                .unwrap()
                .key;
            let open = koha_lines.iter().filter(|line| line.vendor == *key).count();
            assert!(open <= *count, "{stage} {name}");
            (name.clone(), open)
        })
        .collect();
    let offered: Vec<(String, usize)> = library
        .store
        .claim_vendors(today)
        .unwrap()
        .into_iter()
        .map(|vendor| (vendor.name, vendor.issues))
        .collect();
    assert_eq!(offered, expected, "{stage} vendors");

    let scenario_of: BTreeMap<SubscriptionId, &str> = library
        .subscriptions
        .iter()
        .map(|(name, id)| (*id, name.as_str()))
        .collect();
    for (key, vendor) in &library.vendors {
        let lines: Vec<KohaLine> = library
            .store
            .claimable(*vendor, today)
            .unwrap()
            .into_iter()
            .map(|line| {
                assert_eq!(line.branch, "Biblioteca Ficticia");
                KohaLine {
                    vendor: key.clone(),
                    scenario: scenario_of[&line.subscription].to_owned(),
                    title: line.title,
                    issn: line.issns.join(" "),
                    number: line.issue.values[0],
                    state: line.issue.state,
                    planned: line.issue.planned,
                    claims: line.claims,
                    claimed_on: line.claimed_on,
                }
            })
            .collect();
        let koha: Vec<KohaLine> = koha_lines
            .iter()
            .filter(|line| line.vendor == *key)
            .map(|line| (*line).clone())
            .collect();
        assert_eq!(lines, koha, "{stage} {key} issues");
    }
}

struct Plain;

impl CalendarNames for Plain {
    fn weekday(&self, index: u8, _short: bool) -> String {
        format!("d{index}")
    }

    fn month(&self, index: u8, _short: bool) -> String {
        format!("m{index}")
    }

    fn season(&self, index: u8, _short: bool) -> String {
        format!("s{index}")
    }
}

/// Sends a claim as the page does: prepared against the vendor's claimable lines, then
/// recorded by the writer. A refusal before the e-mail comes back as the claim refusal.
fn claim(
    library: &Library,
    vendor: VendorId,
    names: &[String],
    today: Date,
) -> Result<(Vec<String>, ClaimRecorded), ClaimRefusal> {
    let stored = library.store.vendor(vendor).unwrap();
    let claimable = library.store.claimable(vendor, today).unwrap();
    let wanted: Vec<_> = names
        .iter()
        .map(|name| issues(library, library.subscriptions[name])[0].id)
        .collect();
    let prepared = match prepare_claim(stored.as_ref(), &claimable, &wanted, today) {
        Ok(prepared) => prepared,
        Err(IssuesError::Refused(IssueRefusal::Claim(refusal))) => return Err(refusal),
        Err(other) => panic!("unexpected failure: {other:?}"),
    };
    let mut addresses = vec![prepared.to.email.clone()];
    addresses.extend(prepared.copies.iter().map(|copy| copy.email.clone()));
    let record = ClaimRecord {
        vendor,
        issues: wanted,
        today,
        carry_notes: true,
        numbering: LateNumbering {
            library: LanguageNumbering {
                names: NameTable::from_names(&Plain),
                formulas: vec![(FactoryPattern::Number, FORMULA.to_owned())],
            },
            languages: Vec::new(),
        },
    };
    let command = WriteCommand::Issues(IssueCommand::Claim(Box::new(record)));
    match library
        .store
        .submit_as(LIBRARIAN.0, command)
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::Issues(IssueOutput::Claimed(recorded)) => Ok((addresses, recorded)),
        other => panic!("expected a claim, got {other:?}"),
    }
}

#[test]
fn claims_offer_send_and_record_what_koha_does() {
    let recording = recording();
    let today = recording.today.unwrap();
    assert_eq!(recording.subscriptions.len(), 17);
    let mut library = library(&recording);
    for (index, subscription) in recording.subscriptions.iter().enumerate() {
        let instance = i64::try_from(index).unwrap() + 1;
        let id = subscribe(&library, instance, subscription.first);
        prepare(&library, id, subscription);
        library.subscriptions.insert(subscription.name.clone(), id);
    }

    // The subscriptions start as Koha's did, with the same missing lists.
    assert_stage(&library, &recording, "before");
    assert_offered(&library, &recording, "before", today);
    // Item 10: Koha counts the closed subscription's late issue under the agency.
    assert_eq!(
        recording.offered["before"][0],
        ("Agencia Ficticia".to_owned(), 10)
    );
    assert_eq!(
        library.store.claim_vendors(today).unwrap()[0].issues,
        9,
        "Elzevir leaves the closed subscription out"
    );

    for koha in &recording.claims {
        let vendor = library.vendors[&koha.vendor];
        let sent = claim(&library, vendor, &koha.scenarios, today);
        match (&koha.refusal, sent) {
            (None, Ok((addresses, recorded))) => {
                let mail = &recording.mails[&koha.stage];
                let mut koha_addresses = vec![mail.to.clone()];
                koha_addresses.extend(mail.copies.iter().cloned());
                assert_eq!(addresses, koha_addresses, "{} recipients", koha.stage);
                assert_eq!(recorded.claimed.len(), koha.scenarios.len());
                assert!(recorded.kept.is_empty());
            }
            (Some(error), Err(refusal)) => {
                assert_eq!(error, "no_email");
                assert_eq!(refusal, ClaimRefusal::NoClaimsContact, "{}", koha.stage);
            }
            (koha_side, ours) => panic!("{}: Koha {koha_side:?}, Elzevir {ours:?}", koha.stage),
        }
        assert_stage(&library, &recording, &koha.stage);
    }
    assert_offered(&library, &recording, "after", today);

    // Item 18: Koha sent from `SerialsDefaultEmailAddress` with `SerialsDefaultReplyTo`,
    // and without them from the library's address with no Reply-To, as Elzevir sends
    // from `[serials] claims_from` or else the notices' sender.
    let first = &recording.mails["claim-1"];
    assert_eq!(
        (first.from.as_str(), first.reply_to.as_str()),
        ("periodicos@example.org", "respostas@example.org")
    );
    let unset = &recording.mails["claim-3"];
    assert_eq!(
        (unset.from.as_str(), unset.reply_to.as_str()),
        ("biblioteca@example.org", "")
    );
}
