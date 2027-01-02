// SPDX-License-Identifier: GPL-3.0-or-later
//! The modules of this server and the only way to their ports
//! (docs/specs/operations/modules.md, items 7 to 10).

use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::{MatchedPath, Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use elzevir_app::cash::CashDesk;
use elzevir_app::courses::CourseDesk;
use elzevir_app::edi::{Edi, EdiServers};
use elzevir_app::home_delivery::HomeDelivery;
use elzevir_app::interlibrary::batches::Batches;
use elzevir_app::interlibrary::copies::ArticleCopies;
use elzevir_app::interlibrary::own::OwnRequests;
use elzevir_app::interlibrary::partner_answers::AnswerDoor;
use elzevir_app::interlibrary::partner_system::PartnerSystems;
use elzevir_app::interlibrary::partners::Partners;
use elzevir_app::interlibrary::requests::Requests;
use elzevir_app::modules::{ModuleSettings, ModuleSwitches};
use elzevir_app::offline::OfflineDesk;
use elzevir_app::online_collection::OnlineCollection;
use elzevir_app::online_collection::title_search::LooseTitleIndex;
use elzevir_app::reading_lists::ReadingLists;
use elzevir_app::repository::{PublicRepository, RepositoryDesk};
use elzevir_app::rotations::Rotations;
use elzevir_app::sales::SalesDesk;
use elzevir_app::staff_api_reads::StaffApiReads;
use elzevir_app::submissions::SubmissionDesk;
use elzevir_app::system_accounts::SystemAccounts;
use elzevir_app::system_requests::SystemRequests;
use elzevir_data::module::Module;
use jiff::civil::Date;

use crate::{AppState, repository, repository_staff};

/// The switches, and the ports of each module, which answer only while it is on.
#[derive(Clone, Default)]
pub(crate) struct Modules {
    switches: ModuleSwitches,
    repository: Option<repository::Access>,
    desk: Option<repository_staff::Desk>,
    offline: Option<crate::offline::Desks>,
    cash: Option<crate::cash::Drawers>,
    sales: Option<Arc<dyn SalesDesk>>,
    rotations: Option<Arc<dyn Rotations>>,
    edi: Option<Arc<dyn Edi>>,
    edi_servers: Option<Arc<dyn EdiServers>>,
    home_delivery: Option<Arc<dyn HomeDelivery>>,
    copies: Option<Arc<dyn ArticleCopies>>,
    courses: Option<Arc<dyn CourseDesk>>,
    reading_lists: Option<Arc<dyn ReadingLists>>,
    partners: Option<Arc<dyn Partners>>,
    partner_systems: Option<Arc<dyn PartnerSystems>>,
    answer_door: Option<Arc<dyn AnswerDoor>>,
    requests: Option<Arc<dyn Requests>>,
    request_batches: Option<Arc<dyn Batches>>,
    own_requests: Option<Arc<dyn OwnRequests>>,
    online_collection: Option<Arc<dyn OnlineCollection>>,
    self_service: Option<crate::SelfServiceDesk>,
    loose_titles: Option<Arc<dyn LooseTitleIndex>>,
    staff_api: Option<crate::staff_api::StaffApi>,
    works: Option<crate::academic_deposits::Works>,
    /// The day the bar of the OPAC was last told whether a reading list is open.
    bar_told: Arc<Mutex<Option<Date>>>,
    /// Where the library switches them.
    pub(crate) settings: Option<Arc<dyn ModuleSettings>>,
}

impl Modules {
    /// The public side of the repository.
    pub(crate) fn repository(&self) -> Option<&repository::Access> {
        self.repository.as_ref().filter(|_| self.repository_is_on())
    }

    /// The staff side of the repository.
    pub(crate) fn repository_desk(&self) -> Option<&repository_staff::Desk> {
        self.desk.as_ref().filter(|_| self.repository_is_on())
    }

    /// What the desks did without the server.
    pub(crate) fn offline(&self) -> Option<&crate::offline::Desks> {
        let on = self.switches.is_on(Module::Offline);
        self.offline.as_ref().filter(|_| on)
    }

    /// The cash registers.
    pub(crate) fn cash(&self) -> Option<&crate::cash::Drawers> {
        let on = self.switches.is_on(Module::Cash);
        self.cash.as_ref().filter(|_| on)
    }

    /// The articles and the sales.
    pub(crate) fn sales(&self) -> Option<&Arc<dyn SalesDesk>> {
        let on = self.switches.is_on(Module::Sales);
        self.sales.as_ref().filter(|_| on)
    }

    /// EDIFACT with vendors.
    pub(crate) fn edi(&self) -> Option<&Arc<dyn Edi>> {
        let on = self.switches.is_on(Module::Edi);
        self.edi.as_ref().filter(|_| on)
    }

    /// Where the servers of those vendors are kept, while the module is on.
    pub(crate) fn edi_servers(&self) -> Option<&Arc<dyn EdiServers>> {
        self.edi_servers.as_ref().filter(|_| self.edi().is_some())
    }

    /// Books taken to patrons at home.
    pub(crate) fn home_delivery(&self) -> Option<&Arc<dyn HomeDelivery>> {
        let on = self.switches.is_on(Module::HomeDelivery);
        self.home_delivery.as_ref().filter(|_| on)
    }

    /// The rotations of Items among branches.
    pub(crate) fn rotations(&self) -> Option<&Arc<dyn Rotations>> {
        let on = self.switches.is_on(Module::Rotation);
        self.rotations.as_ref().filter(|_| on)
    }

    /// The copies of articles from our own shelves.
    pub(crate) fn article_copies(&self) -> Option<&Arc<dyn ArticleCopies>> {
        let on = self.switches.is_on(Module::ArticleCopies);
        self.copies.as_ref().filter(|_| on)
    }

    /// The courses and what is aside for them.
    pub(crate) fn courses(&self) -> Option<&Arc<dyn CourseDesk>> {
        let on = self.switches.is_on(Module::CourseReserves);
        self.courses.as_ref().filter(|_| on)
    }

    /// The reading lists of the courses.
    pub(crate) fn reading_lists(&self) -> Option<&Arc<dyn ReadingLists>> {
        let on = self.switches.is_on(Module::CourseReserves);
        self.reading_lists.as_ref().filter(|_| on)
    }

    /// The partner libraries.
    pub(crate) fn partners(&self) -> Option<&Arc<dyn Partners>> {
        let on = self.switches.is_on(Module::InterlibraryLoan);
        self.partners.as_ref().filter(|_| on)
    }

    /// The systems of the partner libraries.
    pub(crate) fn partner_systems(&self) -> Option<&Arc<dyn PartnerSystems>> {
        let on = self.switches.is_on(Module::InterlibraryLoan);
        self.partner_systems.as_ref().filter(|_| on)
    }

    /// Where the systems of the partner libraries answer.
    pub(crate) fn answer_door(&self) -> Option<&Arc<dyn AnswerDoor>> {
        let on = self.switches.is_on(Module::InterlibraryLoan);
        self.answer_door.as_ref().filter(|_| on)
    }

    /// The requests between libraries.
    pub(crate) fn requests(&self) -> Option<&Arc<dyn Requests>> {
        let on = self.switches.is_on(Module::InterlibraryLoan);
        self.requests.as_ref().filter(|_| on)
    }

    /// The batches of requests between libraries.
    pub(crate) fn request_batches(&self) -> Option<&Arc<dyn Batches>> {
        let on = self.switches.is_on(Module::InterlibraryLoan);
        self.request_batches.as_ref().filter(|_| on)
    }

    /// What patrons ask of other libraries on the OPAC.
    pub(crate) fn own_requests(&self) -> Option<&Arc<dyn OwnRequests>> {
        let on = self.has_interlibrary_loan();
        self.own_requests.as_ref().filter(|_| on)
    }

    /// What the library subscribes to.
    pub(crate) fn online_collection(&self) -> Option<&Arc<dyn OnlineCollection>> {
        let on = self.switches.is_on(Module::ElectronicResources);
        self.online_collection.as_ref().filter(|_| on)
    }

    /// The stations where patrons serve themselves.
    pub(crate) fn self_service(&self) -> Option<&crate::SelfServiceDesk> {
        let on = self.switches.is_on(Module::SelfService);
        self.self_service.as_ref().filter(|_| on)
    }

    /// The search of the titles of packages without a record.
    pub(crate) fn loose_titles(&self) -> Option<&Arc<dyn LooseTitleIndex>> {
        self.loose_titles.as_ref()
    }

    /// The API of the other systems of the institution.
    pub(crate) fn staff_api(&self) -> Option<&crate::staff_api::StaffApi> {
        let on = self.switches.is_on(Module::StaffApi);
        self.staff_api.as_ref().filter(|_| on)
    }

    /// The works authors send, which have nowhere to go without the repository.
    pub(crate) fn works(&self) -> Option<&crate::academic_deposits::Works> {
        let on = self.switches.is_on(Module::AcademicDeposits) && self.repository_is_on();
        self.works.as_ref().filter(|_| on)
    }

    /// Whether the library lends and borrows between libraries.
    pub(crate) fn has_interlibrary_loan(&self) -> bool {
        self.switches.is_on(Module::InterlibraryLoan)
    }

    /// Whether Items are kept for patrons between two days.
    pub(crate) fn has_bookings(&self) -> bool {
        self.switches.is_on(Module::Bookings)
    }

    /// Whether a hold may ask for a loan to be returned sooner.
    pub(crate) fn has_recalls(&self) -> bool {
        self.switches.is_on(Module::Recalls)
    }

    /// Whether the bar still has to learn if a reading list is open on `today`, which it
    /// is told once a day and after each change of the courses.
    fn bar_waits(&self, today: Date) -> bool {
        let mut told = self.bar_told.lock().unwrap_or_else(PoisonError::into_inner);
        told.replace(today) != Some(today)
    }

    /// Has the bar learn again whether a reading list is open.
    fn ask_again(&self) {
        *self.bar_told.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn repository_is_on(&self) -> bool {
        self.switches.is_on(Module::Repository)
    }

    /// Whether the choice `key` of the policy is there: the ones of a module go with it.
    pub(crate) fn has_choice(&self, key: &str) -> bool {
        Module::of_choice(key).is_none_or(|module| self.switches.is_on(module))
    }

    /// Whether the permission `name` may be given: the ones of a module go with it.
    pub(crate) fn has_permission(&self, name: &str) -> bool {
        Module::of_permission(name).is_none_or(|module| self.switches.is_on(module))
    }

    /// Whether the hub `key` is there: the hub of a module goes with it.
    pub(crate) fn has_hub(&self, key: &str) -> bool {
        Module::of_hub(key).is_none_or(|module| self.switches.is_on(module))
    }
}

impl AppState {
    /// Whether the library has a digital repository now.
    pub(crate) fn has_repository(&self) -> bool {
        self.modules.repository_is_on()
    }

    /// The switches of this server, shared with every copy of the state.
    #[must_use]
    pub fn module_switches(&self) -> ModuleSwitches {
        self.modules.switches.clone()
    }

    /// Asks `switches` which modules are on: the store's, so that pages and commands agree.
    #[must_use]
    pub fn with_module_switches(mut self, switches: ModuleSwitches) -> Self {
        self.modules.switches = switches;
        self
    }

    /// Lets the staff switch the modules (docs/specs/operations/modules.md, item 21).
    #[must_use]
    pub fn with_module_settings(mut self, settings: Arc<dyn ModuleSettings>) -> Self {
        self.modules.settings = Some(settings);
        self
    }

    /// Attach staff repository operations to the institution's existing writer.
    #[must_use]
    pub fn with_repository_desk(mut self, port: Arc<dyn RepositoryDesk>) -> Self {
        self.modules.desk = Some(repository_staff::Desk::new(port));
        self
    }

    /// Lets the staff send what a desk did without the server
    /// (docs/specs/circulation/offline.md, item 29).
    #[must_use]
    pub fn with_offline_desk(mut self, port: Arc<dyn OfflineDesk>) -> Self {
        self.modules.offline = Some(crate::offline::Desks::new(port));
        self
    }

    /// Gives the desks their cash registers
    /// (docs/specs/circulation/cash-register.md, item 31).
    #[must_use]
    pub fn with_cash_desk(mut self, port: Arc<dyn CashDesk>) -> Self {
        self.modules.cash = Some(crate::cash::Drawers::new(port));
        self
    }

    /// Lets the staff sell at the desk (docs/specs/circulation/sales.md, item 1).
    #[must_use]
    pub fn with_sales_desk(mut self, port: Arc<dyn SalesDesk>) -> Self {
        self.modules.sales = Some(port);
        self
    }

    /// Lets the staff receive the messages of vendors by EDIFACT
    /// (docs/specs/acquisitions/edifact.md, item 23).
    #[must_use]
    pub fn with_edi(mut self, port: Arc<dyn Edi>) -> Self {
        self.modules.edi = Some(port);
        self
    }

    /// Lets the staff say the servers of those vendors (the same document, item 91).
    #[must_use]
    pub fn with_edi_servers(mut self, port: Arc<dyn EdiServers>) -> Self {
        self.modules.edi_servers = Some(port);
        self
    }

    /// Lets the staff take books to patrons at home
    /// (docs/specs/circulation/home-delivery.md, item 1).
    #[must_use]
    pub fn with_home_delivery(mut self, port: Arc<dyn HomeDelivery>) -> Self {
        self.modules.home_delivery = Some(port);
        self
    }

    /// Lets the staff take Items from branch to branch on a plan
    /// (docs/specs/circulation/rotation.md, item 1).
    #[must_use]
    pub fn with_rotations(mut self, port: Arc<dyn Rotations>) -> Self {
        self.modules.rotations = Some(port);
        self
    }

    /// Lets patrons ask for copies of articles
    /// (docs/specs/circulation/article-copies.md, item 1).
    #[must_use]
    pub fn with_article_copies(mut self, port: Arc<dyn ArticleCopies>) -> Self {
        self.modules.copies = Some(port);
        self
    }

    /// Lets the staff set Items aside for courses
    /// (docs/specs/circulation/course-reserves.md, item 19).
    #[must_use]
    pub fn with_course_desk(mut self, port: Arc<dyn CourseDesk>) -> Self {
        self.modules.courses = Some(port);
        self
    }

    /// Lets the staff keep the reading lists of the courses, and readers see them
    /// (docs/specs/circulation/course-reserves.md, items 25 to 26e).
    #[must_use]
    pub fn with_reading_lists(mut self, port: Arc<dyn ReadingLists>) -> Self {
        self.modules.reading_lists = Some(port);
        self
    }

    /// Lets the staff keep the partner libraries
    /// (docs/specs/circulation/interlibrary-loan.md, item 12).
    #[must_use]
    pub fn with_partners(mut self, port: Arc<dyn Partners>) -> Self {
        self.modules.partners = Some(port);
        self
    }

    /// Lets the staff say what the system of a partner is and ask by it
    /// (docs/specs/circulation/interlibrary-loan.md, section 15). It is over the same
    /// registry as [`Self::with_partners`].
    #[must_use]
    pub fn with_partner_systems(mut self, port: Arc<dyn PartnerSystems>) -> Self {
        self.modules.partner_systems = Some(port);
        self
    }

    /// Lets the systems of the partners answer what they were asked for
    /// (docs/specs/circulation/interlibrary-loan.md, section 16).
    #[must_use]
    pub fn with_partner_answers(mut self, door: Arc<dyn AnswerDoor>) -> Self {
        self.modules.answer_door = Some(door);
        self
    }

    /// Opens the stations where patrons serve themselves
    /// (docs/specs/circulation/self-service.md).
    #[must_use]
    pub fn with_self_service(mut self, desk: crate::SelfServiceDesk) -> Self {
        self.modules.self_service = Some(desk);
        self
    }

    /// Lets the staff keep what the library subscribes to
    /// (docs/specs/acquisitions/electronic-resources.md).
    #[must_use]
    pub fn with_online_collection(mut self, port: Arc<dyn OnlineCollection>) -> Self {
        self.modules.online_collection = Some(port);
        self
    }

    /// Connects the search of the titles of packages without a record
    /// (docs/specs/acquisitions/electronic-resources.md, section 12). Without it the public
    /// search shows none.
    #[must_use]
    pub fn with_loose_titles(mut self, index: Arc<dyn LooseTitleIndex>) -> Self {
        self.modules.loose_titles = Some(index);
        self
    }

    /// Lets other systems of the institution call the staff API
    /// (docs/specs/operations/staff-api.md).
    #[must_use]
    pub fn with_staff_api(
        mut self,
        accounts: Arc<dyn SystemAccounts>,
        reads: Arc<dyn StaffApiReads>,
        requests: Arc<dyn SystemRequests>,
    ) -> Self {
        let api = crate::staff_api::StaffApi::new(accounts, reads, requests);
        self.modules.staff_api = Some(api);
        self
    }

    /// Lets the staff ask other libraries for books and copies, and answer theirs
    /// (docs/specs/circulation/interlibrary-loan.md, section 3).
    #[must_use]
    pub fn with_interlibrary_requests(mut self, port: Arc<dyn Requests>) -> Self {
        self.modules.requests = Some(port);
        self
    }

    /// Lets the staff follow requests in batches
    /// (docs/specs/circulation/interlibrary-loan.md, section 13).
    #[must_use]
    pub fn with_request_batches(mut self, port: Arc<dyn Batches>) -> Self {
        self.modules.request_batches = Some(port);
        self
    }

    /// Lets patrons ask for books of other libraries on the OPAC
    /// (docs/specs/circulation/interlibrary-loan.md, section 6).
    #[must_use]
    pub fn with_own_interlibrary_requests(mut self, port: Arc<dyn OwnRequests>) -> Self {
        self.modules.own_requests = Some(port);
        self
    }

    /// Lets authors send works to the repository on the OPAC
    /// (docs/specs/repository/academic-output.md, section 5).
    #[must_use]
    pub fn with_works(mut self, port: Arc<dyn SubmissionDesk>) -> Self {
        self.modules.works = Some(crate::academic_deposits::Works::new(port));
        self
    }

    /// Connect public deposit pages and downloads for this institution.
    #[must_use]
    pub fn with_repository(mut self, port: Arc<dyn PublicRepository>) -> Self {
        self.modules.repository = Some(repository::Access::new(port));
        self
    }
}

/// Takes the `Allow` header away from an answer that says nothing is there: the router
/// writes it after every layer, for a method the address does not have, and it would tell
/// that the address of a module that is off exists (item 9).
pub(crate) fn without_methods(mut response: Response) -> Response {
    if response.status() == StatusCode::NOT_FOUND {
        response.headers_mut().remove(header::ALLOW);
    }
    response
}

/// Answers an address of a module that is off as one that never existed (item 9), and
/// keeps the scopes of the OPAC bar in step with the repository.
pub(crate) async fn gate(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let module = request
        .extensions()
        .get::<MatchedPath>()
        .and_then(|route| Module::of_route(route.as_str()));
    if module.is_some_and(|module| !state.modules.switches.is_on(module)) {
        if request.uri().path().starts_with("/api/") {
            return crate::api::unknown().await;
        }
        // Not kept, as for any other address that is not there: the module may come back.
        return (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")]).into_response();
    }
    state
        .inner
        .i18n
        .set_repository(state.modules.repository().is_some());
    state
        .inner
        .i18n
        .set_asks_elsewhere(state.has_accounts() && state.modules.own_requests().is_some());
    link_reading_lists(&state).await;
    let changes = module == Some(Module::CourseReserves) && request.method() == Method::POST;
    let response = next.run(request).await;
    if changes {
        state.modules.ask_again();
    }
    response
}

/// Links the bar of the OPAC to the reading lists while the library keeps courses and one
/// of their lists is open (docs/specs/circulation/course-reserves.md, item 26a).
async fn link_reading_lists(state: &AppState) {
    let Some(lists) = state.modules.reading_lists().cloned() else {
        state.inner.i18n.set_reading_lists(false);
        state.modules.ask_again();
        return;
    };
    let today = crate::patrons::today(state);
    if !state.modules.bar_waits(today) {
        return;
    }
    match tokio::task::spawn_blocking(move || lists.open_courses(today)).await {
        Ok(Ok(open)) => state.inner.i18n.set_reading_lists(!open.is_empty()),
        // The bar stays as it was, and the next page asks again.
        Ok(Err(_)) | Err(_) => state.modules.ask_again(),
    }
}
