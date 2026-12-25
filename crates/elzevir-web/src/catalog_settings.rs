// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog settings page and the barcode format in force
//! (docs/specs/catalog/automatic-barcodes.md, items 16 to 18).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::call_number::{Frequency, Mark, Method, Profile, Starter, System, Tables};
use elzevir_app::catalog_settings::{
    CatalogSettings, CatalogSettingsCommand, CatalogSettingsError, CatalogSettingsRefusal,
    CatalogSettingsStore, NextBarcode,
};
use elzevir_app::staff::Permission;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::AutomaticRefusal;
use elzevir_web_templates::ProfileForm;
use elzevir_web_templates::{BarcodeFormatChoice, I18n, StaffCatalogSettings, StarterChoice};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const PAGE: &str = "/equipe/admin/catalogo";

/// The barcode format in force: the one saved on the page, else `elzevir.toml`'s
/// (item 16), read when a barcode is given (item 18). Without the settings store, the
/// file's.
///
/// # Errors
/// 503 when the settings cannot be read.
pub(crate) async fn auto_barcode(state: &AppState) -> Result<AutoBarcode, Box<Response>> {
    let file = state.inner.config.auto_barcode;
    let Some(store) = state.catalog_settings.clone() else {
        return Ok(file);
    };
    match tokio::task::spawn_blocking(move || store.catalog_settings()).await {
        Ok(Ok(settings)) => Ok(settings.auto_barcode_or(file)),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Whether the staff bar offers the page.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.catalog_settings.is_some() && session.identity.can(Permission::CatalogPolicy)
}

/// The signed-in administrator and the settings, or the answer that ends the request.
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn CatalogSettingsStore>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(store) = state.catalog_settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::CatalogPolicy) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::CatalogPolicy,
        ])));
    }
    Ok((session, store))
}

pub(crate) const fn label_key(format: AutoBarcode) -> &'static str {
    match format {
        AutoBarcode::Off => "barcode-format-off",
        AutoBarcode::Incremental => "barcode-format-incremental",
        AutoBarcode::Annual => "barcode-format-annual",
        AutoBarcode::BranchYearMonth => "barcode-format-branch",
        AutoBarcode::Ean13 => "barcode-format-ean13",
    }
}

const fn hint_key(format: AutoBarcode) -> &'static str {
    match format {
        AutoBarcode::Off => "barcode-format-off-hint",
        AutoBarcode::Incremental => "barcode-format-incremental-hint",
        AutoBarcode::Annual => "barcode-format-annual-hint",
        AutoBarcode::BranchYearMonth => "barcode-format-branch-hint",
        AutoBarcode::Ean13 => "barcode-format-ean13-hint",
    }
}

/// What a format gives now, as read, and whether it names a problem; the branch
/// format names the branch whose prefix it used.
fn next_text(t: &I18n, next: &NextBarcode, branch: Option<&str>) -> (String, bool) {
    match (&next.next, next.format, branch) {
        (Ok(Some(barcode)), AutoBarcode::BranchYearMonth, Some(branch)) => (
            t.get_texts(
                "catalog-settings-next-branch",
                &[("barcode", barcode), ("branch", branch)],
            ),
            false,
        ),
        (Ok(Some(barcode)), ..) => (
            t.get_with("catalog-settings-next", "barcode", barcode),
            false,
        ),
        (Ok(None), ..) => (t.get("catalog-settings-next-none"), false),
        (Err(refusal), ..) => {
            let key = match refusal {
                AutomaticRefusal::NoPrefix => "catalog-settings-next-no-prefix",
                AutomaticRefusal::Exhausted => "catalog-settings-next-exhausted",
                AutomaticRefusal::AllTaken => "catalog-settings-next-all-taken",
            };
            (t.get(key), true)
        }
    }
}

/// What the page shows: the settings, what each format gives today, and the branch
/// whose prefix the branch format's preview uses.
struct Shown {
    settings: CatalogSettings,
    scopes: Vec<(String, String)>,
    profiles: std::collections::BTreeMap<String, Profile>,
    next: Vec<NextBarcode>,
    /// The first branch, in name order, with a barcode prefix (item 17).
    branch: Option<String>,
    /// Sections generation reads now, managed ones included (ADR 0025).
    tables: Tables,
    /// Saved versions of each managed section, for the version list and rollback.
    versions: std::collections::BTreeMap<String, elzevir_app::call_number::versions::History>,
}

/// The settings and what each format gives today, read together.
async fn read(
    state: &AppState,
    store: &Arc<dyn CatalogSettingsStore>,
) -> Result<Shown, Box<Response>> {
    let store = Arc::clone(store);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let today = crate::circulation::now(state).date();
    let file = state.inner.config.author_table.clone();
    let read = move || -> Result<_, CatalogSettingsError> {
        let codes = catalog
            .codes()
            .map_err(|error| CatalogSettingsError::Unavailable(error.to_string()))?;
        let first = codes.barcode_prefixes.first();
        let next = store.next_barcodes(today, first.map(|(_, prefix)| prefix))?;
        let scopes = codes
            .branches
            .iter()
            .map(|b| (b.id.0.to_string(), b.name.clone()))
            .chain(codes.collections.iter().map(|c| {
                (
                    format!("{}/{}", c.branch.0, c.id.0),
                    format!("{} / {}", codes.branch(c.branch), c.name),
                )
            }))
            .collect();
        Ok(Shown {
            scopes,
            settings: store.catalog_settings()?,
            profiles: store.profiles()?,
            next,
            branch: first.map(|(branch, _)| codes.branch(*branch).to_owned()),
            tables: store.author_tables(file)?,
            versions: store.author_table_versions()?,
        })
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(read)) => Ok(read),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Draws the page with `chosen` selected.
fn page(
    state: &AppState,
    session: &ActiveSession,
    shown: &Shown,
    params: &PageParams,
    chosen: AutoBarcode,
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let t = &state.inner.i18n;
    let file = state.inner.config.auto_barcode;
    let Shown {
        settings,
        profiles,
        scopes,
        next,
        branch,
        tables,
        versions,
    } = shown;
    // Prefixes are typed on the registries page, which needs cataloguing.
    let to_branches = session.identity.can(Permission::Cataloguing);
    let formats = next
        .iter()
        .map(|next| {
            let (text, warns) = next_text(t, next, branch.as_deref());
            BarcodeFormatChoice {
                branches_link: (warns
                    && to_branches
                    && next.next == Err(AutomaticRefusal::NoPrefix))
                .then(|| t.get("catalog-settings-to-branches")),
                value: next.format.as_str(),
                label: t.get(label_key(next.format)),
                hint: t.get(hint_key(next.format)),
                next: text,
                warns,
                selected: next.format == chosen,
            }
        })
        .collect();
    let from_file = settings.auto_barcode.is_none().then(|| {
        t.get_with(
            "catalog-settings-from-file",
            "format",
            &t.get(label_key(file)),
        )
    });
    let starter = params.start.as_deref().and_then(Starter::from_code);
    let new = starter.map_or_else(Profile::starting, Starter::profile);
    let status = refused
        .as_ref()
        .map_or(StatusCode::OK, |(status, _)| *status);
    let body = render(&StaffCatalogSettings {
        t,
        csrf: &session.csrf,
        scopes,
        profiles: profiles
            .iter()
            .map(|(name, p)| profile_form(t, name, p, tables))
            .chain(std::iter::once(profile_form(t, "", &new, tables)))
            .collect(),
        inspection: tables
            .available()
            .then(|| inspection::inspect(tables, versions, params, profiles, t)),
        table_names: tables.names().into_iter().map(str::to_owned).collect(),
        table_available: tables.available(),
        starters: starters(t, starter),
        formats,
        row_version: settings.row_version,
        from_file,
        notice,
        refused: refused.map(|(_, message)| message),
    });
    (status, body).into_response()
}

/// Query string of the page: what the last change did.
#[derive(Default, Deserialize)]
pub(crate) struct PageParams {
    section: Option<String>,
    heading: Option<String>,
    table_page: Option<usize>,
    #[serde(default)]
    feito: Option<String>,
    /// The kind of library a new profile starts from.
    #[serde(default, rename = "modelo")]
    start: Option<String>,
}

/// `GET /equipe/admin/catalogo`: the form (item 17).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if params.section.as_ref().is_some_and(|s| s.len() > 48)
        || params
            .heading
            .as_ref()
            .is_some_and(|s| s.chars().count() > 256 || s.chars().any(char::is_control))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let read = match read(&state, &store).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let chosen = read
        .settings
        .auto_barcode_or(state.inner.config.auto_barcode);
    let notice = match params.feito.as_deref() {
        Some("salvo") => Some(state.inner.i18n.get("catalog-settings-saved")),
        Some("tabela") => Some(state.inner.i18n.get("author-table-changed")),
        _ => None,
    };
    page(&state, &session, &read, &params, chosen, notice, None)
}

/// The fields the form posts.
#[derive(Deserialize)]
pub(crate) struct SettingsFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    auto_barcode: String,
}

/// `POST /equipe/admin/catalogo`: saves the format over the version read (item 17).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<SettingsFields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let Some(format) = AutoBarcode::from_name(&fields.auto_barcode) else {
        return match read(&state, &store).await {
            Ok(read) => {
                let chosen = read
                    .settings
                    .auto_barcode_or(state.inner.config.auto_barcode);
                let message = t.get("catalog-settings-error-format");
                page(
                    &state,
                    &session,
                    &read,
                    &PageParams::default(),
                    chosen,
                    None,
                    Some((StatusCode::UNPROCESSABLE_ENTITY, message)),
                )
            }
            Err(response) => *response,
        };
    };
    let command = CatalogSettingsCommand::Save {
        auto_barcode: format,
        row_version: fields.row_version,
    };
    let writer = Arc::clone(&store);
    let actor = session.identity.id;
    let result = tokio::task::spawn_blocking(move || writer.change(actor, command))
        .await
        .unwrap_or_else(|error| Err(CatalogSettingsError::Unavailable(error.to_string())));
    match result {
        Ok(()) => Redirect::to(&format!("{PAGE}?feito=salvo")).into_response(),
        Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale)) => {
            // The form comes back with the stored version and the choice kept, so saving
            // again replaces what the other person saved.
            match read(&state, &store).await {
                Ok(read) => page(
                    &state,
                    &session,
                    &read,
                    &PageParams::default(),
                    format,
                    None,
                    Some((
                        StatusCode::UNPROCESSABLE_ENTITY,
                        t.get("catalog-settings-error-stale"),
                    )),
                ),
                Err(response) => *response,
            }
        }
        Err(
            CatalogSettingsError::Refused(CatalogSettingsRefusal::InvalidProfile)
            | CatalogSettingsError::AuthorTable(_)
            | CatalogSettingsError::Denied
            | CatalogSettingsError::Busy
            | CatalogSettingsError::Unavailable(_),
        ) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The kinds of library a new profile can start from, each with an example of what it
/// gives (call-number.md, section 37).
fn starters(t: &I18n, chosen: Option<Starter>) -> Vec<StarterChoice> {
    Starter::ALL
        .into_iter()
        .map(|kind| StarterChoice {
            code: kind.code(),
            label: t.get(match kind {
                Starter::School => "call-starter-school",
                Starter::Public => "call-starter-public",
                Starter::Academic => "call-starter-academic",
                Starter::Special => "call-starter-special",
                Starter::Congress => "call-starter-congress",
                Starter::Personal => "call-starter-personal",
            }),
            // Every starter gives two examples; a test in the app layer proves it.
            example: kind
                .profile()
                .examples()
                .map(|[_, second]| second)
                .unwrap_or_default(),
            selected: chosen == Some(kind),
        })
        .collect()
}

/// How the interface names a declared system, or its absence.
const fn system_key(system: Option<System>) -> &'static str {
    match system {
        Some(System::Pha) => "table-system-pha",
        Some(System::CutterSanborn) => "table-system-cutter-sanborn",
        None => "table-system-none",
    }
}

/// Names the saved profiles whose number rule was made for another system than the one
/// declared for `section` (CN-05). Advice only: no profile or number changes.
pub(crate) fn misfit_text(
    profiles: &std::collections::BTreeMap<String, Profile>,
    section: &str,
    system: Option<System>,
    t: &I18n,
) -> Option<String> {
    let names: Vec<&str> = profiles
        .iter()
        .filter(|(_, profile)| profile.misfits(section, system))
        .map(|(name, _)| name.as_str())
        .collect();
    (!names.is_empty()).then(|| {
        t.get_texts(
            "table-system-misfit",
            &[
                ("system", &t.get(system_key(system))),
                ("profiles", &names.join(", ")),
            ],
        )
    })
}

fn profile_form(t: &I18n, name: &str, p: &Profile, tables: &Tables) -> ProfileForm {
    use elzevir_app::call_number::{
        BiographyRule, CompiledRule, Corporate, CriticismRule, EventRule, LanguageMark, Personal,
        ShelfArea, TableDigits, TitleRule, TranslatorMark,
    };
    let frequency = |f| match f {
        Frequency::All => "all",
        Frequency::Later => "later",
        Frequency::Never => "never",
    };
    ProfileForm {
        name: name.into(),
        scheme: p.scheme.clone(),
        digits: match p.digits {
            TableDigits::Original => "original",
            TableDigits::PhaThree => "pha_three",
            TableDigits::PhaTwo => "pha_two",
        },
        misfit: tables.misfit(p).map(|system| {
            t.get_texts(
                "call-digits-misfit",
                &[("system", &t.get(system_key(Some(system))))],
            )
        }),
        personal: match p.personal {
            Personal::Recorded => "recorded",
            Personal::Base => "base",
            Personal::Surname => "surname",
        },
        corporate: match p.corporate {
            Corporate::First => "first",
            Corporate::Base => "base",
            Corporate::Full => "full",
        },
        title: match p.title {
            TitleRule::Instance => "instance",
            TitleRule::Preferred => "preferred",
        },
        translation: match p.translation {
            LanguageMark::None => "none",
            LanguageMark::Joined => "joined",
            LanguageMark::Point => "point",
            LanguageMark::Colon => "colon",
        },
        biography: match p.biography {
            BiographyRule::Writer => "writer",
            BiographyRule::Subject => "subject",
        },
        criticism: match p.criticism {
            CriticismRule::Critic => "critic",
            CriticismRule::Author => "author",
        },
        compiled: match p.compiled {
            CompiledRule::Organizer => "organizer",
            CompiledRule::Title => "title",
        },
        event: match p.event {
            EventRule::Usual => "usual",
            EventRule::Year => "year",
        },
        translator: match p.translator {
            TranslatorMark::Never => "never",
            TranslatorMark::Always => "always",
        },
        // A list to start from. Once saved it belongs to the profile, so the language of
        // the interface never changes a call number.
        language_letters: if p.language_letters.is_empty() {
            t.get("call-language-letters-start")
        } else {
            p.language_letters.clone()
        },
        shelf: match p.shelf {
            ShelfArea::Library => "library",
            ShelfArea::Branch => "branch",
            ShelfArea::Collection => "collection",
            ShelfArea::Off => "off",
        },
        scope: p.scope.clone(),
        table_name: p.table_name.clone(),
        layout: p.layout.clone(),
        separator: p.separator.clone(),
        method: match p.method {
            Method::Table => "table",
            Method::Title => "title",
            Method::Letters => "letters",
            Method::Lc => "lc",
            Method::None => "none",
        },
        mark: match p.mark {
            Mark::None => "none",
            Mark::One => "one",
            Mark::Two => "two",
            Mark::Three => "three",
        },
        edition: frequency(p.edition),
        copy: frequency(p.copy),
    }
}

#[derive(Deserialize)]
pub(crate) struct ProfileFields {
    csrf: String,
    row_version: i64,
    name: String,
    action: String,
    /// The barcode of a book to try the profile with, which is never saved.
    #[serde(default)]
    trial: String,
    #[serde(flatten)]
    profile: Profile,
}

/// The number the profile in the form gives one book of the library. Nothing is saved.
async fn trial(
    state: AppState,
    store: Arc<dyn CatalogSettingsStore>,
    profile: Profile,
    barcode: String,
) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        let tables = store
            .author_tables(state.inner.config.author_table.clone())
            .map_err(drop)?;
        let from = crate::items::Tried {
            t: &state.inner.i18n,
            records: &*state.inner.staff_ports.records,
            items: &*state.inner.staff_ports.items,
            tables: &tables,
        };
        let answer = crate::items::tried(&from, &profile, &barcode)?;
        Ok::<_, ()>(answer.map(|answer| {
            let label = answer
                .proposed
                .map(|(item, number)| crate::items::label_with(&state, item, &number));
            serde_json::json!({"said": answer.said, "label": label})
        }))
    });
    match read.await {
        Ok(Ok(Ok(answer))) => axum::Json(answer).into_response(),
        Ok(Ok(Err(why))) => (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// A separate form leaves the barcode setting and existing Items intact.
pub(crate) async fn profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(mut fields): Form<ProfileFields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(pair) => pair,
        Err(r) => return *r,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let invalid = || {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            t.get("call-profile-invalid"),
        )
            .into_response()
    };
    if fields.action == "example" {
        return match fields.profile.examples() {
            Ok(examples) => examples.join("\n").into_response(),
            Err(_) => invalid(),
        };
    }
    let name = fields.name.trim().to_owned();
    if fields.profile.translation == elzevir_app::call_number::LanguageMark::None {
        // The form always shows a list to start from; without the rule it is not a choice.
        fields.profile.language_letters.clear();
        fields.profile.translator = elzevir_app::call_number::TranslatorMark::Never;
    } else if !fields.profile.valid_languages() && fields.action != "remove" {
        let message = t.get("call-language-letters-invalid");
        return (StatusCode::UNPROCESSABLE_ENTITY, message).into_response();
    }
    if fields.action == "trial" {
        if !fields.profile.valid() || fields.trial.len() > 256 {
            return invalid();
        }
        return trial(state.clone(), store, fields.profile, fields.trial).await;
    }
    if fields.action == "create" {
        let check = Arc::clone(&store);
        let candidate = name.clone();
        match tokio::task::spawn_blocking(move || {
            check.profiles().map(|ps| ps.contains_key(&candidate))
        })
        .await
        {
            Ok(Ok(false)) => {}
            Ok(Ok(true)) => return (StatusCode::CONFLICT, t.get("call-duplicate")).into_response(),
            _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
    let profile = match fields.action.as_str() {
        "create" | "save" if fields.profile.valid() => {
            let section = fields.profile.table_name.clone();
            let check = Arc::clone(&store);
            let file = state.inner.config.author_table.clone();
            // A selected section that fails verification still exists; generation refuses it.
            let present = tokio::task::spawn_blocking(move || {
                check
                    .author_tables(file)
                    .map(|tables| !matches!(tables.section(&section), Ok(None)))
            });
            let Ok(Ok(present)) = present.await else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            if fields.profile.uses_section(&fields.profile.table_name) && !present {
                let key = if fields.profile.table_name.is_empty() {
                    "call-no-table"
                } else {
                    "call-table-missing"
                };
                return (StatusCode::UNPROCESSABLE_ENTITY, t.get(key)).into_response();
            }
            Some(Box::new(fields.profile))
        }
        "remove" => None,
        _ => return invalid(),
    };
    let command = CatalogSettingsCommand::Profile {
        name,
        profile,
        row_version: fields.row_version,
    };
    match tokio::task::spawn_blocking(move || store.change(session.identity.id, command)).await {
        Ok(Ok(())) => {
            Redirect::to("/equipe/admin/catalogo?feito=salvo#call-profiles").into_response()
        }
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            (StatusCode::CONFLICT, t.get("call-profile-stale")).into_response()
        }
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::InvalidProfile))) => invalid(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

mod inspection {
    //! CN-01. A read-only view of the same snapshot used by Item previews.

    use elzevir_app::call_number::versions::{History, Impact};
    use elzevir_app::call_number::{Origin, Profile, Tables};
    use elzevir_domain::call_number::{MainEntry, NotationError, name_key};
    use elzevir_web_templates::{I18n, TableInspection, VersionRow};
    use std::cmp::Ordering;
    use std::collections::BTreeMap;

    use super::{PageParams, misfit_text, system_key};

    const PAGE_SIZE: usize = 15;

    /// CN-04c. The section generation reads now, managed or from the startup file.
    pub(super) fn inspect(
        tables: &Tables,
        versions: &BTreeMap<String, History>,
        params: &PageParams,
        profiles: &BTreeMap<String, Profile>,
        t: &I18n,
    ) -> TableInspection {
        let mut view = TableInspection {
            open: params.section.is_some() || params.heading.is_some(),
            selected: params.section.clone().unwrap_or_default(),
            heading: params.heading.clone().unwrap_or_default(),
            // An unverified section stays listed, with no entries to count.
            sections: std::iter::once("")
                .chain(tables.names())
                .filter(|id| !matches!(tables.origin(id), Origin::Absent))
                .map(|id| {
                    let count = tables.section(id).ok().flatten();
                    (id.to_owned(), count.map_or(0, |s| s.report().entries))
                })
                .collect(),
            ..Default::default()
        };
        view.users = profiles
            .iter()
            .filter(|(_, p)| p.uses_section(&view.selected))
            .map(|(name, _)| name.clone())
            .collect();
        view.origin = origin(tables.origin(&view.selected), t);
        if let Origin::Managed { managed, .. } = tables.origin(&view.selected) {
            view.misfit = misfit_text(profiles, &view.selected, managed.system, t);
        }
        // The list comes before any early return: rollback is the way out of a damaged
        // selection.
        version_list(&mut view, versions, profiles, t);
        let table = match tables.section(&view.selected) {
            Ok(Some(table)) => table,
            Ok(None) => {
                view.missing = true;
                return view;
            }
            Err(_) => {
                view.unverified = true;
                return view;
            }
        };
        let report = table.report();
        for (label, lines) in [
            ("inspect-unread", &report.not_understood),
            ("inspect-repeated", &report.repeated),
            ("inspect-order", &report.out_of_order),
        ] {
            if !lines.is_empty() {
                view.diagnostics.push((
                    t.get(label),
                    lines
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(", "),
                ));
            }
        }
        let mut matched = None;
        if !view.heading.trim().is_empty() {
            view.key = name_key(&view.heading);
            view.reason = t.get(match table.match_key(&view.key) {
                Err(NotationError::NoLetter) => "inspect-letter",
                Err(NotationError::NoEntryForLetter) => "inspect-absent",
                Ok((index, row)) => {
                    matched = Some(index);
                    if let Ok(n) = table.lookup(MainEntry::Filing(&view.heading), "", "") {
                        view.result = Some((n.entry, n.notation, row.line));
                    }
                    match row.key.cmp(&view.key) {
                        Ordering::Equal => "inspect-exact",
                        Ordering::Less => "inspect-previous",
                        Ordering::Greater => "inspect-first",
                    }
                }
            });
        }
        view.pages = report.entries.div_ceil(PAGE_SIZE).max(1);
        view.page = params
            .table_page
            .unwrap_or_else(|| matched.unwrap_or(0) / PAGE_SIZE + 1)
            .clamp(1, view.pages);
        let offset = (view.page - 1) * PAGE_SIZE;
        view.rows = table
            .rows(offset)
            .take(PAGE_SIZE)
            .enumerate()
            .map(|(i, r)| {
                (
                    r.line,
                    r.text.clone(),
                    r.number.clone(),
                    matched == Some(offset + i),
                )
            })
            .collect();
        view
    }

    /// The saved versions of the selected managed section, with what a rollback names.
    fn version_list(
        view: &mut TableInspection,
        versions: &BTreeMap<String, History>,
        profiles: &BTreeMap<String, Profile>,
        t: &I18n,
    ) {
        let Some(history) = versions.get(&view.selected) else {
            return;
        };
        let Ok(impact) = Impact::review(&view.selected, profiles) else {
            return;
        };
        view.revision = history.revision;
        impact.sha256().clone_into(&mut view.impact);
        view.versions = history
            .saved
            .iter()
            .map(|saved| VersionRow {
                version: saved.version,
                source: saved.source.clone(),
                edition: saved.edition.clone(),
                system: t.get(system_key(saved.system)),
                misfit: misfit_text(profiles, &view.selected, saved.system, t),
                digest: saved.sha256.get(..12).unwrap_or_default().to_owned(),
                selected: saved.version == history.selected,
            })
            .collect();
    }

    /// Where the selected section comes from, with its provenance when managed.
    fn origin(origin: Origin<'_>, t: &I18n) -> Vec<String> {
        match origin {
            Origin::Absent => Vec::new(),
            Origin::File => vec![t.get("inspect-origin-file")],
            Origin::Managed { managed, shadows } => {
                let (version, revision) =
                    (managed.version.to_string(), managed.revision.to_string());
                let mut lines = vec![t.get_texts(
                    "inspect-origin-managed",
                    &[
                        ("version", &version),
                        ("revision", &revision),
                        ("source", &managed.source),
                        ("edition", &managed.edition),
                    ],
                )];
                lines.push(match managed.system {
                    Some(_) => t.get_texts(
                        "inspect-origin-system",
                        &[("system", &t.get(system_key(managed.system)))],
                    ),
                    None => t.get("inspect-origin-no-system"),
                });
                if shadows {
                    lines.push(t.get("inspect-origin-shadow"));
                }
                lines
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use elzevir_app::call_number::{Managed, Origin, System};
        use elzevir_domain::call_number::AuthorTable;
        use elzevir_web_templates::I18n;
        use std::sync::Arc;

        #[test]
        fn the_origin_reads_in_both_languages() {
            let managed = Managed {
                revision: 3,
                version: 2,
                sha256: String::new(),
                source: "Local copy".into(),
                edition: "1969".into(),
                system: Some(System::CutterSanborn),
                table: Ok(Arc::new(AuthorTable::default())),
            };
            let origin = Origin::Managed {
                managed: &managed,
                shadows: true,
            };
            for (t, words) in [
                (
                    I18n::english().unwrap(),
                    ["saved version", "Cutter-Sanborn, declared", "replaces"],
                ),
                (
                    I18n::portuguese().unwrap(),
                    ["versão salva", "Cutter-Sanborn, declarado", "substitui"],
                ),
            ] {
                let lines = super::origin(origin, &t).join(" ");
                for word in words.iter().chain(&["Local copy", "1969"]) {
                    assert!(lines.contains(word), "{lines}");
                }
                assert_eq!(super::origin(Origin::Absent, &t), Vec::<String>::new());
                assert_eq!(super::origin(Origin::File, &t).len(), 1);
            }
        }
    }
}

/// Read one proposed section. Authenticate before buffering the bounded body.
pub(crate) async fn preview_table(
    State(state): State<AppState>,
    Query(mapping): Query<elzevir_app::call_number::preview::Mapping>,
    request: axum::extract::Request,
) -> Response {
    use elzevir_app::call_number::preview::{MAX_BYTES, check_view};
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let (session, store) = match open(&state, request.headers()) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let token = request
        .headers()
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok());
    if !token.is_some_and(|value| tokens_match(&session.csrf, value)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(slot) = SLOTS.try_acquire() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let Ok(bytes) = axum::body::to_bytes(request.into_body(), MAX_BYTES).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let table = state.inner.config.author_table.clone();
    tokio::task::spawn_blocking(move || {
        use elzevir_app::call_number::versions::Impact;
        let _slot = slot;
        // Compare with what generation reads now, a managed version included.
        let Ok(tables) = store.author_tables(table) else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let mut report = match check_view(&bytes, &mapping, &tables) {
            Ok(report) => report,
            Err(problem) => {
                return (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(problem)).into_response();
            }
        };
        if let Some(section) = mapping.section.as_deref() {
            let Ok(profiles) = store.profiles() else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            let Ok(impact) = Impact::review(section, &profiles) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            report.impact = Some(impact);
        }
        axum::Json(report).into_response()
    })
    .await
    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
