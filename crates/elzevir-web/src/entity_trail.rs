// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of an entity that holds no patron's data
//! (docs/specs/catalog/history.md, section 8): one page for every such entity, told apart
//! by what it reads with, who may open it and where it leads back. Its lines name no
//! patron.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::{KeptAuthorityMerge, UndoAuthorityMerge};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::donors::DonorId;
use elzevir_app::gifts::GiftEntryId;
use elzevir_app::sign_in_providers::ProviderId;
use elzevir_app::source_servers::ServerId;
use elzevir_app::trail::{
    TRAIL_PAGE_SIZE, TrailEntry, TrailPage, TrailReader, What, describe, record_kinds,
};
use elzevir_app::undo::Saved;
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{AgentId, SubjectId};
use elzevir_domain::policy::PolicyLevel;
use elzevir_web_templates::{I18n, StaffEntityTrail, TrailLine};

use crate::importing::repositories as repositories_page;
use crate::patron_trail::TrailQuery;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::trail_lines::{Words, desks};
use crate::{AppState, render};

/// What sets one entity's History apart.
struct Kept {
    entity: AuditEntity,
    /// Who may open it: whoever may open the entity's own page.
    access: fn(&AppState, &ActiveSession) -> bool,
    /// The menu entry the page belongs to.
    scope: &'static str,
    /// The entity's own page, the way back.
    page: fn(i64) -> String,
    /// The History's own address, for its page links.
    address: fn(i64) -> String,
    /// The heading's message for an entity that exists, with `$name`.
    about: &'static str,
    /// The heading's message for one that no longer exists, with `$number`.
    gone: &'static str,
    /// Where a deleted entity's History leads back to.
    list: &'static str,
    /// The way back's words.
    back: &'static str,
}

/// An authority is edited in the catalog's focused block, which has no address of its
/// own, so its History leads back to the catalog.
const CATALOG: &str = "/equipe/acervo";

const AGENT: Kept = Kept {
    entity: AuditEntity::Agent,
    access: crate::staff_bar::catalogues,
    scope: "acervo",
    page: |_| CATALOG.to_owned(),
    address: |id| format!("/equipe/acervo/autoridade/{id}/historico"),
    about: "trail-agent-about",
    gone: "trail-agent-gone",
    list: CATALOG,
    back: "trail-catalog-back",
};

const SUBJECT: Kept = Kept {
    entity: AuditEntity::Subject,
    access: crate::staff_bar::catalogues,
    scope: "acervo",
    page: |_| CATALOG.to_owned(),
    address: |id| format!("/equipe/acervo/assunto/{id}/historico"),
    about: "trail-subject-about",
    gone: "trail-subject-gone",
    list: CATALOG,
    back: "trail-catalog-back",
};

const VENDOR: Kept = Kept {
    entity: AuditEntity::Vendor,
    access: crate::vendors::keeps_vendors,
    scope: "",
    page: |id| crate::vendors::page_of(VendorId(id)),
    address: |id| format!("{}/historico", crate::vendors::page_of(VendorId(id))),
    about: "trail-vendor-about",
    gone: "trail-vendor-gone",
    list: "/equipe/aquisicao/fornecedores",
    back: "trail-vendor-back",
};

/// A donor is called by the number, so the page names nobody (gifts.md, item 14).
const DONOR: Kept = Kept {
    entity: AuditEntity::Donor,
    access: crate::donors::keeps_donors,
    scope: "",
    page: |id| crate::donors::page_of(DonorId(id)),
    address: |id| format!("{}/historico", crate::donors::page_of(DonorId(id))),
    about: "trail-donor-about",
    gone: "trail-donor-gone",
    list: crate::donors::LIST,
    back: "trail-donor-back",
};

/// An entry without a purchase is called by its number (gifts.md, item 26).
const GIFT_ENTRY: Kept = Kept {
    entity: AuditEntity::GiftEntry,
    access: crate::gifts::keeps_gifts,
    scope: "",
    page: |id| crate::gifts::page_of(GiftEntryId(id)),
    address: |id| format!("{}/historico", crate::gifts::page_of(GiftEntryId(id))),
    about: "trail-gift-entry-about",
    gone: "trail-gift-entry-gone",
    list: crate::gifts::LIST,
    back: "trail-gift-entry-back",
};

const SUBSCRIPTION: Kept = Kept {
    entity: AuditEntity::Subscription,
    access: crate::serials::subscriptions::sees_subscriptions,
    scope: "",
    page: |id| format!("/equipe/periodicos/assinaturas/{id}"),
    address: |id| format!("/equipe/periodicos/assinaturas/{id}/alteracoes"),
    about: "trail-subscription-about",
    gone: "trail-subscription-gone",
    list: "/equipe/periodicos/assinaturas",
    back: "trail-subscription-back",
};

const BASKET: Kept = Kept {
    entity: AuditEntity::Basket,
    access: crate::baskets::keeps_baskets,
    scope: "",
    page: |id| format!("/equipe/aquisicao/cestas/{id}"),
    address: |id| format!("/equipe/aquisicao/cestas/{id}/historico"),
    about: "trail-basket-about",
    gone: "trail-basket-gone",
    list: "/equipe/aquisicao/cestas",
    back: "trail-basket-back",
};

const ORDER_LINE: Kept = Kept {
    entity: AuditEntity::OrderLine,
    access: crate::order_line_pages::keeps_order_lines,
    scope: "",
    page: |id| format!("/equipe/aquisicao/linhas/{id}"),
    address: |id| format!("/equipe/aquisicao/linhas/{id}/historico"),
    about: "trail-order-line-about",
    gone: "trail-order-line-gone",
    list: "/equipe/aquisicao/cestas",
    back: "trail-order-line-back",
};

const INVOICE: Kept = Kept {
    entity: AuditEntity::Invoice,
    access: crate::invoices::keeps_invoices,
    scope: "",
    page: |id| format!("{}/{id}", crate::invoices::LIST),
    address: |id| format!("{}/{id}/historico", crate::invoices::LIST),
    about: "trail-invoice-about",
    gone: "trail-invoice-gone",
    list: crate::invoices::LIST,
    back: "trail-invoice-back",
};

/// A fund is kept on its budget's page, which the History does not know, so it leads
/// back to the budgets.
const FUND: Kept = Kept {
    entity: AuditEntity::Fund,
    access: crate::budgets::keeps_budgets,
    scope: "",
    page: |_| BUDGETS.to_owned(),
    address: |id| format!("/equipe/aquisicao/fundos/{id}/historico"),
    about: "trail-fund-about",
    gone: "trail-fund-gone",
    list: BUDGETS,
    back: "trail-fund-back",
};

const BUDGET: Kept = Kept {
    entity: AuditEntity::Budget,
    access: crate::budgets::keeps_budgets,
    scope: "",
    page: |id| format!("{BUDGETS}/{id}"),
    address: |id| format!("{BUDGETS}/{id}/historico"),
    about: "trail-budget-about",
    gone: "trail-budget-gone",
    list: BUDGETS,
    back: "trail-budget-back",
};

/// The list of budgets.
const BUDGETS: &str = "/equipe/aquisicao/orcamentos";

/// The staff profiles and their accounts, on one page.
const PROFILES: &str = "/equipe/admin/perfis";

const STAFF_ACCOUNT: Kept = Kept {
    entity: AuditEntity::StaffAccount,
    access: crate::staff_bar::manages_staff,
    scope: "",
    // The account's own page (staff-profiles.md, item 32).
    page: |id| format!("{PROFILES}/contas/{id}"),
    address: |id| format!("{PROFILES}/contas/{id}/historico"),
    about: "trail-staff-account-about",
    gone: "trail-staff-account-gone",
    list: PROFILES,
    back: "trail-staff-account-back",
};

const STAFF_PROFILE: Kept = Kept {
    entity: AuditEntity::StaffProfile,
    access: crate::staff_bar::manages_staff,
    scope: "",
    page: |_| PROFILES.to_owned(),
    address: |id| format!("{PROFILES}/{id}/historico"),
    about: "trail-staff-profile-about",
    gone: "trail-staff-profile-gone",
    list: PROFILES,
    back: "trail-profiles-back",
};

/// The patron categories, on one page.
const CATEGORIES: &str = "/equipe/leitores/categorias";

const CATEGORY: Kept = Kept {
    entity: AuditEntity::PatronCategory,
    access: crate::staff_bar::manages_patrons,
    scope: "",
    page: |_| CATEGORIES.to_owned(),
    address: |id| format!("{CATEGORIES}/{id}/historico"),
    about: "trail-category-about",
    gone: "trail-category-gone",
    list: CATEGORIES,
    back: "trail-categories-back",
};

/// The institution's circulation rules, one entity.
const RULES: Kept = Kept {
    entity: AuditEntity::CirculationRules,
    access: crate::staff_bar::sets_rules,
    scope: "",
    page: |_| "/equipe/admin/regras".to_owned(),
    address: |_| "/equipe/admin/regras/historico".to_owned(),
    about: "trail-rules-about",
    gone: "trail-rules-about",
    list: "/equipe/admin/regras",
    back: "trail-rules-back",
};

/// The catalog settings, one row of settings.
const CATALOG_SETTINGS: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::catalog_settings::offered,
    scope: "",
    page: |_| "/equipe/admin/catalogo".to_owned(),
    address: |_| "/equipe/admin/catalogo/historico".to_owned(),
    about: "trail-catalog-settings-about",
    gone: "trail-catalog-settings-about",
    list: "/equipe/admin/catalogo",
    back: "trail-catalog-settings-back",
};

/// The rules of what the public does not see, one entity.
const OPAC_RULES: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::opac_rules::offered,
    scope: "",
    page: |_| crate::opac_rules::PAGE.to_owned(),
    address: |_| format!("{}/historico", crate::opac_rules::PAGE),
    about: "trail-opac-rules-about",
    gone: "trail-opac-rules-about",
    list: crate::opac_rules::PAGE,
    back: "trail-opac-rules-back",
};

/// The modules the library switches (docs/specs/operations/modules.md, item 25), one entity.
const MODULES: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::module_pages::offered,
    scope: "",
    page: |_| crate::module_pages::PAGE.to_owned(),
    address: |_| format!("{}/historico", crate::module_pages::PAGE),
    about: "modules-title",
    gone: "modules-title",
    list: crate::module_pages::PAGE,
    back: "modules-back",
};

/// The sets offered for harvest (docs/specs/opac/oai-pmh.md, item 11i), one entity.
const HARVEST_SETS: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::harvest_sets::offered,
    scope: "",
    page: |_| crate::harvest_sets::LIST.to_owned(),
    address: |_| format!("{}/historico", crate::harvest_sets::LIST),
    about: "trail-harvest-sets-about",
    gone: "trail-harvest-sets-about",
    list: crate::harvest_sets::LIST,
    back: "harvest-sets-back",
};

/// The repositories the library harvests (docs/specs/catalog/oai-harvesting.md, section 3),
/// one entity.
const REPOSITORIES: Kept = Kept {
    entity: AuditEntity::Settings,
    access: repositories_page::offered,
    scope: "",
    page: |_| repositories_page::LIST.to_owned(),
    address: |_| format!("{}/historico", repositories_page::LIST),
    about: "repositories-title",
    gone: "repositories-title",
    list: repositories_page::LIST,
    back: "repositories-back",
};

/// The self-check terminals (docs/specs/circulation/sip2.md, item 40), one entity.
const SELF_CHECK: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::self_check_terminals::offered,
    scope: "",
    page: |_| crate::self_check_terminals::LIST.to_owned(),
    address: |_| format!("{}/historico", crate::self_check_terminals::LIST),
    about: "terminals-title",
    gone: "terminals-title",
    list: crate::self_check_terminals::LIST,
    back: "terminals-back",
};

/// The self-service stations (docs/specs/circulation/self-service.md, item 15), one entity.
const SELF_SERVICE: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::self_service::stations::offered,
    scope: "",
    page: |_| crate::self_service::stations::LIST.to_owned(),
    address: |_| format!("{}/historico", crate::self_service::stations::LIST),
    about: "stations-title",
    gone: "stations-title",
    list: crate::self_service::stations::LIST,
    back: "stations-back",
};

/// The servers records are copied from (docs/specs/catalog/copy-cataloging.md, item 4).
const SOURCE_SERVER: Kept = Kept {
    entity: AuditEntity::SourceServer,
    access: crate::source_servers::offered,
    scope: "",
    page: |id| crate::source_servers::page_of(ServerId(id)),
    address: |id| format!("{}/historico", crate::source_servers::page_of(ServerId(id))),
    about: "trail-source-server-about",
    gone: "trail-source-server-gone",
    list: crate::source_servers::LIST,
    back: "trail-source-server-back",
};

/// The providers of the institution's sign-in
/// (docs/specs/operations/institutional-login.md, item 7).
const SIGN_IN_PROVIDER: Kept = Kept {
    entity: AuditEntity::SignInProvider,
    access: crate::institutional_login::offered,
    scope: "",
    page: |id| crate::institutional_login::page_of(ProviderId(id)),
    address: |id| {
        format!(
            "{}/historico",
            crate::institutional_login::page_of(ProviderId(id))
        )
    },
    about: "trail-sign-in-about",
    gone: "trail-sign-in-gone",
    list: crate::institutional_login::LIST,
    back: "trail-sign-in-back",
};

/// A saved report (docs/specs/operations/reports.md, "Reports of the institution", item 7).
/// Whether the account may open this one is asked before the page is read.
const REPORT: Kept = Kept {
    entity: AuditEntity::Report,
    access: crate::report_studio::uses_studio,
    scope: "",
    page: |id| format!("/equipe/relatorios/estudio/{id}/historico"),
    address: |id| format!("/equipe/relatorios/estudio/{id}/alteracoes"),
    about: "trail-report-about",
    gone: "trail-report-gone",
    list: crate::report_studio::institution::LIST,
    back: "trail-report-back",
};

/// An address outside the accounts that gets results of reports
/// (docs/specs/operations/reports.md, "Delivery of a report", item 11).
const REPORT_DESTINATION: Kept = Kept {
    entity: AuditEntity::ReportDestination,
    access: crate::report_studio::delivery::keeps_destinations,
    scope: "",
    page: |_| crate::report_studio::delivery::DESTINATIONS.to_owned(),
    address: |id| {
        format!(
            "{}/{id}/historico",
            crate::report_studio::delivery::DESTINATIONS
        )
    },
    about: "trail-report-destination-about",
    gone: "trail-report-destination-gone",
    list: crate::report_studio::delivery::DESTINATIONS,
    back: "trail-report-destination-back",
};

/// A task of the server, whose name is the interface's and not the store's.
const TASK: Kept = Kept {
    entity: AuditEntity::Task,
    access: crate::tasks::offered,
    scope: "",
    page: crate::tasks::page_of,
    address: |id| format!("{}/historico", crate::tasks::page_of(id)),
    about: "trail-task-about",
    gone: "trail-task-about",
    list: crate::tasks::PATH,
    back: "trail-task-back",
};

/// The default values of a new record, one entity.
const RECORD_DEFAULTS: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::record_defaults::offered,
    scope: "",
    page: |_| crate::record_defaults::PAGE.to_owned(),
    address: |_| format!("{}/historico", crate::record_defaults::PAGE),
    about: "defaults-title",
    gone: "defaults-title",
    list: crate::record_defaults::PAGE,
    back: "trail-opac-rules-back",
};

/// The record templates, one entity.
const FORM_TEMPLATES: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::form_templates::offered,
    scope: "",
    page: |_| crate::form_templates::PAGE.to_owned(),
    address: |_| format!("{}/historico", crate::form_templates::PAGE),
    about: "form-templates-title",
    gone: "form-templates-title",
    list: crate::form_templates::PAGE,
    back: "form-templates-back",
};

/// What the library expects of a record, one entity.
const QUALITY_RULES: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::quality_rules::offered,
    scope: "",
    page: |_| crate::quality_rules::PAGE.to_owned(),
    address: |_| format!("{}/historico", crate::quality_rules::PAGE),
    about: "trail-quality-rules-about",
    gone: "trail-quality-rules-about",
    list: crate::quality_rules::PAGE,
    back: "trail-opac-rules-back",
};

/// The institution's policy choices, the row `circulation_settings`
/// (docs/specs/operations/policy-choices.md, item 21).
const CIRCULATION_CHOICES: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::circulation_choices::offered,
    scope: "",
    page: |_| "/equipe/admin/escolhas".to_owned(),
    address: |_| "/equipe/admin/escolhas/historico".to_owned(),
    about: "trail-choices-about",
    gone: "trail-choices-about",
    list: "/equipe/admin/escolhas",
    back: "trail-choices-back",
};

/// The AI Center, one more row of settings (docs/specs/interface/assistant.md, item 2.9).
const AI_CENTER: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::ai_settings::offered,
    scope: "",
    page: |_| "/equipe/admin/ia".to_owned(),
    address: |_| "/equipe/admin/ia/historico".to_owned(),
    about: "trail-ai-about",
    gone: "trail-ai-about",
    list: "/equipe/admin/ia",
    back: "trail-ai-back",
};

/// The portal's appearance, the other row of settings.
const APPEARANCE: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::staff_bar::sets_appearance,
    scope: "",
    page: |_| "/equipe/admin/aparencia".to_owned(),
    address: |_| "/equipe/admin/aparencia/historico".to_owned(),
    about: "trail-appearance-about",
    gone: "trail-appearance-about",
    list: "/equipe/admin/aparencia",
    back: "trail-appearance-back",
};

/// A cash register. The uses of it have a History each.
const CASH_REGISTER: Kept = Kept {
    entity: AuditEntity::CashRegister,
    access: crate::cash::operates,
    scope: "",
    page: |id| format!("{}/{id}", crate::cash::PATH),
    address: |id| format!("{}/{id}/historico", crate::cash::PATH),
    about: "trail-cash-register-about",
    // A register is archived and never deleted.
    gone: "trail-cash-register-about",
    list: crate::cash::PATH,
    back: "cash-go-register",
};

/// One use of a cash register.
const CASH_SESSION: Kept = Kept {
    entity: AuditEntity::CashSession,
    access: crate::cash::operates,
    scope: "",
    page: |id| format!("{}/sessoes/{id}", crate::cash::PATH),
    address: |id| format!("{}/sessoes/{id}/historico", crate::cash::PATH),
    about: "cash-session-named",
    gone: "cash-session-named",
    list: crate::cash::PATH,
    back: "trail-cash-session-back",
};

/// An article the library sells.
const SALE_ARTICLE: Kept = Kept {
    entity: AuditEntity::SaleArticle,
    access: crate::sales::keeps,
    scope: "",
    page: |id| format!("{}/{id}", crate::sales::ARTICLES),
    address: |id| format!("{}/{id}/historico", crate::sales::ARTICLES),
    about: "trail-article-about",
    // An article is archived and never deleted.
    gone: "trail-article-about",
    list: crate::sales::ARTICLES,
    back: "trail-article-back",
};

/// A sale.
const SALE: Kept = Kept {
    entity: AuditEntity::Sale,
    access: crate::sales::sells,
    scope: "",
    page: |id| format!("{}/{id}", crate::sales::PATH),
    address: |id| format!("{}/{id}/historico", crate::sales::PATH),
    about: "sales-numbered",
    gone: "sales-numbered",
    list: crate::sales::PATH,
    back: "trail-sale-back",
};

/// A connection with a vendor.
const EDI_CONNECTION: Kept = Kept {
    entity: AuditEntity::EdiConnection,
    access: crate::edi::connects,
    scope: "",
    page: |id| format!("{}/{id}", crate::edi::CONNECTIONS),
    address: |id| format!("{}/{id}/historico", crate::edi::CONNECTIONS),
    about: "trail-edi-connection-about",
    gone: "trail-edi-connection-gone",
    list: crate::edi::CONNECTIONS,
    back: "trail-edi-connection-back",
};

/// A message of a vendor.
const EDI_MESSAGE: Kept = Kept {
    entity: AuditEntity::EdiMessage,
    access: crate::edi::reads,
    scope: "",
    page: |id| format!("{}/{id}", crate::edi::MESSAGES),
    address: |id| format!("{}/{id}/historico", crate::edi::MESSAGES),
    about: "trail-edi-message-about",
    gone: "trail-edi-message-gone",
    list: crate::edi::PATH,
    back: "trail-edi-message-back",
};

/// The codes vendors know the library by, one entity.
const EDI_CODES: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::edi::connects,
    scope: "",
    page: |_| crate::edi::CODES.to_owned(),
    address: |_| format!("{}/historico", crate::edi::CODES),
    about: "edi-own-codes",
    gone: "edi-own-codes",
    list: crate::edi::CODES,
    back: "trail-edi-codes-back",
};

/// A patron who gets books at home.
const AT_HOME: Kept = Kept {
    entity: AuditEntity::HomeDelivery,
    access: crate::home_delivery::keeps,
    scope: "",
    page: |id| crate::home_delivery::address(elzevir_domain::patron::PatronId(id)),
    address: |id| {
        let page = crate::home_delivery::address(elzevir_domain::patron::PatronId(id));
        format!("{page}/historico")
    },
    about: "trail-at-home-about",
    gone: "trail-at-home-gone",
    list: crate::home_delivery::PATH,
    back: "trail-at-home-back",
};

/// Who takes books to patrons at home, one entity.
const AT_HOME_HELPERS: Kept = Kept {
    entity: AuditEntity::Settings,
    access: crate::home_delivery::keeps,
    scope: "",
    page: |_| crate::home_delivery::HELPERS.to_owned(),
    address: |_| format!("{}/historico", crate::home_delivery::HELPERS),
    about: "at-home-helpers",
    gone: "at-home-helpers",
    list: crate::home_delivery::HELPERS,
    back: "trail-at-home-helpers-back",
};

/// A rotation.
const ROTATION: Kept = Kept {
    entity: AuditEntity::Rotation,
    access: crate::rotations::keeps,
    scope: "",
    page: |id| format!("{}/{id}", crate::rotations::PLANS),
    address: |id| format!("{}/{id}/historico", crate::rotations::PLANS),
    about: "trail-rotation-about",
    gone: "trail-rotation-gone",
    list: crate::rotations::PLANS,
    back: "trail-rotation-back",
};

/// A copy of an article from our own shelves.
const ARTICLE_COPY: Kept = Kept {
    entity: AuditEntity::ArticleCopy,
    access: crate::copies::handles,
    scope: "",
    page: |id| format!("{}/{id}", crate::copies::PATH),
    address: |id| format!("{}/{id}/historico", crate::copies::PATH),
    about: "trail-copies-about",
    gone: "trail-copies-gone",
    list: crate::copies::PATH,
    back: "ill-back",
};

/// A course.
const COURSE: Kept = Kept {
    entity: AuditEntity::Course,
    access: crate::courses::opens,
    scope: "",
    page: |id| format!("{}/{id}", crate::courses::PATH),
    address: |id| format!("{}/{id}/historico", crate::courses::PATH),
    about: "trail-course-about",
    gone: "trail-course-gone",
    list: crate::courses::PATH,
    back: "courses-go-course",
};

/// A period of a course.
const COURSE_OFFERING: Kept = Kept {
    entity: AuditEntity::CourseOffering,
    access: crate::courses::opens,
    scope: "",
    page: |id| format!("{}/ofertas/{id}", crate::courses::PATH),
    address: |id| format!("{}/ofertas/{id}/historico", crate::courses::PATH),
    about: "trail-course-period-about",
    gone: "trail-course-period-gone",
    list: crate::courses::PATH,
    back: "trail-course-period-back",
};

/// A partner library.
const PARTNER: Kept = Kept {
    entity: AuditEntity::PartnerLibrary,
    access: crate::interlibrary::keeps_partners,
    scope: "",
    page: |id| format!("{}/{id}", crate::interlibrary::PARTNERS),
    address: |id| format!("{}/{id}/historico", crate::interlibrary::PARTNERS),
    about: "trail-partner-about",
    gone: "trail-partner-gone",
    list: crate::interlibrary::PARTNERS,
    back: "partners-go",
};

/// An agreement about electronic resources.
const ONLINE_AGREEMENT: Kept = Kept {
    entity: AuditEntity::OnlineAgreement,
    access: crate::online_collection::sees_agreements,
    scope: "",
    page: |id| format!("{}/{id}", crate::online_collection::AGREEMENTS),
    address: |id| format!("{}/{id}/historico", crate::online_collection::AGREEMENTS),
    about: "trail-online-agreement-about",
    gone: "trail-online-agreement-gone",
    list: crate::online_collection::AGREEMENTS,
    back: "online-agreements-go",
};

/// A platform of electronic resources.
const ONLINE_PLATFORM: Kept = Kept {
    entity: AuditEntity::OnlinePlatform,
    access: crate::online_collection::sees_packages,
    scope: "",
    page: |id| format!("{}/{id}", crate::online_collection::PLATFORMS),
    address: |id| format!("{}/{id}/historico", crate::online_collection::PLATFORMS),
    about: "trail-online-platform-about",
    gone: "trail-online-platform-gone",
    list: crate::online_collection::PLATFORMS,
    back: "online-platforms-go",
};

/// A package of electronic resources.
const ONLINE_PACKAGE: Kept = Kept {
    entity: AuditEntity::OnlinePackage,
    access: crate::online_collection::sees_packages,
    scope: "",
    page: |id| format!("{}/{id}", crate::online_collection::PACKAGES),
    address: |id| format!("{}/{id}/historico", crate::online_collection::PACKAGES),
    about: "trail-online-package-about",
    gone: "trail-online-package-gone",
    list: crate::online_collection::PACKAGES,
    back: "online-packages-go",
};

/// A request between libraries.
const REQUEST: Kept = Kept {
    entity: AuditEntity::InterlibraryRequest,
    access: crate::interlibrary::sees_requests,
    scope: "",
    page: |id| format!("{}/{id}", crate::interlibrary::REQUESTS),
    address: |id| format!("{}/{id}/historico", crate::interlibrary::REQUESTS),
    about: "trail-ill-about",
    gone: "trail-ill-gone",
    list: crate::interlibrary::REQUESTS,
    back: "ill-back",
};

/// A batch of requests between libraries.
const REQUEST_BATCH: Kept = Kept {
    entity: AuditEntity::InterlibraryBatch,
    access: crate::interlibrary::sees_requests,
    scope: "",
    page: |id| format!("{}/{id}", crate::interlibrary::BATCHES),
    address: |id| format!("{}/{id}/historico", crate::interlibrary::BATCHES),
    about: "trail-ill-batch-about",
    gone: "trail-ill-batch-gone",
    list: crate::interlibrary::BATCHES,
    back: "ill-batch-go",
};

/// The registries of branches, shelving places, collections and policies.
const REGISTRIES: &str = "/equipe/admin/cadastros";

const BRANCH: Kept = Kept {
    entity: AuditEntity::Branch,
    access: crate::staff_bar::catalogues,
    scope: "",
    page: |_| REGISTRIES.to_owned(),
    address: |id| format!("{REGISTRIES}/bibliotecas/{id}/historico"),
    about: "trail-branch-about",
    gone: "trail-branch-gone",
    list: REGISTRIES,
    back: "trail-registries-back",
};

const POLICY: Kept = Kept {
    entity: AuditEntity::CirculationPolicy,
    access: crate::staff_bar::catalogues,
    scope: "",
    page: |_| REGISTRIES.to_owned(),
    address: |id| format!("{REGISTRIES}/politicas/{id}/historico"),
    about: "trail-policy-about",
    gone: "trail-policy-gone",
    list: REGISTRIES,
    back: "trail-registries-back",
};

/// The records of the History pages of section 8 a hub page's "Recent" section lists
/// (interface §22 item 19), with their hub and, for an entity there is one of, its id.
const RECENT: &[(&str, &Kept, Option<i64>)] = &[
    ("authorities", &AGENT, None),
    ("authorities", &SUBJECT, None),
    ("serials", &SUBSCRIPTION, None),
    ("acquisitions", &VENDOR, None),
    ("acquisitions", &DONOR, None),
    ("acquisitions", &GIFT_ENTRY, None),
    ("acquisitions", &BASKET, None),
    ("acquisitions", &ORDER_LINE, None),
    ("acquisitions", &INVOICE, None),
    ("acquisitions", &FUND, None),
    ("acquisitions", &BUDGET, None),
    ("patrons", &CATEGORY, None),
    ("administration", &STAFF_ACCOUNT, None),
    ("administration", &STAFF_PROFILE, None),
    ("administration", &BRANCH, None),
    ("administration", &POLICY, None),
    ("administration", &SOURCE_SERVER, None),
    ("administration", &SIGN_IN_PROVIDER, None),
    ("reports", &REPORT_DESTINATION, None),
    ("administration", &TASK, None),
    (
        "administration",
        &RULES,
        Some(elzevir_app::audit_entities::RULES),
    ),
    (
        "administration",
        &CATALOG_SETTINGS,
        Some(elzevir_app::audit_entities::CATALOG_SETTINGS),
    ),
    (
        "administration",
        &OPAC_RULES,
        Some(elzevir_app::audit_entities::OPAC_SETTINGS),
    ),
    (
        "administration",
        &QUALITY_RULES,
        Some(elzevir_app::audit_entities::QUALITY_SETTINGS),
    ),
    (
        "administration",
        &RECORD_DEFAULTS,
        Some(elzevir_app::audit_entities::RECORD_DEFAULTS),
    ),
    (
        "administration",
        &FORM_TEMPLATES,
        Some(elzevir_app::audit_entities::FORM_TEMPLATES),
    ),
    (
        "administration",
        &MODULES,
        Some(elzevir_app::audit_entities::MODULES),
    ),
    (
        "administration",
        &HARVEST_SETS,
        Some(elzevir_app::audit_entities::OAI_SETS),
    ),
    (
        "catalog",
        &REPOSITORIES,
        Some(elzevir_app::audit_entities::HARVEST_SOURCES),
    ),
    (
        "administration",
        &SELF_CHECK,
        Some(elzevir_app::audit_entities::SIP_TERMINALS),
    ),
    (
        "administration",
        &SELF_SERVICE,
        Some(elzevir_app::audit_entities::SELF_SERVICE),
    ),
    (
        "circulation",
        &AT_HOME_HELPERS,
        Some(elzevir_app::audit_entities::HOME_DELIVERY_HELPERS),
    ),
    (
        "acquisitions",
        &EDI_CODES,
        Some(elzevir_app::audit_entities::EDI_OWN_CODES),
    ),
    (
        "administration",
        &APPEARANCE,
        Some(elzevir_app::audit_entities::APPEARANCE),
    ),
    (
        "administration",
        &AI_CENTER,
        Some(elzevir_app::audit_entities::AI_CENTER),
    ),
];

/// The kinds of record of section 8 that `hub`'s "Recent" section lists.
pub(crate) fn recent_entities(hub: &str) -> Vec<AuditEntity> {
    let mut entities: Vec<AuditEntity> = RECENT
        .iter()
        .filter(|(home, ..)| *home == hub)
        .map(|(_, kept, _)| kept.entity)
        .collect();
    entities.dedup();
    entities
}

/// Where a recent record leads, for an operator who may open its History: the record's
/// own page when it has one, else its History. `None` for a record of another hub, or one
/// the operator may not open.
pub(crate) fn recent_link(
    hub: &str,
    entity: AuditEntity,
    id: i64,
    state: &AppState,
    session: &ActiveSession,
) -> Option<String> {
    let (_, kept, _) = RECENT.iter().find(|(home, kept, fixed)| {
        *home == hub && kept.entity == entity && fixed.is_none_or(|fixed| fixed == id)
    })?;
    if !(kept.access)(state, session) {
        return None;
    }
    let page = (kept.page)(id);
    Some(if page == kept.list {
        (kept.address)(id)
    } else {
        page
    })
}

/// The History pages of section 8.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/autoridade/{id}/historico", get(agent))
        .route("/equipe/acervo/assunto/{id}/historico", get(subject))
        .route("/equipe/aquisicao/fornecedores/{id}/historico", get(vendor))
        .route("/equipe/aquisicao/doadores/{id}/historico", get(donor))
        .route("/equipe/aquisicao/doacoes/{id}/historico", get(gift_entry))
        .route(
            "/equipe/admin/servidores/{id}/historico",
            get(source_server),
        )
        .route(
            "/equipe/admin/login-da-instituicao/{id}/historico",
            get(sign_in_provider),
        )
        .route("/equipe/admin/tarefas/{id}/historico", get(task))
        .route(
            "/equipe/periodicos/assinaturas/{id}/alteracoes",
            get(subscription),
        )
        .route("/equipe/aquisicao/cestas/{id}/historico", get(basket))
        .route("/equipe/aquisicao/linhas/{id}/historico", get(order_line))
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/historico",
            get(invoice),
        )
        .route("/equipe/aquisicao/fundos/{id}/historico", get(fund))
        .route("/equipe/aquisicao/orcamentos/{id}/historico", get(budget))
        .route(
            "/equipe/admin/perfis/contas/{id}/historico",
            get(staff_account),
        )
        .route("/equipe/admin/perfis/{id}/historico", get(staff_profile))
        .route(
            "/equipe/admin/cadastros/bibliotecas/{id}/historico",
            get(branch),
        )
        .route(
            "/equipe/admin/cadastros/politicas/{id}/historico",
            get(policy),
        )
        .route("/equipe/leitores/categorias/{id}/historico", get(category))
        .route("/equipe/relatorios/estudio/{id}/alteracoes", get(report))
        .route(
            "/equipe/relatorios/destinos/{id}/historico",
            get(report_destination),
        )
        .route("/equipe/admin/regras/historico", get(rules))
        .route("/equipe/admin/catalogo/historico", get(catalog_settings))
        .route("/equipe/admin/visibilidade/historico", get(opac_rules))
        .route("/equipe/admin/qualidade/historico", get(quality_rules))
        .route(
            "/equipe/admin/valores-padrao/historico",
            get(record_defaults),
        )
        .route(
            "/equipe/admin/modelos-de-cadastro/historico",
            get(form_templates),
        )
        .route("/equipe/admin/modulos/historico", get(modules))
        .route("/equipe/admin/coleta/historico", get(harvest_sets))
        .route(
            "/equipe/acervo/importar/repositorios/historico",
            get(repositories),
        )
        .route("/equipe/admin/autoatendimento/historico", get(self_check))
        .route("/equipe/admin/aparencia/historico", get(appearance))
        .route("/equipe/admin/escolhas/historico", get(circulation_choices))
        .route("/equipe/admin/ia/historico", get(ai_center))
}

/// A History page's handler: the path's id and the page asked for, read as `$kept` says.
macro_rules! page {
    ($(#[$doc:meta])* $name:ident, $kept:expr) => {
        $(#[$doc])*
        pub(crate) async fn $name(
            State(state): State<AppState>,
            headers: HeaderMap,
            Path(id): Path<i64>,
            Query(query): Query<TrailQuery>,
        ) -> Response {
            history(&state, &headers, id, query.page(), &$kept).await
        }
    };
}

page!(
    /// `GET /equipe/acervo/autoridade/{id}/historico`: a name authority's History.
    agent,
    AGENT
);
page!(
    /// `GET /equipe/acervo/assunto/{id}/historico`: a subject authority's History.
    subject,
    SUBJECT
);
page!(
    /// `GET /equipe/aquisicao/fornecedores/{id}/historico`: a vendor's History.
    vendor,
    VENDOR
);
page!(
    /// `GET /equipe/admin/servidores/{id}/historico`: a server's History.
    source_server,
    SOURCE_SERVER
);
page!(
    /// `GET /equipe/admin/login-da-instituicao/{id}/historico`: the History of a provider of
    /// the institution's sign-in.
    sign_in_provider,
    SIGN_IN_PROVIDER
);
page!(
    /// `GET /equipe/relatorios/destinos/{id}/historico`: a destination's History.
    report_destination,
    REPORT_DESTINATION
);
page!(
    /// `GET /equipe/admin/tarefas/{id}/historico`: who asked for a task to run.
    task,
    TASK
);
page!(
    /// `GET /equipe/aquisicao/doadores/{id}/historico`: a donor's History.
    donor,
    DONOR
);
page!(
    /// `GET /equipe/aquisicao/doacoes/{id}/historico`: the History of an entry without a
    /// purchase.
    gift_entry,
    GIFT_ENTRY
);
page!(
    /// `GET /equipe/periodicos/assinaturas/{id}/alteracoes`: a subscription's History. Its
    /// `/historico` is the serial history the subscription keeps (Koha's
    /// `subscriptionhistory`), so the History takes another address.
    subscription,
    SUBSCRIPTION
);
page!(
    /// `GET /equipe/aquisicao/cestas/{id}/historico`: a basket's History.
    basket,
    BASKET
);
page!(
    /// `GET /equipe/aquisicao/linhas/{id}/historico`: an order line's History.
    order_line,
    ORDER_LINE
);
page!(
    /// `GET /equipe/aquisicao/notas-fiscais/{id}/historico`: an invoice's History.
    invoice,
    INVOICE
);
page!(
    /// `GET /equipe/aquisicao/fundos/{id}/historico`: a fund's History.
    fund,
    FUND
);
page!(
    /// `GET /equipe/aquisicao/orcamentos/{id}/historico`: a budget's History.
    budget,
    BUDGET
);
page!(
    /// `GET /equipe/admin/perfis/contas/{id}/historico`: a staff account's History.
    staff_account,
    STAFF_ACCOUNT
);
page!(
    /// `GET /equipe/admin/perfis/{id}/historico`: a staff profile's History.
    staff_profile,
    STAFF_PROFILE
);
page!(
    /// `GET /equipe/admin/cadastros/bibliotecas/{id}/historico`: a branch's History.
    branch,
    BRANCH
);
page!(
    /// `GET /equipe/admin/cadastros/politicas/{id}/historico`: a circulation policy's
    /// History.
    policy,
    POLICY
);

page!(
    /// `GET /equipe/leitores/categorias/{id}/historico`: a patron category's History.
    category,
    CATEGORY
);

/// The handler of an entity there is one of: the page asked for, read as `$kept` says
/// for the entity's fixed id.
macro_rules! one {
    ($(#[$doc:meta])* $name:ident, $kept:expr, $id:expr) => {
        $(#[$doc])*
        pub(crate) async fn $name(
            State(state): State<AppState>,
            headers: HeaderMap,
            Query(query): Query<TrailQuery>,
        ) -> Response {
            history(&state, &headers, $id, query.page(), &$kept).await
        }
    };
}

one!(
    /// `GET /equipe/admin/regras/historico`: the circulation rules' History.
    rules,
    RULES,
    elzevir_app::audit_entities::RULES
);
one!(
    /// `GET /equipe/admin/catalogo/historico`: the catalog settings' History.
    catalog_settings,
    CATALOG_SETTINGS,
    elzevir_app::audit_entities::CATALOG_SETTINGS
);
one!(
    /// `GET /equipe/admin/visibilidade/historico`: the History of the rules of what the
    /// public does not see.
    opac_rules,
    OPAC_RULES,
    elzevir_app::audit_entities::OPAC_SETTINGS
);
one!(
    /// `GET /equipe/admin/qualidade/historico`: the History of what the library expects of
    /// a record.
    quality_rules,
    QUALITY_RULES,
    elzevir_app::audit_entities::QUALITY_SETTINGS
);
one!(
    /// `GET /equipe/admin/valores-padrao/historico`: the History of the default values of
    /// a new record.
    record_defaults,
    RECORD_DEFAULTS,
    elzevir_app::audit_entities::RECORD_DEFAULTS
);
one!(
    /// `GET /equipe/admin/modelos-de-cadastro/historico`: the History of the record
    /// templates.
    form_templates,
    FORM_TEMPLATES,
    elzevir_app::audit_entities::FORM_TEMPLATES
);
one!(
    /// `GET /equipe/admin/modulos/historico`: the History of the modules.
    modules,
    MODULES,
    elzevir_app::audit_entities::MODULES
);
one!(
    /// `GET /equipe/admin/coleta/historico`: the History of the sets offered for harvest.
    harvest_sets,
    HARVEST_SETS,
    elzevir_app::audit_entities::OAI_SETS
);
one!(
    /// `GET /equipe/acervo/importar/repositorios/historico`: the repositories' History.
    repositories,
    REPOSITORIES,
    elzevir_app::audit_entities::HARVEST_SOURCES
);
one!(
    /// `GET /equipe/admin/autoatendimento/historico`: the self-check terminals' History.
    self_check,
    SELF_CHECK,
    elzevir_app::audit_entities::SIP_TERMINALS
);
one!(
    /// `GET /equipe/admin/estacoes/historico`: the self-service stations' History.
    self_service,
    SELF_SERVICE,
    elzevir_app::audit_entities::SELF_SERVICE
);
one!(
    /// `GET /equipe/aquisicao/edi/codigos/historico`: the History of the library's codes.
    edi_codes,
    EDI_CODES,
    elzevir_app::audit_entities::EDI_OWN_CODES
);
one!(
    /// `GET /equipe/circulacao/entrega-em-casa/ajudantes/historico`: the History of who helps.
    home_delivery_helpers,
    AT_HOME_HELPERS,
    elzevir_app::audit_entities::HOME_DELIVERY_HELPERS
);
one!(
    /// `GET /equipe/admin/escolhas/historico`: the policy choices' History.
    circulation_choices,
    CIRCULATION_CHOICES,
    elzevir_app::audit_entities::CIRCULATION_SETTINGS
);
one!(
    /// `GET /equipe/admin/ia/historico`: the AI Center's History.
    ai_center,
    AI_CENTER,
    elzevir_app::audit_entities::AI_CENTER
);
one!(
    /// `GET /equipe/admin/aparencia/historico`: the appearance's History.
    appearance,
    APPEARANCE,
    elzevir_app::audit_entities::APPEARANCE
);

/// `GET /equipe/relatorios/estudio/{id}/alteracoes`: a report's History. That of a report of
/// one person is only theirs. One that is gone was of the institution, because a person's own
/// is never deleted.
pub(crate) async fn report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    match crate::report_studio::institution::may_read(&state, &headers, id).await {
        Ok(()) => history(&state, &headers, id, query.page(), &REPORT).await,
        Err(response) => response,
    }
}

/// The History of a cash register, or of one use of it, for who works at its branch, which
/// the caller has asked (docs/specs/circulation/cash-register.md, item 42).
pub(crate) async fn of_cash(
    state: &AppState,
    headers: &HeaderMap,
    of: crate::cash::Logged,
    query: &TrailQuery,
) -> Response {
    let (id, kept) = match of {
        crate::cash::Logged::Register(register) => (register.0, CASH_REGISTER),
        crate::cash::Logged::Session(session) => (session.0, CASH_SESSION),
    };
    history(state, headers, id, query.page(), &kept).await
}

/// The History of a sale, for who works at its branch, or of an article, which the caller has
/// asked (docs/specs/circulation/sales.md, item 22).
pub(crate) async fn of_sales(
    state: &AppState,
    headers: &HeaderMap,
    of: crate::sales::Logged,
    query: &TrailQuery,
) -> Response {
    let (id, kept) = match of {
        crate::sales::Logged::Article(article) => (article.0, SALE_ARTICLE),
        crate::sales::Logged::Sale(sale) => (sale.0, SALE),
    };
    history(state, headers, id, query.page(), &kept).await
}

/// The History of a connection with a vendor, one that no longer exists too
/// (docs/specs/acquisitions/edifact.md, item 35).
pub(crate) async fn of_edi_connection(
    state: &AppState,
    headers: &HeaderMap,
    connection: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, connection, query.page(), &EDI_CONNECTION).await
}

/// The History of a message of a vendor (the same item).
pub(crate) async fn of_edi_message(
    state: &AppState,
    headers: &HeaderMap,
    message: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, message, query.page(), &EDI_MESSAGE).await
}

/// The History of a patron who gets books at home
/// (docs/specs/circulation/home-delivery.md, item 16).
pub(crate) async fn of_home_delivery(
    state: &AppState,
    headers: &HeaderMap,
    patron: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, patron, query.page(), &AT_HOME).await
}

/// The History of a rotation, one that no longer exists too
/// (docs/specs/circulation/rotation.md, item 17).
pub(crate) async fn of_rotation(
    state: &AppState,
    headers: &HeaderMap,
    rotation: elzevir_app::rotations::RotationId,
    query: &TrailQuery,
) -> Response {
    history(state, headers, rotation.0, query.page(), &ROTATION).await
}

/// The History of a copy from our own shelves
/// (docs/specs/circulation/article-copies.md, item 23).
pub(crate) async fn of_copy(
    state: &AppState,
    headers: &HeaderMap,
    request: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, request, query.page(), &ARTICLE_COPY).await
}

/// The History of a course, or of one of its periods
/// (docs/specs/circulation/course-reserves.md, item 22).
pub(crate) async fn of_courses(
    state: &AppState,
    headers: &HeaderMap,
    of: crate::courses::Logged,
    query: &TrailQuery,
) -> Response {
    let (id, kept) = match of {
        crate::courses::Logged::Course(course) => (course.0, COURSE),
        crate::courses::Logged::Offering(offering) => (offering.0, COURSE_OFFERING),
    };
    history(state, headers, id, query.page(), &kept).await
}

/// The History of a request between libraries
/// (docs/specs/circulation/interlibrary-loan.md, item 29).
pub(crate) async fn of_request(
    state: &AppState,
    headers: &HeaderMap,
    request: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, request, query.page(), &REQUEST).await
}

/// The History of a batch of requests (docs/specs/circulation/interlibrary-loan.md, item 108).
pub(crate) async fn of_request_batch(
    state: &AppState,
    headers: &HeaderMap,
    batch: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, batch, query.page(), &REQUEST_BATCH).await
}

/// The History of a partner library (docs/specs/circulation/interlibrary-loan.md, item 13).
pub(crate) async fn of_partner(
    state: &AppState,
    headers: &HeaderMap,
    partner: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, partner, query.page(), &PARTNER).await
}

/// The History of an agreement about electronic resources
/// (docs/specs/acquisitions/electronic-resources.md).
pub(crate) async fn of_online_agreement(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, id, query.page(), &ONLINE_AGREEMENT).await
}

/// The History of a platform of electronic resources
/// (docs/specs/acquisitions/electronic-resources.md).
pub(crate) async fn of_online_platform(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, id, query.page(), &ONLINE_PLATFORM).await
}

/// The History of a package of electronic resources
/// (docs/specs/acquisitions/electronic-resources.md).
pub(crate) async fn of_online_package(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
    query: &TrailQuery,
) -> Response {
    history(state, headers, id, query.page(), &ONLINE_PACKAGE).await
}

/// What the page read.
struct Read {
    /// The periods of courses the lines name.
    courses: BTreeMap<i64, String>,
    name: Option<String>,
    page: TrailPage,
    /// What each entry on the page did.
    whats: Vec<What>,
    /// The names of the branches the lines name.
    branches: BTreeMap<i64, String>,
    /// The names of the patron categories the lines name.
    categories: BTreeMap<i64, String>,
    /// The last renaming of an authority, which can be undone.
    undo: Option<i64>,
    /// The merges into an authority that can be undone.
    merges: Vec<KeptAuthorityMerge>,
}

async fn history(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
    page: usize,
    kept: &Kept,
) -> Response {
    let Some(session) = current_session(state, headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !(kept.access)(state, &session) {
        return crate::refusal::lacking(&session, |session| (kept.access)(state, session));
    }
    let Some(trail) = state.trail.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let entity = kept.entity;
    let history = Arc::clone(&state.inner.staff_ports.history);
    let read = tokio::task::spawn_blocking(move || {
        let offset = (page - 1).saturating_mul(TRAIL_PAGE_SIZE);
        let read = trail.trail(entity, id, offset, TRAIL_PAGE_SIZE)?;
        let earlier = earlier_records(trail.as_ref(), entity, id, &read.entries)?;
        let whats: Vec<What> = read
            .entries
            .iter()
            .zip(&earlier)
            .map(|(entry, earlier)| describe(entry, earlier.as_ref()))
            .collect();
        let branches = branches_named(trail.as_ref(), &read.entries, &whats)?;
        let categories = categories_named(trail.as_ref(), &whats)?;
        Ok::<_, CatalogReadError>(Read {
            name: trail.name(entity, id)?,
            courses: crate::trail_lines::courses(trail.as_ref(), &whats)?,
            whats,
            branches,
            categories,
            // Of these entities, only an authority's name goes back (undo.md, item 17).
            undo: saved(entity, id).and_then(|saved| crate::undoing::last_of(&*history, saved)),
            merges: match saved(entity, id) {
                Some(Saved::Authority(kept)) => history.authority_merges(kept)?,
                _ => Vec::new(),
            },
            page: read,
        })
    })
    .await;
    let Ok(Ok(read)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let words = Words::plain(t)
        .naming_branches(read.branches)
        .naming_courses(read.courses)
        .naming_categories(read.categories);
    let pages = read.page.total.div_ceil(TRAIL_PAGE_SIZE).max(1);
    let lines = read
        .page
        .entries
        .iter()
        .zip(read.whats)
        .map(|(entry, what)| TrailLine {
            undo: (Some(entry.seq) == read.undo).then(|| crate::undoing::address(entry.seq)),
            unmerge: read
                .merges
                .iter()
                .filter(|merge| merge.merge == entry.seq)
                .map(|merge| unmerging(t, merge))
                .collect(),
            ..words.line(entry, what)
        })
        .collect();
    let name = match elzevir_app::tasks::Task::from_number(id) {
        Some(task) if entity == AuditEntity::Task => Some(crate::tasks::name(t, task)),
        None if entity == AuditEntity::Task => return StatusCode::NOT_FOUND.into_response(),
        _ => read.name,
    };
    let (about, back) = match name {
        Some(name) => (
            t.get_texts(kept.about, &[("name", &name), ("number", &id.to_string())]),
            (kept.page)(id),
        ),
        None => (
            t.get_with(kept.gone, "number", &id.to_string()),
            kept.list.to_owned(),
        ),
    };
    render(&StaffEntityTrail {
        t,
        scope: kept.scope,
        about,
        back: (back, t.get(kept.back)),
        hint: t.get("trail-entity-hint"),
        lines,
        total: u64::try_from(read.page.total).unwrap_or(u64::MAX),
        page: u64::try_from(page).unwrap_or(u64::MAX),
        pages: u64::try_from(pages).unwrap_or(u64::MAX),
        address: (kept.address)(id),
    })
}

/// The names of the patron categories the lines speak of.
fn categories_named(
    trail: &dyn TrailReader,
    whats: &[What],
) -> Result<BTreeMap<i64, String>, CatalogReadError> {
    let mut categories = BTreeMap::new();
    for what in whats {
        if let What::Excepted {
            level: PolicyLevel::Category(category),
            ..
        } = what
            && let Some(name) = trail.name(AuditEntity::PatronCategory, category.0)?
        {
            categories.insert(category.0, name);
        }
    }
    Ok(categories)
}

/// The names of the branches the lines speak of: where each act happened, and those the act
/// itself is about.
fn branches_named(
    trail: &dyn TrailReader,
    entries: &[TrailEntry],
    whats: &[What],
) -> Result<BTreeMap<i64, String>, CatalogReadError> {
    let mut branches = desks(trail, entries)?;
    for what in whats {
        let named: &[i64] = match what {
            What::Reports { branch, .. } | What::ActiveBranch { branch } => {
                std::slice::from_ref(branch)
            }
            What::Reach {
                branches: Some(branches),
            } => branches,
            What::Excepted {
                level: PolicyLevel::Branch(branch),
                ..
            } => std::slice::from_ref(&branch.0),
            _ => &[],
        };
        for branch in named {
            if let Some(name) = trail.name(AuditEntity::Branch, *branch)? {
                branches.insert(*branch, name);
            }
        }
    }
    Ok(branches)
}

/// "Undo the merge of …", and where.
fn unmerging(t: &I18n, merge: &KeptAuthorityMerge) -> (String, String) {
    let (removed, heading) = &merge.removed;
    let undo = UndoAuthorityMerge {
        merge: merge.merge,
        removed: *removed,
    };
    (
        t.get_with("undo-authority-link", "heading", heading),
        crate::authority_unmerging::address(undo),
    )
}

/// What of `entity` a save can be undone in.
const fn saved(entity: AuditEntity, id: i64) -> Option<Saved> {
    match entity {
        AuditEntity::Agent => Some(Saved::Authority(LinkedAuthority::Agent(AgentId(id)))),
        AuditEntity::Subject => Some(Saved::Authority(LinkedAuthority::Subject(SubjectId(id)))),
        _ => None,
    }
}

/// For each change of a record on the page, the record before it: the next older one on
/// the page, or the newest before the page. Only the changes (not the first record) look
/// for one.
fn earlier_records(
    trail: &dyn TrailReader,
    entity: AuditEntity,
    id: i64,
    entries: &[TrailEntry],
) -> Result<Vec<Option<TrailEntry>>, CatalogReadError> {
    let kinds = record_kinds(entity);
    let record = |entry: &TrailEntry| kinds.contains(&entry.kind.as_str());
    entries
        .iter()
        .enumerate()
        .map(|(at, entry)| {
            if !record(entry) {
                return Ok(None);
            }
            match entries.iter().skip(at + 1).find(|older| record(older)) {
                Some(older) => Ok(Some(older.clone())),
                None => trail.latest_before(entity, id, entry.seq, kinds),
            }
        })
        .collect()
}
