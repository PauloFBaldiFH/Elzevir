// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of an operator as the assistant finds and opens them
//! (docs/specs/interface/assistant.md, sections 5.16 to 5.19). It lists what the pages of
//! the Studio list, and never runs or saves a report.

use elzevir_app::assistant::guide::Place;
use elzevir_app::assistant::{
    ReportAsk, ReportEntry, ReportField, ReportId, ReportLink, ReportLook, ReportPrepared,
    ReportRows, ReportShape, ReportShelf, ReportShown,
};
use elzevir_app::modules::ModuleSwitches;
use elzevir_app::reports::compiler::Given;
use elzevir_app::reports::definition::{self, Checked, Choice, Show};
use elzevir_app::reports::model::EntityId;
use elzevir_app::reports::ready::READY;
use elzevir_app::reports::studio::Draft;
use elzevir_app::reports::{ReportError, ReportReader};
use elzevir_app::staff::{Permission, StaffIdentity};
use elzevir_web_templates::{AssistantNewReport, AssistantReport, I18n};

use super::editor::BLANK;
use super::questions::{self, Saved};
use super::{lines, vocabulary};
use crate::circulation::money;
use crate::patrons::shown as shown_day;

/// The reports of who asks.
pub(crate) struct Shelf<'a> {
    pub(crate) t: &'a I18n,
    pub(crate) reader: &'a dyn ReportReader,
    pub(crate) identity: &'a StaffIdentity,
    /// The modules the library has: the fields of the others are not offered.
    pub(crate) modules: ModuleSwitches,
}

impl Shelf<'_> {
    fn sql(&self) -> bool {
        self.identity.can(Permission::ReportSql)
    }

    fn entry(&self, id: ReportId, name: String) -> ReportEntry {
        let href = match id {
            // This page goes on to the one that runs the report, when that is another.
            ReportId::Own(id) => format!("/equipe/relatorios/estudio?id={id}"),
            ReportId::Received { id, revision } => Saved::Received(id, revision).address(),
            ReportId::Ready(_) => "/equipe/relatorios/estudio/modelos#studio-ready".to_owned(),
        };
        let area = self.t.get("studio-title");
        ReportEntry {
            id,
            place: Place { name, area, href },
        }
    }

    fn look_at(&self, draft: &Draft) -> Result<ReportLook, ReportError> {
        if !questions::runs_here(draft) {
            return Ok(ReportLook::OwnPage);
        }
        match definition::open(&draft.body) {
            Ok(report) => Ok(ReportLook::Asks(self.shape(&report)?)),
            Err(_) => Ok(ReportLook::OwnPage),
        }
    }
}

impl ReportShelf for Shelf<'_> {
    fn reports(&self) -> Result<Vec<ReportEntry>, ReportError> {
        let own = self.reader.library(self.identity.id, self.sql())?;
        let received = self.reader.received(self.identity.id)?;
        let own = (own.into_iter()).map(|one| self.entry(ReportId::Own(one.0), one.1));
        let received = received
            .into_iter()
            .map(|(id, name, revision)| self.entry(ReportId::Received { id, revision }, name));
        let ready = (READY.iter())
            .filter(|one| (one.group.module()).is_none_or(|module| self.modules.is_on(module)))
            .map(|one| self.entry(ReportId::Ready(one), self.t.get(one.title)));
        Ok(own.chain(received).chain(ready).collect())
    }

    fn look(&self, report: ReportId) -> Result<Option<ReportLook>, ReportError> {
        let operator = self.identity.id;
        let draft = match report {
            ReportId::Own(id) => self.reader.draft(operator, id, self.sql())?,
            ReportId::Received { id, revision } => {
                self.reader.received_draft(operator, id, revision)?
            }
            ReportId::Ready(ready) => {
                let report = definition::open(ready.definition)
                    .map_err(|error| ReportError(error.to_string()))?;
                return Ok(Some(ReportLook::Asks(self.shape(&report)?)));
            }
        };
        draft.map(|draft| self.look_at(&draft)).transpose()
    }

    fn has(&self, id: EntityId) -> bool {
        (id.module()).is_none_or(|module| self.modules.is_on(module))
    }

    fn rows(&self, id: EntityId) -> Result<ReportRows, ReportError> {
        let (t, entity) = (self.t, id.entity());
        let may = &self.identity.permissions;
        let fields: Vec<_> = (entity.fields.iter())
            .filter(|field| vocabulary::visible(field, may, &self.modules))
            .collect();
        let choices: Vec<_> = (fields.iter())
            .filter_map(|field| Choice::of(id, field.kind))
            .collect();
        let mut lists = vocabulary::lists(t, self.reader, &choices)?.into_iter();
        let fields = (fields.into_iter())
            .map(|field| ReportField {
                name: field.name,
                label: t.get(field.label),
                kind: field.kind,
                optional: field.optional,
                offered: Choice::of(id, field.kind).and_then(|_| lists.next()),
            })
            .collect();
        let link = |name, label, to| ReportLink {
            name,
            label: t.get(label),
            to,
        };
        Ok(ReportRows {
            rows: t.get(entity.label),
            fields,
            leads_to: (entity.relations.iter())
                .filter(|one| vocabulary::opens(one.target, may, &self.modules))
                .map(|one| link(one.name, one.label, one.target))
                .collect(),
            lists: (entity.many.iter())
                .filter(|one| vocabulary::opens(one.target, may, &self.modules))
                .map(|one| link(one.name, one.label, one.target))
                .collect(),
        })
    }

    fn shape(&self, report: &Checked) -> Result<ReportShape, ReportError> {
        let t = self.t;
        let may = &self.identity.permissions;
        let lists = (self.reader).list_choices(questions::lists_of(report, may))?;
        let offers = questions::offers(t, report, lists, may);
        let questions = (report.questions().zip(offers))
            .map(|((question, asked), offered)| {
                let about = questions::label(t, asked);
                ReportAsk {
                    field: questions::field_of(question),
                    title: question.title.clone().unwrap_or_else(|| about.clone()),
                    about,
                    asked,
                    offered,
                }
            })
            .collect();
        let definition = report.definition();
        Ok(ReportShape {
            rows: t.get(definition.entity.entity().label),
            adds_up: matches!(definition.show, Show::Summary(_)),
            fields: lines::fields(t, report),
            questions,
        })
    }
}

/// The card of a report, whose button opens it with the answers filled in.
pub(crate) fn card(t: &I18n, report: &ReportShown) -> AssistantReport {
    let mut fields = Vec::new();
    let mut asks = Vec::with_capacity(report.questions.len());
    for question in &report.questions {
        let typed: Vec<String> = (question.values.iter())
            .map(|(given, _)| match given {
                Given::Text(text) => text.clone(),
                Given::Number(number) => number.to_string(),
                Given::Day(day) => day.to_string(),
                Given::Amount(amount) => money(t, *amount),
            })
            .collect();
        let said: Vec<String> = (question.values.iter().zip(&typed))
            .map(|((given, name), typed)| match (given, name) {
                (_, Some(name)) => name.clone(),
                (Given::Day(day), None) => shown_day(t, *day),
                (_, None) => typed.clone(),
            })
            .collect();
        asks.push((
            question.title.clone(),
            (!said.is_empty()).then(|| said.join("; ")),
        ));
        // The page takes a list that is typed as one field with a line for each value.
        if question.values.iter().any(|(_, name)| name.is_some()) {
            fields.extend(typed.into_iter().map(|one| (question.field.clone(), one)));
        } else if !typed.is_empty() {
            fields.push((question.field.clone(), typed.join("\n")));
        }
    }
    let fills = match report.id {
        ReportId::Own(id) => Some(Saved::Own(id).address()),
        ReportId::Received { id, revision } => Some(Saved::Received(id, revision).address()),
        ReportId::Ready(_) => None,
    };
    let whose = match report.id {
        ReportId::Own(_) => "assistant-report-own",
        ReportId::Received { .. } => "assistant-report-received",
        ReportId::Ready(_) => "assistant-report-ready",
    };
    AssistantReport {
        name: report.place.name.clone(),
        whose: t.get(whose),
        href: report.place.href.clone(),
        action: fills.filter(|_| !fields.is_empty()),
        fields,
        asks,
    }
}

/// The card of a new report, whose button opens it in the editor.
pub(crate) fn new_card(t: &I18n, report: &ReportPrepared) -> AssistantNewReport {
    let rows = if report.adds_up {
        "assistant-new-report-adds"
    } else {
        "assistant-new-report-lists"
    };
    AssistantNewReport {
        name: report.name.clone(),
        rows: t.get_texts(rows, &[("rows", &report.rows)]),
        shows: report.fields.clone(),
        asks: report.questions.clone(),
        definition: report.definition.clone(),
        action: BLANK,
    }
}
