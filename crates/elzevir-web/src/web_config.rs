// SPDX-License-Identifier: GPL-3.0-or-later
//! What the server's file tells the web layer.

use std::sync::Arc;
use std::time::Duration;

use elzevir_domain::call_number::AuthorTable;

use crate::NoticeMail;

/// Web settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebConfig {
    /// Mark cookies `Secure`. Off only for plain-HTTP development and tests.
    pub secure_cookies: bool,
    /// How long a staff session lasts without use.
    pub session_idle: Duration,
    /// Where the IRIs of the BIBFRAME export start; the requested host's `/bibframe` when
    /// `None` (bibframe-completo.md, item 28b).
    pub iri_base: Option<String>,
    /// The address readers reach the server at, which the staff's MARC downloads write a
    /// deposit's `856` with; the requested host when `None`
    /// (docs/specs/repository/deposit.md, item 26).
    pub public_address: Option<String>,
    /// The address the staff open Elzevir at, which the institution's sign-in sends the
    /// browser back to (docs/specs/operations/institutional-login.md, item 8).
    pub staff_address: Option<String>,
    /// The library's author table, which the item grid's suggested call number reads
    /// (docs/specs/catalog/call-number.md); no suggestion without one.
    pub author_table: Option<Arc<AuthorTable>>,
    /// The library's time zone, where "today" of a work list begins
    /// (docs/specs/catalog/facets.md, item 16).
    pub time_zone: jiff::tz::TimeZone,
    /// For how many days a returned loan keeps its patron, when the library set a period;
    /// the reading history page shows nothing older
    /// (docs/specs/circulation/lgpd.md, items 12 and 21).
    pub reading_history_days: Option<u32>,
    /// Days after the enrolment expired after which a patron is anonymized; the Privacy
    /// page says so (docs/specs/opac/patron-account.md, item 66).
    pub anonymize_expired_days: Option<u32>,
    /// Days after their last change after which purchase suggestions no longer pending are
    /// deleted; the Privacy page says so (item 66).
    pub suggestions_days: Option<u32>,
    /// The address of the library's privacy policy (docs/specs/opac/privacy-policy-consent.md,
    /// item 1); without one no patron is asked to accept it.
    pub policy_url: Option<String>,
    /// The library gets a hidden copy of the notices sent by e-mail; the Privacy page says so
    /// (docs/specs/circulation/notices.md, item 18e).
    pub notices_copied: bool,
    /// Whether the notices go out by e-mail: without a mail server they wait
    /// (docs/specs/circulation/notices.md, items 18f and 47).
    pub notice_mail: NoticeMail,
    /// Whether an Item made without a barcode is numbered automatically
    /// (docs/specs/serials/receiving.md, item 22.5; Koha: `autoBarcode`).
    pub auto_barcode: elzevir_domain::barcode::AutoBarcode,
    /// What the server's file says for each of its keys, for the page that shows how the
    /// library is configured (docs/specs/operations/library-configuration.md).
    pub file_says: elzevir_app::file_keys::FileSays,
    /// What receiving and undoing a receipt do to the Items' status
    /// (docs/specs/acquisitions/receiving.md, items 16 and 20).
    pub receipt_item_statuses: elzevir_domain::acquisitions::receipt::ReceiptItemStatuses,
    /// Whether the server has somewhere for the folders that files of vendors come and go by
    /// (docs/specs/acquisitions/edifact.md, item 78).
    pub edi_folder: bool,
    /// Which fields and subfields of a MARC file's records give their lines and Items
    /// (docs/specs/acquisitions/orders.md, item 15; Koha: `MarcFieldsToOrder`,
    /// `MarcItemFieldsToOrder`).
    pub marc_order: elzevir_app::order_file::MarcOrderMapping,
    /// The OPAC's public address, which invitation links to lists and links that change a
    /// password point to (docs/specs/opac/lists.md, item 21); `None` when the file has none.
    pub list_sharing: Option<String>,
    /// The librarian named under the catalog card (docs/specs/catalog/catalog-card.md,
    /// item 19); `None` when the library names nobody.
    pub cataloguer: Option<elzevir_app::citation::Cataloguer>,
    /// The country and area code a typed mobile number is completed with
    /// (docs/specs/circulation/message-preferences.md, item 14).
    pub numbers: elzevir_domain::mobile_number::NumberDefaults,
    /// The hosts the reader's browser may load covers from: those of the outside cover
    /// sources that are on (docs/specs/catalog/covers.md, item 12).
    pub cover_hosts: Vec<&'static str>,
    /// The outside sources whose addresses count for the home carousel: Google Books and
    /// Amazon when they are on (docs/specs/opac/cover-carousel.md, item 4).
    pub cover_links: Vec<elzevir_app::cover_lookup::LinkSource>,
    /// The outside cover sources that are on, which the appearance page compares with
    /// all of them (docs/specs/catalog/covers.md, item 36).
    pub cover_sources: Vec<elzevir_app::cover_lookup::OutsideSource>,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            secure_cookies: true,
            session_idle: Duration::from_hours(8),
            iri_base: None,
            public_address: None,
            staff_address: None,
            author_table: None,
            time_zone: jiff::tz::TimeZone::UTC,
            reading_history_days: None,
            anonymize_expired_days: None,
            suggestions_days: None,
            policy_url: None,
            notices_copied: false,
            notice_mail: NoticeMail::Off,
            auto_barcode: elzevir_domain::barcode::AutoBarcode::Off,
            file_says: elzevir_app::file_keys::FileSays::default(),
            edi_folder: false,
            receipt_item_statuses:
                elzevir_domain::acquisitions::receipt::ReceiptItemStatuses::default(),
            marc_order: elzevir_app::order_file::MarcOrderMapping::default(),
            list_sharing: None,
            cataloguer: None,
            numbers: elzevir_domain::mobile_number::NumberDefaults::default(),
            cover_hosts: Vec::new(),
            cover_links: Vec::new(),
            cover_sources: Vec::new(),
        }
    }
}
