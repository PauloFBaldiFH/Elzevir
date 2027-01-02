// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines of a History in the words of the screen (docs/specs/catalog/history.md,
//! sections 5 and 6), shared by the History pages of each entity.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::authority_page::AuthorityText;
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::item_status::{StatusKind, StatusName};
use elzevir_app::loans::ReturnDate;
use elzevir_app::offline::ActKind;
use elzevir_app::reports::delivery::Outcome;
use elzevir_app::staff::Permission;
use elzevir_app::trail::registers::Act;
use elzevir_app::trail::{
    AuthorityEdited, OpenedReport, Part, PartChange, PatronPart, ProfilePart, ProviderPart,
    ReadHow, ServerPart, TrailEntry, TrailReader, VendorPart, What, describe,
};
use elzevir_domain::account::PaymentKind;
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::catalog::Money;
use elzevir_domain::policy::PolicyLevel;
use elzevir_web_templates::{I18n, TrailChange, TrailLine};

/// The names of the branches where the page's operations were made, and of those its holds
/// were moved to, by id. A branch that is gone has none, and its line gives its number.
pub(crate) fn desks(
    trail: &dyn TrailReader,
    entries: &[TrailEntry],
) -> Result<BTreeMap<i64, String>, CatalogReadError> {
    let desks: BTreeSet<i64> = entries
        .iter()
        .filter_map(|entry| match describe(entry, None) {
            What::HoldPickup { branch } => Some(branch),
            _ => entry.desk().map(|desk| desk.0),
        })
        .collect();
    let mut names = BTreeMap::new();
    for desk in desks {
        if let Some(name) = trail.name(AuditEntity::Branch, desk)? {
            names.insert(desk, name);
        }
    }
    Ok(names)
}

/// How much each credit that `entries` void was of, by its line; one that is gone has none.
pub(crate) fn voided(
    trail: &dyn TrailReader,
    entries: &[TrailEntry],
) -> Result<BTreeMap<i64, Money>, CatalogReadError> {
    let mut amounts = BTreeMap::new();
    for entry in entries {
        if let What::Voided { line, .. } = describe(entry, None)
            && let Some(amount) = trail.account_amount(line)?
        {
            amounts.insert(line.0, Money(amount.0.abs()));
        }
    }
    Ok(amounts)
}

/// The names of the periods of courses `whats` set Items aside for, by id, or of the partner
/// libraries they asked: no page has lines of both. One that is gone has none.
pub(crate) fn courses(
    trail: &dyn TrailReader,
    whats: &[What],
) -> Result<BTreeMap<i64, String>, CatalogReadError> {
    let mut names = BTreeMap::new();
    for what in whats {
        if let What::Courses(command) = what
            && let Some(offering) = command.offering()
            && let Some(name) = trail.name(AuditEntity::CourseOffering, offering.0)?
        {
            names.insert(offering.0, name);
        }
        if let What::Interlibrary(command) = what
            && let Some(partner) = command.asked()
            && let Some(name) = trail.name(AuditEntity::PartnerLibrary, partner.0)?
        {
            names.insert(partner.0, name);
        }
    }
    Ok(names)
}

/// What a History page needs to put its lines in words.
pub(crate) struct Words<'a> {
    t: &'a I18n,
    /// The entity's own sentences, tried before the common ones: `trail-item-` and the
    /// kind, for an Item's History.
    own: Option<&'static str>,
    /// The patrons a line may name, by id; any other is "a patron".
    patrons: BTreeMap<i64, String>,
    /// How much each voided credit was of.
    amounts: BTreeMap<i64, Money>,
    /// The library's names of the status numbers.
    statuses: Vec<StatusName>,
    /// The branches a line may name, by id; any other is named by its number.
    branches: BTreeMap<i64, String>,
    /// The periods of courses a line may name, by id.
    courses: BTreeMap<i64, String>,
    /// The patron categories a line may name, by id.
    categories: BTreeMap<i64, String>,
    /// The additional patron fields a line may name, by id.
    patron_fields: BTreeMap<i64, String>,
    /// The hold whose History this is, if it is one's.
    hold: Option<i64>,
    /// What each batch changed in the patron of the page, by its number.
    batches: BTreeMap<i64, Vec<PartChange>>,
}

/// A line about what the library chose for its catalog; empty for any other line.
fn catalog_choice(t: &I18n, what: &What) -> String {
    match what {
        What::HidFromPublic {
            rules,
            hides_emptied_records,
            exempt_categories,
        } => crate::opac_rules::said(t, *rules, *hides_emptied_records, *exempt_categories),
        What::Expects { properties } => crate::quality_rules::said(t, *properties),
        What::RecordDefaults { content, removed } => {
            crate::record_defaults::said(t, content, *removed)
        }
        What::SwitchedModule { module, on } => crate::module_pages::said(t, *module, *on),
        What::HarvestSet { done, name, left } => {
            crate::harvest_sets::said(t, *done, name, left.as_ref())
        }
        _ => String::new(),
    }
}

impl<'a> Words<'a> {
    /// The common sentences, naming no patron.
    pub(crate) fn plain(t: &'a I18n) -> Self {
        Self {
            t,
            own: None,
            patrons: BTreeMap::new(),
            amounts: BTreeMap::new(),
            statuses: Vec::new(),
            branches: BTreeMap::new(),
            courses: BTreeMap::new(),
            categories: BTreeMap::new(),
            patron_fields: BTreeMap::new(),
            hold: None,
            batches: BTreeMap::new(),
        }
    }

    /// The same words, in the History of `hold`, when the entity is one.
    pub(crate) fn about_hold(self, hold: Option<i64>) -> Self {
        Self { hold, ..self }
    }

    /// The same words, with what each batch changed in the patron.
    pub(crate) fn with_batches(self, batches: BTreeMap<i64, Vec<PartChange>>) -> Self {
        Self { batches, ..self }
    }

    /// The same words, naming these branches.
    pub(crate) fn naming_branches(self, branches: BTreeMap<i64, String>) -> Self {
        Self { branches, ..self }
    }

    /// The same words, with how much each voided credit was of.
    pub(crate) fn with_amounts(self, amounts: BTreeMap<i64, Money>) -> Self {
        Self { amounts, ..self }
    }

    /// The same words, naming these periods of courses.
    pub(crate) fn naming_courses(self, courses: BTreeMap<i64, String>) -> Self {
        Self { courses, ..self }
    }

    /// The same words, naming these patron categories.
    pub(crate) fn naming_categories(self, categories: BTreeMap<i64, String>) -> Self {
        Self { categories, ..self }
    }

    /// The same words, naming these additional patron fields.
    pub(crate) fn naming_patron_fields(self, patron_fields: BTreeMap<i64, String>) -> Self {
        Self {
            patron_fields,
            ..self
        }
    }

    /// A part that changed; an additional field by its name while the library has it.
    fn part(&self, part: &PartChange) -> TrailChange {
        let said = change(self.t, part);
        let Part::PatronField(field) = part.part else {
            return said;
        };
        match self.patron_fields.get(&field.0) {
            Some(name) => TrailChange {
                part: self.t.get_with("trail-additional-field", "name", name),
                ..said
            },
            None => said,
        }
    }

    /// An entity's own sentences first, the patrons a line may name and the status names.
    pub(crate) fn of(
        t: &'a I18n,
        own: &'static str,
        patrons: BTreeMap<i64, String>,
        statuses: Vec<StatusName>,
    ) -> Self {
        Self {
            t,
            own: Some(own),
            patrons,
            amounts: BTreeMap::new(),
            statuses,
            branches: BTreeMap::new(),
            courses: BTreeMap::new(),
            categories: BTreeMap::new(),
            patron_fields: BTreeMap::new(),
            hold: None,
            batches: BTreeMap::new(),
        }
    }

    /// The line of a logged command.
    pub(crate) fn line(&self, entry: &TrailEntry, what: What) -> TrailLine {
        let t = self.t;
        let when = entry.at.as_deref().map_or_else(
            || t.get("history-unknown-time"),
            |at| crate::patrons::logged_text(t, at),
        );
        // A registry change names what it did after its kind (history.md, section 10).
        let kind = match &what {
            What::Done { kind, .. }
            | What::Turned { kind, .. }
            | What::Named { kind, .. }
            | What::Chose { kind, .. } => kind.clone(),
            _ => entry.kind.clone(),
        };
        let by_partner = matches!(
            &what,
            What::Interlibrary(elzevir_app::interlibrary::InterlibraryCommand::Heard(_))
        );
        let (what, changes) = self.sentence(&kind, what);
        TrailLine {
            at: entry.at.clone().unwrap_or_default(),
            when,
            who: entry.actor.clone().unwrap_or_else(|| {
                t.get(if by_partner {
                    "trail-ill-heard-by"
                } else if entry.own_device {
                    "trail-own-device"
                } else {
                    "trail-no-account"
                })
            }),
            desk: entry.desk().map(|desk| self.branch(desk.0)),
            what,
            changes,
            undo: None,
            unmerge: Vec::new(),
        }
    }

    /// The key of a kind's sentence: the entity's own, else the common one, else none.
    fn key(&self, kind: &str) -> Option<String> {
        let kind = kind.replace(['.', '_'], "-");
        self.own
            .map(|own| format!("{own}{kind}"))
            .into_iter()
            .chain([format!("trail-{kind}")])
            .find(|key| self.t.has(key))
    }

    /// The sentence of a command kind; "Other change" for a kind this build has no sentence
    /// for.
    #[expect(clippy::too_many_lines, reason = "one arm for each kind of operation")]
    fn sentence(&self, kind: &str, what: What) -> (String, Vec<TrailChange>) {
        let t = self.t;
        let key = self.key(kind);
        let said = |texts: &[(&str, &str)]| {
            key.as_deref()
                .map_or_else(|| t.get("history-other"), |key| t.get_texts(key, texts))
        };
        match what {
            What::Done {
                barcode,
                patron,
                exception,
                chosen_due,
                kind,
            } => {
                let named = patron
                    .and_then(|patron| self.patrons.get(&patron).cloned())
                    .unwrap_or_else(|| t.get("trail-a-patron"));
                let sentence = said(&[
                    ("barcode", barcode.as_deref().unwrap_or("")),
                    ("patron", &named),
                ]);
                let reason = if kind == "circ.undo_checkout" {
                    "trail-undo-reason"
                } else {
                    "trail-desk-exception"
                };
                let exception = exception.map(|given| exception_text(t, reason, given));
                (done_text(t, sentence, chosen_due, exception), Vec::new())
            }
            What::Returned { barcode, date } => {
                let line = said(&[("barcode", &barcode)]);
                (line + " " + &return_date_text(t, &date), Vec::new())
            }
            What::Turned { on, .. } => (
                said(&[("state", if on { "on" } else { "off" })]),
                Vec::new(),
            ),
            What::Charged { amount, reason } => {
                (money_text(t, said(&[]), Some(amount), &reason), Vec::new())
            }
            What::Voided {
                line,
                no_money_left,
                note,
            } => {
                let said = said(&[("state", if no_money_left { "on" } else { "off" })]);
                let amount = self.amounts.get(&line.0).copied();
                (money_text(t, said, amount, &note), Vec::new())
            }
            What::ProfileSaved { permissions } => {
                let names: Vec<String> = permissions
                    .iter()
                    .map(|permission| t.get(&permission_label(*permission)))
                    .collect();
                let allows = t.get_with("trail-profile-allows", "permissions", &names.join("; "));
                (format!("{} {allows}", said(&[])), Vec::new())
            }
            What::Paid { kind, amount } => (paid_text(t, kind, amount), Vec::new()),
            What::Offline {
                act,
                barcode,
                amount,
                moment,
            } => (
                offline_text(t, act, (&barcode, amount), moment.datetime()),
                Vec::new(),
            ),
            What::Restricted { until, reason } => {
                (restricted_text(t, said(&[]), until, &reason), Vec::new())
            }
            What::Status { status, from, to } => (self.of_status(status, from, to), Vec::new()),
            What::Changed(parts) => (
                said(&[]),
                parts.iter().map(|part| self.part(part)).collect(),
            ),
            What::ChangedWhole => {
                let whole = key.as_deref().map(|key| format!("{key}-whole"));
                let whole = whole.filter(|whole| t.has(whole));
                let line = whole.map_or_else(|| said(&[]), |whole| t.get(&whole));
                (line, Vec::new())
            }
            what @ (What::HidFromPublic { .. }
            | What::Expects { .. }
            | What::RecordDefaults { .. }
            | What::SwitchedModule { .. }
            | What::HarvestSet { .. }) => (catalog_choice(t, &what), Vec::new()),
            What::Batch { number, undone, .. } => (
                said(&[("batch", &number.to_string())]),
                self.of_batch(number, undone),
            ),
            What::Cash(command) => (crate::cash::logged(t, &command), Vec::new()),
            What::Edi(command) => (crate::edi::logged(t, &command), Vec::new()),
            What::HomeDelivery(command) => (crate::home_delivery::logged(t, &command), Vec::new()),
            What::Rotation(command) => (crate::rotations::logged(t, &command), Vec::new()),
            What::Sales(command) => (crate::sales::logged(t, &command), Vec::new()),
            What::Interlibrary(command) => {
                let asked = command.asked().and_then(|id| self.courses.get(&id.0));
                let said = crate::interlibrary::logged(t, &command, asked.map(String::as_str));
                (said, Vec::new())
            }
            What::Online(command) => (crate::online_collection::logged(t, &command), Vec::new()),
            What::Courses(command) => {
                let of = command.offering().and_then(|id| self.courses.get(&id.0));
                let said = crate::courses::logged(t, &command, of.map(String::as_str));
                (said, Vec::new())
            }
            What::Named { ref kind, ref name } if kind == crate::institutional_login::OFFERED => (
                crate::institutional_login::offer_said(t, name, said),
                Vec::new(),
            ),
            What::Named { name, .. } => (said(&[("name", &name)]), Vec::new()),
            What::TemporaryPlace(change) => (crate::history::what(t, &[], &change), Vec::new()),
            What::Registered { act, name } => (registered_text(t, act, name), Vec::new()),
            what @ (What::Reports { .. }
            | What::ActiveBranch { .. }
            | What::HoldPickup { .. }
            | What::DueDateGiven { .. }
            | What::Reach { .. }
            | What::MovedInQueue { .. }
            | What::Recalled { .. }) => (self.of_place(&what), Vec::new()),
            what @ (What::Chose { .. } | What::Excepted { .. }) => {
                (self.of_choice(&what, said), Vec::new())
            }
            What::Profile {
                profile,
                changes,
                reason,
            } => {
                let key = key.as_deref().unwrap_or("history-other");
                (
                    crate::library_profile::said(t, key, profile, &reason),
                    crate::library_profile::trail(t, &changes),
                )
            }
            What::ChoseForCatalog(choice) => (
                said(&[("choices", &crate::bin_period::said(t, choice))]),
                Vec::new(),
            ),
            What::ReadPatrons {
                report,
                fields,
                how,
            } => (read_patrons(t, report, &fields, &how), Vec::new()),
            What::Delivered {
                to,
                outcome,
                fields,
            } => (delivered(t, &to, outcome, &fields), Vec::new()),
            What::Authority(edited) => (authority_edited(t, &edited), Vec::new()),
            What::AuthorityRelated {
                one,
                relation,
                other,
            } => {
                let sentence = format!("trail-authority-related-{}", relation.name());
                let names = [("one", one.as_str()), ("other", other.as_str())];
                (t.get_texts(&sentence, &names), Vec::new())
            }
        }
    }

    /// A status of an Item, before and after, by the names the library gives them.
    fn of_status(&self, status: StatusKind, from: i64, to: i64) -> String {
        let label = |number| crate::item_status::label(self.t, &self.statuses, status, number);
        self.t.get_texts(
            "trail-item-status",
            &[
                (
                    "status",
                    &self.t.get(crate::item_status::generic_key(status)),
                ),
                ("was", &label(from)),
                ("became", &label(to)),
            ],
        )
    }

    /// What a batch changed in the patron; its undoing goes the other way.
    fn of_batch(&self, number: i64, undone: bool) -> Vec<TrailChange> {
        let said = |done: &PartChange| {
            let mut done = done.clone();
            if undone {
                done.values = done.values.map(|(before, after)| (after, before));
            }
            change(self.t, &done)
        };
        let parts = self.batches.get(&number).into_iter().flatten();
        // The notices a batch copied from the category: undoing gives back the patron's own.
        parts
            .filter(|done| !undone || done.part != Part::Patron(PatronPart::CategoryNotices))
            .map(said)
            .collect()
    }

    /// A branch by its name, or by its number once it is gone.
    fn branch(&self, branch: i64) -> String {
        self.branches.get(&branch).cloned().unwrap_or_else(|| {
            self.t
                .get_with("trail-branch-number", "number", &branch.to_string())
        })
    }

    /// The line of the choices saved, or of an exception of one, with its reason; `said`
    /// puts the texts in the sentence of the command. Empty for any other line.
    fn of_choice(&self, what: &What, said: impl Fn(&[(&str, &str)]) -> String) -> String {
        let t = self.t;
        match what {
            What::Chose {
                choices, reason, ..
            } => {
                let choices = crate::circulation_choices::said_all(t, choices);
                with_reason(t, said(&[("choices", &choices)]), reason.as_deref())
            }
            What::Excepted {
                choice,
                level,
                value,
                reason,
            } => {
                let level = self.level(*level);
                let choices = crate::circulation_choices::said_all(t, &[(*choice, value.clone())]);
                let line = said(&[("level", &level), ("choices", &choices)]);
                with_reason(t, line, reason.as_deref())
            }
            _ => String::new(),
        }
    }

    /// Whom an exception of a choice is for.
    fn level(&self, level: PolicyLevel) -> String {
        let (key, name) = match level {
            PolicyLevel::Branch(id) => ("choice-level-branch", self.branch(id.0)),
            PolicyLevel::Category(id) => (
                "choice-level-category",
                self.categories
                    .get(&id.0)
                    .cloned()
                    .unwrap_or_else(|| id.0.to_string()),
            ),
        };
        self.t.get_with(key, "name", &name)
    }

    /// A line about a place: a report branch given to an account or taken back, the session's
    /// active branch changed, the reach set, a hold moved in its queue or picked up
    /// elsewhere; empty for any other line.
    fn of_place(&self, what: &What) -> String {
        let t = self.t;
        match what {
            What::Reports {
                login,
                branch,
                grant,
            } => t.get_texts(
                if *grant {
                    "trail-staff-report-branch-granted"
                } else {
                    "trail-staff-report-branch-revoked"
                },
                &[("branch", &self.branch(*branch)), ("login", login)],
            ),
            What::ActiveBranch { branch } => {
                t.get_with("trail-staff-active-branch", "branch", &self.branch(*branch))
            }
            What::DueDateGiven { day } => t.get_with(
                "trail-circ-give-due-date",
                "date",
                &crate::patrons::shown(t, *day),
            ),
            What::HoldPickup { branch } => t.get_with(
                "trail-circ-change-hold-pickup",
                "branch",
                &self.branch(*branch),
            ),
            What::Recalled { hold } => t.get(if self.hold.is_some_and(|shown| shown != *hold) {
                "trail-recalls-ask-other"
            } else {
                "trail-recalls-ask"
            }),
            What::MovedInQueue {
                hold,
                from,
                to,
                reason,
            } => t.get_texts(
                if self.hold.is_some_and(|shown| shown != *hold) {
                    "trail-circ-move-hold-other"
                } else {
                    "trail-circ-move-hold"
                },
                &[
                    ("from", &from.to_string()),
                    ("to", &to.to_string()),
                    ("reason", reason),
                ],
            ),
            What::Reach { branches: None } => t.get("trail-staff-set-reach-everywhere"),
            What::Reach {
                branches: Some(branches),
            } => {
                let names: Vec<String> = branches.iter().map(|id| self.branch(*id)).collect();
                t.get_with("trail-staff-set-reach", "branches", &names.join(", "))
            }
            _ => String::new(),
        }
    }
}

/// The result of a report that was sent to somebody, or was not.
fn delivered(t: &I18n, to: &str, outcome: Outcome, fields: &[String]) -> String {
    let how = crate::report_studio::schedules::outcome(t, outcome);
    let texts = [
        ("to", to),
        ("how", &*how),
        ("fields", &patron_labels(t, fields)),
    ];
    let key = if fields.is_empty() {
        "trail-reports-delivered"
    } else {
        "trail-reports-delivered-patrons"
    };
    t.get_texts(key, &texts)
}

/// Personal fields of patrons by their labels.
fn patron_labels(t: &I18n, fields: &[String]) -> String {
    let patron = elzevir_app::reports::model::EntityId::Patron.entity();
    let fields: Vec<_> = (fields.iter())
        .map(|name| match patron.field(name) {
            Some(field) => t.get(field.label),
            // A field of an older version.
            None => name.clone(),
        })
        .collect();
    fields.join(", ")
}

/// Personal data of patrons read in a report, by the labels of the fields.
fn read_patrons(t: &I18n, report: OpenedReport, fields: &[String], how: &ReadHow) -> String {
    let report = match report {
        OpenedReport::Own(number) => {
            t.get_with("trail-reports-run-own", "number", &number.to_string())
        }
        OpenedReport::Received => t.get("trail-reports-run-received"),
        OpenedReport::Unsaved => t.get("trail-reports-run-unsaved"),
    };
    let fields = patron_labels(t, fields);
    let texts = [("report", &*report), ("fields", &fields)];
    match how {
        ReadHow::Opened => t.get_texts("trail-reports-run-patrons", &texts),
        ReadHow::Downloaded => t.get_texts("trail-reports-run-patrons-file", &texts),
        ReadHow::Kept => t.get_texts("trail-reports-keep-patrons", &texts),
        ReadHow::SentTo(tool) => {
            // A tool of an older version has only its name.
            let tool = crate::report_studio::tool_label(tool)
                .map_or_else(|| tool.clone(), |label| t.get(label));
            let texts = [("report", &*report), ("fields", &fields), ("tool", &tool)];
            t.get_texts("trail-reports-run-patrons-sent", &texts)
        }
    }
}

pub(crate) fn change(t: &I18n, change: &PartChange) -> TrailChange {
    let blank = |text: &str| {
        if text.is_empty() {
            t.get("trail-blank")
        } else {
            text.to_owned()
        }
    };
    // A yes-or-no part keeps "on" and "off" in the trail; the screen says it in words.
    let said = |text: &str| match (change.part, text) {
        (Part::Vendor(VendorPart::Active), "on") => t.get("trail-yes"),
        (Part::Vendor(VendorPart::Active), "off") => t.get("trail-no"),
        (Part::Profile(ProfilePart::Permission(_) | ProfilePart::SecondFactor), "on") => {
            t.get("trail-yes")
        }
        (Part::Profile(ProfilePart::Permission(_) | ProfilePart::SecondFactor), "off") => {
            t.get("trail-no")
        }
        (Part::Server(part), text) => {
            crate::source_servers::part_value(t, part, text).unwrap_or_else(|| blank(text))
        }
        (Part::Provider(part), text) => {
            crate::institutional_login::part_value(t, part, text).unwrap_or_else(|| blank(text))
        }
        _ => blank(text),
    };
    TrailChange {
        part: match change.part {
            Part::Profile(ProfilePart::Permission(permission)) => {
                t.get(&permission_label(permission))
            }
            part => t.get(part_label(part)),
        },
        values: change
            .values
            .as_ref()
            .map(|(was, became)| (said(was), said(became))),
    }
}

/// The record's own label for each part.
fn part_label(part: Part) -> &'static str {
    match part {
        Part::Patron(part) => patron_part_label(part),
        Part::PatronField(_) => "trail-additional-fields",
        Part::Profile(ProfilePart::Name) => "trail-part-profile-name",
        Part::Profile(ProfilePart::Permission(_)) => "trail-part-profile-permission",
        Part::Profile(ProfilePart::SecondFactor) => "staff-profiles-second-factor",
        Part::Vendor(part) => match part {
            VendorPart::Name => "trail-part-vendor-name",
            VendorPart::Active => "trail-part-vendor-active",
            VendorPart::Notes => "trail-part-vendor-notes",
            VendorPart::Contacts => "trail-part-vendor-contacts",
            VendorPart::Purchasing => "trail-part-vendor-purchasing",
        },
        Part::Server(part) => match part {
            ServerPart::Name => "sources-name",
            ServerPart::Protocol => "sources-protocol",
            ServerPart::Records => "sources-records",
            ServerPart::Address => "sources-address",
            ServerPart::Databases => "sources-databases",
            ServerPart::Format => "sources-format",
            ServerPart::Charset => "sources-charset",
            ServerPart::Indexes => "sources-indexes",
            ServerPart::Attributes => "sources-attributes",
            ServerPart::TimeLimit => "sources-timeout-short",
            ServerPart::Country => "sources-country",
            ServerPart::Login => "sources-login",
            ServerPart::Password => "sources-password",
            ServerPart::OwnNetwork => "sources-own-network-short",
        },
        Part::Provider(part) => match part {
            ProviderPart::Name => "signin-name",
            ProviderPart::Issuer => "signin-issuer",
            ProviderPart::ClientId => "signin-client-id",
            ProviderPart::Domains => "signin-domains",
            ProviderPart::OwnNetwork => "sources-own-network-short",
            ProviderPart::Secret => "signin-secret",
        },
    }
}

/// The patron record's own label for each part.
fn patron_part_label(part: PatronPart) -> &'static str {
    match part {
        PatronPart::CardNumber => "patron-cardnumber",
        PatronPart::Surname => "patron-surname",
        PatronPart::FirstName => "patron-first-name",
        PatronPart::PreferredName => "patron-preferred-name",
        PatronPart::IdNumber => "patron-cpf",
        PatronPart::ExternalId => "patron-external-id",
        PatronPart::DateOfBirth => "patron-date-of-birth",
        PatronPart::Email => "patron-email",
        PatronPart::SecondEmail => "patron-second-email",
        PatronPart::Phone => "patron-phone",
        PatronPart::MobileNumber => "patron-mobile-number",
        PatronPart::Address => "patron-address",
        PatronPart::Branch => "patron-branch",
        PatronPart::Category => "patron-category",
        PatronPart::Enrolled => "patron-enrolled",
        PatronPart::Expires => "patron-expires",
        PatronPart::StaffNote => "patron-staff-note",
        PatronPart::ReadingHistory => "patron-reading-history",
        PatronPart::AdditionalFields => "trail-additional-fields",
        PatronPart::CategoryNotices => "trail-category-notices",
    }
}

/// What was done to a register, with the name of the row where the log has it.
fn registered_text(t: &I18n, act: Act, name: Option<String>) -> String {
    let done = t.get(match act {
        Act::Added => "trail-register-added",
        Act::Changed => "trail-register-changed",
        Act::Removed => "trail-register-removed",
        Act::Moved => "trail-register-moved",
        Act::Cancelled => "trail-register-cancelled",
    });
    match name {
        Some(name) => t.get_texts("trail-register-named", &[("act", &done), ("name", &name)]),
        None => done,
    }
}

/// What was done to what a patron owes, how much and why (history.md, section 7, item 4).
fn money_text(t: &I18n, said: String, amount: Option<Money>, reason: &str) -> String {
    let said = match amount {
        Some(amount) => t.get_texts(
            "trail-of-amount",
            &[
                ("what", &said),
                ("amount", &crate::circulation::money(t, amount)),
            ],
        ),
        None => said,
    };
    if reason.is_empty() {
        return said;
    }
    format!(
        "{said} {}",
        t.get_with("choice-reason-said", "reason", reason)
    )
}

/// The name of a permission, as the staff profiles page has it.
fn permission_label(permission: Permission) -> String {
    format!("staff-permission-{}", permission.as_str())
}

/// What was received, forgiven or charged back, and how much.
fn paid_text(t: &I18n, kind: PaymentKind, amount: Money) -> String {
    let kind = match kind {
        PaymentKind::Payment => "trail-paid-payment",
        PaymentKind::Writeoff => "trail-paid-writeoff",
        PaymentKind::Replacement => "trail-paid-replacement",
        PaymentKind::Compensation => "trail-paid-compensation",
    };
    t.get_with(kind, "amount", &crate::circulation::money(t, amount))
}

/// What a desk did while the server was out, and when (offline.md, item 29).
fn offline_text(
    t: &I18n,
    act: ActKind,
    (barcode, amount): (&str, Option<Money>),
    at: jiff::civil::DateTime,
) -> String {
    let key = match act {
        ActKind::Checkout => "trail-offline-checkout",
        ActKind::Return => "trail-offline-return",
        ActKind::Payment => "trail-offline-payment",
    };
    let amount = amount.map_or_else(String::new, |amount| crate::circulation::money(t, amount));
    let date = crate::return_when::moment(t, at);
    t.get_texts(
        key,
        &[("barcode", barcode), ("amount", &amount), ("date", &date)],
    )
}

/// The line of a restriction the staff placed or lifted, `said`: until when it holds, and why
/// (suspension.md, item 20).
fn restricted_text(
    t: &I18n,
    mut said: String,
    until: Option<jiff::civil::Date>,
    reason: &str,
) -> String {
    if let Some(until) = until {
        let day = crate::patrons::shown(t, until);
        said.push(' ');
        said.push_str(&t.get_with("trail-restricted-until", "date", &day));
    }
    if !reason.is_empty() {
        said.push(' ');
        said.push_str(&t.get_with("choice-reason-said", "reason", reason));
    }
    said
}

/// The line of a policy choice, with why when a reason was given.
fn with_reason(t: &I18n, line: String, reason: Option<&str>) -> String {
    match reason {
        Some(reason) => format!(
            "{line} {}",
            t.get_with("choice-reason-said", "reason", reason)
        ),
        None => line,
    }
}

/// A checkout's or a renewal's line, with the due date the desk asked for (checkout.md,
/// item 37) and the exception it went through.
fn done_text(
    t: &I18n,
    sentence: String,
    chosen_due: Option<jiff::civil::Date>,
    exception: Option<String>,
) -> String {
    let due = chosen_due
        .map(|due| t.get_with("trail-chosen-due", "date", &crate::patrons::shown(t, due)));
    [Some(sentence), due, exception]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words a line that went through a desk exception ends with (desk-exceptions.md,
/// item 14), or an undone checkout with why (checkout.md, item 42): the reason as it was
/// named then, what the desk wrote, and who authorized it there when that was another account
/// (item 41). `key` is the sentence, and with `-note` the one that has both.
fn exception_text(t: &I18n, key: &str, exception: DeskException) -> String {
    let authorized = exception
        .authorized_by
        .as_ref()
        .map(|by| t.get_with("trail-desk-exception-authorized", "login", &by.login));
    let reason = exception
        .reason
        .map_or_else(|| exception.note.clone(), |reason| reason.name);
    let why = if exception.note.is_empty() || reason == exception.note {
        t.get_with(key, "reason", &reason)
    } else {
        t.get_texts(
            &format!("{key}-note"),
            &[("reason", &reason), ("note", &exception.note)],
        )
    };
    match authorized {
        Some(authorized) => format!("{why} {authorized}"),
        None => why,
    }
}

/// The words the line of a check-in with a return date ends with: who gave the date, and
/// the date (check-in.md, item 26).
fn return_date_text(t: &I18n, date: &ReturnDate) -> String {
    let key = match date {
        ReturnDate::ReturnBox(_) => "trail-return-date-box",
        ReturnDate::Terminal(_) => "trail-return-date-terminal",
        ReturnDate::Given(_) => "trail-return-date-given",
    };
    let at = date.moment().datetime();
    t.get_with(key, "date", &crate::return_when::moment(t, at))
}

/// What an edit of an authority left: its heading, search-only terms and own identifiers
/// (authorities.md, items 62 and 72).
fn authority_edited(t: &I18n, edited: &AuthorityEdited) -> String {
    let mut said = Vec::new();
    if let Some(became) = &edited.became {
        said.push(match &edited.was {
            Some(was) => t.get_texts("trail-heading-changed", &[("was", was), ("became", became)]),
            None => t.get_with("trail-heading-set", "became", became),
        });
    }
    for (values, key, none) in [
        (
            &edited.terms,
            "trail-search-terms",
            "trail-search-terms-none",
        ),
        (
            &edited.identifiers,
            "trail-identifiers",
            "trail-identifiers-none",
        ),
    ] {
        if let Some(values) = values {
            said.push(if values.is_empty() {
                t.get(none)
            } else {
                t.get_with(key, "values", &values.join("; "))
            });
        }
    }
    if let Some(text) = &edited.text {
        said.extend(authority_text(t, text));
    }
    said.join(". ")
}

/// What the library wrote of an authority: each field with what it holds
/// (authorities.md, item 114).
fn authority_text(t: &I18n, text: &AuthorityText) -> Vec<String> {
    let line = |label: &str, values: &[&str]| {
        (!values.is_empty()).then(|| {
            let values = values.join("; ");
            let name = t.get(label);
            t.get_texts(
                "trail-authority-text",
                &[("name", &name), ("values", &values)],
            )
        })
    };
    let variants: Vec<&str> = text.variants.iter().map(String::as_str).collect();
    let notes = AuthorityNoteKind::ALL.into_iter().filter_map(|kind| {
        let written: Vec<&str> = text
            .notes
            .iter()
            .filter(|note| note.kind == kind)
            .map(|note| note.text.as_str())
            .collect();
        line(&crate::authority_page::note_keys(kind).0, &written)
    });
    let said: Vec<String> = line("authority-page-variants", &variants)
        .into_iter()
        .chain(notes)
        .collect();
    if said.is_empty() {
        vec![t.get("trail-authority-text-none")]
    } else {
        said
    }
}
