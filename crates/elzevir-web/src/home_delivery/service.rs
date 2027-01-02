// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library keeps of one patron who gets books at home, and the visits to them
//! (docs/specs/circulation/home-delivery.md, items 3 to 12).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::home_delivery::{
    Helper, HomeDeliveryCommand, HomeDeliveryError, HomeDeliveryOutput, HomeDeliveryRefusal,
    Person, Plan, Service, Visit, VisitDetails, VisitId,
};
use elzevir_app::patrons::{PatronCommand, PatronDeskError};
use elzevir_domain::home_delivery::{DayPart, next_visit, weekday};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    BarBranch, EdiChoice, HomeDeliveryPatronPage, HomePlan, HomeService, HomeVisit, I18n, Notice,
};
use jiff::civil::Date;

use super::{PATH, Port, failed, keeps, opened, with, words};
use crate::AppState;
use crate::after_post::record_page;
use crate::cash::{answered, go, notice};
use crate::circulation::{ok, refused};
use crate::patron_trail::TrailQuery;
use crate::patrons::{sees_patrons, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The address of a patron's page in the service.
pub(crate) fn address(patron: PatronId) -> String {
    format!("{}/entrega-em-casa", record_page(patron))
}

/// Whether the patron's record leads to the page (item 2).
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    keeps(state, session)
}

/// What a person sent.
#[derive(Debug, Default)]
pub(super) struct Typed {
    csrf: String,
    act: String,
    row_version: i64,
    weekday: i8,
    weeks: String,
    texts: [String; 4],
    agreed: bool,
    visit: Option<i64>,
    day: String,
    part: String,
    chooser: Option<PatronId>,
    deliverer: Option<PatronId>,
}

impl Typed {
    /// The form; `None` when it is none of this page.
    fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self::default();
        let helper = |value: &str| match value {
            "" => Some(None),
            number => number.parse().ok().map(|number| Some(PatronId(number))),
        };
        for (name, value) in fields {
            let [materials, subjects, authors, note] = &mut typed.texts;
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "acao" => typed.act = value,
                "versao" => typed.row_version = value.parse().ok()?,
                "dia" => typed.weekday = value.parse().ok()?,
                "semanas" => typed.weeks = value,
                "materiais" => *materials = value,
                "assuntos" => *subjects = value,
                "autores" => *authors = value,
                "observacao" => *note = value,
                "concorda" => typed.agreed = true,
                "visita" => typed.visit = Some(value.parse().ok()?),
                "data" => typed.day = value,
                "parte" => typed.part = value,
                "escolhe" => typed.chooser = helper(&value)?,
                "leva" => typed.deliverer = helper(&value)?,
                _ => return None,
            }
        }
        Some(typed)
    }

    fn plan(&self) -> Result<Plan, HomeDeliveryRefusal> {
        let [materials, subjects, authors, note] = self.texts.clone();
        let weeks = self.weeks.trim().parse();
        Ok(Plan {
            weekday: (self.weekday != 0).then_some(self.weekday),
            weeks: weeks.map_err(|_| HomeDeliveryRefusal::BadWeeks)?,
            materials,
            subjects,
            authors,
            note,
        })
    }

    fn visit(&self) -> Result<VisitDetails, HomeDeliveryRefusal> {
        let day = self.day.trim().parse();
        Ok(VisitDetails {
            day: day.map_err(|_| HomeDeliveryRefusal::BadDate)?,
            part: self.part.clone(),
            chooser: self.chooser,
            deliverer: self.deliverer,
        })
    }

    /// What the form asks; `None` for an act it does not have.
    fn command(
        &self,
        patron: PatronId,
    ) -> Option<Result<HomeDeliveryCommand, HomeDeliveryRefusal>> {
        let row_version = self.row_version;
        Some(match (self.act.as_str(), self.visit.map(VisitId)) {
            ("entrar", None) => self.plan().map(|plan| HomeDeliveryCommand::Join {
                patron,
                plan,
                agreed: self.agreed,
            }),
            ("salvar", None) => self.plan().map(|plan| HomeDeliveryCommand::Change {
                patron,
                row_version,
                plan,
            }),
            ("concordou", None) => Ok(HomeDeliveryCommand::Agree {
                patron,
                row_version,
            }),
            ("encerrar", None) => Ok(HomeDeliveryCommand::End {
                patron,
                row_version,
            }),
            ("nova-visita", None) => self
                .visit()
                .map(|visit| HomeDeliveryCommand::AddVisit { patron, visit }),
            ("mudar-visita", Some(id)) => {
                self.visit().map(|visit| HomeDeliveryCommand::ChangeVisit {
                    patron,
                    id,
                    row_version,
                    visit,
                })
            }
            ("tirar-visita", Some(id)) => Ok(HomeDeliveryCommand::RemoveVisit {
                patron,
                id,
                row_version,
            }),
            _ => return None,
        })
    }

    /// Whether the plan was typed, and not a visit.
    fn is_plan(&self) -> bool {
        matches!(self.act.as_str(), "entrar" | "salvar")
    }

    /// Whether a visit was typed.
    fn is_visit(&self) -> bool {
        matches!(self.act.as_str(), "nova-visita" | "mudar-visita")
    }
}

/// The name of the patron, when they are on file and the account works with their branch. The
/// opening of the record is logged, as on every page of it.
async fn named(
    state: &AppState,
    session: &ActiveSession,
    patron: PatronId,
) -> Result<String, StatusCode> {
    let desk = state.patrons.clone().ok_or(StatusCode::NOT_FOUND)?;
    let (actor, logs) = (session.identity.id, sees_patrons(session));
    let read = tokio::task::spawn_blocking(move || -> Result<_, PatronDeskError> {
        if desk.out_of_sight(actor, patron)?.is_some() {
            return Ok(Err(StatusCode::FORBIDDEN));
        }
        let Some(found) = desk.patron(patron)? else {
            return Ok(Err(StatusCode::NOT_FOUND));
        };
        if logs {
            desk.apply(actor, PatronCommand::View(patron))?;
        }
        let given = found.fields.preferred_name.or(found.fields.first_name);
        let name = format!("{} {}", given.unwrap_or_default(), found.fields.surname);
        Ok(Ok(name.trim().to_owned()))
    });
    match read.await {
        Ok(Ok(named)) => named,
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// `GET /equipe/leitores/{id}/entrega-em-casa`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let patron = PatronId(id);
    let said = notice(&state, &headers, &session, &address(patron));
    page(&state, (&session, &port), patron, (said, None)).await
}

/// The page, with what was typed and refused.
async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    patron: PatronId,
    (notice, typed): (Option<Notice>, Option<Typed>),
) -> Response {
    let name = match named(state, session, patron).await {
        Ok(name) => name,
        Err(status) => return status.into_response(),
    };
    let (actor, day) = (session.identity.id, today(state));
    let read = with(port, move |port| {
        Ok((port.service(patron, day)?, port.helpers(actor, day)?))
    });
    let (kept, helpers) = match read.await {
        Ok(read) => read,
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    let refused = typed.is_some();
    let Some(policy) = crate::patron_form_rules::policy(state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let months = policy.consent_months().value.max(1);
    let page = HomeDeliveryPatronPage {
        t,
        csrf: &session.csrf,
        action: address(patron),
        name,
        record: sees_patrons(session).then(|| record_page(patron)),
        notice,
        kept_for: t.get_numbers("at-home-kept-for", &[("months", u64::from(months))]),
        plan: plan(
            t,
            kept.as_ref(),
            typed.as_ref().filter(|typed| typed.is_plan()),
        ),
        service: kept.map(|kept| {
            let typed = typed.as_ref().filter(|typed| typed.is_visit());
            of_service(t, &kept, (&helpers, day), typed)
        }),
    };
    answered(&page, refused)
}

/// The plan as it is kept, or as it was typed.
fn plan(t: &I18n, kept: Option<&Service>, typed: Option<&Typed>) -> HomePlan {
    let shown = match (typed, kept) {
        (Some(typed), _) => {
            let [materials, subjects, authors, note] = typed.texts.clone();
            HomePlan {
                weeks: typed.weeks.clone(),
                materials,
                subjects,
                authors,
                note,
                ..HomePlan::default()
            }
        }
        (None, Some(Service { plan, .. })) => HomePlan {
            weeks: plan.weeks.to_string(),
            materials: plan.materials.clone(),
            subjects: plan.subjects.clone(),
            authors: plan.authors.clone(),
            note: plan.note.clone(),
            ..HomePlan::default()
        },
        (None, None) => HomePlan {
            weeks: "1".to_owned(),
            ..HomePlan::default()
        },
    };
    let chosen = typed
        .map(|typed| typed.weekday)
        .or_else(|| kept.and_then(|kept| kept.plan.weekday))
        .unwrap_or_default();
    let days = (1..=7).filter_map(|number| {
        Some(BarBranch {
            id: i64::from(number),
            name: words::weekday(t, weekday(number)?),
            selected: number == chosen,
        })
    });
    let any = BarBranch {
        id: 0,
        name: t.get("at-home-any-day"),
        selected: chosen == 0,
    };
    HomePlan {
        days: std::iter::once(any).chain(days).collect(),
        warns: typed.is_some(),
        ..shown
    }
}

/// What a patron in the service has besides the plan.
fn of_service(
    t: &I18n,
    kept: &Service,
    (helpers, today): (&[Helper], Date),
    typed: Option<&Typed>,
) -> HomeService {
    let until = shown(t, kept.until);
    let agreement = kept.agreed_on.map_or_else(
        || t.get_with("at-home-to-ask", "day", &until),
        |agreed| {
            let agreed = shown(t, agreed);
            t.get_texts(
                "at-home-agreed-on",
                &[("agreed", &agreed), ("until", &until)],
            )
        },
    );
    let last = kept.visits.iter().map(|visit| visit.day).max();
    let next = next_visit(kept.plan.day(), kept.plan.frequency(), last, today);
    let typed_for = |id: Option<i64>| typed.filter(|typed| typed.visit == id);
    HomeService {
        row_version: kept.row_version,
        agreement,
        to_ask: kept.agreed_on.is_none(),
        visits: (kept.visits.iter())
            .map(|visit| HomeVisit {
                id: Some(visit.id.0),
                row_version: visit.row_version,
                name: words::when(t, visit.day, visit.part),
                helped: helped(t, visit),
                ..fields(t, helpers, &details(visit), typed_for(Some(visit.id.0)))
            })
            .collect(),
        new_visit: kept.agreed_on.is_some().then(|| {
            let suggested = VisitDetails {
                day: next,
                part: DayPart::Morning.name().to_owned(),
                chooser: None,
                deliverer: None,
            };
            fields(t, helpers, &suggested, typed_for(None))
        }),
    }
}

fn details(visit: &Visit) -> VisitDetails {
    let id = |person: &Option<Person>| person.as_ref().map(|person| person.patron);
    VisitDetails {
        day: visit.day,
        part: visit.part.name().to_owned(),
        chooser: id(&visit.chooser),
        deliverer: id(&visit.deliverer),
    }
}

/// Who chooses and who takes, in words.
fn helped(t: &I18n, visit: &Visit) -> String {
    let (chooser, deliverer) = (
        words::person(t, visit.chooser.as_ref()),
        words::person(t, visit.deliverer.as_ref()),
    );
    t.get_texts(
        "at-home-visit-helped",
        &[("chooser", &chooser), ("deliverer", &deliverer)],
    )
}

/// The fields of a visit as it is kept, or as it was typed.
fn fields(t: &I18n, helpers: &[Helper], kept: &VisitDetails, typed: Option<&Typed>) -> HomeVisit {
    let part = typed.map_or(kept.part.as_str(), |typed| typed.part.as_str());
    let (chooser, deliverer) = typed.map_or((kept.chooser, kept.deliverer), |typed| {
        (typed.chooser, typed.deliverer)
    });
    let of = |helps: fn(&Helper) -> bool, chosen: Option<PatronId>| {
        (helpers.iter().filter(|one| helps(one)))
            .map(|one| BarBranch {
                id: one.person.patron.0,
                name: one.person.name.clone(),
                selected: Some(one.person.patron) == chosen,
            })
            .collect()
    };
    HomeVisit {
        day: typed.map_or_else(|| kept.day.to_string(), |typed| typed.day.clone()),
        parts: (DayPart::ALL.into_iter())
            .map(|one| EdiChoice {
                value: one.name(),
                name: words::part(t, one),
                selected: one.name() == part,
            })
            .collect(),
        choosers: of(|one| one.chooses, chooser),
        deliverers: of(|one| one.delivers, deliverer),
        warns: typed.is_some(),
        ..HomeVisit::default()
    }
}

/// `POST /equipe/leitores/{id}/entrega-em-casa`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(sent): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::read(sent) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = PatronId(id);
    let Some(command) = typed.command(patron) else {
        return (StatusCode::BAD_REQUEST, "unknown action").into_response();
    };
    let actor = session.identity.id;
    let done = match command {
        Ok(command) => with(&port, move |port| port.change_home_delivery(actor, command)).await,
        Err(refusal) => Err(refusal.into()),
    };
    let t = &state.inner.i18n;
    match done {
        Ok(HomeDeliveryOutput::Ended { visits, .. }) => {
            let said = ok(t.get_numbers("at-home-ended", &[("visits", visits)]));
            go(&state, (&headers, &session), PATH, said)
        }
        Ok(_) => {
            let said = ok(t.get(match typed.act.as_str() {
                "entrar" => "at-home-joined",
                "concordou" => "at-home-agreement-kept",
                "nova-visita" => "at-home-visit-added",
                "tirar-visita" => "at-home-visit-removed",
                _ => "at-home-saved",
            }));
            go(&state, (&headers, &session), &address(patron), said)
        }
        Err(HomeDeliveryError::Refused(refusal)) => {
            let said = Some(refused(words::said(t, refusal)));
            page(&state, (&session, &port), patron, (said, Some(typed))).await
        }
        Err(error) => failed(&error),
    }
}

/// `GET /equipe/leitores/{id}/entrega-em-casa/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let session = match opened(&state, &headers) {
        Ok((session, _)) => session,
        Err(response) => return *response,
    };
    if let Err(status) = named(&state, &session, PatronId(id)).await {
        return status.into_response();
    }
    crate::entity_trail::of_home_delivery(&state, &headers, id, &query).await
}
