// SPDX-License-Identifier: GPL-3.0-or-later
//! Every key of the library's `elzevir.toml`, with where its value is changed: a choice of the
//! library, a page of its own, or only the file, and why
//! (docs/specs/operations/library-configuration.md, items 5 to 9). The binary reads the values
//! when the server starts; the page that shows them never receives a secret.

use elzevir_data::policy_choice::ChoiceKey;

/// Where the value of a key is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// A choice of the library, which the file only answers for while nothing is saved.
    Choice(ChoiceKey),
    /// Another staff page, by its address, which starts from the file.
    Page(&'static str),
    /// The file alone, for a reason.
    Server(Why),
}

/// Why only who runs the server changes a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It names a file on the server's disk.
    Disk,
    /// It is an address or a limit of what this server offers to other machines.
    Network,
    /// It connects to a service outside the library.
    Service,
    /// It connects to services outside the library, and some of them see who views the catalog.
    Viewers,
    /// It is, or leads to, a password or a key: only whether it is set is shown.
    Secret,
    /// It decides what is deleted for good.
    Deletes,
    /// It guides one of the server's automatic tasks.
    Task,
    /// It describes how data comes from another system.
    Exchange,
    /// It is read once, when the server starts.
    Start,
}

impl Why {
    /// The name its text ends with.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Disk => "disk",
            Self::Network => "network",
            Self::Service => "service",
            Self::Viewers => "viewers",
            Self::Secret => "secret",
            Self::Deletes => "deletes",
            Self::Task => "task",
            Self::Exchange => "exchange",
            Self::Start => "start",
        }
    }
}

/// What holds while the file does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unset {
    /// Nothing: what the key is for is off, or has no limit.
    Nothing,
    /// The data is kept for good: the key is a period after which it is erased.
    Forever,
    /// Yes or no.
    On(bool),
    /// This value.
    Said(&'static str),
    /// What the server's computer is set to.
    Computer,
    /// The sender of the library's e-mail.
    Sender,
    /// The branch concerned.
    Branch,
    /// The port that goes with the kind of protection.
    BySecurity,
    /// Elzevir's own template.
    Elzevir,
}

impl Unset {
    /// The name its text ends with, where the text is not the value itself.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::Forever => "forever",
            Self::On(true) => "yes",
            Self::On(false) => "no",
            Self::Said(_) => "said",
            Self::Computer => "computer",
            Self::Sender => "sender",
            Self::Branch => "branch",
            Self::BySecurity => "by-security",
            Self::Elzevir => "elzevir",
        }
    }
}

/// A key of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileKey {
    /// Its section and name, such as `notices.sms.url`.
    pub path: &'static str,
    /// Where its value is changed.
    pub kept: Kept,
    /// What holds while the file does not say.
    pub unset: Unset,
}

impl FileKey {
    /// The key of the text that says what it is for.
    #[must_use]
    pub fn label(&self) -> String {
        format!("file-key-{}", self.path.replace(['.', '_'], "-"))
    }
}

/// What the file says for a key, fit to be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileValue {
    /// Yes or no.
    On(bool),
    /// A text or a number, an address without what may carry a credential.
    Said(String),
    /// Something that is only told to be there.
    Configured,
    /// A list or a table, told by how many entries it has.
    Entries(usize),
}

/// What the file said when the server started: the value of each key it sets, in the order of
/// [`FILE_KEYS`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileSays(pub Vec<(FileKey, FileValue)>);

impl FileSays {
    /// The value the file gives `key`, if any.
    #[must_use]
    pub fn of(&self, key: &FileKey) -> Option<&FileValue> {
        self.0
            .iter()
            .find(|(said, _)| said.path == key.path)
            .map(|(_, value)| value)
    }
}

/// `text` as it may be shown: of a web address only the server and the path, since a user, a
/// password or a key may travel in the rest.
#[must_use]
pub fn shown_text(text: &str) -> String {
    let Some((scheme, rest)) = text.split_once("://") else {
        return text.to_owned();
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = rest
        .split_once('/')
        .map_or((rest, None), |(authority, path)| (authority, Some(path)));
    let host = authority.rsplit('@').next().unwrap_or_default();
    path.map_or_else(
        || format!("{scheme}://{host}"),
        |path| format!("{scheme}://{host}/{path}"),
    )
}

/// Every key, in the order the page lists them. A test of the server compares the list with
/// what the file accepts, so that a new key enters here.
pub const FILE_KEYS: &[FileKey] = &[
    FileKey {
        path: "library.time_zone",
        kept: Kept::Server(Why::Start),
        unset: Unset::Computer,
    },
    FileKey {
        path: "catalog.auto_barcode",
        kept: Kept::Page("/equipe/admin/catalogo"),
        unset: Unset::Said("off"),
    },
    FileKey {
        path: "call_number.author_table",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "search.complete_words",
        kept: Kept::Server(Why::Start),
        unset: Unset::On(true),
    },
    FileKey {
        path: "search.cancelled_numbers",
        kept: Kept::Server(Why::Start),
        unset: Unset::On(false),
    },
    FileKey {
        path: "circulation.renewal_base",
        kept: Kept::Choice(ChoiceKey::RenewalBase),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.automatic_renewal_base",
        kept: Kept::Choice(ChoiceKey::AutomaticRenewalBase),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.automatic_renewal_notices",
        kept: Kept::Choice(ChoiceKey::AutomaticRenewalNotices),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.patrons_control_automatic_renewal",
        kept: Kept::Choice(ChoiceKey::PatronsControlAutomaticRenewal),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.on_site_checkouts",
        kept: Kept::Choice(ChoiceKey::OnSiteCheckouts),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.record_local_use",
        kept: Kept::Choice(ChoiceKey::RecordLocalUse),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.enrolment_renewal_base",
        kept: Kept::Choice(ChoiceKey::EnrolmentRenewalBase),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.holds.expire_waiting",
        kept: Kept::Choice(ChoiceKey::ExpireWaitingHolds),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.holds.patrons_suspend",
        kept: Kept::Choice(ChoiceKey::PatronsSuspendHolds),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.long_overdue.days",
        kept: Kept::Server(Why::Task),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "circulation.long_overdue.lost_status",
        kept: Kept::Server(Why::Task),
        unset: Unset::Said("1"),
    },
    FileKey {
        path: "circulation.long_overdue.charge",
        kept: Kept::Server(Why::Task),
        unset: Unset::On(false),
    },
    FileKey {
        path: "circulation.long_overdue.max_days",
        kept: Kept::Server(Why::Task),
        unset: Unset::Said("366"),
    },
    FileKey {
        path: "circulation.long_overdue.mark_returned",
        kept: Kept::Server(Why::Task),
        unset: Unset::On(false),
    },
    FileKey {
        path: "circulation.long_overdue.skip_lost_statuses",
        kept: Kept::Server(Why::Task),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "privacy.reading_history_days",
        kept: Kept::Server(Why::Deletes),
        unset: Unset::Forever,
    },
    FileKey {
        path: "privacy.anonymize_expired_days",
        kept: Kept::Server(Why::Deletes),
        unset: Unset::Forever,
    },
    FileKey {
        path: "privacy.donor_days",
        kept: Kept::Server(Why::Deletes),
        unset: Unset::Forever,
    },
    FileKey {
        path: "privacy.policy_url",
        kept: Kept::Server(Why::Start),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "serials.carry_notes",
        kept: Kept::Choice(ChoiceKey::CarryNotes),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "serials.previous_issue_loanable",
        kept: Kept::Choice(ChoiceKey::PreviousIssueLoanable),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "serials.renewal_adds_suggestion",
        kept: Kept::Choice(ChoiceKey::RenewalAddsSuggestion),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "serials.routing_lists",
        kept: Kept::Choice(ChoiceKey::RoutingLists),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "serials.routing_adds_holds",
        kept: Kept::Choice(ChoiceKey::RoutingAddsHolds),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "serials.claims_from",
        kept: Kept::Choice(ChoiceKey::ClaimsFrom),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "serials.claims_reply_to",
        kept: Kept::Choice(ChoiceKey::ClaimsReplyTo),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "serials.staff_issue_count",
        kept: Kept::Choice(ChoiceKey::StaffIssueCount),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "acquisitions.fund_values_include_tax",
        kept: Kept::Choice(ChoiceKey::FundValuesIncludeTax),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "acquisitions.price_rounding",
        kept: Kept::Choice(ChoiceKey::PriceRounding),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "acquisitions.create_items",
        kept: Kept::Choice(ChoiceKey::CreateItems),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "acquisitions.orders_from",
        kept: Kept::Choice(ChoiceKey::OrdersFrom),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "acquisitions.orders_reply_to",
        kept: Kept::Choice(ChoiceKey::OrdersReplyTo),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "acquisitions.received_item_status",
        kept: Kept::Server(Why::Start),
        unset: Unset::Said("available"),
    },
    FileKey {
        path: "acquisitions.undone_receipt_item_status",
        kept: Kept::Server(Why::Start),
        unset: Unset::Said("unchanged"),
    },
    FileKey {
        path: "acquisitions.edi_folder",
        kept: Kept::Server(Why::Start),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "acquisitions.marc_order",
        kept: Kept::Server(Why::Exchange),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.country",
        kept: Kept::Server(Why::Start),
        unset: Unset::Said("55"),
    },
    FileKey {
        path: "notices.area",
        kept: Kept::Server(Why::Start),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.email_reply_to",
        kept: Kept::Server(Why::Service),
        unset: Unset::Sender,
    },
    FileKey {
        path: "notices.email_return_path",
        kept: Kept::Server(Why::Service),
        unset: Unset::Sender,
    },
    FileKey {
        path: "notices.overdue_report_to",
        kept: Kept::Server(Why::Service),
        unset: Unset::Branch,
    },
    FileKey {
        path: "notices.notice_copy_to",
        kept: Kept::Server(Why::Service),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.passed_on_report_to",
        kept: Kept::Server(Why::Service),
        unset: Unset::Branch,
    },
    FileKey {
        path: "notices.mistakes_to",
        kept: Kept::Server(Why::Service),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.problems_to",
        kept: Kept::Server(Why::Service),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.email.from",
        kept: Kept::Server(Why::Service),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.email.host",
        kept: Kept::Server(Why::Service),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.email.port",
        kept: Kept::Server(Why::Service),
        unset: Unset::BySecurity,
    },
    FileKey {
        path: "notices.email.security",
        kept: Kept::Server(Why::Service),
        unset: Unset::Said("starttls"),
    },
    FileKey {
        path: "notices.email.user",
        kept: Kept::Server(Why::Secret),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.email.password_env",
        kept: Kept::Server(Why::Secret),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.phone_from_hour",
        kept: Kept::Server(Why::Task),
        unset: Unset::Said("8"),
    },
    FileKey {
        path: "notices.phone_until_hour",
        kept: Kept::Server(Why::Task),
        unset: Unset::Said("20"),
    },
    FileKey {
        path: "notices.telegram.token_env",
        kept: Kept::Server(Why::Secret),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.telegram.api",
        kept: Kept::Server(Why::Service),
        unset: Unset::Said("https://api.telegram.org"),
    },
    FileKey {
        path: "notices.whatsapp.url",
        kept: Kept::Server(Why::Service),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.whatsapp.gateway",
        kept: Kept::Server(Why::Service),
        unset: Unset::Said("evolution"),
    },
    FileKey {
        path: "notices.whatsapp.instance",
        kept: Kept::Server(Why::Secret),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.whatsapp.token_env",
        kept: Kept::Server(Why::Secret),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.sms.url",
        kept: Kept::Server(Why::Service),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.sms.token_env",
        kept: Kept::Server(Why::Secret),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "notices.sms.max_chars",
        kept: Kept::Server(Why::Service),
        unset: Unset::Said("160"),
    },
    FileKey {
        path: "printing.spine_labels",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Elzevir,
    },
    FileKey {
        path: "printing.patron_cards",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Elzevir,
    },
    FileKey {
        path: "printing.receipts",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Elzevir,
    },
    FileKey {
        path: "printing.discharges",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Elzevir,
    },
    FileKey {
        path: "printing.catalog_card",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Elzevir,
    },
    FileKey {
        path: "printing.gift_agreement",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Elzevir,
    },
    FileKey {
        path: "printing.gift_thanks",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Elzevir,
    },
    FileKey {
        path: "printing.cataloguer",
        kept: Kept::Server(Why::Start),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "printing.cataloguer_registration",
        kept: Kept::Server(Why::Start),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.address",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.password_reset",
        kept: Kept::Choice(ChoiceKey::PasswordReset),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.self_registration",
        kept: Kept::Choice(ChoiceKey::SelfRegistration),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.self_registration_verify",
        kept: Kept::Choice(ChoiceKey::SelfRegistrationVerify),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.self_registration_waiting_days",
        kept: Kept::Choice(ChoiceKey::SelfRegistrationWaitingDays),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.patron_details",
        kept: Kept::Choice(ChoiceKey::PatronDetails),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.password_change",
        kept: Kept::Choice(ChoiceKey::PasswordChange),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.approve_details",
        kept: Kept::Choice(ChoiceKey::ApproveDetails),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.list_sharing",
        kept: Kept::Choice(ChoiceKey::ListSharing),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.serial_issue_count",
        kept: Kept::Choice(ChoiceKey::OpacIssueCount),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.self_registration_category",
        kept: Kept::Page("/equipe/leitores/categorias"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "opac.self_registration_branches",
        kept: Kept::Page("/equipe/admin/cadastros"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "suggestions.enabled",
        kept: Kept::Choice(ChoiceKey::PurchaseSuggestions),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "suggestions.required",
        kept: Kept::Page("/equipe/admin/escolhas"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "suggestions.hidden",
        kept: Kept::Page("/equipe/admin/escolhas"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "suggestions.max_open",
        kept: Kept::Choice(ChoiceKey::MaxOpenSuggestions),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "suggestions.max_total",
        kept: Kept::Choice(ChoiceKey::MaxTotalSuggestions),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "suggestions.period_days",
        kept: Kept::Choice(ChoiceKey::SuggestionPeriodDays),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "suggestions.excluded_categories",
        kept: Kept::Page("/equipe/leitores/categorias"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "suggestions.keep_days",
        kept: Kept::Server(Why::Deletes),
        unset: Unset::Forever,
    },
    FileKey {
        path: "import.batch_retention_days",
        kept: Kept::Server(Why::Deletes),
        unset: Unset::Said("30"),
    },
    FileKey {
        path: "import.source_set_retention_days",
        kept: Kept::Server(Why::Deletes),
        unset: Unset::Said("30"),
    },
    FileKey {
        path: "covers.sources",
        kept: Kept::Server(Why::Viewers),
        unset: Unset::Said("open_library, google, amazon"),
    },
    FileKey {
        path: "covers.contact",
        kept: Kept::Server(Why::Service),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "sip2.listen",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "sip2.certificate",
        kept: Kept::Server(Why::Disk),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "sip2.key",
        kept: Kept::Server(Why::Secret),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "sip2.timeout_seconds",
        kept: Kept::Server(Why::Network),
        unset: Unset::Said("300"),
    },
    FileKey {
        path: "sip2.currency",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "sip2.terminals",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "z3950.listen",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "z3950.database",
        kept: Kept::Server(Why::Network),
        unset: Unset::Said("biblios"),
    },
    FileKey {
        path: "z3950.timeout_seconds",
        kept: Kept::Server(Why::Network),
        unset: Unset::Said("300"),
    },
    FileKey {
        path: "z3950.max_records",
        kept: Kept::Server(Why::Network),
        unset: Unset::Said("100"),
    },
    FileKey {
        path: "sru.enabled",
        kept: Kept::Server(Why::Network),
        unset: Unset::On(false),
    },
    FileKey {
        path: "sru.base_url",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "sru.title",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "sru.default_records",
        kept: Kept::Server(Why::Network),
        unset: Unset::Said("10"),
    },
    FileKey {
        path: "sru.max_records",
        kept: Kept::Server(Why::Network),
        unset: Unset::Said("50"),
    },
    FileKey {
        path: "oai.enabled",
        kept: Kept::Server(Why::Network),
        unset: Unset::On(false),
    },
    FileKey {
        path: "oai.repository_identifier",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "oai.base_url",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "oai.repository_name",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "oai.admin_email",
        kept: Kept::Server(Why::Network),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "oai.max_count",
        kept: Kept::Server(Why::Network),
        unset: Unset::Said("50"),
    },
    FileKey {
        path: "draft_sources",
        kept: Kept::Page("/equipe/admin/servidores"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai.enabled",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai.provider",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai.protocol",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai.endpoint",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai.credential",
        kept: Kept::Server(Why::Secret),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai.vision_model",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai.text_model",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai.timeout_seconds",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Said("30"),
    },
    FileKey {
        path: "ai_profiles",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "ai_daily_limit",
        kept: Kept::Page("/equipe/admin/ia"),
        unset: Unset::Nothing,
    },
    FileKey {
        path: "koha_legacy",
        kept: Kept::Server(Why::Exchange),
        unset: Unset::Nothing,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_shown_without_what_may_carry_a_credential() {
        for (written, shown) in [
            (
                "https://user:key@sms.example.org/send?key=1",
                "https://sms.example.org/send",
            ),
            ("https://sms.example.org#key", "https://sms.example.org"),
            ("https://sms.example.org/a@b", "https://sms.example.org/a@b"),
            ("starttls", "starttls"),
        ] {
            assert_eq!(shown_text(written), shown);
        }
    }

    #[test]
    fn no_key_is_listed_twice() {
        let mut paths: Vec<&str> = FILE_KEYS.iter().map(|key| key.path).collect();
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), FILE_KEYS.len());
    }
}
