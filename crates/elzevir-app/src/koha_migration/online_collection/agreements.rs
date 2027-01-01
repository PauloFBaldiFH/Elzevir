// SPDX-License-Identifier: GPL-3.0-or-later
//! The agreements of Koha with their periods, licences, people, relations, and documents
//! (docs/specs/acquisitions/electronic-resources.md, items 61 to 65).

use std::collections::{BTreeMap, HashSet};

use elzevir_domain::acquisitions::agreement::{
    AgreementState, MAX_PERIODS, PeriodDays, PeriodRefusal, RenewalIntent, check_periods,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use super::{KohaAgreement, KohaAgreementFile, KohaOnline, KohaRelation, Source};
use super::{distinct, fitted, id};
use crate::koha_migration::dump::{Row, Table};
use crate::koha_migration::{date, number, text};
use crate::online_collection::agreements::{
    AgreementDetails, MAX_PEOPLE, MAX_REASON_CHARS, MAX_RELATED, MAX_TERMS, Period, PersonRole,
    RelationKind, Terms, TermsKind, TermsRole,
};
use crate::online_collection::{
    MAX_ADDRESS_CHARS, MAX_NAME_CHARS, MAX_NOTE_CHARS, MAX_TEXT_CHARS, is_address,
};
use crate::purchase_files::{MAX_DOCUMENT_TEXT, document_name};

/// The rows that stand beside the agreements, by `agreement_id`.
struct Beside<'a> {
    periods: BTreeMap<i64, Vec<&'a Row>>,
    licenses: BTreeMap<i64, Vec<&'a Row>>,
    people: BTreeMap<i64, Vec<&'a Row>>,
    /// The licences, by `license_id`.
    every_license: BTreeMap<i64, &'a Row>,
    /// The people of the licences, by `license_id`.
    license_people: BTreeMap<i64, Vec<&'a Row>>,
}

/// The rows of `table` that name each `column`.
fn by<'a>(source: &'a Source<'_>, table: Table, column: &str) -> BTreeMap<i64, Vec<&'a Row>> {
    let mut found: BTreeMap<i64, Vec<&Row>> = BTreeMap::new();
    for row in source.rows(table) {
        if let Some(of) = id(row, column) {
            found.entry(of).or_default().push(row);
        }
    }
    found
}

pub(super) fn read(source: &Source<'_>, logins: &BTreeMap<u64, String>, online: &mut KohaOnline) {
    let beside = Beside {
        periods: by(source, Table::OnlinePeriods, "agreement_id"),
        licenses: by(source, Table::OnlineAgreementLicenses, "agreement_id"),
        people: by(source, Table::OnlinePeople, "agreement_id"),
        every_license: (source.rows(Table::OnlineLicenses).iter())
            .filter_map(|row| Some((id(row, "license_id")?, row)))
            .collect(),
        license_people: by(source, Table::OnlinePeople, "license_id"),
    };
    let mut notes = notes_of_relations(source);
    let mut taken = HashSet::new();
    for row in source.rows(Table::OnlineAgreements) {
        let Some(number) = id(row, "agreement_id") else {
            continue;
        };
        let mut one = Reading {
            source,
            beside: &beside,
            online: &mut *online,
            number,
            notes: Vec::new(),
        };
        let details = one.details(row);
        let people = one.people(logins);
        let mut lines = one.notes;
        lines.extend(notes.remove(&number).unwrap_or_default());
        let agreement = KohaAgreement {
            number,
            vendor: number_of(row, "vendor_id"),
            people,
            details: AgreementDetails {
                name: distinct(details.name, number, MAX_NAME_CHARS, &mut taken),
                note: lines.join("\n"),
                ..details
            },
        };
        online.agreements.push(agreement);
    }
    let named: HashSet<i64> = (beside.licenses.values().flatten())
        .filter_map(|row| id(row, "license_id"))
        .collect();
    online.left.licenses = (beside.every_license.iter())
        .filter(|(license, _)| !named.contains(license))
        .filter_map(|(_, row)| text(row, "name"))
        .collect();
    relations(source, online);
    documents(source, &beside, online);
    for agreement in &mut online.agreements {
        let note = &mut agreement.details.note;
        *note = fitted(note, MAX_TEXT_CHARS, true, &mut online.left.cut);
    }
}

fn number_of(row: &Row, column: &str) -> Option<u64> {
    number(text(row, column).as_deref())
}

/// An agreement being read.
struct Reading<'a, 'b> {
    source: &'a Source<'b>,
    beside: &'a Beside<'a>,
    online: &'a mut KohaOnline,
    number: i64,
    /// What has no field here.
    notes: Vec<String>,
}

impl Reading<'_, '_> {
    fn fitted(&mut self, row: &Row, column: &str, most: usize, lines: bool) -> String {
        let value = text(row, column).unwrap_or_default();
        fitted(&value, most, lines, &mut self.online.left.cut)
    }

    /// Keeps a word of the library's own list in the note.
    fn own_word(&mut self, category: &str, code: &str) {
        self.online.left.own_words += 1;
        let word = self.source.word(category, code);
        self.notes.push(word);
    }

    fn details(&mut self, row: &Row) -> AgreementDetails {
        self.notes.extend(text(row, "license_info"));
        let status = text(row, "status").unwrap_or_default();
        let state = match status.as_str() {
            "active" => AgreementState::Active,
            "in_negotiation" => AgreementState::Negotiating,
            "closed" => AgreementState::Closed,
            // One the library added: its dates still warn.
            _ => {
                self.own_word("ERM_AGREEMENT_STATUS", &status);
                AgreementState::Active
            }
        };
        let reason = text(row, "closure_reason");
        let reason = reason.map(|code| self.source.word("ERM_AGREEMENT_CLOSURE_REASON", &code));
        let mut closed_because = String::new();
        match reason {
            Some(reason) if state == AgreementState::Closed => {
                let cut = &mut self.online.left.cut;
                closed_because = fitted(&reason, MAX_REASON_CHARS, false, cut);
            }
            Some(reason) => self.notes.push(reason),
            None => {}
        }
        let priority = text(row, "renewal_priority").unwrap_or_default();
        let intent = match priority.as_str() {
            "" => RenewalIntent::Unsaid,
            "for_review" => RenewalIntent::Review,
            "renew" => RenewalIntent::Renew,
            "cancel" => RenewalIntent::Cancel,
            _ => {
                self.own_word("ERM_AGREEMENT_RENEWAL_PRIORITY", &priority);
                RenewalIntent::Unsaid
            }
        };
        let name = self.fitted(row, "name", MAX_NAME_CHARS, false);
        AgreementDetails {
            name: if name.is_empty() {
                format!("Koha {}", self.number)
            } else {
                name
            },
            description: self.fitted(row, "description", MAX_TEXT_CHARS, true),
            state,
            closed_because,
            intent,
            is_perpetual: text(row, "is_perpetual").as_deref() == Some("1"),
            periods: self.periods(),
            terms: self.terms(),
            ..AgreementDetails::default()
        }
    }

    /// The periods, by their days. Koha takes them over each other, and they come so.
    fn periods(&mut self) -> Vec<Period> {
        let beside = self.beside;
        let mut periods = Vec::new();
        for row in beside.periods.get(&self.number).into_iter().flatten() {
            let day = |column| date(text(row, column).as_deref());
            let Some(start) = day("started_on") else {
                continue;
            };
            let end = day("ended_on");
            if let Some(end) = end.filter(|end| *end < start) {
                self.notes.push(format!("{start} / {end}"));
            }
            periods.push(Period {
                days: PeriodDays {
                    start,
                    end: end.filter(|end| *end >= start),
                    notice_by: day("cancellation_deadline"),
                },
                contract: None,
                note: self.fitted(row, "notes", MAX_NOTE_CHARS, true),
            });
        }
        periods.sort_by_key(|period| period.days.start);
        self.at_most(&mut periods, MAX_PERIODS);
        let days: Vec<PeriodDays> = periods.iter().map(|period| period.days).collect();
        let overlap = matches!(check_periods(&days), Err(PeriodRefusal::Overlap(..)));
        self.online.left.overlaps += usize::from(overlap);
        periods
    }

    /// Keeps the first `most`, and counts the rest.
    fn at_most<T>(&mut self, lines: &mut Vec<T>, most: usize) {
        self.online.left.past_the_most += lines.len().saturating_sub(most);
        lines.truncate(most);
    }

    /// The licences the agreement is under, each written in it (item 9).
    fn terms(&mut self) -> Vec<Terms> {
        let beside = self.beside;
        let mut all = Vec::new();
        for link in beside.licenses.get(&self.number).into_iter().flatten() {
            let license = id(link, "license_id").and_then(|id| beside.every_license.get(&id));
            if let Some(license) = license {
                all.push(self.terms_of(link, license));
            }
        }
        self.at_most(&mut all, MAX_TERMS);
        all
    }

    fn terms_of(&mut self, link: &Row, license: &Row) -> Terms {
        let mut lines: Vec<String> = [text(license, "description"), text(link, "notes")]
            .into_iter()
            .flatten()
            .collect();
        let mut own = |category: &str, code: String| {
            self.online.left.own_words += 1;
            lines.push(self.source.word(category, &code));
        };
        let kind = match text(license, "type").as_deref() {
            Some("local") | None => TermsKind::Local,
            Some("consortial") => TermsKind::Consortium,
            Some("national") => TermsKind::National,
            Some("alliance") => TermsKind::Alliance,
            Some(other) => {
                own("ERM_LICENSE_TYPE", other.to_owned());
                TermsKind::Local
            }
        };
        let role = match text(link, "status").as_deref() {
            Some("controlling") | None => TermsRole::Controlling,
            Some("future") => TermsRole::Future,
            Some("history") => TermsRole::Past,
            Some(other) => {
                own("ERM_AGREEMENT_LICENSE_STATUS", other.to_owned());
                TermsRole::Past
            }
        };
        // The state of the licence itself has no field here, and is said when it is not in
        // force.
        if let Some(status) = text(license, "status").filter(|status| status != "active") {
            lines.push(self.source.word("ERM_LICENSE_STATUS", &status));
        }
        let mut address = text(link, "uri").unwrap_or_default();
        if !address.is_empty()
            && (!is_address(&address) || address.chars().count() > MAX_ADDRESS_CHARS)
        {
            lines.push(std::mem::take(&mut address));
        }
        let paper_at = text(link, "physical_location")
            .map(|code| self.source.word("ERM_AGREEMENT_LICENSE_LOCATION", &code))
            .unwrap_or_default();
        let start = date(text(license, "started_on").as_deref());
        let end = date(text(license, "ended_on").as_deref());
        let name = self.fitted(license, "name", MAX_NAME_CHARS, false);
        let cut = &mut self.online.left.cut;
        Terms {
            name: if name.is_empty() {
                "Koha".to_owned()
            } else {
                name
            },
            kind,
            role,
            start,
            end: end.filter(|end| start.is_none_or(|start| *end >= start)),
            address,
            paper_at: fitted(&paper_at, MAX_NAME_CHARS, false, cut),
            note: fitted(&lines.join("\n"), MAX_NOTE_CHARS, true, cut),
            ..Terms::default()
        }
    }

    /// The staff of the agreement, then those of its licences, each once.
    fn people(&mut self, logins: &BTreeMap<u64, String>) -> Vec<(String, PersonRole)> {
        let beside = self.beside;
        let own = beside.people.get(&self.number).into_iter().flatten();
        let of_licenses = (beside.licenses.get(&self.number).into_iter().flatten())
            .filter_map(|link| beside.license_people.get(&id(link, "license_id")?))
            .flatten();
        let mut seen = HashSet::new();
        let mut people = Vec::new();
        for (row, is_own) in own
            .map(|row| (row, true))
            .chain(of_licenses.map(|row| (row, false)))
        {
            let Some(who) = number_of(row, "user_id").filter(|who| seen.insert(*who)) else {
                continue;
            };
            let Some(login) = logins.get(&who) else {
                self.online.left.people += 1;
                continue;
            };
            let role = match text(row, "role").as_deref() {
                Some("librarian") if is_own => PersonRole::Responsible,
                _ => PersonRole::TakesPart,
            };
            people.push((login.clone(), role));
        }
        self.at_most(&mut people, MAX_PEOPLE);
        people
    }
}

/// The notes of the relations, which have no field here, by the agreement they are said of.
/// Koha writes each relation twice, once from each side.
fn notes_of_relations(source: &Source<'_>) -> BTreeMap<i64, Vec<String>> {
    let mut notes: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    let mut seen = HashSet::new();
    for row in source.rows(Table::OnlineRelations) {
        let (Some(of), Some(to), Some(note)) = (
            id(row, "agreement_id"),
            id(row, "related_agreement_id"),
            text(row, "notes"),
        ) else {
            continue;
        };
        if seen.insert((of.min(to), of.max(to), note.clone())) {
            notes.entry(of).or_default().push(note);
        }
    }
    notes
}

/// What each agreement is to another, said once.
///
/// Koha: `Koha::ERM::Agreement::agreement_relationships`, which writes the opposite too.
fn relations(source: &Source<'_>, online: &mut KohaOnline) {
    let there: HashSet<i64> = online.agreements.iter().map(|one| one.number).collect();
    let mut seen = HashSet::new();
    let mut count: BTreeMap<i64, usize> = BTreeMap::new();
    for row in source.rows(Table::OnlineRelations) {
        let (Some(one), Some(other), Some(said)) = (
            id(row, "agreement_id"),
            id(row, "related_agreement_id"),
            text(row, "relationship"),
        ) else {
            continue;
        };
        let (kind, is_turned) = match said.as_str() {
            "supersedes" => (RelationKind::Replaces, false),
            "is-superseded-by" => (RelationKind::Replaces, true),
            "provides_post-cancellation_access_for" => (RelationKind::AccessAfter, false),
            "has-post-cancellation-access-in" => (RelationKind::AccessAfter, true),
            "tracks_demand-driven_acquisitions_for" => (RelationKind::OnDemandOf, false),
            "has-demand-driven-acquisitions-in" => (RelationKind::OnDemandOf, true),
            // Its frontfiles are in the other, so it has the backfiles.
            "has_frontfile_in" => (RelationKind::BackfilesOf, false),
            "has_backfile_in" => (RelationKind::BackfilesOf, true),
            _ => (RelationKind::Related, false),
        };
        let (of, to) = if is_turned {
            (other, one)
        } else {
            (one, other)
        };
        let is_new = of != to
            && there.contains(&of)
            && there.contains(&to)
            && seen.insert((of.min(to), of.max(to)));
        if !is_new {
            continue;
        }
        let said = count.entry(of).or_default();
        *said += 1;
        if *said > MAX_RELATED {
            online.left.past_the_most += 1;
        } else {
            online.relations.push(KohaRelation { of, to, kind });
        }
    }
}

/// The documents of the agreements and of the licences they are under. One without a file
/// is a line of the note.
fn documents(source: &Source<'_>, beside: &Beside<'_>, online: &mut KohaOnline) {
    for row in source.rows(Table::OnlineDocuments) {
        let owners: Vec<i64> = match (id(row, "agreement_id"), id(row, "license_id")) {
            (Some(agreement), _) => vec![agreement],
            (None, Some(license)) => (beside.licenses.iter())
                .filter(|(_, links)| {
                    links
                        .iter()
                        .any(|link| id(link, "license_id") == Some(license))
                })
                .map(|(agreement, _)| *agreement)
                .collect(),
            (None, None) => Vec::new(),
        };
        let bytes = (row.iter())
            .find(|(column, _)| *column == "file_content")
            .and_then(|(_, value)| value.clone())
            .filter(|bytes| !bytes.is_empty());
        let name = document_name(&text(row, "file_name").unwrap_or_default());
        let said: Vec<String> = ["file_description", "physical_location", "uri", "notes"]
            .into_iter()
            .filter_map(|column| text(row, column))
            .collect();
        let said = said.join(" · ");
        let mut cut = 0;
        let description = fitted(&said, MAX_DOCUMENT_TEXT, false, &mut cut);
        // A file the dump names and does not bring is counted, and its name stays.
        online.left.unread += usize::from(bytes.is_none() && !name.is_empty());
        for agreement in owners {
            if bytes.is_none() || cut > 0 {
                let line = [name.as_str(), said.as_str()]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let of = online
                    .agreements
                    .iter_mut()
                    .find(|one| one.number == agreement);
                if let Some(of) = of.filter(|_| !line.is_empty()) {
                    let note = &mut of.details.note;
                    if !note.is_empty() {
                        note.push('\n');
                    }
                    note.push_str(&line);
                }
            }
            if let Some(bytes) = &bytes {
                online.files.push(KohaAgreementFile {
                    agreement,
                    name: if name.is_empty() {
                        text(row, "document_id").unwrap_or_default()
                    } else {
                        name.clone()
                    },
                    description: description.clone(),
                    added_at: text(row, "uploaded_on").and_then(|at| {
                        let at = at.parse::<DateTime>().ok()?;
                        Some(at.to_zoned(TimeZone::UTC).ok()?.timestamp())
                    }),
                    bytes: bytes.clone(),
                });
            }
        }
    }
}
