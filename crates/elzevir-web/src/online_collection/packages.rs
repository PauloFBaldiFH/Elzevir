// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/acervo-online/pacotes`: the packages of titles the library subscribes to
//! (docs/specs/acquisitions/electronic-resources.md, section 5).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::online_collection::agreements::AgreementId;
use elzevir_app::online_collection::packages::{
    Package, PackageChoice, PackageCommand, PackageContent, PackageDetails, PackageId,
    PackageQuery, PackageRefusal,
};
use elzevir_app::online_collection::platforms::{Platform, PlatformId};
use elzevir_app::online_collection::{
    MAX_NAME_CHARS, MAX_TEXT_CHARS, OnlineCommand, OnlineError, OnlineOutput, OnlineRefusal,
    PAGE_SIZE,
};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use elzevir_web_templates::{
    I18n, Notice, OnlineField, OnlineFormPage, OnlineInput, OnlineListPage, OnlineRow, OnlineSaid,
    OnlineSection,
};

use super::audience;
use super::forms::{Said as _, Typed, Unread, numbered, vendors, words};
use super::words::said_of_package;
use super::{
    AGREEMENTS, Asked, PACKAGES, Port, SEES, counted, failed, found, go, notice, opened, with,
};
use crate::circulation::{ok, refused};
use crate::patron_trail::TrailQuery;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const NEEDED: [Permission; 1] = [Permission::OnlinePackages];

/// The page of a package.
fn address(id: PackageId) -> String {
    format!("{PACKAGES}/{}", id.0)
}

fn changes(session: &ActiveSession) -> bool {
    session.identity.can(Permission::OnlinePackages)
}

/// Every platform, those in use first, then by name.
async fn platforms(port: &Port) -> Result<Vec<Platform>, OnlineError> {
    with(port, |port| {
        let mut all = Vec::new();
        loop {
            let page = port.platforms("", all.len())?;
            let last = page.platforms.len() < PAGE_SIZE;
            all.extend(page.platforms);
            if last {
                return Ok(all);
            }
        }
    })
    .await
}

/// `GET /equipe/acervo-online/pacotes`.
pub(super) async fn all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let query = PackageQuery {
        words: asked.words(),
        platform: asked.plataforma.parse().ok().map(PlatformId),
        content: PackageContent::named(&asked.conteudo),
        agreement: None,
        offset: asked.offset(),
    };
    let read = match with(&port, move |port| port.packages(&query)).await {
        Ok(read) => read,
        Err(error) => return failed(&error, &SEES),
    };
    let platforms = match platforms(&port).await {
        Ok(platforms) => platforms,
        Err(error) => return failed(&error, &SEES),
    };
    let t = &state.inner.i18n;
    let (previous, next) = asked.around(PACKAGES, read.total);
    render(&OnlineListPage {
        t,
        url: PACKAGES.to_owned(),
        back: super::to_home(t),
        warning: None,
        act: None,
        notice: notice(&state, &headers, &session, PACKAGES),
        title: t.get("online-packages"),
        hint: t.get("online-packages-hint"),
        asked: asked.words(),
        filters: filters(t, &asked, &platforms),
        new: changes(&session).then(|| OnlineSaid {
            href: Some(format!("{PACKAGES}/novo")),
            text: t.get("online-package-new"),
        }),
        total: counted(t, "online-packages-total", read.total),
        order: t.get("online-order-in-use"),
        columns: [
            "online-platform",
            "online-vendor",
            "online-content",
            "online-in-use",
        ]
        .map(|key| t.get(key))
        .to_vec(),
        rows: read
            .packages
            .into_iter()
            .map(|one| OnlineRow {
                href: address(one.id),
                name: one.details.name,
                cells: vec![
                    one.platform_name.unwrap_or_default(),
                    one.vendor_name.unwrap_or_default(),
                    t.get(&format!("online-content-{}", one.details.content.name())),
                    super::words::yes_or_no(t, one.details.in_use),
                ],
            })
            .collect(),
        none: t.get("online-packages-none"),
        previous,
        next,
    })
}

fn filters(t: &I18n, asked: &Asked, platforms: &[Platform]) -> Vec<OnlineField> {
    let mut filter = Typed::default();
    filter.put("plataforma", asked.plataforma.clone());
    filter.put("conteudo", asked.conteudo.clone());
    let mut contents = words(
        t,
        "online-content",
        PackageContent::ALL,
        PackageContent::name,
    );
    if let OnlineInput::Choice(options) = &mut contents {
        options.insert(0, super::words::any(t));
    }
    let all = platforms
        .iter()
        .map(|one| (one.id.0, one.details.name.clone()));
    let platforms = numbered(t.get("online-any"), all);
    vec![
        filter.field(t, "plataforma", "online-platform", platforms),
        filter.field(t, "conteudo", "online-content", contents),
    ]
}

/// `GET /equipe/acervo-online/pacotes/novo`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let fresh = PackageDetails {
        in_use: true,
        ..PackageDetails::default()
    };
    let form = (values(&fresh), None, false);
    page(&state, (&session, &port), None, form).await
}

/// `GET /equipe/acervo-online/pacotes/{package}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = PackageId(number);
    let kept = match found(with(&port, move |port| port.package(id)).await) {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let notice = notice(&state, &headers, &session, &address(id));
    let form = (values(&kept.details), notice, false);
    page(&state, (&session, &port), Some(kept), form).await
}

/// `GET /equipe/acervo-online/pacotes/{package}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    crate::entity_trail::of_online_package(&state, &headers, number, &query).await
}

fn values(details: &PackageDetails) -> Typed {
    let mut form = Typed::default();
    let number = |number: Option<i64>| number.map_or_else(String::new, |number| number.to_string());
    form.put("nome", &details.name);
    form.put("plataforma", number(details.platform.map(|one| one.0)));
    form.put("fornecedor", number(details.vendor.map(|one| one.0)));
    form.put("conteudo", details.content.name());
    form.put("escolha", details.choice.name());
    form.put("nota", &details.note);
    form.tick("em_uso", details.in_use);
    audience::put(&mut form, &details.audience);
    form.tick("na_busca", details.shows_loose);
    for agreement in details.agreements.iter().flatten() {
        form.tick(&format!("acordo-{}", agreement.0), true);
    }
    form
}

/// What the form says of the package; its agreements only from who `sees` them (item 19).
fn details(form: &Typed, sees: bool) -> Result<PackageDetails, Unread> {
    Ok(PackageDetails {
        name: form.text("nome"),
        platform: form
            .number("plataforma", "online-platform")?
            .map(PlatformId),
        vendor: form.number("fornecedor", "online-vendor")?.map(VendorId),
        agreements: sees.then(|| {
            form.numbers_after("acordo-")
                .into_iter()
                .map(AgreementId)
                .collect()
        }),
        content: form.word("conteudo", "online-content", PackageContent::named)?,
        choice: form.word("escolha", "online-choice", PackageChoice::named)?,
        note: form.text("nota"),
        in_use: form.is_ticked("em_uso"),
        audience: audience::read(form)?,
        shows_loose: form.is_ticked("na_busca"),
    })
}

/// The page of `kept`, or of a new one, with the form, what was done, and whether the form
/// holds what was typed and not saved.
async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    kept: Option<Package>,
    (form, notice, warns): (Typed, Option<Notice>, bool),
) -> Response {
    let t = &state.inner.i18n;
    let platforms = match platforms(port).await {
        Ok(platforms) => platforms,
        Err(error) => return failed(&error, &NEEDED),
    };
    let agreements = match with(port, |port| port.agreement_names()).await {
        Ok(agreements) => agreements,
        Err(error) => return failed(&error, &NEEDED),
    };
    let chosen = kept.as_ref().and_then(|kept| kept.details.vendor);
    let vendors = vendors(state, chosen).await;
    let is_refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let own = kept.as_ref().and_then(|kept| kept.details.platform);
    let platforms = numbered(
        t.get("online-no-platform"),
        platforms
            .into_iter()
            .filter(|one| one.details.in_use || Some(one.id) == own)
            .map(|one| (one.id.0, one.details.name)),
    );
    let sees = session.identity.can(Permission::OnlineAgreements);
    let mut sections = vec![about(t, &form, kept.is_none() || warns, platforms, vendors)];
    sections.push(audience::section(state, &form).await);
    let mut said = Vec::new();
    if sees && changes(session) {
        sections.push(under(t, &form, &agreements));
    } else if let Some(kept) = &kept {
        let own = kept.details.agreements.as_deref().unwrap_or_default();
        said.push((
            t.get("online-agreements"),
            said_under(t, own, &agreements, sees),
        ));
    }
    let ways = match &kept {
        None => Vec::new(),
        Some(kept) => {
            let id = kept.id;
            match with(port, move |port| port.title_counts(id)).await {
                Ok(counts) => std::iter::once(super::titles::on_package(t, id, counts))
                    .chain(super::costs::on_package(state, session, id))
                    .collect(),
                Err(error) => return failed(&error, &NEEDED),
            }
        }
    };
    let page = OnlineFormPage {
        t,
        csrf: &session.csrf,
        url: kept
            .as_ref()
            .map_or_else(|| format!("{PACKAGES}/novo"), |kept| address(kept.id)),
        back: OnlineSaid {
            href: Some(PACKAGES.to_owned()),
            text: t.get("online-packages"),
        },
        title: kept.as_ref().map_or_else(
            || t.get("online-package-new"),
            |kept| kept.details.name.clone(),
        ),
        is_kept: kept.is_some(),
        row_version: kept.as_ref().map_or(0, |kept| kept.row_version),
        ways,
        warnings: Vec::new(),
        sections,
        said,
        delete_hint: changes(session).then(|| t.get("online-package-delete-hint")),
        warns,
        notice,
    };
    let mut response = render(&page);
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

fn about(
    t: &I18n,
    form: &Typed,
    focus: bool,
    platforms: OnlineInput,
    vendors: OnlineInput,
) -> OnlineSection {
    let contents = words(
        t,
        "online-content",
        PackageContent::ALL,
        PackageContent::name,
    );
    let choices = words(t, "online-choice", PackageChoice::ALL, PackageChoice::name);
    OnlineSection {
        title: t.get("online-about"),
        fields: vec![
            form.field(t, "nome", "online-name", OnlineInput::Line(MAX_NAME_CHARS))
                .required()
                .focused(focus),
            form.field(t, "plataforma", "online-platform", platforms),
            form.field(t, "fornecedor", "online-vendor", vendors),
            form.field(t, "conteudo", "online-content", contents),
            form.field(t, "escolha", "online-choice", choices),
            form.field(t, "nota", "online-note", OnlineInput::Text(MAX_TEXT_CHARS)),
            form.field(t, "em_uso", "online-in-use", OnlineInput::Tick)
                .helped(t, "online-package-in-use-hint"),
        ],
        ..OnlineSection::default()
    }
}

/// The agreements to tick.
fn under(t: &I18n, form: &Typed, agreements: &[(AgreementId, String)]) -> OnlineSection {
    let tick = |(id, name): &(AgreementId, String)| {
        let field = form.field(
            t,
            format!("acordo-{}", id.0),
            "online-agreement",
            OnlineInput::Tick,
        );
        OnlineField {
            label: name.clone(),
            ..field
        }
    };
    OnlineSection {
        title: t.get("online-agreements"),
        hint: agreements
            .is_empty()
            .then(|| t.get("online-agreements-none")),
        fields: agreements.iter().map(tick).collect(),
        ..OnlineSection::default()
    }
}

/// The agreements of a package for who does not change them; who may not see them reads only
/// how many they are (item 19).
fn said_under(
    t: &I18n,
    own: &[AgreementId],
    agreements: &[(AgreementId, String)],
    sees: bool,
) -> Vec<OnlineSaid> {
    if own.is_empty() {
        return Vec::new();
    }
    if !sees {
        return vec![OnlineSaid {
            href: None,
            text: counted(t, "online-agreements-hidden", own.len()),
        }];
    }
    agreements
        .iter()
        .filter(|(id, _)| own.contains(id))
        .map(|(id, name)| OnlineSaid {
            href: Some(format!("{AGREEMENTS}/{}", id.0)),
            text: name.clone(),
        })
        .collect()
}

/// `POST /equipe/acervo-online/pacotes/novo`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    act(&state, &headers, None, pairs).await
}

/// `POST /equipe/acervo-online/pacotes/{package}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    act(&state, &headers, Some(PackageId(number)), pairs).await
}

async fn act(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<PackageId>,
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
    let sees = session.identity.can(Permission::OnlineAgreements);
    let (command, done) = match (typed.text("acao").as_str(), id) {
        ("salvar", None) => (
            details(&typed, sees).map(PackageCommand::Add),
            "online-package-added",
        ),
        ("salvar", Some(id)) => (
            details(&typed, sees).map(|details| PackageCommand::Change {
                id,
                row_version,
                details,
            }),
            "online-saved",
        ),
        ("apagar", Some(id)) => (
            Ok(PackageCommand::Delete { id, row_version }),
            "online-package-deleted",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let deletes = matches!(command, Ok(PackageCommand::Delete { .. }));
    let actor = session.identity.id;
    let t = &state.inner.i18n;
    let said = match command {
        Err(Unread(label)) => super::words::unread(t, label),
        Ok(command) => {
            let command = OnlineCommand::Package(command);
            match with(&port, move |port| port.change_online(actor, command)).await {
                Ok(OnlineOutput::Package(id)) if !deletes => {
                    return go(state, (headers, &session), &address(id), ok(t.get(done)));
                }
                Ok(_) => return go(state, (headers, &session), PACKAGES, ok(t.get(done))),
                Err(OnlineError::Refused(OnlineRefusal::Package(refusal))) => {
                    let said = said_of_package(t, &refusal);
                    if refusal == PackageRefusal::Unknown {
                        return go(state, (headers, &session), PACKAGES, refused(said));
                    }
                    said
                }
                Err(error) => return failed(&error, &NEEDED),
            }
        }
    };
    // Read again, with the version of now: somebody may have changed it meanwhile.
    let kept = match id {
        None => None,
        Some(id) => match found(with(&port, move |port| port.package(id)).await) {
            Ok(kept) => Some(kept),
            Err(response) => return *response,
        },
    };
    let typed = match &kept {
        Some(kept) if deletes => values(&kept.details),
        _ => typed,
    };
    let form = (typed, Some(refused(said)), !deletes);
    page(state, (&session, &port), kept, form).await
}
