// SPDX-License-Identifier: GPL-3.0-or-later
//! Askama templates for the OPAC and the staff interface, kept in their own crate to bound rebuild time.
//!
//! Templates never contain interface text: every string comes from Fluent through [`I18n`]
//! (English first, then Brazilian Portuguese; docs/architecture/04-decisions.md, §1 item 7).

mod advanced_panel;
mod bar_suggestions;
pub use bar_suggestions::{BarSuggestion, BarSuggestions, LastPatrons};
mod browse_headings;
pub use browse_headings::{FewerWordsLine, HeadingLine, HeadingsView, Suggestion};
mod report_delivery;
mod report_editor;
mod report_institution;
mod report_kept;
mod report_run;
mod report_schedules;
mod report_statement;
mod search_feed;
mod self_renewal;
mod self_service;
mod staff_interlibrary;
mod staff_invoices;
mod staff_repository;
pub use opac_discharges::{
    DischargeAnswer, OpacDischargeCheck, OpacDischargeRow, OpacDischargeWaiting, OpacDischarges,
};
pub use opac_interlibrary::{OpacIllForm, OpacIllFound, OpacIllList, OpacIllRow};
pub use opac_works::{
    AlikeRecord, OpacWork, OpacWorkFile, OpacWorkForm, OpacWorkRow, OpacWorkSend, OpacWorks,
    ReceivedWorkPage, ReceivedWorkRow, ReceivedWorksPage, WorkAnswer, WorkTyped,
};
pub use search_feed::{FeedItem, SearchFeed};
pub use staff_discharge_class::{
    DischargeClassLine, DischargeClassPatron, DischargeClassPreview, DischargeClassStatement,
    StaffDischargeClass, StaffDischargeClassNew,
};
pub use staff_discharge_requests::{DischargeRequestRow, StaffDischargeRequests};
pub use staff_discharges::{
    DischargeRequested, DischargeRow, DischargeWork, StaffDischarges, StoppedBy,
};
pub use staff_invoices::{
    AdjustmentView, AdjustmentsView, AwaitingRow, FundReceivedRow, InvoiceButton, InvoiceDuplicate,
    InvoiceFilterView, InvoiceForm, InvoiceLineRow, InvoiceLinesView, InvoiceRow, MergeRow,
    ReadingAnswer, ReadingLink, ReceiptSuggestion, ReceivedLineRow, StaffAdjustmentReasons,
    StaffInvoice, StaffInvoiceMerge, StaffInvoices, StaffReceipt, StaffReceiving, StaffShipments,
};
pub use staff_repository::{
    DepositCardFile, DepositCardVersion, DepositTerms, DeskFileFormat, DeskText, DeskVersionRow,
    EmbargoForm, EmbargoView, FileView, LicenceChoice, Player, StaffDeposit, StaffDepositCard,
    StaffDepositFile,
};
pub use staff_return_claims::{
    ClaimActions, ClaimTyped, ClaimableRow, ReturnClaimRow, StaffReturnClaims,
};
mod ai_settings;
mod assistant;
pub use assistant::{
    AssistantDeposit, AssistantDepositCard, AssistantDepositFile, AssistantDepositStep,
    AssistantEdit, AssistantEditCard, AssistantEditRow, AssistantEdits, AssistantHolding,
    AssistantLive, AssistantLog, AssistantName, AssistantNameCard, AssistantNewReport,
    AssistantNoKey, AssistantPanel, AssistantPatronCard, AssistantPatronList, AssistantPatronRow,
    AssistantPiece, AssistantPlace, AssistantRead, AssistantRecord, AssistantRenewal,
    AssistantRenewalCard, AssistantRenewalRow, AssistantReport, AssistantSearch, AssistantSubject,
    AssistantTurn,
};
mod appearance;
mod board;
mod catalog_settings;
mod category_ages;
mod circulation_choices;
mod contents;
mod covers;
mod photo_subjects;
pub use covers::{ChoiceRow, CoverRow, LinkRow, StaffCoverChoices, StaffCovers};
pub use photo_subjects::{PhotoSubject, StaffPhotoSubjects};
mod library_style;
mod link_lines;
mod list_choices;
pub use link_lines::{LinkLines, TitleLine};
mod drawn_cover;
mod sketched_cover;
pub use drawn_cover::drawn_cover;
pub use sketched_cover::sketched_cover;
mod due_notices;
mod full_text;
mod harvest_sets;
mod harvest_sources;
mod home_carousel;
mod loan_notes;
mod marc_left_out;
mod markdown;
mod next_shelf;
mod opac_account;
mod self_check_bins;
mod self_check_terminals;
pub use harvest_sets::{
    HarvestItemsView, HarvestSetField, HarvestSetPage, HarvestSetRow, HarvestSetsPage,
    HarvestSource, HarvestSources,
};
pub use harvest_sources::{
    AuthorityThereRow, DeletedThereRow, HarvestLine, RepositoriesPage, RepositoryField,
    RepositoryForm, RepositoryPage, RepositoryRow, RepositoryView,
};
pub use home_carousel::{CarouselCover, HomeCarouselView};
pub use self_check_bins::{
    BinChoice, BinEnd, BinField, BinGroup, BinRow, BinTest, TerminalBinPage, TerminalBinsPage,
};
pub use self_check_terminals::{
    BroughtTerminal, TerminalChoice, TerminalField, TerminalImportPage, TerminalLeftOut,
    TerminalPage, TerminalPreview, TerminalRow, TerminalsPage,
};
pub use self_service::{
    OpacOwnDevice, StationAnswer, StationAsk, StationBatch, StationBook, StationBrowser,
    StationCode, StationEnd, StationField, StationHold, StationPage, StationRow, StationStart,
    StationVisit, StationsPage,
};
mod article_copies;
mod found_by;
mod opac_authority;
mod opac_authors;
mod opac_cite;
mod opac_lists;
mod opac_own_searches;
mod opac_popular;
mod opac_reading_lists;
mod opac_routing_lists;
mod opac_serial_alerts;
mod opac_subscriptions;
mod patron_batches;
mod patron_details;
mod patron_messages;
mod purchase_suggestions;
mod staff_authority_duplicates;
mod staff_authority_export;
mod staff_authority_in_work;
mod staff_authority_linking;
mod staff_authority_list;
mod staff_authority_merge;
mod staff_authority_page;
mod staff_authority_unlink;
mod staff_authority_unrecorded;
mod staff_authority_unused;
mod staff_authority_works;
mod staff_bar;
mod staff_basket_groups;
mod staff_baskets;
mod staff_bin;
mod staff_bin_period;
mod staff_block_deletion;
mod staff_bookings;
mod staff_budget_copy;
mod staff_budget_funds;
mod staff_budget_move;
mod staff_budgets;
mod staff_calendar;
mod staff_capture;
mod staff_card_dialog;
mod staff_card_summary;
mod staff_cash;
mod staff_catalog;
mod staff_circulation_rules;
mod staff_cords;
mod staff_courses;
mod staff_cover_receiving;
mod staff_currencies;
mod staff_desk_record;
mod staff_detail_lines;
mod staff_donors;
mod staff_duplicates;
mod staff_gifts;
mod staff_holds_to_pull;
mod staff_host_parts;
mod staff_items_not_found;
mod staff_kit_pieces;
mod staff_koha_switch;
mod staff_network;
mod staff_order_search;
mod staff_order_sheets;
mod staff_partner_systems;
mod staff_partners;
mod staff_purchase_fields;
mod staff_purchase_files;
mod staff_purchase_overview;
mod staff_recalls;
mod staff_refusal;
mod staff_rotations;
mod staff_sales;
mod staff_serial_alerts;
pub use staff_capture::StaffCapture;
mod opac_branches;
pub use opac_branches::{BranchLine, OpacBranch, OpacBranches};
mod opac_discharges;
mod opac_interlibrary;
mod opac_online;
mod opac_works;
mod page_problems;
mod patron_sections;
mod patron_template;
mod record_reports;
mod relation_map;
mod staff_account;
mod staff_branch_desks;
mod staff_branch_shipments;
mod staff_call_audit;
mod staff_call_batches;
mod staff_card_batches;
mod staff_card_designs;
mod staff_card_print;
mod staff_claims_to_look_for;
mod staff_configuration;
mod staff_discharge_class;
mod staff_discharge_requests;
mod staff_discharges;
mod staff_edi;
mod staff_enrolments_ending;
mod staff_expiry_worklist;
mod staff_form_templates;
mod staff_health;
mod staff_hold_queue;
mod staff_hold_slip;
mod staff_home_delivery;
mod staff_hub_series;
mod staff_import;
mod staff_instance_move;
mod staff_instance_orders;
mod staff_instance_subscriptions;
mod staff_institutional_login;
mod staff_inventory;
mod staff_item_batches;
mod staff_item_grid;
mod staff_item_move;
mod staff_item_status;
mod staff_items_found;
mod staff_label_batches;
mod staff_label_designs;
mod staff_label_print;
mod staff_label_range;
mod staff_late_orders;
mod staff_library_lists;
mod staff_library_people;
mod staff_library_profile;
mod staff_loan_simulator;
mod staff_missed_searches;
mod staff_modules;
mod staff_navigation;
mod staff_notice_center;
mod staff_notice_rules;
mod staff_offline;
mod staff_online;
mod staff_opac_rules;
mod staff_order_file;
mod staff_order_lines;
mod staff_outside_ages;
mod staff_overdue_loans;
mod staff_past_imports;
mod staff_patrons;
mod staff_preferences;
mod staff_print_images;
mod staff_print_settings;
mod staff_profiles;
mod staff_quality_rules;
mod staff_record_batch;
mod staff_record_defaults;
mod staff_record_duplicates;
mod staff_record_fields;
mod staff_record_form;
mod staff_record_merge;
mod staff_registries;
mod staff_reports;
mod staff_return_claims;
mod staff_routing_list;
mod staff_second_factor;
mod staff_serials;
mod staff_shelf_inventory;
mod staff_source_servers;
mod staff_spine_labels;
mod staff_subscription_form;
mod staff_subscription_history;
mod staff_subscription_renew;
mod staff_system_accounts;
mod staff_taken_items;
mod staff_tasks;
mod staff_title_holds;
mod staff_titles_to_catalog;
mod staff_trail;
mod staff_transfers;
mod staff_undo;
mod staff_vendors;
mod staff_waiting_holds;
mod staff_what_changed;
mod staff_work_move;
mod subscription_batches;

pub use advanced_panel::{
    AdvancedPanel, KeptFilter, LastFields, PanelChoice, PanelGroup, PanelOption, PanelPlaces,
    PanelRow, PanelSaving, PlaceOption, families_key, show_key,
};
pub use ai_settings::{
    AiAccepted, AiModelTest, AiPresetShown, AiStepShown, AiTestShown, AiTokens, AiUsageLine,
    AiUseShown, CaptureOption, CaptureTotals, StaffAiCenter, StaffAiUsage, StaffCaptureSettings,
    StaffOwnKey,
};
pub use appearance::{CarouselGroup, FormsGroup, LanguagesGroup, StaffAppearance};
pub use article_copies::{
    ArticleCopiesPage, CopyAsks, CopyDeskPage, CopyDoes, CopyFields, CopyFormPage, CopyLine,
    CopySlip, CopyWay, OpacCopies, OpacCopyForm, OpacCopyRow,
};
pub use board::{ArrivalRow, ArrivalsCard, BoardCard, KindChoice, StaffBoardNote, note_color};
pub use catalog_settings::{
    BarcodeFormatChoice, ProfileForm, StaffCatalogSettings, StarterChoice, TableInspection,
    VersionRow,
};
pub use category_ages::{CategoryAgesForm, OutsideAgesLine, StaffCategoryAges};
pub use circulation_choices::{
    ChoiceExceptionShown, ChoiceExceptionsShown, ChoiceGroupShown, ChoiceShown,
    ExceptionLevelShown, FileValues, MatrixRowShown, StaffBlockMatrix, StaffCirculationChoices,
    StaffExceptionReasons,
};
pub use contents::{
    BlockForm, BlockKind, ButtonForm, CellForm, ContentChoice, ContentLanguage, ContentLanguages,
    ContentPreview, ContentPreviewFrame, ContentRow, ContentTab, DrawnBlock, DrawnButton,
    DrawnCard, DrawnCell, DrawnContact, DrawnLink, EditorTexts, FoundPage, LanguageState,
    NewsBranch, NewsCard, OpacContentPage, OpacNewsList, PageBlocks, PageLink, PageStateForm,
    ReadContent, ShowcaseTexts, StaffContentForm, StaffContentPage, StaffContents, VersionLine,
};
pub use due_notices::{DueNoticeChoice, DueNoticesForm, DueNoticesSection, NoticeLanguageChoice};
pub use found_by::{DiscoveryGroup, OpenSearch, SiteMap, SiteMapIndex, SiteMapRecord};
pub use full_text::{ElsewhereLink, FullTextGroup, FullTextKind, ResolverLink};
pub use library_style::{
    LibraryStyleSample, StaffLibraryStyle, StyleFormer, StyleLeftOut, StylePart,
};
pub use list_choices::{ListChoices, ListColumn};
pub use loan_notes::{LoanNoteRow, OpacLoanNote, StaffLoanNotes};
pub use marc_left_out::{MarcLeftOutNote, MarcLeftOutPage, MarcLeftOutRecord, MarcLeftOutRow};
pub use markdown::{markdown_excerpt, markdown_html, with_words};
pub use next_shelf::{NextShelfView, OpacShelf, ShelfStand};
pub use opac_account::{
    CardImage, HoldDayField, HoldGivingUp, HoldItemChoice, HoldTitle, HoldVolumeChoice,
    NewPasswordStep, OpacAccount, OpacAnyEditionForm, OpacAnyEditionLink, OpacBookingRow,
    OpacBookings, OpacEditionChoice, OpacGuarantorView, OpacHoldForm, OpacHoldPickup, OpacHoldRow,
    OpacLoan, OpacLogin, OpacNote, OpacNotice, OpacPasswordAsk, OpacPasswordChange,
    OpacPasswordNew, OpacPolicy, OpacPrivacy, OpacRecall, OpacRecallLink, OpacRecallView,
    OpacRegistration, OpacRelative, OpacRequestEdition, OpacSeveralHolds, OpacVirtualCard,
    OwnPasswordStep, PatronPanel, PickupChoice, PrivacyErasure, PrivacyMonth, PrivacyProof,
    RegistrationStep, RegistrationValues,
};
pub use opac_authority::{AuthorityTitle, AuthorityTitles, HeadingAround, OpacAuthority};
pub use opac_authors::{AuthorBlock, AuthorFactLine};
pub use opac_cite::{AddressCode, CitedReference, OpacCite};
pub use opac_lists::{
    AddingChoice, InvitedList, OpacList, OpacListAdding, OpacListInvitation, OpacListLink,
    OpacLists, OpacOwnList, OpacOwnLists, OwnListForms, OwnListRow, OwnListSharing, PickedTitles,
    RemovableTitle, SharedWith,
};
pub use opac_online::{LooseTitles, OnlineAccess, OnlineAddress, SubscribedLine, SubscribedTitle};
pub use opac_own_searches::{AccountSearch, OnAccount, OpacOwnSearches, SearchKeeping};
pub use opac_popular::OpacPopular;
pub use opac_reading_lists::{
    OpacEntry, OpacEntryGroup, OpacReadingList, OpacReadingLists, ReadingListLink,
};
pub use opac_routing_lists::{OpacRoutingLists, OpacRoutingRow, PatronRoutingRow};
pub use opac_serial_alerts::{
    AlertOffer, OpacSerialAlertAsk, OpacSerialAlertRow, OpacSerialAlerts,
};
pub use opac_subscriptions::{
    OpacIssueRow, OpacIssueSummary, OpacIssueYear, OpacSerialIssues, OpacSubscriptionView,
};
pub use page_problems::{OpacPageProblem, PageProblemRow, StaffPageProblems};
pub use patron_batches::{
    PatronBatchField, PatronBatchForm, PatronBatchLine, PatronBatchPreview, PatronBatchRow,
    PatronBatchSent, StaffPatronBatch, StaffPatronBatchNew, StaffPatronBatches,
};
pub use patron_details::{
    DetailInput, DetailRequestView, ErasureRequestView, OpacDetails, RegistrationView,
    RegistrationsView, StaffDetailRequests,
};
pub use patron_messages::{
    EndedMessageRow, MessageDraft, MessageRow, MessagesPanel, OpacMessageRow,
};
pub use patron_sections::PatronSection;
pub use patron_template::{
    CategoryTemplateRow, DeskField, DeskHint, DeskSection, PatronFieldText, PatronFieldTexts,
    PatronRowStart, PatronTemplatePage, PatronTemplateRow, PatronTemplateSection,
};
pub use purchase_suggestions::{
    FundGroup, OpacSuggestionForm, OpacSuggestions, OpacTitlesAsked, OwnSuggestionRow,
    ReasonListView, StaffSuggestionEdit, StaffSuggestionForm, StaffSuggestionReasons,
    StaffSuggestions, SuggestedBy, SuggestionChoice, SuggestionCostFields, SuggestionDuplicate,
    SuggestionHoldRow, SuggestionHolder, SuggestionInput, SuggestionInputKind, TitleAsked,
    WorklistLine, WorklistReader, WorklistTab,
};
pub use record_reports::{
    OpacReport, OpacReportStep, RecordReportRow, StaffRecordReports, StaffReportPage,
    WhoReportsView,
};
pub use relation_map::{
    Carries, RelationBlock, RelationColumn, RelationGroup, RelationLine, RelationMap, Tie,
};
pub use report_delivery::{
    DestinationForm, DestinationRow, ReportDestinations, ReportsSent, ScheduleSends, SentRow,
};
pub use report_editor::ReportEditor;
pub use report_institution::{
    InstitutionReportRow, ReportAddress, ReportGive, ReportGroupRow, ReportGroups, ReportKeys,
    ReportOfAll, ReportShelf, ReportsOfAll,
};
pub use report_kept::{KeptList, KeptRow, ReportKept};
pub use report_run::{
    ChartJoint, ChartLine, ChartName, ChartPoint, ChartShape, ChartStrip, PanelCard, ReportAnswer,
    ReportCell, ReportHeading, ReportPanel, ReportQuestion, ReportRun, ReportRunChart,
    ReportRunLines, ReportSend, ReportSendPart, ReportSent,
};
pub use report_schedules::{ReportSchedules, ScheduleForm, ScheduleRow};
pub use report_statement::{ReportStatement, SqlAsk, SqlColumn, SqlRelation};
pub use self_renewal::{
    OpacSelfRenewal, OwnRenewalOffer, OwnRenewalStep, SelfRenewalForm, StaffSelfRenewal,
};
pub use staff_account::{BranchBox, ReachView, StaffAccountPage};
pub use staff_authority_duplicates::{
    AuthorityDuplicatesPage, DuplicateGroupView, DuplicateMemberView,
};
pub use staff_authority_export::{AuthorityExportPage, ExportChoice, FoundAuthorities, LeftOut};
pub use staff_authority_in_work::NameInWorkDialog;
pub use staff_authority_linking::{AmbiguousView, AuthorityLinkingPage, LinkView};
pub use staff_authority_list::{AuthorityListPage, AuthorityRow, AuthorityTab};
pub use staff_authority_merge::{AuthorityMergeDialog, MergeSide, MergeSwap};
pub use staff_authority_page::{
    AuthorityClassOption, AuthorityPageView, AuthorityRefusedView, AuthorityRelationChoice,
    AuthorityRelationGroup, AuthorityRelationRow, AuthorityRelationsView, AuthorityTextField,
    RecordLines, StoredAuthorityView,
};
pub use staff_authority_unlink::{AuthorityUnlinkDialog, UnlinkEditionView, UnlinkWorkView};
pub use staff_authority_unrecorded::{UnrecordedHeadingView, UnrecordedHeadingsPage};
pub use staff_authority_unused::{UnusedAuthoritiesPage, UnusedAuthorityView, UnusedNotice};
pub use staff_authority_works::{AuthorityWorkView, AuthorityWorksDialog};
pub use staff_bar::{
    AiButton, BarBranch, BarKey, BarLink, BarPin, BarScope, BarSearch, HubLink, HubSection, MapHub,
    ReadingLine, ReturnMode, ReturnWhen, ScopeKind, ScreenTrail, StaffBar, StaffBarLine, StaffHub,
    StaffMap, TrailStep,
};
pub use staff_basket_groups::{
    BasketGroupForm, BasketGroupRow, GroupActions, GroupBasketLink, StaffBasketGroup,
    StaffBasketGroups,
};
pub use staff_baskets::{
    BasketChoice, BasketClosing, BasketDeleting, BasketFact, BasketForm, BasketRow,
    BasketUsersForm, OrderVendorRow, StaffBasket, StaffCancelReasons, StaffOrderVendors,
    StaffVendorBaskets,
};
pub use staff_bin::{
    BinBack, BinBlockView, BinDeletionPage, BinDescribedItem, BinDescribedPage, BinListPage,
    BinNeededView, BinPastPage, BinPeriodView, BinPurgePage, BinPurgedPage, BinRestoredPage,
    BinRowView,
};
pub use staff_bin_period::{AutoPurgeView, BinPeriodPage};
pub use staff_block_deletion::{
    BlockDeletedDialog, BlockDeletionDialog, EmptiedAnswer, EmptiedQuestion, FamiliesDeletedDialog,
    FamilyDeletionDialog, KeptFamilies, KeptFamily, ObstacleLine, RecordDeletionPage,
    RecordsDeletedPage,
};
pub use staff_bookings::{
    BookableItemRow, BookablePolicyRow, BookingCalendar, BookingCalendarRow, BookingCopyRow,
    BookingForm, BookingRow, BookingView, PatronBookingRow, StaffBookable, StaffBooking,
    StaffBookingTitle, StaffBookings,
};
pub use staff_branch_desks::{BranchDeskForm, StaffBranchDesks};
pub use staff_branch_shipments::{
    ShipmentItemView, ShipmentLineView, ShipmentView, ShipmentsTo, StaffBranchShipment,
    StaffBranchShipments,
};
pub use staff_budget_copy::{BudgetCopyForm, StaffBudgetCopy};
pub use staff_budget_funds::{
    BudgetHead, FundChoice, FundForm, FundRow, FundUseLine, FundUseRow, FundUseSums,
    StaffBudgetFunds,
};
pub use staff_budget_move::{MoveTarget, MovedFundRow, StaffBudgetMove};
pub use staff_budgets::{BudgetForm, BudgetRow, StaffBudgets};
pub use staff_calendar::{DayCell, EntryLine, HoursLine, StaffCalendar};
pub use staff_call_audit::{
    CallAuditCount, CallAuditRow, CallAuditScheme, StaffCallAudit, StaffCallAuditWhole,
};
pub use staff_call_batches::{
    CallBatchItemRow, CallBatchLine, CallReviewRow, StaffCallBatch, StaffCallBatches,
    StaffCallReview,
};
pub use staff_card_batches::{
    CardBatchEntryRow, StaffCardBatch, StaffCardBatchChoose, StaffCardBatchNew, StaffCardBatches,
};
pub use staff_card_designs::{
    AddButton, CardDesignForm, CardDesignRow, CardElementRow, CardHandles, CardInput,
    StaffCardDesign,
};
pub use staff_card_dialog::{CardDialog, CardView};
pub use staff_card_print::StaffCardPrint;
pub use staff_card_summary::{CardSummary, SummaryRow, SummaryShape};
pub use staff_cash::{
    CashChoice, CashCountRow, CashFact, CashKeptRow, CashKindRow, CashMovementRow, CashOption,
    CashPage, CashRegisterPage, CashRegistersPage, CashRow, CashSessionPage, CashSummaryPage,
    CashTakingsRow, CashTyped, CashUseRow, CashUsesPage,
};
pub use staff_catalog::{
    ActiveFilter, AuthorityLine, BatchChoices, BlockOffer, CompactMeta, Cord, DepositSegment,
    DigitalFiles, FacetMenu, FacetOption, FacetStrip, FamilyLine, HostLine, HubLine, InstanceLine,
    ListAdding, LoneWorkLine, LoneWorksLine, OwnItemsSwitch, PhotoSubjects, PillInstance, PillLine,
    ResultWalk, SavedListLink, SavedSearchLink, ScanLine, SignalCountLine, StaffCatalog,
    StaffItemPill, StaffLendServed, WorkLine, WorkListLink,
};
pub use staff_circulation_rules::{
    Choice, LossPart, RuleGroupPart, RuleRow, ScopeLine, StaffCirculationRules,
};
pub use staff_claims_to_look_for::{ClaimLookedFor, StaffClaimsToLookFor};
pub use staff_configuration::{ConfigurationGroup, ConfigurationLine, StaffConfiguration};
pub use staff_cords::{
    CordLineView, CordListView, CordNotice, CordRoleForm, CordTarget, StaffCords, StaffCordsDialog,
};
pub use staff_courses::{
    AsideRow, BackRow, ChangingEntry, ChangingItem, CopiesPage, CopiesRow, CopyTyped, CourseChoice,
    CourseChoices, CoursePage, CourseRow, CourseTyped, CoursesPage, EndingPeriod, EntryRow,
    ItemsBackPage, JoinListPage, ListTyped, OfferingFormPage, OfferingPage, OfferingRow,
    OfferingTyped, ReadingListPage,
};
pub use staff_cover_receiving::{
    CoverAnswer, CoverAnswerPart, CoverChoice, CoverLine, CoverOption, CoverOther, CoverOutcome,
    StaffCoverReceiving,
};
pub use staff_currencies::{CurrencyChoice, CurrencyForm, CurrencyRow, StaffCurrencies};
pub use staff_desk_record::{
    DeskFinding, DeskRecordForm, DeskRecordOffer, DeskRecordPage, WaitingDeskRecordView,
    WaitingDeskRecordsPage,
};
pub use staff_detail_lines::{
    DetailCell, DetailLine, DetailLineFragment, DetailPicker, DetailValue,
};
pub use staff_donors::{DonorFields, DonorPatron, DonorRow, DonorState, StaffDonor, StaffDonors};
pub use staff_duplicates::{DuplicateView, DuplicatesPanel};
pub use staff_edi::{
    EdiAlone, EdiApply, EdiChoice, EdiCodeRow, EdiCodesPage, EdiConnectionPage, EdiConnectionRow,
    EdiConnectionsPage, EdiGroupOrders, EdiKept, EdiLineRow, EdiLink, EdiMessagePage,
    EdiMessageRow, EdiMessagesPage, EdiOrderRow, EdiOrdersPart, EdiPick, EdiRuleRow, EdiRulesPage,
    EdiServerPage, EdiTab,
};
pub use staff_enrolments_ending::{EndingRow, StaffEnrolmentsEnding};
pub use staff_expiry_worklist::{ExpiryRow, StaffExpiryWorklist};
pub use staff_form_templates::{
    FormTemplatePage, FormTemplateRow, FormTemplatesPage, TemplateChoice, TemplateChoices,
    TemplateFieldRow, TemplateSectionRow, TemplateStart, ValueListForm, ValueListPage,
    ValueListRow, ValueListsPage,
};
pub use staff_gifts::{
    GiftAccept, GiftAcceptForm, GiftDonorChoice, GiftEntryFields, GiftEntryRow, GiftPapers,
    GiftRecord, GiftSearch, GiftTitleFields, GiftTitleRow, GiftTitleState, GiftTitles, GiftView,
    StaffGiftEntries, StaffGiftEntry, StaffGiftTitle,
};
pub use staff_health::{ClockLoan, HealthClock, HealthPart, StaffHealth};
pub use staff_hold_queue::{
    MoveForm, QueuePurchase, QueueRowView, QueueSuggestion, QueuedTitleView, QueuesShown,
    StaffHoldQueue, StaffHoldQueues,
};
pub use staff_hold_slip::{HoldSlipView, StaffHoldSlip};
pub use staff_holds_to_pull::{PullItemView, PullRowView, StaffHoldsToPull};
pub use staff_home_delivery::{
    HomeDeliveryHelpersPage, HomeDeliveryPage, HomeDeliveryPatronPage, HomeHelperRow, HomePlan,
    HomeService, HomeVisit, HomeVisitRow, HomeWaitingRow,
};
pub use staff_host_parts::{HostChoiceDialog, HostPartView, HostPartsDialog};
pub use staff_hub_series::{HubSeriesDialog, SeriesWorkView};
pub use staff_import::{
    AlternativeOption, AlternativesView, BiblivreForm, CopyChoiceView, DumpColumnRow, DumpOffer,
    DumpSources, DumpTableRow, DumpTablesView, DumpText, DumpTextChoice, FieldMapping,
    ImportAccents, ImportBatchLink, ImportChoice, ImportColumn, ImportColumns, ImportDetail,
    ImportDraft, ImportLeft, ImportLeftField, ImportLeftGroup, ImportMatch, ImportMatching,
    ImportPage, ImportPreview, ImportReceipt, ImportRule, ImportSample, ImportStopped,
    ImportUnreadable, ImportUpload, ImportView, JunctionMapping, KnownTablesView, LibraryBatchRow,
    OwnLinkView, PatronChoiceView, PatronPartView, PatronProposalView, PatronRecipeView,
    PatronWriteView, PostgresTable, ProposalView, RecipeAgain, RecipeColumnView, RecipeFinding,
    RecipeItemsView, RecipeKeyOption, RecipeLinkView, RecipeStepView, RecipeSubjectColumn,
    RecipeUntitledView, RecipeView, RecipeWholeEnded, RecipeWholeState, RecipeWholeView,
    RecipeWriteItems, RecipeWriteView, RecordBlocks, RefusedLinkRow, RefusedTitle, RelationView,
    RelationsView, ReviewExtent, SourceMemberRow, UnfinishedImport, WholeConfirmed, WholeWriting,
};
pub use staff_instance_move::{InstanceMoveDialog, MoveWorkView};
pub use staff_instance_orders::InstanceOrdersDialog;
pub use staff_instance_subscriptions::{InstanceSubscriptionView, InstanceSubscriptionsDialog};
pub use staff_institutional_login::{
    AccountSignIn, BranchAtSignIn, ExceptionAuthorized, FindByChoice, InvitationPage,
    LinkConfirmation, LinkedRow, NewcomerPart, OpacLeaving, OwnSignIn, PatronOfferPart, PatronWay,
    PlaceChoice, ProviderForm, ProviderOffer, ProviderPage, ProviderRow, ProviderTested,
    ProvidersPage,
};
pub use staff_interlibrary::{
    IllArrival, IllAsk, IllAsks, IllBatchPage, IllBatchRow, IllBatchesPage, IllChoice, IllComment,
    IllCost, IllDay, IllFact, IllFillPage, IllFormPage, IllMailPage, IllMailed, IllMessage,
    IllMessages, IllQueuePage, IllRequestPage, IllRow, IllSending, IllStep, IllTab, IllTell,
    IllTells, IllTerms, IllTyped,
};
pub use staff_inventory::{
    InventoryChoice, InventoryForm, InventoryRow, InventoryView, StaffInventory,
};
pub use staff_item_batches::{
    BatchNote, BatchOption, BatchOutcomeRow, BatchSelect, BatchText, ItemBatchChange,
    ItemBatchDelete, ItemBatchReport, ItemBatchResult, ItemBatchRow, StaffItemBatches,
};
pub use staff_item_grid::{
    GridCell, GridColumn, GridList, GridOption, GridRow, ItemGrid, SuggestedCallNumber,
};
pub use staff_item_move::{ItemMoveDialog, MoveChoice, MoveRecord};
pub use staff_item_status::{
    DeskStatusLine, DeskStatusPart, ItemStatusView, LastBorrowerLine, LossWorth, NoRenewalPart,
    ShelfRuleLine, ShelfRulePart, StaffHoldReasons, StaffItemStatus, StaffStatusNames, StatusForm,
    StatusKindNames,
};
pub use staff_items_found::{FoundItemLine, ItemColumn, StaffItemsFound};
pub use staff_items_not_found::{NotFoundRow, StaffItemsNotFound, StuckRow};
pub use staff_kit_pieces::{IncompleteKitRow, KitItemRow, KitView, PieceRow, StaffKitPieces};
pub use staff_koha_switch::{
    StaffKohaPreview, StaffKohaPreviewGroup, StaffKohaSwitch, SwitchGap, SwitchGroup,
    SwitchListLink, SwitchRow,
};
pub use staff_label_batches::{
    BatchAdded, BatchEntryRow, BatchPageLink, BatchRow, PrintDefaultsBox, StaffLabelBatch,
    StaffLabelBatchChoose, StaffLabelBatchNew, StaffLabelBatches,
};
pub use staff_label_designs::{
    DesignForm, DesignRow, ElementRow, NumberInput, PartSlot, StaffLabelDesign, StaffLabelDesigns,
};
pub use staff_label_print::{StaffLabelPrint, StartPosition};
pub use staff_label_range::StaffLabelRange;
pub use staff_late_orders::{LateOrderRow, LateVendorChoice, StaffLateOrders};
pub use staff_library_lists::{
    LibraryListChoice, LibraryListEntryRow, LibraryListOption, LibraryListRow, ListSortChoice,
    StaffLibraryList, StaffLibraryListAdding, StaffLibraryLists,
};
pub use staff_library_people::{LibraryPeoplePage, StarterGroup, StarterRow};
pub use staff_library_profile::{
    LibraryProfilePage, ProfileAnswerGroup, ProfileAnswerRow, ProfileOffer, ProfilePreview,
    ProfileUndo,
};
pub use staff_loan_simulator::{SimulatorAnswer, StaffLoanSimulator};
pub use staff_missed_searches::{
    MissedAuthorityGroup, MissedAuthorityPage, MissedAuthorityView, MissedKeptView,
    MissedNoisePage, MissedPeriodView, MissedSearchesPage, MissedTermView, NoiseTermView,
};
pub use staff_modules::{ModuleSwitchForm, ModuleView, ModulesPage};
pub use staff_navigation::{HubPlace, PinGroup, PinRow, StaffNavigation};
pub use staff_network::{NetworkLine, NetworkNumber, StaffNetwork, StaffNetworkPage};
pub use staff_notice_center::{NoticeRow, NoticeTab, RunRow, StaffNoticeCenter};
pub use staff_notice_rules::{
    NoticeLevelRow, NoticePreview, NoticePreviewCase, NoticePreviewMessage, NoticeRuleLine,
    NoticeTextBranch, NoticeTextForm, NoticeTextLanguage, NoticeTextState, PrintedNotice,
    StaffNoticeRules, StaffPrintNotices,
};
pub use staff_offline::{
    OfflineAccept, OfflineDecision, OfflineDoneRow, OfflineFact, OfflineField, OfflineFilePage,
    OfflineFileRow, OfflineLinePage, OfflinePage, OfflinePreview, OfflineTurn, OfflineWaitingRow,
};
pub use staff_online::{
    OnlineAct, OnlineCostPage, OnlineCostYear, OnlineField, OnlineFile, OnlineFilePage,
    OnlineFormPage, OnlineGroup, OnlineHomePage, OnlineInput, OnlineListPage, OnlineMore,
    OnlineOption, OnlinePayment, OnlineRow, OnlineSaid, OnlineSection, OnlineTitlePage,
    OnlineUsageTable, OnlineUsedTitlePage,
};
pub use staff_opac_rules::{
    MissedDaysView, OnOrderView, OpacExemptCategory, OpacRuleGroup, OpacRuleOption, OpacRulesPage,
};
pub use staff_order_file::{
    OrderFileBatch, OrderFileChosen, OrderFileMade, OrderFileRecord, StaffOrderFile,
};
pub use staff_order_lines::{
    BasketSumsRow, BasketTotalsView, OrderLineCancelling, OrderLineChoice, OrderLineDraft,
    OrderLineDuplicate, OrderLineForm, OrderLineItems, OrderLineMove, OrderLineRemoval,
    OrderLineRow, OrderLineShare, OrderLineShares, OrderLineSource, OrderLineSubscriptionChoice,
    StaffOrderLine, StaffOrderLinePick, StaffOrderLineTransfer, TransferBasket, TransferVendor,
};
pub use staff_order_search::{FoundLineRow, StaffOrderLineCopy, StaffOrderLineSearch};
pub use staff_order_sheets::{
    OrderSheetChoice, ReturnedChange, ReturnedMissing, ReturnedPreview, ReturnedResult,
    ReturnedRowView, SheetColumnField, SheetModelRow, StaffOrderSheetReturn, StaffSheetModel,
    StaffSheetModels,
};
pub use staff_outside_ages::{OutsideAgesCount, OutsideAgesRow, StaffOutsideAges};
pub use staff_overdue_loans::{OverdueRow, OverdueSort, StaffOverdueLoans};
pub use staff_partner_systems::{IllSystem, IllSystemPage, PartnerSystemPage, PartnerSystemTyped};
pub use staff_partners::{PartnerPage, PartnerRow, PartnerTyped, PartnersPage};
pub use staff_past_imports::{
    PastImport, PastImportGoOn, PastImportLeft, PastImportListed, PastImportProgress,
    PastImportUndo, PastImports,
};
pub use staff_patrons::{
    AccountRow, AnonymizeSection, AsideForm, AutomaticRenewalBox, CategoryLine, CategoryMoveView,
    ChosenDueField, CodeList, Cover, DeleteSection, DependentView, DeskFound, DeskFoundItem,
    DeskOption, DuplicateRow, DuplicatesView, EnrolmentEnding, EntryAbout, EntryTyped, Erasing,
    ExceptionFields, ExtraInput, ExtraValueLine, FieldFormatForm, FieldRule, FirstCategoryView,
    GuarantorRow, HoldExceptionForm, HoldHistoryRow, HoldRow, HoldSuspensionAction, LentNowRow,
    ListedCode, LoanCountLine, LoanLine, Notice, PartsForm, PasswordSection, PatronClaims,
    PatronFieldForm, PatronFormRules, PatronFormValues, PatronHeader, PatronLine, PatronWarnings,
    PaymentMethodRow, ReductionTyped, RestrictionLift, RestrictionRow, RestrictionTyped, SendForm,
    SheetChoices, SheetLineView, SheetResult, SituationAction, SituationRow, SlipLine, SlipSection,
    StaffChargeReduction, StaffCheckin, StaffCheckoutSlip, StaffHoldHistory, StaffLoanCounts,
    StaffManualEntry, StaffPatron, StaffPatronCategories, StaffPatronFields, StaffPatronForm,
    StaffPatronGuarantors, StaffPatronPaymentMethods, StaffPatronRestrictions, StaffPatronSheet,
    StaffPatrons, StaffReadLoan, StaffReadingHistory, StaffReadings, StaffReadingsPage,
    StaffRenewal, StaffRestrictionTypes, StatusChip,
};
pub use staff_preferences::StaffPreferences;
pub use staff_print_images::{ImageFacts, ImageForm, ImageRow, StaffPrintImage, StaffPrintImages};
pub use staff_print_settings::{
    AdjustmentForm, AdjustmentRow, LengthGroup, LengthInput, PrintChoice, PrintTab, SheetForm,
    SheetRow, StaffPrintAdjustment, StaffPrintAdjustments, StaffPrintSheet, StaffPrintSheets,
};
pub use staff_profiles::{
    MemberView, PermissionBox, ProfileView, StaffProfilesPage, UndecidedView,
};
pub use staff_purchase_fields::{
    FieldBox, FilledField, PurchaseFieldRow, PurchaseFieldSection, StaffPurchaseField,
    StaffPurchaseFields, StaffPurchaseFilling,
};
pub use staff_purchase_files::{PurchaseFileRow, PurchaseFilesLink, StaffPurchaseFiles};
pub use staff_purchase_overview::{
    OrderLineFund, PendingCell, PendingColumn, PendingTab, StaffPurchasePendings,
};
pub use staff_quality_rules::{
    IncompleteMenu, IncompleteOption, MissingMark, QualityEntity, QualityGroup, QualityOption,
    QualityRulesPage, QualitySuggestion,
};
pub use staff_recalls::{OpenRecallRow, RecallView, StaffRecall, StaffRecalls};
pub use staff_record_batch::{
    RecordBatchChoice, RecordBatchLeft, RecordBatchListed, RecordBatchPage, RecordBatchPreview,
    RecordBatchResult, RecordBatchRow, RecordBatchUndo, RecordBatchValues, RecordBatches,
    RecordTemplateRow, RecordTemplateSaved, RecordTemplates,
};
pub use staff_record_defaults::{DefaultsLine, DefaultsPart, DefaultsSet, RecordDefaultsPage};
pub use staff_record_duplicates::{
    ApartPairView, RecordDuplicateView, RecordDuplicatesPage, RecordGroupView,
};
pub use staff_record_fields::{FieldEntry, FieldGroup, FieldValue, ItemFields, RecordFields};
pub use staff_record_form::{
    AuthorityApproval, AuthorityNote, AuthorityStation, BesideRow, ColumnKind, ComparedBlock,
    DraftAnswer, DraftComparison, DraftLine, DraftNote, DraftOutcome, DraftStation, FieldAsked,
    FormCell, FormColumn, FormField, FormInput, FormLensBar, FormOption, FormPart, FormSection,
    History, HistoryLine, IdentifierChip, ImpactLine, ImpactNote, ImportOriginPanel, JoinedLine,
    JoinedLines, JoinedRecord, LibraryNote, LibraryOffer, NewRecordForm, OriginLine, RecordForm,
    RelationChoice, RelationOption, RelativesLine, RelatorList, StartOption,
};
pub use staff_record_merge::{ComparedRow, ComparedValue, MergedSide, RecordMergeDialog};
pub use staff_refusal::{
    NotOffered, OpacBusy, OpacMaintenance, OpacNoAddress, OpacNotOffered, StaffBranchRefused,
    StaffBusy, StaffNotDone, StaffNotFound, StaffOwnPassword, StaffRefusal,
};
pub use staff_registries::{BranchPart, RegistryRow, StaffRegistries};
pub use staff_reports::{
    CsvOptions, DailyReturns, FundParameters, GuidedReport, OpenLoans, ReadyGroup, ReportChart,
    ReportHistory, ReportStudio, ReportTable, ReportTemplates, StaffReports, StudioCirculation,
    StudioDictionary, StudioForm, StudioFundOrders, StudioResult, StudioRun, StudioSaved,
};
pub use staff_rotations::{
    DueRow, RotatingRow, RotationDuePage, RotationFields, RotationKept, RotationPage, RotationRow,
    RotationsPage, StageFields,
};
pub use staff_routing_list::{RoutingRow, SlipIssue, StaffRoutingList, StaffRoutingSlip};
pub use staff_sales::{
    ArticlePage, ArticleRow, ArticlesPage, RefundTyped, SaleListRow, SalePage, SaleSum,
    SalesListPage, SellPage, SellRow, SoldRow,
};
pub use staff_second_factor::{
    AccountCode, CodeAtTheDoor, CodesAtTheDoor, KeyShown, NewKeyPage, OwnCode,
};
pub use staff_serial_alerts::{AlertPatronRow, PatronAlertRow, SubscriptionAlerts};
pub use staff_serials::{
    ClaimPreview, ClaimRow, ClaimVendorLink, ClaimVendorShown, CloseButton, CounterFields,
    DeleteConfirm, ExpiryWarning, FigureRows, GenerateFields, IssueRow, PartBody, PatternPart,
    ReceiveBlock, ReceiveItemFields, SerialListKeys, SerialRowLine, StaffIssueReceiving,
    StaffSerialClaims, StaffSerialFrequencyForm, StaffSerialPatternForm, StaffSerialRows,
    StaffSubscription, StaffSubscriptionIssues, StaffSubscriptions, SubscriptionCost,
    SubscriptionFact, SubscriptionFigure, SubscriptionIssue, SubscriptionLink,
    SubscriptionOrderRow, SubscriptionPanel, SubscriptionRow, SubscriptionSituation,
    SubscriptionYear, SuccessorView,
};
pub use staff_shelf_inventory::{
    ShelfAnswer, ShelfLineView, ShelfListLine, ShelfSessionRow, StaffShelfList, StaffShelfSession,
    StaffShelfSessions,
};
pub use staff_source_servers::{
    ChosenServer, DiscoveredServers, DiscoveryAction, DiscoveryTab, ImportedServer, KeptServer,
    LeftOutServer, SearchedServers, ServerAction, ServerChoice, ServerConflict,
    ServerDiscoveryPage, ServerForm, ServerHealth, ServerImportPage, ServerIndex, ServerLink,
    ServerPreview, ServerRow, ServerTab, ServerTestResult, ServerTestStep, SourceChoice,
    SourceChoiceAnswer, SourceServerPage, SourceServersPage, SourceSlot, StationSources,
};
pub use staff_spine_labels::{SpineLabelRow, SpineLabelView, StaffSpineLabels};
pub use staff_subscription_form::{
    ChoiceGroup, PreviewRow, StaffSubscriptionForm, StaffSubscriptionPick, SubscriptionChoice,
    SubscriptionCounter, SubscriptionInstance, SubscriptionPreview, WeekdayBox,
};
pub use staff_subscription_history::StaffSubscriptionHistory;
pub use staff_subscription_renew::{RenewSuggestionFields, StaffSubscriptionRenew};
pub use staff_system_accounts::{
    KeyLifeOption, NewSystemAccountPage, SystemAccountForm, SystemAccountPage, SystemAccountRow,
    SystemAccountsPage, SystemAddress, SystemCallRow, SystemCallsView, SystemKeyMade, SystemKeyRow,
    SystemReach,
};
pub use staff_taken_items::{
    NotTaken, TakeBranch, TakeForm, TakenBackPage, TakenConfirm, TakenGroup, TakenItemsPage,
    TakenList, TakenRow,
};
pub use staff_tasks::{
    RunLine, StaffTaskRuns, StaffTasks, TaskIndex, TaskRow, UnreadLoanList, UnreadLoanRow,
};
pub use staff_title_holds::{PatronPick, StaffTitleHolds, TitleHolding};
pub use staff_titles_to_catalog::{TitleToCatalogView, TitlesToCatalogPage};
pub use staff_trail::{StaffEntityTrail, StaffPatronTrail, TrailChange, TrailLine};
pub use staff_transfers::{
    BranchChoice, BranchGroupForm, IncomingRow, ItemLimitField, LimitCell, LimitRow, NetworkRow,
    PullOrderRow, StaffBranchGroups, StaffPullOrder, StaffTransferLimits, StaffTransfers,
};
pub use staff_undo::{UndoPage, UndonePage};
pub use staff_vendors::{
    ContactCard, ContractForm, ContractRow, MethodChoice, OtherNameRow, PurchasingFields,
    StaffPaymentMethods, StaffVendor, StaffVendorContracts, StaffVendors, VendorContracts,
    VendorCurrency, VendorForm, VendorRow, VendorSubscriptions,
};
pub use staff_waiting_holds::{
    LeftOnShelfView, PassedOnView, QueuedRequestView, StaffWaitingHolds, WaitingGroupView,
    WaitingRowView,
};
pub use staff_what_changed::{ChangeRow, ChangesNotice, StaffWhatChanged};
pub use staff_work_move::{MoveEmptiedHub, MoveHubTo, MoveHubView, WorkMoveDialog};
pub use subscription_batches::{
    StaffSubscriptionBatch, StaffSubscriptionBatchNew, StaffSubscriptionBatches,
    SubscriptionBatchForm, SubscriptionBatchLine, SubscriptionBatchPreview, SubscriptionBatchValue,
    SubscriptionTick,
};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use askama::Template;
use elzevir_domain::discovery::Discovery;
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_domain::opac_policy::{ItemPlace, SignInWith};
use elzevir_domain::written_forms::{DateForm, TimeForm, WrittenForms};
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentResource, FluentValue};
use unic_langid::{LanguageIdentifier, langid};

/// English messages, compiled into the binary.
const EN_MESSAGES: &str = include_str!("../locales/en/main.ftl");
const PT_BR_MAIN: &str = include_str!("../locales/pt-BR/main.ftl");
/// The labels of the BIBFRAME ontology, which publishes them in English only.
const PT_BR_ONTOLOGY: &str = include_str!("../locales/pt-BR/ontology.ftl");
/// The values of the Library of Congress vocabularies, published in English only.
const PT_BR_VOCABULARIES: &str = include_str!("../locales/pt-BR/vocabularies.ftl");

/// Interface texts for one language, and the library's brand they are shown under. A clone
/// is the same texts and the same brand, not a copy of them.
#[derive(Clone)]
pub struct I18n {
    language: Language,
    bundle: Arc<FluentBundle<FluentResource>>,
    // Every page already receives the texts; what the library shows of itself, one per
    // institution, travels with them rather than through each page's own fields, and is
    // the same in every language (docs/specs/opac/language.md, item 10).
    site: Arc<Site>,
    // The blocks drawn the same for every reader, read on every page like the brand. Their
    // labels are in this language.
    site_blocks: Arc<RwLock<SiteBlocks>>,
}

/// The languages the OPAC offers and where its pages show the choice
/// (docs/specs/opac/language.md, items 1 and 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguagesOffered {
    /// The languages, the library's preferred first.
    pub languages: OpacLanguages,
    /// Where the choice shows.
    pub selector: LanguageSelector,
}

/// Who enters the OPAC and what they do there, as the library chose
/// (docs/specs/opac/closed-catalog.md).
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says whether the library offers one thing, and any mix of them is valid"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortalOffers {
    /// Whether anyone reads the catalog, or only who signed in (item 1).
    pub public_catalog: bool,
    /// Whether patrons have accounts (item 9).
    pub accounts: bool,
    /// Whether they renew their loans there (docs/specs/opac/patron-account.md, item 20a).
    pub renewals: bool,
    /// Whether they place holds there (item 23d of the same).
    pub holds: bool,
    /// Whether they suggest purchases there (docs/specs/acquisitions/suggestions.md, item 4).
    pub suggestions: bool,
    /// Whether it lists the titles others asked the library to buy
    /// (docs/specs/acquisitions/suggestions.md, item 6a).
    pub others_suggestions: bool,
    /// Whether who has no account suggests purchases (item 5a of the same).
    pub visitor_suggestions: bool,
    /// What they type to sign in (docs/specs/opac/patron-account.md, item 5a).
    pub sign_in_with: SignInWith,
    /// Whether anyone sees the reading lists, or only who signed in
    /// (docs/specs/circulation/course-reserves.md, item 26c).
    pub reading_lists: bool,
    /// Whether those lists name who teaches.
    pub reading_list_instructors: bool,
    /// Whether they choose a new password from an e-mailed link (item 28 of the same).
    pub password_reset: bool,
    /// Whether they share their lists (docs/specs/opac/lists.md, item 21).
    pub list_sharing: bool,
    /// Whether people create their own accounts (item 35 of the same).
    pub self_registration: bool,
    /// Whether a link sent to their e-mail is opened first (item 41 of the same).
    pub verify_registration: bool,
    /// Whether the library marked the category they wait in (item 35 of the same).
    pub registration_category: bool,
    /// Which branch the copies of a record show (docs/specs/opac/branches.md, item 1).
    pub copies_show: ItemPlace,
    /// Which branch the list of results says of the copies available (item 1a of the same).
    pub results_show: ItemPlace,
    /// The kinds of note a record leaves out (docs/specs/catalog/opac-visibility.md, item 30).
    pub hidden_notes: elzevir_domain::hidden_notes::HiddenNotes,
    /// What a record tells of its authors (docs/specs/catalog/authorities.md, item 86).
    pub author_information: elzevir_domain::author_facts::ShownFacts,
    /// Which branches narrow a search (item 2 of the same).
    pub branch_facets: ItemPlace,
    /// Which Items a branch stands for when a search looks there (item 7 of the same).
    pub place_looks_at: ItemPlace,
    /// Whether a signed-in patron searches their own branch first (item 9 of the same).
    pub own_branch_first: bool,
    /// Whether the OPAC has a page of the branches (item 10 of the same).
    pub branch_pages: bool,
    /// Whether every page links it: it has something to say.
    pub branch_link: bool,
    /// Whether a visitor chooses whose news to read (item 13 of the same).
    pub news_of_any_branch: bool,
}

impl PortalOffers {
    /// The key of the text that names the field of the sign-in.
    #[must_use]
    pub const fn sign_in_field(&self) -> &'static str {
        match self.sign_in_with {
            SignInWith::CardNumber => "opac-login-card",
            SignInWith::CardNumberOrEmail => "opac-login-card-or-email",
            SignInWith::CardNumberOrIdNumber => "opac-login-card-or-id-number",
            SignInWith::Any => "opac-login-any",
        }
    }

    /// The key of the text that refuses a sign-in.
    #[must_use]
    pub const fn sign_in_refused(&self) -> &'static str {
        match self.sign_in_with {
            SignInWith::CardNumber => "opac-login-invalid",
            SignInWith::CardNumberOrEmail => "opac-login-invalid-email",
            SignInWith::CardNumberOrIdNumber => "opac-login-invalid-id-number",
            SignInWith::Any => "opac-login-invalid-any",
        }
    }
}

impl Default for PortalOffers {
    /// Koha's defaults.
    fn default() -> Self {
        Self {
            public_catalog: true,
            accounts: true,
            renewals: true,
            holds: true,
            suggestions: true,
            others_suggestions: false,
            visitor_suggestions: false,
            sign_in_with: SignInWith::CardNumber,
            reading_lists: true,
            reading_list_instructors: true,
            password_reset: false,
            list_sharing: false,
            self_registration: false,
            verify_registration: false,
            registration_category: false,
            copies_show: ItemPlace::Holding,
            hidden_notes: elzevir_domain::hidden_notes::HiddenNotes::default(),
            author_information: elzevir_domain::author_facts::ShownFacts::default(),
            branch_facets: ItemPlace::Holding,
            results_show: ItemPlace::Home,
            place_looks_at: ItemPlace::Home,
            own_branch_first: false,
            branch_pages: false,
            branch_link: false,
            news_of_any_branch: false,
        }
    }
}

/// What the pages of every language show of the library.
struct Site {
    // The language the library writes in, which its staff interface is in.
    library: Language,
    languages: RwLock<LanguagesOffered>,
    // How the library writes dates, times and amounts (docs/specs/opac/written-forms.md).
    forms: RwLock<WrittenForms>,
    // What it tells search engines (docs/specs/opac/found-by-search-engines.md, item 10).
    discovery: RwLock<Discovery>,
    brand: RwLock<Brand>,
    // Whether the institution has the repository, which adds the Repository scope to the
    // OPAC bar on every page (docs/specs/repository/deposit.md, stage 5, item 4).
    repository: AtomicBool,
    // Whether patrons ask for books of other libraries there
    // (docs/specs/circulation/interlibrary-loan.md, item 49).
    asks_elsewhere: AtomicBool,
    // Whether the library has published a list, which adds "Lists" to the OPAC bar on
    // every page (docs/specs/opac/lists.md, item 12).
    public_lists: AtomicBool,
    reading_lists: AtomicBool,
    // Whether it has the page of the most used titles, which adds it to the bar
    // (docs/specs/opac/showcases-of-use.md, item 5).
    popular_page: AtomicBool,
    // Who enters the OPAC and what they do there (docs/specs/opac/closed-catalog.md).
    portal: RwLock<PortalOffers>,
    // Whether the OPAC lists a visitor's own searches (docs/specs/opac/own-searches.md).
    own_searches: AtomicBool,
    // Whether the foot of the pages leads to the form of a problem in them
    // (docs/specs/opac/page-problems.md, item 2).
    page_problems: AtomicBool,
    // The address of the help for the fields of the catalog's forms, empty for the
    // ontology's own pages (docs/specs/catalog/editing.md, item 70).
    field_help: RwLock<String>,
    // The address of the library's own style, for the public pages that take one
    // (docs/specs/interface/library-style.md, item 1).
    library_style: RwLock<Option<String>>,
}

impl Site {
    /// Nothing of the library yet, in `language` alone.
    fn of(language: Language) -> Self {
        Self {
            library: language,
            languages: RwLock::new(LanguagesOffered {
                languages: OpacLanguages::only(language),
                selector: LanguageSelector::default(),
            }),
            forms: RwLock::default(),
            discovery: RwLock::default(),
            brand: RwLock::default(),
            repository: AtomicBool::default(),
            asks_elsewhere: AtomicBool::default(),
            public_lists: AtomicBool::default(),
            reading_lists: AtomicBool::default(),
            popular_page: AtomicBool::default(),
            portal: RwLock::default(),
            own_searches: AtomicBool::default(),
            page_problems: AtomicBool::default(),
            field_help: RwLock::default(),
            library_style: RwLock::default(),
        }
    }
}

/// The home page blocks drawn the same for every reader, as safe HTML from
/// [`markdown_html`], in display order (docs/specs/interface/appearance.md, items 10 and
/// 11).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteBlocks {
    /// The foot of every OPAC page.
    pub opac_footer: Vec<String>,
    /// The pages linked from the foot of every OPAC page, on [`Self::day`]
    /// (docs/specs/interface/page-builder.md, item 5).
    pub opac_footer_links: Vec<PageLink>,
    /// The library's calendar day (`YYYY-MM-DD`) the footer links were chosen for, since
    /// a page's window opens and closes with the day.
    pub day: String,
    /// The OPAC's patron sign-in panel.
    pub opac_sign_in: Vec<String>,
    /// The blocks of the page the OPAC answers with while it is closed for maintenance.
    pub opac_maintenance: Vec<String>,
    /// Under a search of the OPAC that found nothing, before the words searched take their
    /// place in it (`with_words`).
    pub opac_no_results: Vec<String>,
    /// The staff sign-in page.
    pub staff_sign_in: Vec<String>,
}

/// What the library shows of itself on every page
/// (docs/specs/interface/appearance.md, item 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brand {
    /// The library's name, if set.
    pub name: Option<String>,
    /// The logo's address, if set.
    pub logo: Option<String>,
    /// The OPAC's accent, as `data-accent` names it.
    pub accent: &'static str,
    /// The browser icon's address, if set; the logo stands in for it.
    pub icon: Option<String>,
    /// The OPAC's background, as `data-backdrop` names it.
    pub backdrop: &'static str,
    /// The address of the library's own background image, when the OPAC shows it.
    pub backdrop_image: Option<String>,
    /// Whether the content of the OPAC pages needs a sheet of its own over the background
    /// (docs/specs/interface/appearance.md, item 18).
    pub sheet: bool,
}

impl Brand {
    /// The image of the browser tab: the icon, or else the logo
    /// (docs/specs/interface/appearance.md, item 19).
    #[must_use]
    pub fn tab_icon(&self) -> Option<&str> {
        self.icon.as_deref().or(self.logo.as_deref())
    }
}

impl Default for Brand {
    fn default() -> Self {
        Self {
            name: None,
            logo: None,
            accent: "teal",
            icon: None,
            backdrop: "dots",
            backdrop_image: None,
            sheet: false,
        }
    }
}

/// `language` as Fluent chooses plural forms and writes numbers by.
fn identifier(language: Language) -> LanguageIdentifier {
    match language {
        Language::English => langid!("en"),
        Language::Portuguese => langid!("pt-BR"),
    }
}

/// The message files could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid Fluent messages for {lang}: {detail}")]
pub struct I18nError {
    lang: String,
    detail: String,
}

impl I18n {
    /// English, the primary language.
    ///
    /// # Errors
    ///
    /// Fails only if the embedded `.ftl` file is invalid, which the tests rule out.
    pub fn english() -> Result<Self, I18nError> {
        Self::load(Language::English, &[EN_MESSAGES])
    }

    /// Brazilian Portuguese language bundle for the import workspace.
    ///
    /// # Errors
    /// Fails if the embedded Fluent resource is invalid.
    pub fn import_portuguese() -> Result<Self, I18nError> {
        Self::load(Language::Portuguese, &[PT_BR_MAIN])
    }

    /// Brazilian Portuguese, with English for keys awaiting translation.
    ///
    /// # Errors
    /// Reports invalid embedded Fluent resources.
    pub fn portuguese() -> Result<Self, I18nError> {
        Self::load(
            Language::Portuguese,
            &[EN_MESSAGES, PT_BR_MAIN, PT_BR_ONTOLOGY, PT_BR_VOCABULARIES],
        )
    }

    /// The texts in `language`.
    ///
    /// # Errors
    /// Reports invalid embedded Fluent resources.
    pub fn of(language: Language) -> Result<Self, I18nError> {
        match language {
            Language::English => Self::english(),
            Language::Portuguese => Self::portuguese(),
        }
    }

    /// These texts under the brand of `other`: what the library shows of itself is one,
    /// whatever the language of the page (docs/specs/opac/language.md, item 10).
    #[must_use]
    pub fn beside(mut self, other: &Self) -> Self {
        self.site = Arc::clone(&other.site);
        self
    }

    /// The messages of `sources`, each one's taking the place of the same ones before it.
    fn load(language: Language, sources: &[&str]) -> Result<Self, I18nError> {
        let error = |detail: String| I18nError {
            lang: language.tag().to_owned(),
            detail,
        };
        let mut bundle = FluentBundle::new_concurrent(vec![identifier(language)]);
        // Unicode isolation marks around placeables would end up inside HTML attributes.
        bundle.set_use_isolating(false);
        for (place, source) in sources.iter().enumerate() {
            let resource = FluentResource::try_new((*source).to_owned())
                .map_err(|(_, errors)| error(format!("{errors:?}")))?;
            if place == 0 {
                bundle
                    .add_resource(resource)
                    .map_err(|errors| error(format!("{errors:?}")))?;
            } else {
                bundle.add_resource_overriding(resource);
            }
        }
        Ok(Self {
            language,
            bundle: Arc::new(bundle),
            site: Arc::new(Site::of(language)),
            site_blocks: Arc::default(),
        })
    }

    /// The label of a class or property of the BIBFRAME ontology in this language, or
    /// `english`, the ontology's own, when the language has none
    /// (docs/specs/catalog/complete-bibframe.md, item 27b).
    #[must_use]
    pub fn ontology(&self, term: &str, english: &str) -> String {
        let key = format!("bf-{term}");
        if self.bundle.has_message(&key) {
            self.get(&key)
        } else {
            english.to_owned()
        }
    }

    /// The name of the value `code` of a Library of Congress vocabulary in this language,
    /// or `english`, the vocabulary's own, when the language has none
    /// (docs/specs/catalog/complete-bibframe.md, item 27e).
    #[must_use]
    pub fn concept(&self, scheme: &str, code: &str, english: &str) -> String {
        let key = format!("v-{scheme}-{code}");
        if self.bundle.has_message(&key) {
            self.get(&key)
        } else {
            english.to_owned()
        }
    }

    /// The library's brand as the pages show it now.
    #[must_use]
    pub fn brand(&self) -> Brand {
        // A writer that panicked left a whole value behind: `set_brand` replaces it at once.
        self.site
            .brand
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Shows `brand` on every page from now on (appearance.md, item 7).
    pub fn set_brand(&self, brand: Brand) {
        *self
            .site
            .brand
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = brand;
    }

    /// The address of the library's own style, when it has one.
    #[must_use]
    pub fn library_style(&self) -> Option<String> {
        self.site
            .library_style
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Gives the public pages the style at `address` from now on, or none.
    pub fn set_library_style(&self, address: Option<String>) {
        *self
            .site
            .library_style
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = address;
    }

    /// The blocks every reader sees, as the pages show them now.
    #[must_use]
    pub fn site_blocks(&self) -> SiteBlocks {
        // A writer that panicked left a whole value behind: the next change replaces it.
        self.site_blocks
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The day the site blocks' footer links were chosen for (`YYYY-MM-DD`), without
    /// copying the blocks.
    #[must_use]
    pub fn site_day(&self) -> String {
        self.site_blocks
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .day
            .clone()
    }

    /// Shows `blocks` on every page from now on.
    pub fn set_site_blocks(&self, blocks: SiteBlocks) {
        *self
            .site_blocks
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = blocks;
    }

    /// Whether the OPAC bar offers the Repository scope.
    #[must_use]
    pub fn repository(&self) -> bool {
        self.site.repository.load(Ordering::Relaxed)
    }

    /// Offers the Repository scope in the OPAC bar from now on, or stops offering it.
    pub fn set_repository(&self, enabled: bool) {
        self.site.repository.store(enabled, Ordering::Relaxed);
    }

    /// Whether the OPAC leads to the requests to other libraries.
    #[must_use]
    pub fn asks_elsewhere(&self) -> bool {
        self.site.asks_elsewhere.load(Ordering::Relaxed)
    }

    /// Leads the OPAC to those requests from now on, or not.
    pub fn set_asks_elsewhere(&self, enabled: bool) {
        self.site.asks_elsewhere.store(enabled, Ordering::Relaxed);
    }

    /// Whether the OPAC bar links to the library's lists.
    #[must_use]
    pub fn public_lists(&self) -> bool {
        self.site.public_lists.load(Ordering::Relaxed)
    }

    /// Links the OPAC bar to the library's lists from now on, or stops linking it.
    pub fn set_public_lists(&self, shown: bool) {
        self.site.public_lists.store(shown, Ordering::Relaxed);
    }

    /// Whether the OPAC bar links to the reading lists of the courses.
    #[must_use]
    pub fn reading_lists(&self) -> bool {
        self.site.reading_lists.load(Ordering::Relaxed)
    }

    /// Links the OPAC bar to the reading lists from now on, or stops linking it.
    pub fn set_reading_lists(&self, shown: bool) {
        self.site.reading_lists.store(shown, Ordering::Relaxed);
    }

    /// Whether the OPAC has the page of the most used titles, and its bar links to it.
    #[must_use]
    pub fn popular_page(&self) -> bool {
        self.site.popular_page.load(Ordering::Relaxed)
    }

    /// Whether the OPAC lists for a visitor what they searched for in the visit.
    #[must_use]
    pub fn own_searches(&self) -> bool {
        self.site.own_searches.load(Ordering::Relaxed)
    }

    /// Offers a visitor their own searches from now on, or stops offering them.
    pub fn set_own_searches(&self, shown: bool) {
        self.site.own_searches.store(shown, Ordering::Relaxed);
    }

    /// Opens the page of the most used titles from now on, or closes it.
    pub fn set_popular_page(&self, shown: bool) {
        self.site.popular_page.store(shown, Ordering::Relaxed);
    }

    /// Who enters the OPAC and what they do there, as the library chose.
    #[must_use]
    pub fn portal(&self) -> PortalOffers {
        // A writer that panicked left a whole value behind: the next change replaces it.
        *self
            .site
            .portal
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Follows `offers` on every page from now on (docs/specs/opac/closed-catalog.md).
    pub fn set_portal(&self, offers: PortalOffers) {
        if self.portal() != offers {
            *self
                .site
                .portal
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = offers;
        }
    }

    /// The page about `term` of the ontology: the library's own, or the Library of
    /// Congress's, where the term's identifier leads (docs/specs/catalog/editing.md, item 70).
    #[must_use]
    pub fn field_help(&self, term: &str) -> String {
        let own = self
            .site
            .field_help
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if own.is_empty() {
            return format!("https://id.loc.gov/ontologies/bibframe/{term}");
        }
        own.replace("{TERM}", term).replace("{LANG}", &self.lang())
    }

    /// Sends who asks what a field is to `address` from now on; empty for the ontology's
    /// own pages.
    pub fn set_field_help(&self, address: String) {
        *self
            .site
            .field_help
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = address;
    }

    /// Whether the foot of the OPAC leads to the form of a problem in the page.
    #[must_use]
    pub fn page_problems(&self) -> bool {
        self.site.page_problems.load(Ordering::Relaxed)
    }

    /// Leads the foot of the OPAC to that form from now on, or not.
    pub fn set_page_problems(&self, offered: bool) {
        self.site.page_problems.store(offered, Ordering::Relaxed);
    }

    /// The languages the OPAC offers now.
    #[must_use]
    pub fn languages_offered(&self) -> LanguagesOffered {
        // A writer that panicked left a whole value behind: the next change replaces it.
        self.site
            .languages
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Offers `offered` on every page from now on (docs/specs/opac/language.md, item 1).
    pub fn set_languages_offered(&self, offered: LanguagesOffered) {
        *self
            .site
            .languages
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = offered;
    }

    /// How the library writes dates, times and amounts now.
    #[must_use]
    pub fn forms(&self) -> WrittenForms {
        *self
            .site
            .forms
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Writes dates, times and amounts as `forms` says from now on, in every language
    /// (docs/specs/opac/written-forms.md, item 1).
    pub fn set_forms(&self, forms: WrittenForms) {
        *self
            .site
            .forms
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = forms;
    }

    /// What the library tells search engines now.
    #[must_use]
    pub fn discovery(&self) -> Discovery {
        // A writer that panicked left a whole value behind: the next change replaces it.
        self.site
            .discovery
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Tells search engines what `discovery` says from now on, on every page
    /// (docs/specs/opac/found-by-search-engines.md, item 10).
    pub fn set_discovery(&self, discovery: Discovery) {
        *self
            .site
            .discovery
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = discovery;
    }

    /// The library's form of a date for the scripts, which write some in the browser; none
    /// while the language decides, as the browser knows how each language does.
    #[must_use]
    pub fn date_pattern(&self) -> Option<&'static str> {
        match self.forms().date {
            DateForm::Language => None,
            form => Some(form.as_str()),
        }
    }

    /// Whether the library writes the time with the twelve hours clock.
    #[must_use]
    pub fn twelve_hours(&self) -> bool {
        self.forms().time == TimeForm::Hours12
    }

    /// The mark before the decimals, in what is shown and in what is typed.
    #[must_use]
    pub fn decimal_separator(&self) -> char {
        self.forms().amount.decimal_mark(self.language).character()
    }

    /// The other languages the bar offers the reader; none when there is no choice there
    /// (docs/specs/opac/language.md, item 13).
    #[must_use]
    pub fn languages_in_bar(&self) -> Vec<Language> {
        let offered = self.languages_offered();
        if !offered.selector.in_bar() {
            return Vec::new();
        }
        offered
            .languages
            .iter()
            .filter(|language| *language != self.language)
            .collect()
    }

    /// Every language the foot of the page offers, this one's too; none when there is no
    /// choice there.
    #[must_use]
    pub fn languages_in_footer(&self) -> Vec<Language> {
        let offered = self.languages_offered();
        if !offered.selector.in_footer() || !offered.languages.several() {
            return Vec::new();
        }
        offered.languages.iter().collect()
    }

    /// The name in the browser tab and the bars: the library's, or Elzevir's.
    #[must_use]
    pub fn site_name(&self) -> String {
        self.brand().name.unwrap_or_else(|| self.get("app-name"))
    }

    /// The language tag, for `<html lang>`.
    #[must_use]
    pub fn lang(&self) -> String {
        self.language.tag().to_owned()
    }

    /// The language the library writes in, whatever the one of these texts
    /// (docs/specs/opac/language.md, item 18).
    #[must_use]
    pub fn library_language(&self) -> Language {
        self.site.library
    }

    /// The language of these texts.
    #[must_use]
    pub const fn language(&self) -> Language {
        self.language
    }

    /// The address of Elzevir's own privacy policy in the interface language
    /// (docs/specs/operations/privacy-policy.md, item 4).
    #[must_use]
    pub fn privacy_policy(&self) -> &'static str {
        match self.language {
            Language::Portuguese => {
                "https://github.com/PauloFBaldiFH/Elzevir/blob/main/PRIVACY.pt-BR.md"
            }
            Language::English => "https://github.com/PauloFBaldiFH/Elzevir/blob/main/PRIVACY.md",
        }
    }

    /// The message for `key`. A missing key renders as the key itself, so a gap shows up
    /// on screen instead of failing the page; the tests make sure none are missing.
    #[must_use]
    pub fn get(&self, key: &str) -> String {
        self.format(key, None)
    }

    fn format(&self, key: &str, args: Option<&fluent_bundle::FluentArgs<'_>>) -> String {
        let Some(pattern) = self.bundle.get_message(key).and_then(|m| m.value()) else {
            return key.to_owned();
        };
        let mut errors = Vec::new();
        self.bundle
            .format_pattern(pattern, args, &mut errors)
            .into_owned()
    }

    /// Whether `key` exists.
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.bundle.has_message(key)
    }

    /// Formats `key` with one named argument.
    #[must_use]
    pub fn get_with(&self, key: &str, name: &str, value: &str) -> String {
        let mut args = fluent_bundle::FluentArgs::new();
        args.set(name, FluentValue::from(value));
        self.format(key, Some(&args))
    }

    /// Formats `key` with several named text arguments.
    #[must_use]
    pub fn get_texts(&self, key: &str, texts: &[(&str, &str)]) -> String {
        let mut args = fluent_bundle::FluentArgs::new();
        for (name, value) in texts {
            args.set(*name, FluentValue::from(*value));
        }
        self.format(key, Some(&args))
    }

    /// Formats `key` with a number that chooses the plural form and named texts.
    #[must_use]
    pub fn get_count_and_texts(
        &self,
        key: &str,
        (name, count): (&str, u64),
        texts: &[(&str, &str)],
    ) -> String {
        let mut args = fluent_bundle::FluentArgs::new();
        args.set(name, FluentValue::from(count));
        for (name, value) in texts {
            args.set(*name, FluentValue::from(*value));
        }
        self.format(key, Some(&args))
    }

    /// Formats `key` with named numbers, which choose plural forms, and named texts.
    #[must_use]
    pub fn get_numbers_and_texts(
        &self,
        key: &str,
        numbers: &[(&str, u64)],
        texts: &[(&str, &str)],
    ) -> String {
        let mut args = fluent_bundle::FluentArgs::new();
        for (name, value) in numbers {
            args.set(*name, FluentValue::from(*value));
        }
        for (name, value) in texts {
            args.set(*name, FluentValue::from(*value));
        }
        self.format(key, Some(&args))
    }

    /// Formats `key` with named numbers, so that plural forms are chosen by the language.
    #[must_use]
    pub fn get_numbers(&self, key: &str, numbers: &[(&str, u64)]) -> String {
        let mut args = fluent_bundle::FluentArgs::new();
        for (name, value) in numbers {
            args.set(*name, FluentValue::from(*value));
        }
        self.format(key, Some(&args))
    }
}

/// OPAC home page.
#[derive(Template)]
#[template(path = "opac_home.html")]
pub struct OpacHome<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Instances catalogued last, newest first; empty when the carousel shows.
    pub recent: Vec<RecentCard>,
    /// The cover carousel, in place of the strip, when it has enough titles
    /// (docs/specs/opac/cover-carousel.md, item 5).
    pub carousel: Option<HomeCarouselView>,
    /// The public notes of the board, newest first; with no news either, the welcome note.
    pub notes: Vec<BoardCard>,
    /// The published news on the board, before the notes.
    pub news: Vec<NewsCard>,
    /// The pages the reader may see, under the board.
    pub pages: Vec<PageLink>,
    /// The home's Markdown blocks, as safe HTML, in display order (appearance.md, item
    /// 11), under the board.
    pub blocks: Vec<String>,
    /// The home's entries written in blocks, as safe HTML, in display order, across the
    /// top of the home (page-builder.md, item 32).
    pub wide: Vec<String>,
    /// The "Patron account" panel.
    pub panel: PatronPanel,
}

/// One Instance of the home page's "last catalogued" strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentCard {
    /// The Instance, for the link to its record.
    pub id: i64,
    /// Its title.
    pub title: String,
    /// Its first contributor.
    pub contributor: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// Its call number.
    pub call_number: Option<String>,
}

/// A categorical value with its icon (docs/specs/catalog/complete-bibframe.md, items 15
/// and 16): the icon never stands alone, the label goes with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Badge {
    /// Symbol id in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Message key of its label.
    pub label_key: &'static str,
}

/// A text with the icon of what it is, such as a contributor with its kind of agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconText<'a> {
    /// Symbol id in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// The text.
    pub text: &'a str,
}

/// Who took part in a Work, with the icon of its kind of agent, and in what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContributorText<'a> {
    /// Symbol id in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// The heading.
    pub name: &'a str,
    /// The role in the language of the page; none when the record gives none.
    pub role: Option<String>,
}

/// One returned loan of the reading history page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLoan {
    /// The title, or the text that says it is no longer in the catalog.
    pub title: String,
    /// The main author.
    pub author: Option<String>,
    /// The public record, while there is one.
    pub url: Option<String>,
    /// "Lent on …, returned on …".
    pub dates: String,
}

/// One order of the reading history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryOrderLink {
    /// Its name.
    pub label: String,
    /// The first page in this order.
    pub url: String,
    /// Whether the list is in this order now.
    pub current: bool,
}

/// `GET /conta/historico`: the patron's own reading history
/// (docs/specs/opac/patron-account.md, items 54 to 58).
#[derive(Template)]
#[template(path = "opac_reading_history.html")]
pub struct OpacReadingHistory<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// "N returned loans", or "N returned loans found" with a search.
    pub count: String,
    /// The search typed, shown again in its field (spec, item 71).
    pub search: Option<String>,
    /// "Page 2 of 5".
    pub page_text: String,
    /// How long each loan is kept, when the library set a period.
    pub retention: Option<String>,
    /// What the loans would have cost, where the library tells it here (item 72a).
    pub savings: Option<String>,
    /// The orders offered, the current one marked.
    pub orders: Vec<HistoryOrderLink>,
    /// The number of the first loan of the page in the whole list, from 1.
    pub first: usize,
    /// The loans of the page.
    pub loans: Vec<HistoryLoan>,
    /// The page before, if any.
    pub previous: Option<String>,
    /// The page after, if any.
    pub next: Option<String>,
}

/// `GET /conta/reservas/historico`: the patron's own ended holds
/// (docs/specs/opac/patron-account.md, items 75 to 77).
#[derive(Template)]
#[template(path = "opac_ended_holds.html")]
pub struct OpacEndedHolds<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// "N ended holds".
    pub count: String,
    /// "Page 2 of 5".
    pub page_text: String,
    /// The number of the first hold of the page in the whole list, from 1.
    pub first: usize,
    /// The holds of the page; `dates` says the library, the days and how it ended.
    pub holds: Vec<HistoryLoan>,
    /// The page before, if any.
    pub previous: Option<String>,
    /// The page after, if any.
    pub next: Option<String>,
}

/// One search result as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultLine {
    /// Instance id, for the link to the record.
    pub instance: i64,
    /// Title.
    pub title: String,
    /// Main contributor.
    pub contributor: Option<String>,
    /// Date of publication.
    pub date: Option<String>,
    /// Its content and carrier, each with its icon.
    pub material: Vec<Badge>,
    /// Call number of the first Item.
    pub call_number: Option<String>,
    /// The "Digital" badge, with the format of its primary file, when the Instance has a
    /// published deposit (docs/specs/repository/deposit.md, stage 5, item 7).
    pub digital: Option<Badge>,
    /// Items of the Instance.
    pub items: u32,
    /// Items available.
    pub available: u32,
    /// Items not lent that are there to be read (search-and-record.md, item 4a).
    pub read_here: u32,
    /// The branches with those, in a network (docs/specs/opac/branches.md, item 1a).
    pub where_available: Option<String>,
    /// The address that opens it online, when it has online access
    /// (docs/specs/opac/search-and-record.md, items 4 and 24).
    pub online: Option<String>,
    /// The address of its main cover's thumbnail, when it has one
    /// (docs/specs/catalog/covers.md, item 9).
    pub cover: Option<String>,
    /// The sketch of its main cover, when the server kept one (covers.md, item 29).
    pub sketch: Option<String>,
    /// What warns of its content (docs/specs/catalog/editing.md, item 69).
    pub content_warnings: Vec<String>,
    /// What the OPAC says of its copies on the way (docs/specs/acquisitions/orders.md, item
    /// 24a), read when it has no copy.
    pub on_the_way: Option<String>,
    /// What a reference manager reads of it, as `COinS`
    /// (docs/specs/opac/found-by-search-engines.md, item 7).
    pub coins: String,
    /// Whether the row has "Save to a list" (docs/specs/opac/lists.md, item 19).
    pub saving: bool,
    /// Whether the row has a checkbox, for what the page does with the titles selected.
    pub picking: bool,
    /// Where the patron asks for a copy of something in it
    /// (docs/specs/circulation/article-copies.md, item 14).
    pub copy_url: Option<String>,
}

impl ResultLine {
    /// What lies under its cover: the sketch of the cover, else the drawing made from its
    /// title (docs/specs/catalog/covers.md, item 29).
    #[must_use]
    pub fn drawn(&self) -> String {
        backdrop(self.sketch.as_deref(), &self.title)
    }

    /// Whether [`Self::drawn`] is the cover's own sketch.
    #[must_use]
    pub fn sketched(&self) -> bool {
        self.sketch.as_deref().and_then(sketched_cover).is_some()
    }

    /// CSS signal class of its call number pill: available, or the "on loan" tone when
    /// every copy is out, or none when it has no copies.
    #[must_use]
    pub const fn signal_class(&self) -> &'static str {
        if self.available > 0 || self.online.is_some() {
            "signal-available"
        } else if self.items > 0 {
            "signal-on-loan"
        } else {
            ""
        }
    }

    /// CSS class of the availability line.
    #[must_use]
    pub const fn availability_class(&self) -> &'static str {
        if self.available > 0 || self.read_here > 0 || self.online.is_some() {
            "available"
        } else {
            "unavailable"
        }
    }

    /// Availability, as a sentence.
    #[must_use]
    pub fn availability_text(&self, t: &I18n) -> String {
        // Online access stands in for copies on the shelf (search-and-record.md, item 4).
        if self.available == 0 && self.online.is_some() {
            t.get("opac-availability-online")
        } else if let (0, Some(text)) = (self.items, &self.on_the_way) {
            text.clone()
        } else if self.items == 0 {
            t.get("opac-availability-no-items")
        } else if self.available == 0 && self.read_here > 0 {
            t.get_numbers(
                "opac-availability-read-here",
                &[("copies", u64::from(self.read_here))],
            )
        } else if self.available == 0 {
            t.get("opac-availability-none")
        } else if self.read_here > 0 {
            t.get_numbers(
                "opac-availability-available-read-here",
                &[
                    ("available", u64::from(self.available)),
                    ("items", u64::from(self.items)),
                    ("copies", u64::from(self.read_here)),
                ],
            )
        } else {
            t.get_numbers(
                "opac-availability-available",
                &[
                    ("available", u64::from(self.available)),
                    ("items", u64::from(self.items)),
                ],
            )
        }
    }
}

/// The list of search results with its page links: a whole page, or only the fragment
/// that HTMX swaps in.
#[derive(Template)]
#[template(path = "opac_results.html", blocks = ["results"])]
pub struct OpacResults<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The query as used.
    pub query: &'a str,
    /// Matching records in all.
    pub total: usize,
    /// This page, from 1.
    pub page: usize,
    /// Whether a next page exists.
    pub has_next: bool,
    /// The results of this page.
    pub rows: Vec<ResultLine>,
    /// Whether this is the Repository scope.
    pub repository: bool,
    /// This search's address without a page, for the page links.
    pub page_base: String,
    /// The digital collection kept, with the address that drops it.
    pub collection: Option<FacetLink>,
    /// The "Digital collection" facet's values, each with the address that keeps it.
    pub collections: Vec<FacetLink>,
    /// The advanced search's rows, filters and range in force, in the Catalog scope
    /// (docs/specs/catalog/advanced-search.md, item 37).
    pub chips: Vec<ActiveFilter>,
    /// The search with its words only, when chips are shown.
    pub clear_url: Option<String>,
    /// The advanced search panel of the page this list belongs to (item 38).
    pub panel: ResultsPanel,
    /// The search's parameters beyond `q`, which the bar's form carries (item 12).
    pub kept: Vec<(String, String)>,
    /// A page of headings in place of the results, when row 1 browses (item 58).
    pub headings: Option<HeadingsView>,
    /// A corrected search, when this one found nothing (item 60).
    pub suggestion: Option<Suggestion>,
    /// That the words typed found nothing, when these are the results without some of them
    /// (docs/specs/catalog/search.md, item 5d).
    pub fewer: Option<FewerWordsLine>,
    /// What the library says to who found nothing
    /// (docs/specs/opac/searches-without-result.md, item 23), as safe HTML.
    pub no_results: Vec<String>,
    /// The headings to see, when the words are a variant form of them
    /// (docs/specs/opac/search-and-record.md, item 27).
    pub see: Vec<SeeLine>,
    /// The page of the one author or subject the results are filtered by
    /// (docs/specs/catalog/authorities.md, item 125).
    pub about: Option<PlaceLine>,
    /// The branch or the group the search is kept to, with the way out of it
    /// (docs/specs/opac/branches.md, item 6).
    pub place: Option<PlaceLine>,
    /// The library's pages with the search's words, above the results
    /// (docs/specs/interface/page-builder.md, item 34).
    pub library_pages: Vec<FoundPage>,
    /// The titles of packages with the search's words and no record, below the results.
    pub loose: LooseTitles,
    /// What the page does with the rows selected.
    pub picked: PickedTitles,
    /// Where this search is kept (docs/specs/opac/own-searches.md, items 2 and 10).
    pub keeping: SearchKeeping,
}

/// Where a search looks, when it is not everywhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceLine {
    /// Which branch or group it is.
    pub text: String,
    /// The same search in every branch.
    pub url: String,
}

/// "You searched for X; see Y" (docs/specs/opac/search-and-record.md, item 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeeLine {
    /// What was typed and that the heading is another.
    pub said: String,
    /// The adopted heading.
    pub heading: String,
    /// Its titles.
    pub url: String,
    /// Whether it is an author or a subject, and how many titles it has.
    pub titles: String,
}

/// The advanced search panel of a page of OPAC results
/// (docs/specs/catalog/advanced-search.md, item 38).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultsPanel {
    /// The search has no panel.
    Absent,
    /// The page has a panel, which the answer with the list alone leaves out: the list
    /// still tells when the panel no longer matches it.
    LeftOut,
    /// The panel, as the whole page shows it.
    Shown(Box<AdvancedPanel>),
}

impl ResultsPanel {
    /// Whether the page this list belongs to has the panel.
    #[must_use]
    pub fn exists(&self) -> bool {
        !matches!(self, Self::Absent)
    }

    /// The panel to show, when this answer carries it.
    #[must_use]
    pub fn shown(&self) -> Option<&AdvancedPanel> {
        match self {
            Self::Shown(panel) => Some(panel),
            Self::Absent | Self::LeftOut => None,
        }
    }
}

/// A facet value of the OPAC results (docs/specs/repository/deposit.md, stage 5, item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetLink {
    /// What the value is called.
    pub label: String,
    /// Families of the results that have it.
    pub families: usize,
    /// Where choosing it, or dropping it when chosen, leads.
    pub url: String,
}

impl OpacResults<'_> {
    /// Whether anything was asked: words, or the advanced search's rows and filters.
    #[must_use]
    pub fn searched(&self) -> bool {
        // An order alone lists the catalog (page-builder.md, item 33): results without
        // words or chips are such a listing.
        !self.query.is_empty() || !self.chips.is_empty() || self.total > 0
    }

    /// Where who found nothing asks another library for it
    /// (docs/specs/circulation/interlibrary-loan.md, item 49).
    fn elsewhere_url(&self) -> Option<String> {
        (self.t.asks_elsewhere() && !self.query.is_empty()).then(|| {
            let title = url_encode(self.query);
            format!("/conta/pedidos-a-outras-bibliotecas/nova?titulo={title}")
        })
    }

    /// The address of the search as a feed (docs/specs/opac/search-feed.md, item 1); a
    /// browse of headings has none.
    #[must_use]
    pub fn feed(&self) -> Option<String> {
        (self.searched() && self.headings.is_none())
            .then(|| SearchFeed::address_of(&self.page_base))
    }

    /// The search in words, as the visitor's own list of searches shows it
    /// (docs/specs/opac/own-searches.md, item 3); `None` when nothing was asked in words or
    /// chips, or the library does not offer the list.
    #[must_use]
    pub fn own_search(&self) -> Option<String> {
        if !self.t.own_searches() {
            return None;
        }
        let words = (!self.query.is_empty()).then(|| self.query.to_owned());
        let chips = self
            .chips
            .iter()
            .map(|chip| format!("{}: {}", self.t.get(chip.facet_key), chip.label));
        let said: Vec<String> = words.into_iter().chain(chips).collect();
        (!said.is_empty()).then(|| said.join(" · "))
    }

    /// How many records matched, as a sentence.
    #[must_use]
    pub fn count_text(&self) -> String {
        self.t.get_numbers(
            "opac-results-count",
            &[("count", u64::try_from(self.total).unwrap_or(u64::MAX))],
        )
    }
}

/// One Item as the record shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemLine {
    /// Home branch.
    pub branch: String,
    /// Shelving location.
    pub location: Option<String>,
    /// Call number.
    pub call_number: Option<String>,
    /// The shelf it stands on (docs/specs/opac/next-shelf.md, item 2).
    pub shelf: Option<String>,
    /// Whether it is available.
    pub available: bool,
    /// Its status, as shown.
    pub status: String,
    /// Symbol of its status's icon in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// CSS class of its shelf signal, the colours of the staff card's item pills.
    pub signal: &'static str,
    /// Its public note (`952$z`); the staff note never reaches the public pages
    /// (item-batches.md, item 19).
    pub note: Option<String>,
    /// Its own address, when it may become a link (items.md, item 53).
    pub address: Option<String>,
}

/// The fields of a record page, in two blocks: `work` for its Work's canvas block and
/// `edition` for its Instance's. They depend only on the record, so they are rendered once
/// per record version and kept (docs/specs/opac/search-and-record.md, items 9 and 17).
#[derive(Template)]
#[template(path = "opac_record_body.html", blocks = ["work", "edition"])]
pub struct OpacRecordBody<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Title.
    pub title: &'a str,
    /// Variant, parallel and abbreviated titles.
    pub other_titles: Vec<&'a str>,
    /// Contributor headings, each with the icon of its kind of agent.
    pub contributors: Vec<ContributorText<'a>>,
    /// The Work's genres and forms.
    pub genres: Vec<&'a str>,
    /// Its content and carrier, each with its icon.
    pub material: Vec<Badge>,
    /// Publisher and date.
    pub publication: Option<String>,
    /// Classification number.
    pub classification: Option<&'a str>,
    /// Subject headings, each with the icon of its kind.
    pub subjects: Vec<IconText<'a>>,
    /// The series statement, as transcribed.
    pub series: Option<&'a str>,
    /// Identifiers.
    pub identifiers: Vec<&'a str>,
    /// Language codes.
    pub languages: Vec<String>,
    /// The summaries, the first one first.
    pub summaries: Vec<&'a str>,
    /// Target audience.
    pub audience: Option<&'a str>,
    /// What warns of the content (docs/specs/catalog/editing.md, item 69).
    pub content_warnings: &'a [String],
    /// General and local notes.
    pub notes: Vec<&'a str>,
    /// Contents notes.
    pub contents: Vec<&'a str>,
    /// What the record says besides, under "More details" (item 7b).
    pub details: Vec<RecordDetail>,
    /// Its related resources, each with its notes (item 22).
    pub related: Vec<OnlineLink<'a>>,
}

/// A line of "More details" on the record page (docs/specs/opac/search-and-record.md,
/// item 7b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordDetail {
    /// What it is.
    pub label: String,
    /// What the record says of it.
    pub values: Vec<String>,
}

/// An electronic location on the record page (docs/specs/opac/search-and-record.md,
/// items 22 and 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineLink<'a> {
    /// The address, which is also the link's text.
    pub address: &'a str,
    /// Whether the address may be a link; otherwise it shows as text.
    pub link: bool,
    /// The way through the institution's proxy (docs/specs/opac/full-text.md, item 2).
    pub through: Option<String>,
    /// The notes that follow it.
    pub notes: Vec<&'a str>,
}

/// What a record page tells search engines, the previews of a shared link and reference
/// managers (docs/specs/opac/found-by-search-engines.md, items 1 to 9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordTold {
    /// The record in a sentence or two; empty when there is nothing to say.
    pub description: String,
    /// The record's own address, whatever address it was read at.
    pub address: Option<String>,
    /// The address of its cover.
    pub image: Option<String>,
    /// The record as JSON-LD, safe inside a `<script>`.
    pub json_ld: String,
    /// The record as `COinS`.
    pub coins: String,
}

/// A record page around an already rendered body.
#[derive(Template)]
#[template(path = "opac_record.html")]
pub struct OpacRecord<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What it tells the programs that read it.
    pub told: RecordTold,
    /// The link to the institution's resolver (docs/specs/opac/full-text.md, item 6).
    pub resolver: Option<ResolverLink>,
    /// The same title in other catalogs (docs/specs/opac/title-elsewhere.md, item 1).
    pub elsewhere: Vec<ElsewhereLink>,
    /// The Instance, for the links that save the record.
    pub id: i64,
    /// The stable page of the Instance's published digital deposit, when it has one.
    pub deposit_url: Option<String>,
    /// The deposit's current public files, read for each request: a deposit changes
    /// without changing the record (docs/specs/repository/deposit.md, stage 5, item 9).
    pub files: Vec<DigitalFile>,
    /// The day the full text opens, while an embargo shows the record without it
    /// (docs/specs/repository/academic-output.md, item 3).
    pub opens_on: Option<String>,
    /// The name of the licence of the deposit and where its text is.
    pub licence: Option<(String, Option<&'static str>)>,
    /// Title, for `<title>`.
    pub title: &'a str,
    /// The record's Work, whose canvas block shows `work_fields`.
    pub work_id: i64,
    /// The `work` block of the rendered [`OpacRecordBody`].
    pub work_fields: &'a str,
    /// The `edition` block of the rendered [`OpacRecordBody`].
    pub edition_fields: &'a str,
    /// Items, read for each request: loans, transfers and holds change without the record.
    pub items: Vec<ItemLine>,
    /// Whether the record can be opened online (search-and-record.md, item 24).
    pub online: bool,
    /// What can be read online, read for each request: it depends on the day and on who
    /// reads (docs/specs/acquisitions/electronic-resources.md, section 8).
    pub access: OnlineAccess,
    /// Where a patron places a hold on the record, when holds are open on the OPAC.
    pub hold_url: Option<String>,
    /// Where a reader saves the record to one of their lists, while patron lists are kept
    /// (docs/specs/opac/lists.md, item 19).
    pub list_url: Option<String>,
    /// The reading lists that ask for the record, as address and course
    /// (docs/specs/circulation/course-reserves.md, item 26b).
    pub reading_lists: Vec<(String, String)>,
    /// What the library tells of its authors (docs/specs/catalog/authorities.md, item 86).
    pub authors: Vec<AuthorBlock>,
    /// Where a reader suggests buying this title, while suggestions are on
    /// (docs/specs/acquisitions/suggestions.md, items 8 and 14).
    pub suggest_url: Option<String>,
    /// Where the patron asks another library for it, while this one has no Item
    /// (docs/specs/circulation/interlibrary-loan.md, item 49).
    pub elsewhere_url: Option<String>,
    /// Where the patron asks for a copy of something in it
    /// (docs/specs/circulation/article-copies.md, item 14).
    pub copy_url: Option<String>,
    /// The form that reports a mistake in the record, while the library takes reports
    /// (docs/specs/opac/record-reports.md, item 2).
    pub report_url: Option<String>,
    /// The record's family as the canvas draws it (search-and-record.md, item 21).
    pub family: Option<FamilyLine>,
    /// Public Works of the family the canvas leaves out.
    pub more_works: usize,
    /// Its covers, main cover first, read for each request like the Items
    /// (docs/specs/catalog/covers.md, item 10).
    pub covers: Vec<CoverLink>,
    /// Its "In:" lines, read for each request (docs/specs/catalog/parts-and-host.md,
    /// item 24).
    pub hosts: Vec<HostLine>,
    /// Its parts visible in the OPAC, by title, read for each request (item 24).
    pub parts: Vec<HostPartView>,
    /// The drawn [`LinkLines`] of its Work, read for each request
    /// (docs/specs/catalog/linking-entries.md, item 20).
    pub work_links: String,
    /// Its own drawn [`LinkLines`].
    pub edition_links: String,
    /// Its subscriptions, oldest first, read for each request
    /// (docs/specs/serials/history-and-alerts.md, item 10).
    pub subscriptions: Vec<OpacSubscriptionView>,
    /// What the OPAC says of the copies on the way of each edition the page shows, by
    /// Instance (docs/specs/acquisitions/orders.md, item 24a).
    pub on_the_way: std::collections::BTreeMap<i64, String>,
}

impl OpacRecord<'_> {
    /// "On the way: 2 copies ordered", for the edition `id`.
    #[must_use]
    pub fn coming(&self, id: &i64) -> Option<&str> {
        self.on_the_way.get(id).map(String::as_str)
    }

    /// "Parts (N)" of the record's parts list (parts-and-host.md, item 24).
    #[must_use]
    pub fn parts_text(&self) -> String {
        self.t.get_numbers(
            "staff-host-parts",
            &[("count", u64::try_from(self.parts.len()).unwrap_or(u64::MAX))],
        )
    }

    /// "There are 2 subscriptions for this title." (history-and-alerts.md, item 10).
    #[must_use]
    pub fn subscriptions_text(&self) -> String {
        self.t.get_numbers(
            "opac-subscriptions-count",
            &[(
                "count",
                u64::try_from(self.subscriptions.len()).unwrap_or(u64::MAX),
            )],
        )
    }

    /// The search for a heading of the canvas's authorities column.
    #[must_use]
    pub fn search_url(&self, heading: &str) -> String {
        format!("/search?q={}", url_encode(heading))
    }

    /// "N more works in this family", when the canvas leaves some out.
    #[must_use]
    pub fn more_works_text(&self) -> Option<String> {
        (self.more_works > 0).then(|| {
            self.t.get_numbers(
                "opac-canvas-more-works",
                &[("count", u64::try_from(self.more_works).unwrap_or(u64::MAX))],
            )
        })
    }
}

/// A cover on the OPAC record: its image and its thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverLink {
    /// The address of its image.
    pub image: String,
    /// The address of its thumbnail.
    pub thumbnail: String,
    /// The size of its image, or of a usual cover when it is not known, so the page keeps
    /// its place before it loads.
    pub size: (u32, u32),
    /// Its sketch, as the server kept it (docs/specs/catalog/covers.md, item 29).
    pub sketch: Option<String>,
}

impl CoverLink {
    /// The size of a cover whose image the server never saw: 2 by 3, as most books.
    pub const USUAL_SIZE: (u32, u32) = (400, 600);

    /// Its sketch drawn, when it has one.
    #[must_use]
    pub fn sketched(&self) -> Option<String> {
        self.sketch.as_deref().and_then(sketched_cover)
    }
}

/// One file of the "Digital files" block of a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigitalFile {
    /// Its label.
    pub label: String,
    /// Message key of its role.
    pub role_key: &'static str,
    /// Its format, with an icon.
    pub format: Badge,
    /// Its size, as shown.
    pub size: String,
    /// Where its current version is downloaded.
    pub download_url: String,
    /// How the record's panel shows it, when a browser can
    /// (docs/specs/repository/deposit.md, stage 5, item 13).
    pub view: Option<FileView>,
}

/// The page for a record that does not exist.
#[derive(Template)]
#[template(path = "opac_not_found.html")]
pub struct OpacNotFound<'a> {
    /// Interface texts.
    pub t: &'a I18n,
}

/// The page for a record that was withdrawn from the catalog
/// (docs/specs/catalog/record-bin.md, item 57).
#[derive(Template)]
#[template(path = "opac_withdrawn.html")]
pub struct OpacWithdrawn<'a> {
    /// Interface texts.
    pub t: &'a I18n,
}

/// Percent-encodes `text` for a query string: unreserved characters stay, everything else
/// becomes `%XX` per UTF-8 byte.
#[must_use]
pub fn url_encode(text: &str) -> String {
    let hex = |nibble: u8| char::from_digit(u32::from(nibble), 16).map(|c| c.to_ascii_uppercase());
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            // Both nibbles are below 16, so `from_digit` always gives a character.
            encoded.extend(hex(byte >> 4));
            encoded.extend(hex(byte & 0x0f));
        }
    }
    encoded
}

/// Staff sign-in page.
#[derive(Template)]
#[template(path = "staff_login.html")]
pub struct StaffLogin<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token echoed in the form.
    pub csrf: &'a str,
    /// Login typed before a failed attempt, to refill the field.
    pub login: &'a str,
    /// The branches to choose from, where the library asks for one; the chosen is marked.
    pub branches: &'a [BarBranch],
    /// The institution's sign-ins offered, each with its name and where it begins
    /// (docs/specs/operations/institutional-login.md, item 15).
    pub providers: &'a [(String, String)],
    /// Why the last attempt opened nothing, in words, with how long to wait before the next
    /// (docs/specs/operations/staff-profiles.md, item 24).
    pub error: Option<&'a str>,
}

/// Staff home page: the notice board and the main modules (interface §22 item 11).
#[derive(Template)]
#[template(path = "staff_home.html")]
pub struct StaffHome<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The modules this operator may see, in the draft's order; placeholders have no link.
    pub modules: Vec<BarLink>,
    /// The screens the account pinned, above the modules
    /// (docs/specs/interface/personal-navigation.md, item 5).
    pub pins: Vec<BarPin>,
    /// The page where the account changes its navigation, where accounts keep one.
    pub customize: Option<&'static str>,
    /// Why the home opened in place of the first screen the account chose
    /// (docs/specs/interface/account-preferences.md, item 8).
    pub instead: Option<String>,
    /// The notes of the board, newest first; with no news either, the welcome note.
    pub notes: Vec<BoardCard>,
    /// What an update changed, for who answers for a policy and did not see it yet.
    pub changes: Option<ChangesNotice>,
    /// What arrived of what this operator ordered, before everything else on the board.
    pub arrivals: Option<ArrivalsCard>,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The published news on the board, before the notes.
    pub news: Vec<NewsCard>,
    /// The staff pages, under the board.
    pub pages: Vec<PageLink>,
    /// The home's Markdown blocks, as safe HTML, in display order (appearance.md, item
    /// 11), under the board.
    pub blocks: Vec<String>,
    /// The home's entries written in blocks, as safe HTML, in display order, across the
    /// top of the home (page-builder.md, item 32).
    pub wide: Vec<String>,
    /// Whether the board is connected, so notes can be written.
    pub board: bool,
    /// Pending work shown on the module cards; only counts above zero.
    pub pending: Vec<PendingChip>,
}

impl StaffHome<'_> {
    /// Whether a count on the card of `module` opens a worklist of its own. A card that
    /// is a link then becomes a card holding links, since a link cannot hold another
    /// (docs/specs/circulation/holds.md, item 26).
    #[must_use]
    pub fn links_on(&self, module: &str) -> bool {
        self.pending
            .iter()
            .any(|chip| chip.module == module && chip.href.is_some())
    }
}

/// One count of pending work on a module card (interface spec, §22 item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingChip {
    /// The Fluent key of the module's name, which says on which card it goes.
    pub module: &'static str,
    /// The count in words.
    pub text: String,
    /// The worklist the count opens, shown as a link on a card that is not one itself
    /// (docs/specs/serials/renewal-and-expiry.md, item 19).
    pub href: Option<String>,
}

/// The sketch of a cover when there is a valid one, else the drawing made from `title`
/// (docs/specs/catalog/covers.md, item 29).
#[must_use]
pub fn backdrop(sketch: Option<&str>, title: &str) -> String {
    sketch
        .and_then(sketched_cover)
        .unwrap_or_else(|| drawn_cover(title))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The policy each language links is a file of this repository
    /// (docs/specs/operations/privacy-policy.md, items 1 and 4).
    #[test]
    fn the_privacy_policy_of_each_language_is_in_the_repository() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (t, file) in [
            (I18n::english().unwrap(), "PRIVACY.md"),
            (I18n::portuguese().unwrap(), "PRIVACY.pt-BR.md"),
        ] {
            assert!(t.privacy_policy().ends_with(&format!("/{file}")));
            assert!(root.join(file).is_file(), "{file}");
        }
    }

    /// Every `t.get("...")` key in every template exists in the English messages.
    #[test]
    fn every_template_key_exists() {
        let t = I18n::english().unwrap();
        let templates = [
            include_str!("../templates/base.html"),
            include_str!("../templates/opac_home.html"),
            include_str!("../templates/opac_carousel.html"),
            include_str!("../templates/staff_repository.html"),
            include_str!("../templates/staff_deposit_card.html"),
            include_str!("../templates/opac_results.html"),
            include_str!("../templates/opac_results_list.html"),
            include_str!("../templates/opac_record.html"),
            include_str!("../templates/opac_hit.html"),
            include_str!("../templates/opac_list_adding.html"),
            include_str!("../templates/opac_list_invitation.html"),
            include_str!("../templates/opac_own_list.html"),
            include_str!("../templates/opac_record_body.html"),
            include_str!("../templates/opac_canvas.html"),
            include_str!("../templates/opac_canvas_alone.html"),
            include_str!("../templates/opac_copy_pills.html"),
            include_str!("../templates/opac_record_covers.html"),
            include_str!("../templates/opac_not_offered.html"),
            include_str!("../templates/opac_not_found.html"),
            include_str!("../templates/staff_login.html"),
            include_str!("../templates/staff_home.html"),
            include_str!("../templates/staff_bar.html"),
            include_str!("../templates/staff_base.html"),
            include_str!("../templates/staff_hub.html"),
            include_str!("../templates/staff_renewal.html"),
            include_str!("../templates/staff_refusal.html"),
            include_str!("../templates/staff_not_found.html"),
            include_str!("../templates/staff_catalog.html"),
            include_str!("../templates/staff_card_summary.html"),
            include_str!("../templates/staff_record_fields.html"),
            include_str!("../templates/staff_record_form.html"),
            include_str!("../templates/staff_new_record.html"),
            include_str!("../templates/staff_draft_answer.html"),
            include_str!("../templates/staff_item_grid.html"),
            include_str!("../templates/staff_form_field.html"),
            include_str!("../templates/staff_form_cell.html"),
            include_str!("../templates/staff_form_piece.html"),
            include_str!("../templates/staff_registries.html"),
            include_str!("../templates/staff_inventory.html"),
            include_str!("../templates/inventory_area.html"),
            include_str!("../templates/staff_shelf_sessions.html"),
            include_str!("../templates/staff_shelf_session.html"),
            include_str!("../templates/staff_shelf_list.html"),
            include_str!("../templates/staff_items_found.html"),
            include_str!("../templates/facet_menus.html"),
            include_str!("../templates/shelf_line.html"),
            include_str!("../templates/staff_call_audit.html"),
            include_str!("../templates/staff_call_audit_whole.html"),
            include_str!("../templates/call_audit_table.html"),
            include_str!("../templates/staff_call_review.html"),
            include_str!("../templates/staff_call_batches.html"),
            include_str!("../templates/staff_call_batch.html"),
            include_str!("../templates/staff_item_batches.html"),
            include_str!("../templates/staff_reports.html"),
            include_str!("../templates/report_templates.html"),
            include_str!("../templates/report_panel.html"),
            include_str!("../templates/studio_guided.html"),
            include_str!("../templates/studio_circulation.html"),
            include_str!("../templates/report_table.html"),
            include_str!("../templates/open_loans.html"),
            include_str!("../templates/daily_returns.html"),
            include_str!("../templates/staff_patrons.html"),
            include_str!("../templates/staff_patron.html"),
            include_str!("../templates/staff_checkout_slip.html"),
            include_str!("../templates/staff_patron_categories.html"),
            include_str!("../templates/staff_patron_form.html"),
            include_str!("../templates/staff_patron_guarantors.html"),
            include_str!("../templates/staff_patron_restrictions.html"),
            include_str!("../templates/staff_restriction_types.html"),
            include_str!("../templates/staff_patron_payment_methods.html"),
            include_str!("../templates/staff_circulation_rules.html"),
            include_str!("../templates/staff_koha_switch.html"),
            include_str!("../templates/staff_cash.html"),
            include_str!("../templates/staff_cash_register.html"),
            include_str!("../templates/staff_cash_registers.html"),
            include_str!("../templates/staff_cash_session.html"),
            include_str!("../templates/staff_waiting_holds.html"),
            include_str!("../templates/staff_hold_queues.html"),
            include_str!("../templates/staff_hold_queue.html"),
            include_str!("../templates/staff_title_holds.html"),
            include_str!("../templates/staff_notice_center.html"),
            include_str!("../templates/staff_notice_rules.html"),
            include_str!("../templates/staff_print_notices.html"),
            include_str!("../templates/staff_calendar.html"),
            include_str!("../templates/staff_board_note.html"),
            include_str!("../templates/board_notes.html"),
            include_str!("../templates/patron_panel.html"),
            include_str!("../templates/opac_login.html"),
            include_str!("../templates/opac_account.html"),
            include_str!("../templates/opac_hold.html"),
            include_str!("../templates/opac_several_holds.html"),
            include_str!("../templates/opac_picked.html"),
            include_str!("../templates/zoom_toggle.html"),
        ];
        let missing = missing_keys(&t, &templates);
        assert!(missing.is_empty(), "missing Fluent keys: {missing:?}");
    }

    /// The same for the pages of the point of sale.
    #[test]
    fn every_key_of_the_sales_exists() {
        let t = I18n::english().unwrap();
        let templates = [
            include_str!("../templates/staff_article.html"),
            include_str!("../templates/staff_articles.html"),
            include_str!("../templates/staff_sale.html"),
            include_str!("../templates/staff_sales.html"),
            include_str!("../templates/staff_sell.html"),
        ];
        let missing = missing_keys(&t, &templates);
        assert!(missing.is_empty(), "missing Fluent keys: {missing:?}");
    }

    /// The same for the pages of the books at home.
    #[test]
    fn every_key_of_home_delivery_exists() {
        let t = I18n::english().unwrap();
        let templates = [
            include_str!("../templates/home_delivery_plan_fields.html"),
            include_str!("../templates/home_delivery_visit_form.html"),
            include_str!("../templates/staff_home_delivery.html"),
            include_str!("../templates/staff_home_delivery_helpers.html"),
            include_str!("../templates/staff_home_delivery_patron.html"),
        ];
        let missing = missing_keys(&t, &templates);
        assert!(missing.is_empty(), "missing Fluent keys: {missing:?}");
    }

    /// The same for the pages of EDIFACT.
    #[test]
    fn every_key_of_edifact_exists() {
        let t = I18n::english().unwrap();
        let templates = [
            include_str!("../templates/staff_edi_codes.html"),
            include_str!("../templates/staff_edi_connection.html"),
            include_str!("../templates/staff_edi_connections.html"),
            include_str!("../templates/staff_edi_message.html"),
            include_str!("../templates/staff_edi_messages.html"),
            include_str!("../templates/staff_edi_orders.html"),
        ];
        let missing = missing_keys(&t, &templates);
        assert!(missing.is_empty(), "missing Fluent keys: {missing:?}");
    }

    /// The same for the pages of the rotations.
    #[test]
    fn every_key_of_the_rotations_exists() {
        let t = I18n::english().unwrap();
        let templates = [
            include_str!("../templates/staff_rotation.html"),
            include_str!("../templates/staff_rotation_due.html"),
            include_str!("../templates/staff_rotations.html"),
        ];
        let missing = missing_keys(&t, &templates);
        assert!(missing.is_empty(), "missing Fluent keys: {missing:?}");
    }

    /// The same for the pages of the copies of articles.
    #[test]
    fn every_key_of_the_copies_exists() {
        let t = I18n::english().unwrap();
        let templates = [
            include_str!("../templates/copy_fields.html"),
            include_str!("../templates/opac_copies.html"),
            include_str!("../templates/opac_copy_form.html"),
            include_str!("../templates/staff_copies.html"),
            include_str!("../templates/staff_copy.html"),
            include_str!("../templates/staff_copy_form.html"),
            include_str!("../templates/staff_copy_slip.html"),
        ];
        let missing = missing_keys(&t, &templates);
        assert!(missing.is_empty(), "missing Fluent keys: {missing:?}");
    }

    /// The same for the pages of the courses.
    #[test]
    fn every_key_of_the_courses_exists() {
        let t = I18n::english().unwrap();
        let templates = [
            include_str!("../templates/staff_courses.html"),
            include_str!("../templates/staff_course.html"),
            include_str!("../templates/staff_course_period.html"),
            include_str!("../templates/course_choices.html"),
            include_str!("../templates/staff_course_items.html"),
            include_str!("../templates/staff_reading_list.html"),
            include_str!("../templates/staff_reading_list_join.html"),
            include_str!("../templates/reading_list_choices.html"),
            include_str!("../templates/opac_reading_lists.html"),
            include_str!("../templates/opac_reading_list.html"),
        ];
        let missing = missing_keys(&t, &templates);
        assert!(missing.is_empty(), "missing Fluent keys: {missing:?}");
    }

    /// The `t.get("...")` keys of `templates` that `t` has no message for.
    fn missing_keys<'a>(t: &I18n, templates: &[&'a str]) -> Vec<&'a str> {
        templates
            .iter()
            .flat_map(|source| source.split("t.get(\"").skip(1))
            .filter_map(|chunk| chunk.split('"').next())
            .filter(|key| !t.has(key))
            .collect()
    }

    #[test]
    fn error_keys_used_by_the_web_layer_exist() {
        let t = I18n::english().unwrap();
        for key in [
            "staff-login-invalid",
            "staff-login-not-staff",
            "staff-login-unavailable",
        ] {
            assert!(t.has(key), "{key}");
        }
    }

    #[test]
    fn pages_render_escaped_html() {
        let t = I18n::english().unwrap();
        let page = StaffLogin {
            t: &t,
            csrf: "token",
            login: "<script>",
            branches: &[],
            providers: &[],
            error: Some("Invalid username or password."),
        }
        .render()
        .unwrap();
        assert!(page.contains(r#"<html lang="en">"#));
        assert!(page.contains("Invalid username or password."));
        assert!(page.contains("&#60;script&#62;") || page.contains("&lt;script&gt;"));
        assert!(!page.contains("<script>\""));
    }

    #[test]
    fn queries_are_encoded_for_urls() {
        assert_eq!(url_encode("café & pão"), "caf%C3%A9%20%26%20p%C3%A3o");
        assert_eq!(url_encode("310.62 P94"), "310.62%20P94");
        assert_eq!(url_encode("a-b_c~d"), "a-b_c~d");
    }

    #[test]
    fn plurals_follow_the_number() {
        let t = I18n::english().unwrap();
        assert_eq!(
            t.get_numbers("opac-results-count", &[("count", 1)]),
            "1 result"
        );
        assert_eq!(
            t.get_numbers("opac-results-count", &[("count", 2)]),
            "2 results"
        );
    }

    #[test]
    fn portuguese_debt_questions_say_above_the_limit() {
        let t = I18n::portuguese().unwrap();
        for key in [
            "choice-checkout-debt-limit",
            "choice-renewal-debt-limit",
            "choice-hold-debt-limit",
        ] {
            let question = t.get(key);
            assert!(
                question.starts_with("Acima de qual valor"),
                "{key}: {question}"
            );
        }
    }

    #[test]
    fn portuguese_counts_say_zero_in_the_plural() {
        // CLDR puts 0 in Portuguese's `one` category, so counts read as "0" need a `[0]`.
        let t = I18n::portuguese().unwrap();
        assert_eq!(
            t.get_numbers(
                "item-batches-summary",
                &[("found", 2), ("missing", 0), ("repeated", 0)]
            ),
            "2 exemplares encontrados, 0 não encontrados, 0 linhas repetidas ignoradas"
        );
        assert_eq!(
            t.get_numbers(
                "item-batches-result-summary",
                &[
                    ("changed", 0),
                    ("unchanged", 1),
                    ("refused", 1),
                    ("missing", 0)
                ]
            ),
            "0 alterados, 1 sem mudança, 1 recusado, 0 não encontrados"
        );
    }

    #[test]
    fn missing_keys_render_as_the_key() {
        let t = I18n::english().unwrap();
        assert_eq!(t.get("no-such-key"), "no-such-key");
    }
}
