// SPDX-License-Identifier: GPL-3.0-or-later
//! What signed-in patrons may do in their account, as the library chose: the `opac` domain of
//! the choice registry, resolved once for every screen (ADR 0021, items 1, 2 and 4;
//! docs/specs/operations/policy-choices.md, item 36).

use std::net::IpAddr;

use elzevir_data::policy_choice::ChoiceKey;

use crate::article_copies::{CopyFields, CopyFormats, CopyLink};
use crate::author_facts::ShownFacts;
use crate::hidden_notes::HiddenNotes;
use crate::interlibrary::RequestKind;
use crate::interlibrary_labels::{Label, labels};
use crate::interlibrary_notices::RequestMails;
use crate::interlibrary_terms::Terms;
use crate::policy::{Resolved, Source, koha_boolean, koha_whole_number, saved_or_file};
use crate::registration_mail::RegistrationMail;
use crate::search_order::Sort;
use crate::suggestion::{FieldUse, SuggestionLimits, SuggestionMail};
use crate::symbology::CardCode;
use crate::work_network::WorkNetwork;

/// What a patron types, with the password, to sign in on the OPAC
/// (docs/specs/opac/patron-account.md, item 5a). The card number always works.
///
/// Koha: `OPACLoginLabelTextContent`, which only names the field: Koha takes the card number
/// or the user name whatever it says. Patrons have no user name here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SignInWith {
    /// The card number only.
    #[default]
    CardNumber,
    /// The card number or the e-mail address.
    CardNumberOrEmail,
    /// The card number or the ID number (CPF).
    CardNumberOrIdNumber,
    /// Any of the three.
    Any,
}

impl SignInWith {
    /// The name in the choice registry; Koha's for the first.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::CardNumber => "cardnumber",
            Self::CardNumberOrEmail => "cardnumber_or_email",
            Self::CardNumberOrIdNumber => "cardnumber_or_id_number",
            Self::Any => "any",
        }
    }

    /// The value of `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::CardNumber,
            Self::CardNumberOrEmail,
            Self::CardNumberOrIdNumber,
            Self::Any,
        ]
        .into_iter()
        .find(|with| with.name() == name)
    }

    /// Whether the e-mail address works.
    #[must_use]
    pub const fn email(self) -> bool {
        matches!(self, Self::CardNumberOrEmail | Self::Any)
    }

    /// Whether the ID number works.
    #[must_use]
    pub const fn id_number(self) -> bool {
        matches!(self, Self::CardNumberOrIdNumber | Self::Any)
    }
}

/// The pages that tell patrons what their loans would have cost
/// (docs/specs/opac/patron-account.md, item 72a; Koha: `OPACShowSavings`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SavingsPages {
    /// The account (`user`).
    pub account: bool,
    /// The reading history (`checkouthistory`).
    pub history: bool,
    /// The home page of who signed in (`summary`).
    pub home: bool,
}

impl SavingsPages {
    /// No page, Koha's default.
    pub const NONE: Self = Self {
        account: false,
        history: false,
        home: false,
    };

    /// The pages of Koha's names joined by commas, as the institution row keeps them.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let has = |name| text.split(',').any(|given| given == name);
        Self {
            account: has("user"),
            history: has("checkouthistory"),
            home: has("summary"),
        }
    }

    /// Koha's names of the pages.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        [
            (self.account, "user"),
            (self.history, "checkouthistory"),
            (self.home, "summary"),
        ]
        .into_iter()
        .filter_map(|(shown, name)| shown.then_some(name))
    }
}

/// The computers of the library, by the addresses the server sees: none when it named none
/// (docs/specs/opac/restricted-pages.md, item 7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryNetworks(Option<WorkNetwork>);

impl LibraryNetworks {
    /// The networks `text` names; an unreadable text names none, so it lets nobody in.
    #[must_use]
    pub fn read(text: &str) -> Self {
        Self(WorkNetwork::parse(text).ok().flatten())
    }

    /// Whether the computer at `address` is one of them.
    #[must_use]
    pub fn has(&self, address: IpAddr) -> bool {
        self.0
            .as_ref()
            .is_some_and(|networks| networks.has(address))
    }
}

impl std::fmt::Display for LibraryNetworks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.as_ref().map_or(Ok(()), |networks| networks.fmt(f))
    }
}

/// The choices of the fields of the reader's suggestion form, in the form's order. The title,
/// always asked for, is no choice (docs/specs/acquisitions/suggestions.md, item 4a).
pub const SUGGESTION_FIELDS: [ChoiceKey; 11] = [
    ChoiceKey::SuggestionAuthor,
    ChoiceKey::SuggestionPublisher,
    ChoiceKey::SuggestionPlace,
    ChoiceKey::SuggestionSeries,
    ChoiceKey::SuggestionIsbn,
    ChoiceKey::SuggestionYear,
    ChoiceKey::SuggestionQuantity,
    ChoiceKey::SuggestionFormat,
    ChoiceKey::SuggestionReason,
    ChoiceKey::SuggestionNote,
    ChoiceKey::SuggestionBranch,
];
/// Which branch stands for an Item where the public and the staff look for one: the one it
/// belongs to, the one it is at now, or both (docs/specs/opac/branches.md, items 1 and 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemPlace {
    /// The one it belongs to.
    Home,
    /// The one it is at now, or was lent from.
    Holding,
    /// Both.
    Both,
}

impl ItemPlace {
    /// The name in the choice registry, which is Koha's in two of its preferences.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Holding => "holding",
            Self::Both => "both",
        }
    }

    /// The name in the choice whose Koha preference names the columns of `items`.
    #[must_use]
    pub const fn column(self) -> &'static str {
        match self {
            Self::Home => "homebranch",
            Self::Holding => "holdingbranch",
            Self::Both => "both",
        }
    }

    /// The value of `name`, in either writing.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Home, Self::Holding, Self::Both]
            .into_iter()
            .find(|place| place.name() == name || place.column() == name)
    }

    /// Whether the branch it belongs to counts.
    #[must_use]
    pub const fn home(self) -> bool {
        matches!(self, Self::Home | Self::Both)
    }

    /// Whether the branch it is at counts.
    #[must_use]
    pub const fn holding(self) -> bool {
        matches!(self, Self::Holding | Self::Both)
    }
}

/// The institution row of the domain, `opac_account_settings`: a column per choice, `None` where the
/// library saved nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacRow {
    /// `opac.account.patron_details` (Koha: `OPACPatronDetails`).
    pub patron_details: Option<bool>,
    /// `opac.account.approve_details` (Koha: `AutoApprovePatronProfileSettings`).
    pub approve_details: Option<bool>,
    /// `opac.account.password_change` (Koha: `OpacPasswordChange`).
    pub password_change: Option<bool>,
    /// `opac.portal.maintenance` (Koha: `OpacMaintenance`).
    pub maintenance: Option<bool>,
    /// `opac.portal.public_catalog` (Koha: `OpacPublic`).
    pub public_catalog: Option<bool>,
    /// `opac.portal.patron_accounts` (Koha: `opacuserlogin`).
    pub patron_accounts: Option<bool>,
    /// `opac.account.patrons_by_institution_only` (Koha: `OPACShibOnly`).
    pub patrons_by_institution_only: Option<bool>,
    /// `opac.account.renewals` (Koha: `OpacRenewalAllowed`).
    pub renewals: Option<bool>,
    /// `opac.account.hold_requests` (Koha: `OPACHoldRequests`).
    pub hold_requests: Option<bool>,
    /// `opac.academic_deposits.sent_work_kinds`.
    pub sent_work_kinds: Option<String>,
    /// `opac.academic_deposits.sent_embargo_months`.
    pub sent_embargo_months: Option<u32>,
    /// `opac.academic_deposits.sent_file_megabytes`.
    pub sent_file_megabytes: Option<u32>,
    /// `opac.academic_deposits.sent_only_pdf`.
    pub sent_only_pdf: Option<bool>,
    /// `opac.academic_deposits.sent_declaration`.
    pub sent_declaration: Option<String>,
    /// `opac.interlibrary.approved_at_once` (Koha: `ILLModuleUnmediated`).
    pub approved_at_once: Option<bool>,
    /// `opac.interlibrary.over_limit_waits`.
    pub over_limit_waits: Option<bool>,
    /// `opac.interlibrary.request_mails` (Koha: `ILLSendStaffNotices`).
    pub request_mails: Option<RequestMails>,
    /// `opac.interlibrary.request_mail_address` (Koha: `ILLDefaultStaffEmail`).
    pub request_mail_address: Option<String>,
    /// `opac.interlibrary.loan_terms`.
    pub loan_terms: Option<String>,
    /// `opac.interlibrary.loan_terms_answers`.
    pub loan_terms_answers: Option<String>,
    /// `opac.interlibrary.copy_terms`.
    pub copy_terms: Option<String>,
    /// `opac.interlibrary.copy_terms_answers`.
    pub copy_terms_answers: Option<String>,
    /// `opac.interlibrary.status_names`.
    pub status_names: Option<String>,
    /// `opac.copies.copies_wanted` (Koha: `ArticleRequestsMandatoryFields`).
    pub copies_wanted: Option<CopyFields>,
    /// `opac.copies.copies_wanted_of_title` (Koha: `ArticleRequestsMandatoryFieldsRecordOnly`).
    pub copies_wanted_of_title: Option<CopyFields>,
    /// `opac.copies.copies_wanted_of_item` (Koha: `ArticleRequestsMandatoryFieldsItemOnly`).
    pub copies_wanted_of_item: Option<CopyFields>,
    /// `opac.copies.copies_formats` (Koha: `ArticleRequestsSupportedFormats`).
    pub copies_formats: Option<CopyFormats>,
    /// `opac.copies.copies_follow_host` (Koha: `ArticleRequestsOpacHostRedirection`).
    pub copies_follow_host: Option<bool>,
    /// `opac.copies.copies_link` (Koha: `ArticleRequestsLinkControl`).
    pub copies_link: Option<CopyLink>,
    /// `opac.suggestions.others_suggestions` (Koha: `OPACViewOthersSuggestions`).
    pub others_suggestions: Option<bool>,
    /// `opac.suggestions.visitor_suggestions` (Koha: `AnonSuggestions`).
    pub visitor_suggestions: Option<bool>,
    /// `opac.suggestions.new_suggestion_mail` (Koha: `EmailPurchaseSuggestions`).
    pub new_suggestion_mail: Option<SuggestionMail>,
    /// `opac.suggestions.suggestion_mail_address` (Koha: `EmailAddressForSuggestions`).
    pub suggestion_mail_address: Option<String>,
    /// `opac.suggestions.purchase_suggestions` (Koha: `suggestion`).
    pub purchase_suggestions: Option<bool>,
    /// The choices of [`SUGGESTION_FIELDS`], in its order (Koha:
    /// `OPACSuggestionMandatoryFields`, `OPACSuggestionUnwantedFields`).
    pub suggestion_fields: [Option<FieldUse>; 11],
    /// `opac.suggestions.max_open_suggestions` (Koha: `MaxOpenSuggestions`).
    pub max_open_suggestions: Option<u32>,
    /// `opac.suggestions.max_total_suggestions` (Koha: `MaxTotalSuggestions`).
    pub max_total_suggestions: Option<u32>,
    /// `opac.suggestions.suggestion_period_days` (Koha: `NumberOfSuggestionDays`).
    pub suggestion_period_days: Option<u32>,
    /// `opac.account.sign_in_with` (Koha: `OPACLoginLabelTextContent`).
    pub sign_in_with: Option<SignInWith>,
    /// `opac.account.virtual_card` (Koha: `OPACVirtualCard`).
    pub virtual_card: Option<bool>,
    /// `opac.account.virtual_card_code` (Koha: `OPACVirtualCardBarcode`).
    pub virtual_card_code: Option<CardCode>,
    /// `opac.account.savings` (Koha: `OPACShowSavings`).
    pub savings: Option<SavingsPages>,
    /// `opac.reading_lists.public_reading_lists`.
    pub public_reading_lists: Option<bool>,
    /// `opac.reading_lists.reading_list_instructors`.
    pub reading_list_instructors: Option<bool>,
    /// `opac.portal.library_networks` (Koha: `RestrictedPageLocalIPs`).
    pub library_networks: Option<LibraryNetworks>,
    /// `opac.portal.hidden_records_networks` (Koha: `OpacSuppressionByIPRange`).
    pub hidden_records_networks: Option<LibraryNetworks>,
    /// `opac.portal.hidden_notes` (Koha: `NotesToHide`).
    pub hidden_notes: Option<HiddenNotes>,
    /// `opac.portal.author_information` (Koha: `OPACAuthorIdentifiersAndInformation`).
    pub author_information: Option<ShownFacts>,
    /// `opac.account.password_reset` (Koha: `OpacResetPassword`).
    pub password_reset: Option<bool>,
    /// `opac.catalog.opac_search_order` (Koha: `OPACdefaultSortField`,
    /// `OPACdefaultSortOrder`).
    pub opac_search_order: Option<Sort>,
    /// `opac.account.list_sharing` (Koha: `OpacAllowSharingPrivateLists`).
    pub list_sharing: Option<bool>,
    /// `opac.account.self_registration` (Koha: `PatronSelfRegistration`).
    pub self_registration: Option<bool>,
    /// `opac.account.self_registration_verify` (Koha: `PatronSelfRegistrationVerifyByEmail`).
    pub self_registration_verify: Option<bool>,
    /// `opac.account.self_registration_waiting_days` (Koha:
    /// `PatronSelfRegistrationExpireTemporaryAccountsDelay`).
    pub self_registration_waiting_days: Option<u32>,
    /// `opac.account.self_registration_unique_email` (Koha:
    /// `PatronSelfRegistrationEmailMustBeUnique`).
    pub self_registration_unique_email: Option<bool>,
    /// `opac.account.registration_mail` (Koha: `EmailPatronRegistrations`).
    pub registration_mail: Option<RegistrationMail>,
    /// `opac.account.registration_mail_address` (Koha: `EmailAddressForPatronRegistrations`).
    pub registration_mail_address: Option<String>,
    /// Whether a patron category is marked for who enrols on the OPAC to wait in: a mark of
    /// the register of categories, read here with the choices it completes.
    pub registration_category_marked: bool,
    /// `opac.portal.copies_show` (Koha: `OpacLocationBranchToDisplay`).
    pub copies_show: Option<ItemPlace>,
    /// `opac.portal.results_show` (Koha: `OPACResultsLibrary`).
    pub results_show: Option<ItemPlace>,
    /// `opac.portal.branch_facets` (Koha: `DisplayLibraryFacets`).
    pub branch_facets: Option<ItemPlace>,
    /// `opac.portal.place_looks_at` (Koha: `SearchLimitLibrary`).
    pub place_looks_at: Option<ItemPlace>,
    /// `opac.portal.own_branch_first` (Koha: `SearchMyLibraryFirst`).
    pub own_branch_first: Option<bool>,
    /// `opac.portal.branch_pages` (Koha: `OPACShowLibraries`).
    pub branch_pages: Option<bool>,
    /// `opac.portal.news_of_any_branch` (Koha: `OpacNewsLibrarySelect`).
    pub news_of_any_branch: Option<bool>,
    /// Whether the page of the branches has something to say: more than one branch the public
    /// sees, or how to reach the one there is. Read here with the choice it completes.
    pub branches_to_show: bool,
    /// The version of the row, raised by each change.
    pub row_version: i64,
}

impl OpacRow {
    /// A row where the library saved nothing.
    pub const EMPTY: Self = Self {
        patron_details: None,
        approve_details: None,
        password_change: None,
        maintenance: None,
        public_catalog: None,
        patron_accounts: None,
        patrons_by_institution_only: None,
        renewals: None,
        hold_requests: None,
        sent_work_kinds: None,
        sent_embargo_months: None,
        sent_file_megabytes: None,
        sent_only_pdf: None,
        sent_declaration: None,
        approved_at_once: None,
        over_limit_waits: None,
        request_mails: None,
        request_mail_address: None,
        loan_terms: None,
        loan_terms_answers: None,
        copy_terms: None,
        copy_terms_answers: None,
        status_names: None,
        copies_wanted: None,
        copies_wanted_of_title: None,
        copies_wanted_of_item: None,
        copies_formats: None,
        copies_follow_host: None,
        copies_link: None,
        others_suggestions: None,
        visitor_suggestions: None,
        new_suggestion_mail: None,
        suggestion_mail_address: None,
        purchase_suggestions: None,
        suggestion_fields: [None; 11],
        max_open_suggestions: None,
        max_total_suggestions: None,
        suggestion_period_days: None,
        sign_in_with: None,
        virtual_card: None,
        virtual_card_code: None,
        savings: None,
        public_reading_lists: None,
        reading_list_instructors: None,
        library_networks: None,
        hidden_records_networks: None,
        hidden_notes: None,
        author_information: None,
        password_reset: None,
        opac_search_order: None,
        list_sharing: None,
        self_registration: None,
        self_registration_verify: None,
        self_registration_waiting_days: None,
        self_registration_unique_email: None,
        registration_mail: None,
        registration_mail_address: None,
        registration_category_marked: false,
        copies_show: None,
        results_show: None,
        branch_facets: None,
        place_looks_at: None,
        own_branch_first: None,
        branch_pages: None,
        news_of_any_branch: None,
        branches_to_show: false,
        row_version: 0,
    };

    /// The row as the source of a value.
    const fn source(&self) -> Source {
        Source::Institution {
            row_version: self.row_version,
        }
    }

    /// The value saved in `column`, with the row's version as its source.
    const fn saved(&self, column: Option<bool>) -> Option<Resolved<bool>> {
        match column {
            Some(value) => Some(Resolved {
                value,
                source: self.source(),
            }),
            None => None,
        }
    }

    /// The value of any kind saved in `column`, with the row's version as its source.
    fn saved_as<T>(&self, column: Option<T>) -> Option<Resolved<T>> {
        column.map(|value| Resolved {
            value,
            source: self.source(),
        })
    }

    /// The same, or `koha`, its default there.
    fn saved_or<T>(&self, column: Option<T>, koha: T) -> Resolved<T> {
        self.saved_as(column)
            .unwrap_or_else(|| Resolved::koha_default(koha))
    }

    /// The place saved in `column`, or `koha`, its default there.
    const fn place(&self, column: Option<ItemPlace>, koha: ItemPlace) -> Resolved<ItemPlace> {
        match column {
            Some(value) => Resolved {
                value,
                source: Source::Institution {
                    row_version: self.row_version,
                },
            },
            None => Resolved {
                value: koha,
                source: Source::KohaDefault,
            },
        }
    }

    /// The networks saved in a column, or none, which is Koha's default too.
    fn networks(&self, column: Option<&LibraryNetworks>) -> Resolved<LibraryNetworks> {
        match column {
            Some(value) => Resolved {
                value: value.clone(),
                source: self.source(),
            },
            None => Resolved::koha_default(LibraryNetworks::default()),
        }
    }

    /// The text saved in a column, or none, which is Koha's default too.
    fn written(&self, column: Option<&String>) -> Resolved<String> {
        match column {
            Some(value) => Resolved {
                value: value.clone(),
                source: self.source(),
            },
            None => Resolved::koha_default(String::new()),
        }
    }

    /// The number saved in `column`, or the factory value of `choice`, which has no key in the
    /// file.
    const fn number(&self, column: Option<u32>, choice: ChoiceKey) -> Resolved<u32> {
        match column {
            Some(value) => Resolved {
                value,
                source: self.source(),
            },
            None => Resolved::koha_default(koha_whole_number(choice)),
        }
    }

    /// The value saved in `column`, or Koha's default of `choice`, which has no key in the
    /// file.
    const fn saved_or_koha(&self, column: Option<bool>, choice: ChoiceKey) -> Resolved<bool> {
        match self.saved(column) {
            Some(saved) => saved,
            None => Resolved {
                value: koha_boolean(choice),
                source: Source::KohaDefault,
            },
        }
    }
}

/// The values of `[opac]` in `elzevir.toml` that the library may save instead: `None` where
/// the key is absent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpacFile {
    /// `patron_details`.
    pub patron_details: Option<bool>,
    /// `approve_details`.
    pub approve_details: Option<bool>,
    /// `password_change`.
    pub password_change: Option<bool>,
    /// `password_reset`.
    pub password_reset: Option<bool>,
    /// `list_sharing`.
    pub list_sharing: Option<bool>,
    /// `self_registration`.
    pub self_registration: Option<bool>,
    /// `self_registration_verify`.
    pub self_registration_verify: Option<bool>,
    /// `self_registration_waiting_days`.
    pub self_registration_waiting_days: Option<u32>,
    /// `[suggestions] enabled`.
    pub purchase_suggestions: Option<bool>,
    /// `[suggestions] required` and `hidden`: the fields they name, in the order of
    /// [`SUGGESTION_FIELDS`].
    pub suggestion_fields: [Option<FieldUse>; 11],
    /// `[suggestions] max_open`.
    pub max_open_suggestions: Option<u32>,
    /// `[suggestions] max_total`.
    pub max_total_suggestions: Option<u32>,
    /// `[suggestions] period_days`.
    pub suggestion_period_days: Option<u32>,
}

/// The policy of the patron's account in force, each value with its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacPolicy {
    patron_details: Resolved<bool>,
    approve_details: Resolved<bool>,
    password_change: Resolved<bool>,
    maintenance: Resolved<bool>,
    public_catalog: Resolved<bool>,
    patron_accounts: Resolved<bool>,
    patrons_by_institution_only: Resolved<bool>,
    renewals: Resolved<bool>,
    hold_requests: Resolved<bool>,
    sent_work_kinds: Resolved<String>,
    sent_embargo_months: Resolved<u32>,
    sent_file_megabytes: Resolved<u32>,
    sent_only_pdf: Resolved<bool>,
    sent_declaration: Resolved<String>,
    approved_at_once: Resolved<bool>,
    over_limit_waits: Resolved<bool>,
    request_mails: Resolved<RequestMails>,
    request_mail_address: Resolved<String>,
    loan_terms: Resolved<String>,
    loan_terms_answers: Resolved<String>,
    copy_terms: Resolved<String>,
    copy_terms_answers: Resolved<String>,
    status_names: Resolved<String>,
    copies_wanted: Resolved<CopyFields>,
    copies_wanted_of_title: Resolved<CopyFields>,
    copies_wanted_of_item: Resolved<CopyFields>,
    copies_formats: Resolved<CopyFormats>,
    copies_follow_host: Resolved<bool>,
    copies_link: Resolved<CopyLink>,
    others_suggestions: Resolved<bool>,
    visitor_suggestions: Resolved<bool>,
    new_suggestion_mail: Resolved<SuggestionMail>,
    suggestion_mail_address: Resolved<String>,
    purchase_suggestions: Resolved<bool>,
    suggestion_fields: [Resolved<FieldUse>; 11],
    max_open_suggestions: Resolved<u32>,
    max_total_suggestions: Resolved<u32>,
    suggestion_period_days: Resolved<u32>,
    sign_in_with: Resolved<SignInWith>,
    virtual_card: Resolved<bool>,
    virtual_card_code: Resolved<CardCode>,
    savings: Resolved<SavingsPages>,
    public_reading_lists: Resolved<bool>,
    reading_list_instructors: Resolved<bool>,
    library_networks: Resolved<LibraryNetworks>,
    hidden_records_networks: Resolved<LibraryNetworks>,
    hidden_notes: Resolved<HiddenNotes>,
    author_information: Resolved<ShownFacts>,
    password_reset: Resolved<bool>,
    opac_search_order: Resolved<Sort>,
    list_sharing: Resolved<bool>,
    self_registration: Resolved<bool>,
    self_registration_verify: Resolved<bool>,
    self_registration_waiting_days: Resolved<u32>,
    self_registration_unique_email: Resolved<bool>,
    registration_mail: Resolved<RegistrationMail>,
    registration_mail_address: Resolved<String>,
    registration_category_marked: bool,
    copies_show: Resolved<ItemPlace>,
    results_show: Resolved<ItemPlace>,
    branch_facets: Resolved<ItemPlace>,
    place_looks_at: Resolved<ItemPlace>,
    own_branch_first: Resolved<bool>,
    branch_pages: Resolved<bool>,
    news_of_any_branch: Resolved<bool>,
    branches_to_show: bool,
}

impl OpacPolicy {
    /// The first value that is set: the row's, the file's, then Koha's default.
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "one field for each choice")]
    pub fn resolve(file: &OpacFile, row: &OpacRow) -> Self {
        Self {
            patron_details: saved_or_file(
                row.saved(row.patron_details),
                file.patron_details,
                "[opac] patron_details",
                koha_boolean(ChoiceKey::PatronDetails),
            ),
            approve_details: saved_or_file(
                row.saved(row.approve_details),
                file.approve_details,
                "[opac] approve_details",
                koha_boolean(ChoiceKey::ApproveDetails),
            ),
            password_change: saved_or_file(
                row.saved(row.password_change),
                file.password_change,
                "[opac] password_change",
                koha_boolean(ChoiceKey::PasswordChange),
            ),
            password_reset: saved_or_file(
                row.saved(row.password_reset),
                file.password_reset,
                "[opac] password_reset",
                koha_boolean(ChoiceKey::PasswordReset),
            ),
            list_sharing: saved_or_file(
                row.saved(row.list_sharing),
                file.list_sharing,
                "[opac] list_sharing",
                koha_boolean(ChoiceKey::ListSharing),
            ),
            self_registration: saved_or_file(
                row.saved(row.self_registration),
                file.self_registration,
                "[opac] self_registration",
                koha_boolean(ChoiceKey::SelfRegistration),
            ),
            self_registration_verify: saved_or_file(
                row.saved(row.self_registration_verify),
                file.self_registration_verify,
                "[opac] self_registration_verify",
                koha_boolean(ChoiceKey::SelfRegistrationVerify),
            ),
            self_registration_waiting_days: saved_or_file(
                row.self_registration_waiting_days.map(|value| Resolved {
                    value,
                    source: row.source(),
                }),
                file.self_registration_waiting_days,
                "[opac] self_registration_waiting_days",
                koha_whole_number(ChoiceKey::SelfRegistrationWaitingDays),
            ),
            self_registration_unique_email: row.saved_or_koha(
                row.self_registration_unique_email,
                ChoiceKey::SelfRegistrationUniqueEmail,
            ),
            registration_mail: match row.registration_mail {
                Some(value) => Resolved {
                    value,
                    source: row.source(),
                },
                None => Resolved::koha_default(RegistrationMail::Nobody),
            },
            registration_mail_address: row.written(row.registration_mail_address.as_ref()),
            registration_category_marked: row.registration_category_marked,
            maintenance: row.saved_or_koha(row.maintenance, ChoiceKey::Maintenance),
            public_catalog: row.saved_or_koha(row.public_catalog, ChoiceKey::PublicCatalog),
            patron_accounts: row.saved_or_koha(row.patron_accounts, ChoiceKey::PatronAccounts),
            patrons_by_institution_only: row.saved_or_koha(
                row.patrons_by_institution_only,
                ChoiceKey::PatronsByInstitutionOnly,
            ),
            renewals: row.saved_or_koha(row.renewals, ChoiceKey::Renewals),
            hold_requests: row.saved_or_koha(row.hold_requests, ChoiceKey::HoldRequests),
            public_reading_lists: row
                .saved_or_koha(row.public_reading_lists, ChoiceKey::PublicReadingLists),
            reading_list_instructors: row.saved_or_koha(
                row.reading_list_instructors,
                ChoiceKey::ReadingListInstructors,
            ),
            sent_work_kinds: row.written(row.sent_work_kinds.as_ref()),
            sent_embargo_months: row.number(row.sent_embargo_months, ChoiceKey::SentEmbargoMonths),
            sent_file_megabytes: row.number(row.sent_file_megabytes, ChoiceKey::SentFileMegabytes),
            sent_only_pdf: row.saved_or_koha(row.sent_only_pdf, ChoiceKey::SentOnlyPdf),
            sent_declaration: row.written(row.sent_declaration.as_ref()),
            approved_at_once: row.saved_or_koha(row.approved_at_once, ChoiceKey::ApprovedAtOnce),
            over_limit_waits: row.saved_or_koha(row.over_limit_waits, ChoiceKey::OverLimitWaits),
            request_mails: match row.request_mails {
                Some(value) => Resolved {
                    value,
                    source: row.source(),
                },
                None => Resolved::koha_default(RequestMails::NONE),
            },
            request_mail_address: row.written(row.request_mail_address.as_ref()),
            loan_terms: row.written(row.loan_terms.as_ref()),
            loan_terms_answers: row.written(row.loan_terms_answers.as_ref()),
            copy_terms: row.written(row.copy_terms.as_ref()),
            copy_terms_answers: row.written(row.copy_terms_answers.as_ref()),
            status_names: row.written(row.status_names.as_ref()),
            copies_wanted: row.saved_or(row.copies_wanted, CopyFields::NONE),
            copies_wanted_of_title: row.saved_or(row.copies_wanted_of_title, CopyFields::NONE),
            copies_wanted_of_item: row.saved_or(row.copies_wanted_of_item, CopyFields::NONE),
            copies_formats: row.saved_or(row.copies_formats, CopyFormats::PAPER),
            copies_follow_host: row
                .saved_or_koha(row.copies_follow_host, ChoiceKey::CopiesFollowHost),
            copies_link: row.saved_or(row.copies_link, CopyLink::WhoMay),
            others_suggestions: row
                .saved_or_koha(row.others_suggestions, ChoiceKey::OthersSuggestions),
            visitor_suggestions: row
                .saved_or_koha(row.visitor_suggestions, ChoiceKey::VisitorSuggestions),
            opac_search_order: match row.opac_search_order {
                Some(value) => Resolved {
                    value,
                    source: Source::Institution {
                        row_version: row.row_version,
                    },
                },
                None => Resolved::koha_default(Sort::Relevance),
            },
            purchase_suggestions: saved_or_file(
                row.saved(row.purchase_suggestions),
                file.purchase_suggestions,
                "[suggestions] enabled",
                koha_boolean(ChoiceKey::PurchaseSuggestions),
            ),
            suggestion_fields: std::array::from_fn(|field| {
                let read = |uses: &[Option<FieldUse>; 11]| uses.get(field).copied().flatten();
                let written = read(&file.suggestion_fields);
                let key = match written {
                    Some(FieldUse::Hidden) => "[suggestions] hidden",
                    _ => "[suggestions] required",
                };
                saved_or_file(
                    row.saved_as(read(&row.suggestion_fields)),
                    written,
                    key,
                    FieldUse::Optional,
                )
            }),
            max_open_suggestions: saved_or_file(
                row.saved_as(row.max_open_suggestions),
                file.max_open_suggestions,
                "[suggestions] max_open",
                koha_whole_number(ChoiceKey::MaxOpenSuggestions),
            ),
            max_total_suggestions: saved_or_file(
                row.saved_as(row.max_total_suggestions),
                file.max_total_suggestions,
                "[suggestions] max_total",
                koha_whole_number(ChoiceKey::MaxTotalSuggestions),
            ),
            suggestion_period_days: saved_or_file(
                row.saved_as(row.suggestion_period_days),
                file.suggestion_period_days,
                "[suggestions] period_days",
                koha_whole_number(ChoiceKey::SuggestionPeriodDays),
            ),
            new_suggestion_mail: match row.new_suggestion_mail {
                Some(value) => Resolved {
                    value,
                    source: row.source(),
                },
                None => Resolved::koha_default(SuggestionMail::Nobody),
            },
            suggestion_mail_address: match &row.suggestion_mail_address {
                Some(value) => Resolved {
                    value: value.clone(),
                    source: row.source(),
                },
                None => Resolved::koha_default(String::new()),
            },
            sign_in_with: match row.sign_in_with {
                Some(value) => Resolved {
                    value,
                    source: row.source(),
                },
                None => Resolved {
                    value: SignInWith::CardNumber,
                    source: Source::KohaDefault,
                },
            },
            virtual_card: row.saved_or_koha(row.virtual_card, ChoiceKey::VirtualCard),
            virtual_card_code: match row.virtual_card_code {
                Some(value) => Resolved {
                    value,
                    source: row.source(),
                },
                None => Resolved {
                    value: CardCode::Code39,
                    source: Source::KohaDefault,
                },
            },
            savings: match row.savings {
                Some(value) => Resolved {
                    value,
                    source: row.source(),
                },
                None => Resolved {
                    value: SavingsPages::NONE,
                    source: Source::KohaDefault,
                },
            },
            library_networks: row.networks(row.library_networks.as_ref()),
            hidden_records_networks: row.networks(row.hidden_records_networks.as_ref()),
            author_information: row.author_information.map_or(
                Resolved::koha_default(ShownFacts::default()),
                |value| Resolved {
                    value,
                    source: row.source(),
                },
            ),
            hidden_notes: match row.hidden_notes {
                Some(value) => Resolved {
                    value,
                    source: row.source(),
                },
                None => Resolved {
                    value: HiddenNotes::default(),
                    source: Source::KohaDefault,
                },
            },
            copies_show: row.place(row.copies_show, ItemPlace::Holding),
            branch_facets: row.place(row.branch_facets, ItemPlace::Holding),
            place_looks_at: row.place(row.place_looks_at, ItemPlace::Home),
            results_show: row.place(row.results_show, ItemPlace::Home),
            own_branch_first: row.saved_or_koha(row.own_branch_first, ChoiceKey::OwnBranchFirst),
            branch_pages: row.saved_or_koha(row.branch_pages, ChoiceKey::BranchPages),
            news_of_any_branch: row
                .saved_or_koha(row.news_of_any_branch, ChoiceKey::NewsOfAnyBranch),
            branches_to_show: row.branches_to_show,
        }
    }

    /// Koha's defaults, with nothing saved and no key in the file.
    #[must_use]
    pub fn koha_defaults() -> Self {
        Self::resolve(&OpacFile::default(), &OpacRow::EMPTY)
    }

    /// Whether signed-in patrons ask to change their details (Koha: `OPACPatronDetails`, on).
    #[must_use]
    pub const fn patron_details(&self) -> Resolved<bool> {
        self.patron_details
    }

    /// Whether those changes apply without the staff (Koha:
    /// `AutoApprovePatronProfileSettings`, off).
    #[must_use]
    pub const fn approve_details(&self) -> Resolved<bool> {
        self.approve_details
    }

    /// Whether a patron who forgot the password chooses a new one from a link sent by e-mail
    /// (Koha: `OpacResetPassword`, off; docs/specs/opac/patron-account.md, item 28).
    #[must_use]
    pub const fn password_reset(&self) -> Resolved<bool> {
        self.password_reset
    }

    /// Whether patrons share their lists by a link (Koha: `OpacAllowSharingPrivateLists`,
    /// off; docs/specs/opac/lists.md, item 21).
    #[must_use]
    pub const fn list_sharing(&self) -> Resolved<bool> {
        self.list_sharing
    }

    /// Whether people create their own accounts (Koha: `PatronSelfRegistration`, off;
    /// docs/specs/opac/patron-account.md, item 35).
    #[must_use]
    pub const fn self_registration(&self) -> Resolved<bool> {
        self.self_registration
    }

    /// Whether the patron exists only after opening a link sent to their e-mail (Koha:
    /// `PatronSelfRegistrationVerifyByEmail`, off; item 41 of the same).
    #[must_use]
    pub const fn self_registration_verify(&self) -> Resolved<bool> {
        self.self_registration_verify
    }

    /// The days after which a patron whom nobody confirmed is anonymized, `0` for never
    /// (Koha: `PatronSelfRegistrationExpireTemporaryAccountsDelay`; item 45 of the same).
    #[must_use]
    pub const fn self_registration_waiting_days(&self) -> Resolved<u32> {
        self.self_registration_waiting_days
    }

    /// Whether nobody registers with the e-mail address of a patron on file (Koha:
    /// `PatronSelfRegistrationEmailMustBeUnique`, off; item 37a of the same).
    #[must_use]
    pub const fn self_registration_unique_email(&self) -> Resolved<bool> {
        self.self_registration_unique_email
    }

    /// Who the server tells of the people who registered (Koha: `EmailPatronRegistrations`,
    /// nobody; item 40e of the same).
    #[must_use]
    pub const fn registration_mail(&self) -> Resolved<RegistrationMail> {
        self.registration_mail
    }

    /// The address chosen for them, empty for none (Koha:
    /// `EmailAddressForPatronRegistrations`).
    #[must_use]
    pub const fn registration_mail_address(&self) -> &Resolved<String> {
        &self.registration_mail_address
    }

    /// Whether a patron category is marked for who enrols on the OPAC to wait in (Koha:
    /// `PatronSelfRegistrationDefaultCategory`; item 35 of the same).
    #[must_use]
    pub const fn registration_category_marked(&self) -> bool {
        self.registration_category_marked
    }

    /// Whether signed-in patrons change their own password (Koha: `OpacPasswordChange`, on).
    #[must_use]
    pub const fn password_change(&self) -> Resolved<bool> {
        self.password_change
    }

    /// Whether the OPAC is closed for maintenance (Koha: `OpacMaintenance`, off).
    #[must_use]
    pub const fn maintenance(&self) -> Resolved<bool> {
        self.maintenance
    }

    /// Whether anyone reads the catalog, or only who signed in (Koha: `OpacPublic`, on;
    /// docs/specs/opac/closed-catalog.md).
    #[must_use]
    pub const fn public_catalog(&self) -> Resolved<bool> {
        self.public_catalog
    }

    /// Whether patrons have accounts on the OPAC (Koha: `opacuserlogin`, on;
    /// docs/specs/opac/closed-catalog.md, item 9).
    #[must_use]
    pub const fn patron_accounts(&self) -> Resolved<bool> {
        self.patron_accounts
    }

    /// Whether a patron linked to a person of the institution's sign-in enters by it alone
    /// (docs/specs/operations/institutional-login.md, item 33; Koha: `OPACShibOnly`, off).
    #[must_use]
    pub const fn patrons_by_institution_only(&self) -> Resolved<bool> {
        self.patrons_by_institution_only
    }

    /// Whether patrons renew their loans from the account (Koha: `OpacRenewalAllowed`, on;
    /// docs/specs/opac/patron-account.md, item 20a).
    #[must_use]
    pub const fn renewals(&self) -> Resolved<bool> {
        self.renewals
    }

    /// The kinds of work an author sends, one on each line; empty for those of the factory
    /// (docs/specs/repository/academic-output.md, item 16).
    #[must_use]
    pub const fn sent_work_kinds(&self) -> &Resolved<String> {
        &self.sent_work_kinds
    }

    /// For how many months an author asks that a work wait; `0` when they do not ask (the
    /// same).
    #[must_use]
    pub const fn sent_embargo_months(&self) -> Resolved<u32> {
        self.sent_embargo_months
    }

    /// The most megabytes of each file (the same, item 17).
    #[must_use]
    pub const fn sent_file_megabytes(&self) -> Resolved<u32> {
        self.sent_file_megabytes
    }

    /// Whether the main file is a PDF and nothing else (the same).
    #[must_use]
    pub const fn sent_only_pdf(&self) -> Resolved<bool> {
        self.sent_only_pdf
    }

    /// What an author accepts before sending; empty for the text of the factory (the same,
    /// item 19).
    #[must_use]
    pub const fn sent_declaration(&self) -> &Resolved<String> {
        &self.sent_declaration
    }

    /// Whether what a patron asks of another library is approved with nobody deciding
    /// (Koha: `ILLModuleUnmediated`, off; docs/specs/circulation/interlibrary-loan.md, item
    /// 52).
    #[must_use]
    pub const fn approved_at_once(&self) -> Resolved<bool> {
        self.approved_at_once
    }

    /// Whether a request past the limit waits for the library to decide, and is not refused
    /// (docs/specs/circulation/interlibrary-loan.md, item 52).
    #[must_use]
    pub const fn over_limit_waits(&self) -> Resolved<bool> {
        self.over_limit_waits
    }

    /// The messages about requests to other libraries that the library asks for
    /// (docs/specs/circulation/interlibrary-loan.md, item 64).
    #[must_use]
    pub const fn request_mails(&self) -> Resolved<RequestMails> {
        self.request_mails
    }

    /// Where they go; empty is the e-mail of the branch of the request.
    #[must_use]
    pub const fn request_mail_address(&self) -> &Resolved<String> {
        &self.request_mail_address
    }

    /// What whoever asks for a book accepts
    /// (docs/specs/circulation/interlibrary-loan.md, items 75 and 76); empty for nothing.
    #[must_use]
    pub const fn loan_terms(&self) -> &Resolved<String> {
        &self.loan_terms
    }

    /// The answers to it, one in each line
    /// (docs/specs/circulation/interlibrary-loan.md, items 75 and 76); empty for nothing.
    #[must_use]
    pub const fn loan_terms_answers(&self) -> &Resolved<String> {
        &self.loan_terms_answers
    }

    /// What whoever asks for a copy accepts
    /// (docs/specs/circulation/interlibrary-loan.md, items 75 and 76); empty for nothing.
    #[must_use]
    pub const fn copy_terms(&self) -> &Resolved<String> {
        &self.copy_terms
    }

    /// The answers to it, one in each line
    /// (docs/specs/circulation/interlibrary-loan.md, items 75 and 76); empty for nothing.
    #[must_use]
    pub const fn copy_terms_answers(&self) -> &Resolved<String> {
        &self.copy_terms_answers
    }

    /// The library's own names for where a request is, one on each line
    /// (docs/specs/circulation/interlibrary-loan.md, item 96); empty for none.
    #[must_use]
    pub const fn status_names(&self) -> &Resolved<String> {
        &self.status_names
    }

    /// The same, read.
    #[must_use]
    pub fn labels(&self) -> Vec<Label> {
        labels(&self.status_names.value)
    }

    /// What has to be filled in to ask for a copy of an article, when the title or an Item may be
    /// asked for (docs/specs/circulation/article-copies.md, item 10).
    #[must_use]
    pub const fn copies_wanted(&self) -> Resolved<CopyFields> {
        self.copies_wanted
    }

    /// The same when the title alone may be asked for.
    #[must_use]
    pub const fn copies_wanted_of_title(&self) -> Resolved<CopyFields> {
        self.copies_wanted_of_title
    }

    /// The same when an Item has to be chosen.
    #[must_use]
    pub const fn copies_wanted_of_item(&self) -> Resolved<CopyFields> {
        self.copies_wanted_of_item
    }

    /// How the library makes copies of articles (docs/specs/circulation/article-copies.md, item 11).
    #[must_use]
    pub const fn copies_formats(&self) -> Resolved<CopyFormats> {
        self.copies_formats
    }

    /// Whether a record with no Item leads to asking for a copy of what it is a part of
    /// (docs/specs/circulation/article-copies.md, item 13).
    #[must_use]
    pub const fn copies_follow_host(&self) -> Resolved<bool> {
        self.copies_follow_host
    }

    /// For whom the results of a search lead to asking for a copy
    /// (docs/specs/circulation/article-copies.md, item 14).
    #[must_use]
    pub const fn copies_link(&self) -> Resolved<CopyLink> {
        self.copies_link
    }

    /// The terms a request of `kind` accepts, when the library wrote them.
    #[must_use]
    pub fn request_terms(&self, kind: RequestKind) -> Option<Terms> {
        let (text, answers) = match kind {
            RequestKind::Loan => (&self.loan_terms, &self.loan_terms_answers),
            RequestKind::Copy => (&self.copy_terms, &self.copy_terms_answers),
        };
        Terms::written(&text.value, &answers.value)
    }

    /// Whether the OPAC lists the titles others asked the library to buy, never by whom
    /// (Koha: `OPACViewOthersSuggestions`, off; docs/specs/acquisitions/suggestions.md, item
    /// 6a).
    #[must_use]
    pub const fn others_suggestions(&self) -> Resolved<bool> {
        self.others_suggestions
    }

    /// Whether who has no account suggests purchases too (Koha: `AnonSuggestions`, off; item
    /// 5a of the same).
    #[must_use]
    pub const fn visitor_suggestions(&self) -> Resolved<bool> {
        self.visitor_suggestions
    }

    /// Whether patrons suggest purchases on the OPAC (Koha: `suggestion`, yes;
    /// docs/specs/acquisitions/suggestions.md, item 4).
    #[must_use]
    pub const fn purchase_suggestions(&self) -> Resolved<bool> {
        self.purchase_suggestions
    }

    /// What the form does with each field, in the order of [`SUGGESTION_FIELDS`] (item 4a of
    /// the same).
    #[must_use]
    pub const fn suggestion_fields(&self) -> &[Resolved<FieldUse>; 11] {
        &self.suggestion_fields
    }

    /// What the form does with the field of `choice`; `None` for a choice of something else.
    #[must_use]
    pub fn suggestion_field(&self, choice: ChoiceKey) -> Option<Resolved<FieldUse>> {
        let place = SUGGESTION_FIELDS.iter().position(|key| *key == choice)?;
        self.suggestion_fields.get(place).copied()
    }

    /// How many pending suggestions a patron may have, zero for any number (Koha:
    /// `MaxOpenSuggestions`).
    #[must_use]
    pub const fn max_open_suggestions(&self) -> Resolved<u32> {
        self.max_open_suggestions
    }

    /// How many suggestions a patron may make in the period, zero for any number (Koha:
    /// `MaxTotalSuggestions`).
    #[must_use]
    pub const fn max_total_suggestions(&self) -> Resolved<u32> {
        self.max_total_suggestions
    }

    /// The days of that period, zero for none (Koha: `NumberOfSuggestionDays`).
    #[must_use]
    pub const fn suggestion_period_days(&self) -> Resolved<u32> {
        self.suggestion_period_days
    }

    /// The limits in force. The second needs both its number and its days, as in Koha.
    #[must_use]
    pub fn suggestion_limits(&self) -> SuggestionLimits {
        let chosen = |number: Resolved<u32>| Some(number.value).filter(|number| *number > 0);
        SuggestionLimits {
            max_open: chosen(self.max_open_suggestions),
            max_total: chosen(self.max_total_suggestions).zip(chosen(self.suggestion_period_days)),
        }
    }

    /// Who the server tells of each new suggestion (Koha: `EmailPurchaseSuggestions`, nobody;
    /// docs/specs/acquisitions/suggestions.md, item 24b).
    #[must_use]
    pub const fn new_suggestion_mail(&self) -> Resolved<SuggestionMail> {
        self.new_suggestion_mail
    }

    /// The address chosen for them, empty for none (Koha: `EmailAddressForSuggestions`).
    #[must_use]
    pub const fn suggestion_mail_address(&self) -> &Resolved<String> {
        &self.suggestion_mail_address
    }

    /// Whether patrons place holds from the OPAC (Koha: `OPACHoldRequests`, on;
    /// docs/specs/opac/patron-account.md, item 23d).
    #[must_use]
    pub const fn hold_requests(&self) -> Resolved<bool> {
        self.hold_requests
    }

    /// What patrons type to sign in (Koha: `OPACLoginLabelTextContent`, the card number;
    /// docs/specs/opac/patron-account.md, item 5a).
    #[must_use]
    pub const fn sign_in_with(&self) -> Resolved<SignInWith> {
        self.sign_in_with
    }

    /// The order a search on the OPAC starts in (docs/specs/catalog/advanced-search.md, item
    /// 10a; Koha: `OPACdefaultSortField` and `OPACdefaultSortOrder`, relevance).
    #[must_use]
    pub const fn opac_search_order(&self) -> Resolved<Sort> {
        self.opac_search_order
    }

    /// Whether the account shows the patron's card with its code (Koha: `OPACVirtualCard`,
    /// off; docs/specs/opac/virtual-card.md).
    #[must_use]
    pub const fn virtual_card(&self) -> Resolved<bool> {
        self.virtual_card
    }

    /// What the code of that card is drawn in (Koha: `OPACVirtualCardBarcode`, Code 39).
    #[must_use]
    pub const fn virtual_card_code(&self) -> Resolved<CardCode> {
        self.virtual_card_code
    }

    /// Where patrons read what their loans would have cost (Koha: `OPACShowSavings`,
    /// nowhere; docs/specs/opac/patron-account.md, item 72a).
    #[must_use]
    pub const fn savings(&self) -> Resolved<SavingsPages> {
        self.savings
    }

    /// Whether anyone sees the reading lists of the courses, or only who signed in (as Koha,
    /// anyone; docs/specs/circulation/course-reserves.md, item 26c).
    #[must_use]
    pub const fn public_reading_lists(&self) -> Resolved<bool> {
        self.public_reading_lists
    }

    /// Whether those lists say who teaches (as Koha, they do; same item).
    #[must_use]
    pub const fn reading_list_instructors(&self) -> Resolved<bool> {
        self.reading_list_instructors
    }

    /// The computers of the library, which read the pages only for who signed in without
    /// signing in (Koha: `RestrictedPageLocalIPs`, none;
    /// docs/specs/opac/restricted-pages.md, item 7).
    #[must_use]
    pub const fn library_networks(&self) -> &Resolved<LibraryNetworks> {
        &self.library_networks
    }

    /// The computers whose readers see the records hidden from the OPAC by their own flag
    /// (Koha: `OpacSuppressionByIPRange`, none; docs/specs/catalog/opac-visibility.md, item
    /// 31).
    #[must_use]
    pub const fn hidden_records_networks(&self) -> &Resolved<LibraryNetworks> {
        &self.hidden_records_networks
    }

    /// What the record in the OPAC tells of its authors besides their names (Koha:
    /// `OPACAuthorIdentifiersAndInformation`, nothing; docs/specs/catalog/authorities.md,
    /// items 86 to 88).
    #[must_use]
    pub const fn author_information(&self) -> Resolved<ShownFacts> {
        self.author_information
    }

    /// The kinds of note the record in the OPAC leaves out (Koha: `NotesToHide`, none; same
    /// document, item 30).
    #[must_use]
    pub const fn hidden_notes(&self) -> Resolved<HiddenNotes> {
        self.hidden_notes
    }

    /// Which branch the copies of a record show in the OPAC (Koha:
    /// `OpacLocationBranchToDisplay`, where they are now; docs/specs/opac/branches.md, item 1).
    #[must_use]
    pub const fn copies_show(&self) -> Resolved<ItemPlace> {
        self.copies_show
    }

    /// Which branch the list of results says of the copies available (Koha:
    /// `OPACResultsLibrary`, the one they belong to; item 1a of the same).
    #[must_use]
    pub const fn results_show(&self) -> Resolved<ItemPlace> {
        self.results_show
    }

    /// Which branches narrow a search (Koha: `DisplayLibraryFacets`, where the Items are now;
    /// docs/specs/opac/branches.md, item 2).
    #[must_use]
    pub const fn branch_facets(&self) -> Resolved<ItemPlace> {
        self.branch_facets
    }

    /// Which Items a branch or a group stands for when a search looks there (Koha:
    /// `SearchLimitLibrary`, those that belong to it; docs/specs/opac/branches.md, item 7).
    #[must_use]
    pub const fn place_looks_at(&self) -> Resolved<ItemPlace> {
        self.place_looks_at
    }

    /// Whether a signed-in patron searches their own branch until they ask for more (Koha:
    /// `SearchMyLibraryFirst`, off; docs/specs/opac/branches.md, item 9).
    #[must_use]
    pub const fn own_branch_first(&self) -> Resolved<bool> {
        self.own_branch_first
    }

    /// Whether the OPAC has a page of the branches (Koha: `OPACShowLibraries`, on;
    /// docs/specs/opac/branches.md, item 10).
    #[must_use]
    pub const fn branch_pages(&self) -> Resolved<bool> {
        self.branch_pages
    }

    /// Whether every page of the OPAC links the page of the branches: it exists, and has
    /// something to say (docs/specs/opac/branches.md, item 10).
    #[must_use]
    pub const fn links_branch_pages(&self) -> bool {
        self.branch_pages.value && self.branches_to_show
    }

    /// Whether a visitor chooses whose news to read (Koha: `OpacNewsLibrarySelect`, off;
    /// docs/specs/opac/branches.md, item 13).
    #[must_use]
    pub const fn news_of_any_branch(&self) -> Resolved<bool> {
        self.news_of_any_branch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saved_value_wins_over_the_file_and_the_file_over_koha() {
        let file = OpacFile {
            patron_details: Some(false),
            approve_details: Some(true),
            password_change: None,
            ..OpacFile::default()
        };
        let row = OpacRow {
            patron_details: Some(true),
            row_version: 4,
            ..OpacRow::EMPTY
        };
        let policy = OpacPolicy::resolve(&file, &row);
        let saved = Source::Institution { row_version: 4 };
        assert_eq!(
            (
                policy.patron_details().value,
                policy.patron_details().source
            ),
            (true, saved)
        );
        assert_eq!(
            policy.approve_details(),
            Resolved {
                value: true,
                source: Source::File("[opac] approve_details")
            }
        );
        assert_eq!(policy.password_change(), Resolved::koha_default(true));
    }

    #[test]
    fn koha_lets_patrons_ask_and_change_their_password_and_staff_approve() {
        let policy = OpacPolicy::koha_defaults();
        assert!(policy.patron_details().value);
        assert!(policy.password_change().value);
        assert!(!policy.approve_details().value);
    }
}
