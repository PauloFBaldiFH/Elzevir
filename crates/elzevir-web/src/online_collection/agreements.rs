// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/acervo-online/acordos`: the agreements about electronic resources
//! (docs/specs/acquisitions/electronic-resources.md, section 3).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::online_collection::agreements::{
    Agreement, AgreementCommand, AgreementDetails, AgreementId, AgreementQuery, AgreementRefusal,
    Allowed, MAX_AT_ONCE, MAX_REASON_CHARS, Period, PersonRole, RelatedAgreement, RelationKind,
    Terms, TermsKind, TermsRole,
};
use elzevir_app::online_collection::packages::{Package, PackageQuery};
use elzevir_app::online_collection::{
    MAX_ADDRESS_CHARS, MAX_NAME_CHARS, MAX_NOTE_CHARS, MAX_TEXT_CHARS, OnlineCommand, OnlineError,
    OnlineOutput, OnlineRefusal,
};
use elzevir_app::purchase_files::FileOwner;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{ContractId, StoredContract, VendorId};
use elzevir_domain::acquisitions::agreement::{
    AgreementState, PeriodDays, RenewalIntent, agreement_warnings,
};
use elzevir_web_templates::{
    I18n, Notice, OnlineFormPage, OnlineInput, OnlineListPage, OnlineMore, OnlineRow, OnlineSaid,
    OnlineSection,
};

use super::forms::{Said as _, Typed, Unread, numbered, vendors, words};
use super::words::said_of_agreement;
use super::{AGREEMENTS, Asked, PACKAGES, Port, counted, failed, found, go, notice, opened, with};
use crate::circulation::{ok, refused};
use crate::patron_trail::TrailQuery;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const NEEDED: [Permission; 1] = [Permission::OnlineAgreements];

/// The lists of the form, each with the fields that are always filled in.
const PERIODS: (&str, &[&str]) = ("periodo", &["contrato"]);
const TERMS: (&str, &[&str]) = (
    "termo",
    &[
        "tipo",
        "papel",
        "emprestimo",
        "fora",
        "impressao",
        "visitante",
    ],
);
const PEOPLE: (&str, &[&str]) = ("pessoa", &["papel"]);
const RELATED: (&str, &[&str]) = ("relacao", &["tipo"]);

/// The page of an agreement.
pub(super) fn address(id: AgreementId) -> String {
    format!("{AGREEMENTS}/{}", id.0)
}

/// `GET /equipe/acervo-online/acordos`.
pub(super) async fn all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let query = AgreementQuery {
        words: asked.words(),
        state: AgreementState::named(&asked.estado),
        offset: asked.offset(),
    };
    let read = match with(&port, move |port| port.agreements(&query)).await {
        Ok(read) => read,
        Err(error) => return failed(&error, &NEEDED),
    };
    let t = &state.inner.i18n;
    let mut filter = Typed::default();
    filter.put("estado", asked.estado.clone());
    let mut states = words(
        t,
        "online-state",
        &AgreementState::ALL,
        AgreementState::name,
    );
    if let OnlineInput::Choice(options) = &mut states {
        options.insert(0, super::words::any(t));
    }
    let (previous, next) = asked.around(AGREEMENTS, read.total);
    render(&OnlineListPage {
        t,
        url: AGREEMENTS.to_owned(),
        back: super::to_home(t),
        warning: None,
        act: None,
        notice: notice(&state, &headers, &session, AGREEMENTS),
        title: t.get("online-agreements"),
        hint: t.get("online-agreements-hint"),
        asked: asked.words(),
        filters: vec![filter.field(t, "estado", "online-state", states)],
        new: Some(OnlineSaid {
            href: Some(format!("{AGREEMENTS}/novo")),
            text: t.get("online-agreement-new"),
        }),
        total: counted(t, "online-agreements-total", read.total),
        order: t.get("online-order-name"),
        columns: ["online-vendor", "online-state", "online-ends-on"]
            .map(|key| t.get(key))
            .to_vec(),
        rows: read
            .lines
            .into_iter()
            .map(|line| OnlineRow {
                href: address(line.id),
                name: line.name,
                cells: vec![
                    line.vendor.unwrap_or_default(),
                    t.get(&format!("online-state-{}", line.state.name())),
                    line.ends_on
                        .map_or_else(String::new, |day| super::words::day(t, day)),
                ],
            })
            .collect(),
        none: t.get("online-agreements-none"),
        previous,
        next,
    })
}

/// `GET /equipe/acervo-online/acordos/novo`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let form = Shown {
        typed: values(&AgreementDetails::default()),
        ..Shown::default()
    };
    page(&state, &session, &port, None, form).await
}

/// `GET /equipe/acervo-online/acordos/{agreement}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = AgreementId(number);
    let kept = match found(with(&port, move |port| port.agreement(id)).await) {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let form = Shown {
        typed: values(&kept.details),
        notice: notice(&state, &headers, &session, &address(id)),
        ..Shown::default()
    };
    page(&state, &session, &port, Some(kept), form).await
}

/// `GET /equipe/acervo-online/acordos/{agreement}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    crate::entity_trail::of_online_agreement(&state, &headers, number, &query).await
}

/// What the form shows, and how.
#[derive(Default)]
struct Shown {
    typed: Typed,
    notice: Option<Notice>,
    /// Whether it holds what was typed and not saved.
    warns: bool,
    /// The list that gets the focus on its new line.
    more: Option<String>,
}

/// The form of an agreement as kept.
fn values(details: &AgreementDetails) -> Typed {
    let mut form = Typed::default();
    form.put("nome", &details.name);
    form.put("fornecedor", number(details.vendor.map(|vendor| vendor.0)));
    form.put("descricao", &details.description);
    form.put("estado", details.state.name());
    form.put("motivo", &details.closed_because);
    form.put("intencao", details.intent.name());
    form.tick("perpetuo", details.is_perpetual);
    form.put("nota", &details.note);
    for (n, period) in (1..).zip(&details.periods) {
        let mut put = |field: &str, value: String| form.put(format!("periodo-{n}-{field}"), value);
        put("inicio", period.days.start.to_string());
        put("fim", day(period.days.end));
        put("aviso", day(period.days.notice_by));
        put(
            "contrato",
            number(period.contract.map(|contract| contract.0)),
        );
        put("nota", period.note.clone());
    }
    for (n, terms) in (1..).zip(&details.terms) {
        let mut put = |field: &str, value: String| form.put(format!("termo-{n}-{field}"), value);
        put("nome", terms.name.clone());
        put("tipo", terms.kind.name().to_owned());
        put("papel", terms.role.name().to_owned());
        put("inicio", day(terms.start));
        put("fim", day(terms.end));
        put("emprestimo", terms.interlibrary_loan.name().to_owned());
        put("fora", terms.remote_access.name().to_owned());
        put("impressao", terms.printing.name().to_owned());
        put("visitante", terms.visitors.name().to_owned());
        put("juntas", number(terms.at_once.map(i64::from)));
        put("endereco", terms.address.clone());
        put("papel_onde", terms.paper_at.clone());
        put("nota", terms.note.clone());
    }
    for (n, (person, role)) in (1..).zip(&details.people) {
        form.put(format!("pessoa-{n}-quem"), person.0.to_string());
        form.put(format!("pessoa-{n}-papel"), role.name());
    }
    for (n, (other, kind)) in (1..).zip(&details.related) {
        form.put(format!("relacao-{n}-acordo"), other.0.to_string());
        form.put(format!("relacao-{n}-tipo"), kind.name());
    }
    form
}

fn number(number: Option<i64>) -> String {
    number.map_or_else(String::new, |number| number.to_string())
}

fn day(day: Option<jiff::civil::Date>) -> String {
    day.map_or_else(String::new, |day| day.to_string())
}

/// What the form says of the agreement.
fn details(form: &Typed) -> Result<AgreementDetails, Unread> {
    Ok(AgreementDetails {
        name: form.text("nome"),
        vendor: form.number("fornecedor", "online-vendor")?.map(VendorId),
        description: form.text("descricao"),
        state: form.word("estado", "online-state", AgreementState::named)?,
        closed_because: form.text("motivo"),
        intent: form.word("intencao", "online-intent", RenewalIntent::named)?,
        is_perpetual: form.is_ticked("perpetuo"),
        note: form.text("nota"),
        periods: form
            .lines(PERIODS.0, PERIODS.1)
            .into_iter()
            .map(|n| period(form, n))
            .collect::<Result<_, _>>()?,
        terms: form
            .lines(TERMS.0, TERMS.1)
            .into_iter()
            .map(|n| terms(form, n))
            .collect::<Result<_, _>>()?,
        people: form
            .lines(PEOPLE.0, PEOPLE.1)
            .into_iter()
            .map(|n| {
                let who: Option<i64> = form.number(&format!("pessoa-{n}-quem"), "online-person")?;
                let role = form.word(
                    &format!("pessoa-{n}-papel"),
                    "online-person-role",
                    PersonRole::named,
                )?;
                Ok((StaffId(who.ok_or(Unread("online-person"))?), role))
            })
            .collect::<Result<_, _>>()?,
        related: form
            .lines(RELATED.0, RELATED.1)
            .into_iter()
            .map(|n| {
                let other: Option<i64> =
                    form.number(&format!("relacao-{n}-acordo"), "online-agreement")?;
                let kind = form.word(
                    &format!("relacao-{n}-tipo"),
                    "online-relation",
                    RelationKind::named,
                )?;
                Ok((AgreementId(other.ok_or(Unread("online-agreement"))?), kind))
            })
            .collect::<Result<_, _>>()?,
    })
}

fn period(form: &Typed, n: usize) -> Result<Period, Unread> {
    let at = |field: &str| format!("periodo-{n}-{field}");
    let start = form.day(&at("inicio"), "online-first-day")?;
    Ok(Period {
        days: PeriodDays {
            start: start.ok_or(Unread("online-first-day"))?,
            end: form.day(&at("fim"), "online-last-day")?,
            notice_by: form.day(&at("aviso"), "online-notice-day")?,
        },
        contract: form
            .number(&at("contrato"), "online-contract")?
            .map(ContractId),
        note: form.text(&at("nota")),
    })
}

fn terms(form: &Typed, n: usize) -> Result<Terms, Unread> {
    let at = |field: &str| format!("termo-{n}-{field}");
    let allowed = |field: &str, label| form.word(&at(field), label, Allowed::named);
    Ok(Terms {
        name: form.text(&at("nome")),
        kind: form.word(&at("tipo"), "online-terms-kind", TermsKind::named)?,
        role: form.word(&at("papel"), "online-terms-role", TermsRole::named)?,
        start: form.day(&at("inicio"), "online-first-day")?,
        end: form.day(&at("fim"), "online-last-day")?,
        interlibrary_loan: allowed("emprestimo", "online-terms-loan")?,
        remote_access: allowed("fora", "online-terms-remote")?,
        printing: allowed("impressao", "online-terms-printing")?,
        visitors: allowed("visitante", "online-terms-visitors")?,
        at_once: form.number(&at("juntas"), "online-terms-at-once")?,
        address: form.text(&at("endereco")),
        paper_at: form.text(&at("papel_onde")),
        note: form.text(&at("nota")),
    })
}

/// What the form offers to choose from.
struct Offered {
    vendors: OnlineInput,
    contracts: Vec<StoredContract>,
    people: Vec<(i64, String)>,
    agreements: Vec<(AgreementId, String)>,
}

async fn offered(
    state: &AppState,
    port: &Port,
    kept: Option<&Agreement>,
) -> Result<Offered, OnlineError> {
    let vendor = kept.and_then(|kept| kept.details.vendor);
    let own = kept.map(|kept| kept.id);
    let (registry, profiles) = (state.vendors.clone(), state.staff_profiles.clone());
    let agreements = with(port, move |port| {
        let mut names = port.agreement_names()?;
        names.retain(|(id, _)| Some(*id) != own);
        Ok(names)
    })
    .await?;
    let read = tokio::task::spawn_blocking(move || {
        // As with the vendors: what cannot be read is not offered, and the writer checks.
        let contracts = vendor
            .zip(registry)
            .and_then(|(vendor, registry)| registry.contracts(vendor).ok());
        let people = profiles.and_then(|profiles| profiles.members().ok());
        (contracts.unwrap_or_default(), people.unwrap_or_default())
    });
    let (contracts, members) = read.await.unwrap_or_default();
    let named = |id: StaffId| {
        kept.is_some_and(|kept| kept.details.people.iter().any(|(person, _)| *person == id))
    };
    Ok(Offered {
        vendors: vendors(state, vendor).await,
        contracts,
        people: members
            .into_iter()
            .filter(|member| member.active || named(member.id))
            .map(|member| (member.id.0, member.login))
            .collect(),
        agreements,
    })
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    port: &Port,
    kept: Option<Agreement>,
    mut form: Shown,
) -> Response {
    let t = &state.inner.i18n;
    let offered = match offered(state, port, kept.as_ref()).await {
        Ok(offered) => offered,
        Err(error) => return failed(&error, &NEEDED),
    };
    let id = kept.as_ref().map(|kept| kept.id);
    let around = with(port, move |port| {
        let Some(id) = id else {
            return Ok((Vec::new(), Vec::new()));
        };
        let under = PackageQuery {
            agreement: Some(id),
            ..PackageQuery::default()
        };
        Ok((port.related_to(id)?, port.packages(&under)?.packages))
    });
    let (related, packages) = match around.await {
        Ok(around) => around,
        Err(error) => return failed(&error, &NEEDED),
    };
    let is_refused = form.notice.as_ref().is_some_and(|notice| notice.refused);
    let (today, notice_days) = super::now(state);
    let warnings = kept.as_ref().map_or_else(Vec::new, |kept| {
        let details = &kept.details;
        let days: Vec<PeriodDays> = details.periods.iter().map(|period| period.days).collect();
        agreement_warnings((details.state, details.intent), &days, today, notice_days)
            .into_iter()
            .map(|warning| super::words::warning(t, warning))
            .collect()
    });
    let ways = match id {
        Some(id) => crate::purchase_files::link(state, FileOwner::Agreement(id)).await,
        None => Ok(None),
    };
    let ways = match ways {
        Ok(way) => way
            .map(|way| OnlineSaid {
                href: Some(way.href),
                text: way.text,
            })
            .into_iter()
            .collect(),
        Err(response) => return *response,
    };
    let page = OnlineFormPage {
        t,
        csrf: &session.csrf,
        url: id.map_or_else(|| format!("{AGREEMENTS}/novo"), address),
        back: OnlineSaid {
            href: Some(AGREEMENTS.to_owned()),
            text: t.get("online-agreements"),
        },
        title: kept.as_ref().map_or_else(
            || t.get("online-agreement-new"),
            |kept| kept.details.name.clone(),
        ),
        is_kept: kept.is_some(),
        row_version: kept.as_ref().map_or(0, |kept| kept.row_version),
        ways,
        warnings,
        sections: sections(t, &mut form, kept.is_none(), &offered),
        said: vec![
            (t.get("online-related-by"), inverse(t, related)),
            (t.get("online-packages"), named_packages(packages)),
        ],
        delete_hint: Some(t.get("online-agreement-delete-hint")),
        warns: form.warns,
        notice: form.notice,
    };
    let mut response = render(&page);
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// What other agreements say of this one, in its words (item 11).
fn inverse(t: &I18n, related: Vec<RelatedAgreement>) -> Vec<OnlineSaid> {
    related
        .into_iter()
        .map(|other| OnlineSaid {
            href: Some(address(other.id)),
            text: t.get_with(
                &format!(
                    "online-relation-inverse-{}",
                    other.kind.name().replace('_', "-")
                ),
                "name",
                &other.name,
            ),
        })
        .collect()
}

fn named_packages(packages: Vec<Package>) -> Vec<OnlineSaid> {
    packages
        .into_iter()
        .map(|package| OnlineSaid {
            href: Some(format!("{PACKAGES}/{}", package.id.0)),
            text: package.details.name,
        })
        .collect()
}

fn sections(t: &I18n, form: &mut Shown, is_new: bool, offered: &Offered) -> Vec<OnlineSection> {
    let starts = is_new || form.warns;
    let counts = [PERIODS, TERMS, PEOPLE, RELATED]
        .map(|(list, choices)| form.typed.renumbered(list, choices));
    let more = form.more.take();
    let (typed, more) = (&form.typed, more.as_deref());
    let [periods, terms, people, related] = counts;
    vec![
        about(t, typed, starts && more.is_none(), offered),
        periods_section(t, typed, (periods, more), offered),
        terms_section(t, typed, (terms, more)),
        people_section(t, typed, (people, more), offered),
        related_section(t, typed, (related, more), offered),
    ]
}

fn about(t: &I18n, form: &Typed, focus: bool, offered: &Offered) -> OnlineSection {
    let states = words(
        t,
        "online-state",
        &AgreementState::ALL,
        AgreementState::name,
    );
    let intents = words(t, "online-intent", &RenewalIntent::ALL, RenewalIntent::name);
    OnlineSection {
        title: t.get("online-about"),
        fields: vec![
            form.field(t, "nome", "online-name", OnlineInput::Line(MAX_NAME_CHARS))
                .required()
                .focused(focus),
            form.field(t, "fornecedor", "online-vendor", offered.vendors.clone()),
            form.field(t, "estado", "online-state", states),
            form.field(
                t,
                "motivo",
                "online-closed-because",
                OnlineInput::Line(MAX_REASON_CHARS),
            )
            .helped(t, "online-closed-because-hint"),
            form.field(t, "intencao", "online-intent", intents)
                .helped(t, "online-intent-hint"),
            form.field(t, "perpetuo", "online-perpetual", OnlineInput::Tick)
                .helped(t, "online-perpetual-hint"),
            form.field(
                t,
                "descricao",
                "online-description",
                OnlineInput::Text(MAX_TEXT_CHARS),
            ),
            form.field(t, "nota", "online-note", OnlineInput::Text(MAX_TEXT_CHARS)),
        ],
        ..OnlineSection::default()
    }
}

/// The lines of a list: those filled in, and an empty one when it was asked for.
fn line_numbers(
    (filled, more): (usize, Option<&str>),
    list: &str,
) -> std::ops::RangeInclusive<usize> {
    1..=filled + usize::from(more == Some(list))
}

fn more(t: &I18n, list: &str, label: &str) -> OnlineMore {
    OnlineMore {
        value: format!("mais-{list}"),
        label: t.get(label),
    }
}

fn periods_section(
    t: &I18n,
    form: &Typed,
    lines: (usize, Option<&str>),
    offered: &Offered,
) -> OnlineSection {
    let contracts = numbered(
        t.get("online-no-contract"),
        offered
            .contracts
            .iter()
            .map(|one| (one.id.0, one.contract.name.clone())),
    );
    let line = |n: usize| {
        let at = |field: &str| format!("periodo-{n}-{field}");
        let is_new = n > lines.0;
        let mut fields = vec![
            form.field(t, at("inicio"), "online-first-day", OnlineInput::Day)
                .focused(is_new),
            form.field(t, at("fim"), "online-last-day", OnlineInput::Day),
            form.field(t, at("aviso"), "online-notice-day", OnlineInput::Day)
                .helped(t, "online-notice-day-hint"),
        ];
        if !offered.contracts.is_empty() {
            let field = form.field(t, at("contrato"), "online-contract", contracts.clone());
            fields.push(field);
        }
        let note = OnlineInput::Text(MAX_NOTE_CHARS);
        fields.push(form.field(t, at("nota"), "online-note", note));
        (
            t.get_with("online-period", "number", &n.to_string()),
            fields,
        )
    };
    OnlineSection {
        title: t.get("online-periods"),
        hint: Some(t.get("online-periods-hint")),
        lines: line_numbers(lines, PERIODS.0).map(line).collect(),
        more: Some(more(t, PERIODS.0, "online-period-more")),
        ..OnlineSection::default()
    }
}

fn terms_section(t: &I18n, form: &Typed, lines: (usize, Option<&str>)) -> OnlineSection {
    let allowed = || words(t, "online-allowed", Allowed::ALL, Allowed::name);
    let line = |n: usize| {
        let at = |field: &str| format!("termo-{n}-{field}");
        let field = |name: &str, label: &str, input| form.field(t, at(name), label, input);
        let kinds = words(t, "online-terms-kind", TermsKind::ALL, TermsKind::name);
        let roles = words(t, "online-terms-role", TermsRole::ALL, TermsRole::name);
        let fields = vec![
            field("nome", "online-name", OnlineInput::Line(MAX_NAME_CHARS)).focused(n > lines.0),
            field("tipo", "online-terms-kind", kinds),
            field("papel", "online-terms-role", roles),
            field("inicio", "online-first-day", OnlineInput::Day),
            field("fim", "online-last-day", OnlineInput::Day),
            field("emprestimo", "online-terms-loan", allowed()),
            field("fora", "online-terms-remote", allowed()),
            field("impressao", "online-terms-printing", allowed()),
            field("visitante", "online-terms-visitors", allowed()),
            field(
                "juntas",
                "online-terms-at-once",
                OnlineInput::Number(MAX_AT_ONCE),
            ),
            field(
                "endereco",
                "online-terms-address",
                OnlineInput::Address(MAX_ADDRESS_CHARS),
            ),
            field(
                "papel_onde",
                "online-terms-paper",
                OnlineInput::Line(MAX_NAME_CHARS),
            ),
            field("nota", "online-note", OnlineInput::Text(MAX_NOTE_CHARS)),
        ];
        (
            t.get_with("online-terms-one", "number", &n.to_string()),
            fields,
        )
    };
    OnlineSection {
        title: t.get("online-terms"),
        hint: Some(t.get("online-terms-hint")),
        lines: line_numbers(lines, TERMS.0).map(line).collect(),
        more: Some(more(t, TERMS.0, "online-terms-more")),
        ..OnlineSection::default()
    }
}

fn people_section(
    t: &I18n,
    form: &Typed,
    lines: (usize, Option<&str>),
    offered: &Offered,
) -> OnlineSection {
    let people = numbered(t.get("online-nobody"), offered.people.clone());
    let line = |n: usize| {
        let roles = words(t, "online-person-role", PersonRole::ALL, PersonRole::name);
        let who = format!("pessoa-{n}-quem");
        let role = format!("pessoa-{n}-papel");
        let fields = vec![
            form.field(t, who, "online-person", people.clone())
                .focused(n > lines.0),
            form.field(t, role, "online-person-role", roles),
        ];
        (
            t.get_with("online-person-one", "number", &n.to_string()),
            fields,
        )
    };
    OnlineSection {
        title: t.get("online-people"),
        lines: line_numbers(lines, PEOPLE.0).map(line).collect(),
        more: Some(more(t, PEOPLE.0, "online-person-more")),
        ..OnlineSection::default()
    }
}

fn related_section(
    t: &I18n,
    form: &Typed,
    lines: (usize, Option<&str>),
    offered: &Offered,
) -> OnlineSection {
    let others = offered.agreements.iter();
    let agreements = numbered(
        t.get("online-no-agreement"),
        others.map(|(id, name)| (id.0, name.clone())),
    );
    let line = |n: usize| {
        let kinds = words(t, "online-relation", RelationKind::ALL, RelationKind::name);
        let kind = format!("relacao-{n}-tipo");
        let other = format!("relacao-{n}-acordo");
        let fields = vec![
            form.field(t, kind, "online-relation", kinds)
                .focused(n > lines.0),
            form.field(t, other, "online-agreement", agreements.clone()),
        ];
        (
            t.get_with("online-relation-one", "number", &n.to_string()),
            fields,
        )
    };
    let has_others = !offered.agreements.is_empty();
    OnlineSection {
        title: t.get("online-related"),
        hint: (!has_others).then(|| t.get("online-related-none")),
        lines: line_numbers(lines, RELATED.0).map(line).collect(),
        more: has_others.then(|| more(t, RELATED.0, "online-relation-more")),
        ..OnlineSection::default()
    }
}

/// `POST /equipe/acervo-online/acordos/novo`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    act(&state, &headers, None, pairs).await
}

/// `POST /equipe/acervo-online/acordos/{agreement}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    act(&state, &headers, Some(AgreementId(number)), pairs).await
}

async fn act(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<AgreementId>,
    pairs: Vec<(String, String)>,
) -> Response {
    let (session, port) = match opened(state, headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::sent(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &typed.text("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let row_version = typed.text("versao").parse().unwrap_or_default();
    let action = typed.text("acao");
    let t = &state.inner.i18n;
    if let Some(list) = action.strip_prefix("mais-") {
        let form = Shown {
            more: Some(list.to_owned()),
            warns: true,
            notice: None,
            typed,
        };
        return again(state, &session, &port, (id, Some(row_version)), form).await;
    }
    let (command, done) = match (action.as_str(), id) {
        ("salvar", None) => (
            details(&typed).map(|details| AgreementCommand::Add(Box::new(details))),
            "online-agreement-added",
        ),
        ("salvar", Some(id)) => (
            details(&typed).map(|details| AgreementCommand::Change {
                id,
                row_version,
                details: Box::new(details),
            }),
            "online-saved",
        ),
        ("apagar", Some(id)) => (
            Ok(AgreementCommand::Delete { id, row_version }),
            "online-agreement-deleted",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let deletes = matches!(command, Ok(AgreementCommand::Delete { .. }));
    let actor = session.identity.id;
    let answer = match command {
        Err(Unread(label)) => Err(super::words::unread(t, label)),
        Ok(command) => {
            let command = OnlineCommand::Agreement(command);
            match with(&port, move |port| port.change_online(actor, command)).await {
                Ok(output) => Ok(output),
                Err(OnlineError::Refused(OnlineRefusal::Agreement(refusal))) => {
                    let said = said_of_agreement(t, &refusal);
                    if refusal == AgreementRefusal::Unknown {
                        return go(state, (headers, &session), AGREEMENTS, refused(said));
                    }
                    Err(said)
                }
                Err(error) => return failed(&error, &NEEDED),
            }
        }
    };
    match answer {
        Ok(OnlineOutput::Agreement(id)) if !deletes => {
            go(state, (headers, &session), &address(id), ok(t.get(done)))
        }
        Ok(_) => go(state, (headers, &session), AGREEMENTS, ok(t.get(done))),
        Err(said) => {
            let form = Shown {
                notice: Some(refused(said)),
                warns: !deletes,
                more: None,
                typed,
            };
            again(state, &session, &port, (id, None), form).await
        }
    }
}

/// The page again with what was typed. After a refusal it takes the version of now, for the
/// person was told of the change; while lines are being added, the one that was read.
async fn again(
    state: &AppState,
    session: &ActiveSession,
    port: &Port,
    (id, version): (Option<AgreementId>, Option<i64>),
    mut form: Shown,
) -> Response {
    let kept = match id {
        None => None,
        Some(id) => match found(with(port, move |port| port.agreement(id)).await) {
            Ok(kept) => Some(Agreement {
                row_version: version.unwrap_or(kept.row_version),
                ..kept
            }),
            Err(response) => return *response,
        },
    };
    if let Some(kept) = kept.as_ref().filter(|_| !form.warns) {
        form.typed = values(&kept.details);
    }
    page(state, session, port, kept, form).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn what_the_form_shows_is_what_it_says() {
        let kept = AgreementDetails {
            name: "Base fictícia".to_owned(),
            vendor: Some(VendorId(3)),
            state: AgreementState::Active,
            intent: RenewalIntent::Renew,
            is_perpetual: true,
            periods: vec![Period {
                days: PeriodDays {
                    start: date(2027, 1, 1),
                    end: Some(date(2027, 12, 31)),
                    notice_by: None,
                },
                contract: Some(ContractId(4)),
                note: "nota".to_owned(),
            }],
            terms: vec![Terms {
                name: "Licença".to_owned(),
                kind: TermsKind::Consortium,
                role: TermsRole::Future,
                printing: Allowed::Yes,
                at_once: Some(5),
                ..Terms::default()
            }],
            people: vec![(StaffId(1), PersonRole::TakesPart)],
            related: vec![(AgreementId(9), RelationKind::BackfilesOf)],
            ..AgreementDetails::default()
        };
        assert_eq!(details(&values(&kept)), Ok(kept));
    }

    #[test]
    fn a_line_without_its_first_day_says_so() {
        let mut form = values(&AgreementDetails::default());
        form.put("periodo-1-fim", "2027-01-01");
        assert_eq!(details(&form), Err(Unread("online-first-day")));
    }
}
