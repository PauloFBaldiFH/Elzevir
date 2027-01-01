// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron signing in to the OPAC and reading their own account
//! (docs/specs/opac/patron-account.md).

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::language::Language;
use elzevir_domain::opac_policy::SignInWith;
use elzevir_domain::patron::PatronId;
use elzevir_domain::patron_activity::Activity;
use jiff::civil::Date;

use crate::patrons::ReadingHistory;
use crate::staff::{DECOY_HASH, hash_password, verify_password};

/// Whether `hash` is a bcrypt hash, as Koha keeps them (`$2a$08$…`).
#[must_use]
pub fn is_koha_hash(hash: &str) -> bool {
    hash.starts_with("$2")
}

/// Whether `password` matches Koha's bcrypt `hash`. Koha hashes the UTF-8 bytes of the
/// password; a malformed hash never matches.
///
/// Koha: `C4::Auth::checkpw_hash`, `Koha::AuthUtils::hash_password`.
fn verify_koha_password(password: &str, hash: &str) -> bool {
    bcrypt::verify(password.as_bytes(), hash).unwrap_or(false)
}

/// Whether `password` is the patron's OPAC password, with the Elzevir's Argon2id `hash`
/// or Koha's bcrypt `hash` the migration brought. Nothing is upgraded: a check that only
/// reads, as the SIP2 server makes, leaves the upgrade to the OPAC sign-in.
///
/// Koha: `C4::Auth::checkpw_hash`.
#[must_use]
pub fn password_matches(password: &str, hash: &str) -> bool {
    if is_koha_hash(hash) {
        verify_koha_password(password, hash)
    } else {
        verify_password(password, hash)
    }
}

/// What signing in compares: the patron and their password hash, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronCredentials {
    /// The patron.
    pub id: PatronId,
    /// The first name, or the surname without one; the only name the OPAC home shows.
    pub greeting: String,
    /// The Argon2id hash, or Koha's bcrypt hash brought by the migration
    /// (docs/specs/migration/koha-patrons.md, item 12); `None` when there is no password.
    pub password_hash: Option<String>,
}

/// A patron signed in to the OPAC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronIdentity {
    /// The patron.
    pub id: PatronId,
    /// The name the OPAC home greets them with.
    pub greeting: String,
}

/// What the patron sees of their own account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronAccount {
    /// Full name, first name first.
    pub name: String,
    /// Library card number.
    pub cardnumber: String,
    /// Name of the home branch.
    pub branch_name: String,
    /// Name of the category.
    pub category_name: String,
    /// Last day of the enrolment.
    pub expires: Date,
    /// Whether the returned loans are kept, as the patron agreed.
    pub reading_history: ReadingHistory,
    /// The additional fields shown on the OPAC, read only
    /// (docs/specs/circulation/patron-attributes.md, item 13).
    pub extra_lines: Vec<crate::patron_fields::ExtraLine>,
    /// The notices before and on the due date the patron wants
    /// (docs/specs/circulation/due-notices.md).
    pub due_notices: elzevir_domain::due_notice::DueNotices,
    /// Whether the library has an e-mail address of the patron, where those notices go.
    pub has_email: bool,
    /// Whether the patron's loans are renewed automatically
    /// (docs/specs/circulation/automatic-renewal.md, item 16).
    pub auto_renew: bool,
    /// The language the patron asked the library's messages in; `None` is the library's
    /// (docs/specs/circulation/notice-language.md, item 1).
    pub notice_language: Option<Language>,
    /// What the patron lets their guarantors see; `None` without a guarantor who is a
    /// patron (docs/specs/circulation/guarantors.md, item 13).
    pub guarantor_view: Option<elzevir_domain::guarantor::GuarantorView>,
    /// The patron's guarantees who let them see something (guarantors.md, item 14).
    pub shared: Vec<crate::guarantors::SharedGuarantee>,
}

/// Returned loans a page of the reading history shows
/// (docs/specs/opac/patron-account.md, item 55).
pub const HISTORY_PAGE: usize = 20;

/// How the reading history is ordered (spec, item 55). Koha: the `order` parameter of
/// `opac-readingrecord.pl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryOrder {
    /// The latest return first.
    #[default]
    Returned,
    /// By title.
    Title,
    /// By main author, then title.
    Author,
}

impl HistoryOrder {
    /// The order named `code` in the address; the latest return first for anything else.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code {
            "titulo" => Self::Title,
            "autor" => Self::Author,
            _ => Self::Returned,
        }
    }

    /// Its name in the address.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Returned => "data",
            Self::Title => "titulo",
            Self::Author => "autor",
        }
    }
}

/// What a patron asks of their reading history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryAsk {
    /// The page, from 1; a page past the last one reads as the last.
    pub page: usize,
    /// The order of the whole list.
    pub order: HistoryOrder,
    /// The first day still inside the library's retention period, when it has one: a
    /// return before it is not shown even if the daily run has not yet taken its patron
    /// away (docs/specs/circulation/lgpd.md, items 13 and 21).
    pub kept_from: Option<Date>,
    /// Words the title or the main author must hold, as typed; `None` or blank lists
    /// everything (spec, item 71).
    pub search: Option<String>,
}

/// One returned loan of the patron's reading history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadLoan {
    /// The title of the Item's Instance; `None` when neither the Item nor its record of
    /// deletion is left.
    pub title: Option<String>,
    /// The main author of its Work, if any.
    pub author: Option<String>,
    /// The Instance, while it exists and the public catalogue shows it, for the link.
    pub record: Option<elzevir_domain::catalog::InstanceId>,
    /// The day it was lent, in the library's time zone.
    pub issued: Date,
    /// The day it was returned, in the library's time zone.
    pub returned: Date,
}

/// One page of a patron's reading history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingHistoryPage {
    /// Returned loans kept in all.
    pub total: usize,
    /// The page shown, from 1.
    pub page: usize,
    /// Its loans, in the order asked.
    pub loans: Vec<ReadLoan>,
}

impl ReadingHistoryPage {
    /// The page `ask` names of `loans`, the whole history already in the order asked:
    /// only the loans whose title or main author holds the search, ignoring case, accents
    /// and punctuation (spec, item 71), counted before they are cut into pages.
    #[must_use]
    pub fn of(loans: Vec<ReadLoan>, ask: &HistoryAsk) -> Self {
        let search = ask
            .search
            .as_deref()
            .map(crate::listing::sort_key)
            .filter(|search| !search.is_empty());
        let found: Vec<ReadLoan> = match search {
            Some(search) => loans
                .into_iter()
                .filter(|loan| holds(loan, &search))
                .collect(),
            None => loans,
        };
        let total = found.len();
        let page = ask.page.clamp(1, last_history_page(total));
        let loans = found
            .into_iter()
            .skip((page - 1).saturating_mul(HISTORY_PAGE))
            .take(HISTORY_PAGE)
            .collect();
        Self { total, page, loans }
    }

    /// The number of pages: at least one, so an empty history still has its page.
    #[must_use]
    pub const fn pages(&self) -> usize {
        last_history_page(self.total)
    }
}

/// How a hold ended (spec, item 76).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldEnd {
    /// The patron picked the Item up.
    PickedUp,
    /// Cancelled by the patron, the staff or the end of the pickup period, with the name of
    /// the cancellation reason when one was given.
    Cancelled(Option<String>),
}

/// One ended hold of the patron (spec, item 76).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedHold {
    /// The title of the record held; `None` when neither the record nor its record of
    /// deletion is left.
    pub title: Option<String>,
    /// The main author of its Work, if any.
    pub author: Option<String>,
    /// The Instance, while it exists and the public catalogue shows it, for the link.
    pub record: Option<elzevir_domain::catalog::InstanceId>,
    /// The pickup library.
    pub pickup: String,
    /// The day the hold was placed.
    pub placed: Date,
    /// The day it ended, in the library's time zone.
    pub ended: Date,
    /// How it ended.
    pub end: HoldEnd,
    /// The volume the hold asked for (docs/specs/circulation/volume-holds.md, item 15).
    pub volume: Option<String>,
}

/// One page of a patron's ended holds (spec, items 75 and 76).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedHoldsPage {
    /// Ended holds kept in all.
    pub total: usize,
    /// The page shown, from 1.
    pub page: usize,
    /// Its holds, the latest placed first.
    pub holds: Vec<EndedHold>,
}

impl EndedHoldsPage {
    /// The number of pages: at least one.
    #[must_use]
    pub const fn pages(&self) -> usize {
        last_history_page(self.total)
    }
}

/// Whether the title or the main author of `loan` holds `search`, already folded.
fn holds(loan: &ReadLoan, search: &str) -> bool {
    [loan.title.as_deref(), loan.author.as_deref()]
        .into_iter()
        .flatten()
        .any(|text| crate::listing::sort_key(text).contains(search))
}

/// The last page of a history of `total` loans, from 1.
#[must_use]
pub const fn last_history_page(total: usize) -> usize {
    if total == 0 {
        1
    } else {
        total.div_ceil(HISTORY_PAGE)
    }
}

/// Reading patron accounts failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("patron accounts unavailable: {0}")]
pub struct PatronAccountError(pub String);

/// The patron accounts as the OPAC reads them. Never lists patrons.
pub trait PatronAccounts: Send + Sync {
    /// The patron with card number `cardnumber`.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn credentials(
        &self,
        cardnumber: &str,
    ) -> Result<Option<PatronCredentials>, PatronAccountError>;

    /// The card number behind `typed`, when it is an e-mail address or an ID number that
    /// `with` takes and that only one patron has (spec, item 5a); `None` for anything else,
    /// a card number included.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn card_behind(
        &self,
        typed: &str,
        with: SignInWith,
    ) -> Result<Option<String>, PatronAccountError>;

    /// What the replacement prices of the Items the patron has on loan, and of those in the
    /// returned loans that still name them since `kept_from`, add up to: each Item once
    /// (spec, item 72a).
    ///
    /// Koha: `Koha::Patron::get_savings`.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn savings(&self, id: PatronId, kept_from: Option<Date>) -> Result<Money, PatronAccountError>;

    /// The patron's own account.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn account(&self, id: PatronId) -> Result<Option<PatronAccount>, PatronAccountError>;

    /// The patron's own branch.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn home_branch(&self, id: PatronId) -> Result<Option<BranchId>, PatronAccountError>;

    /// A page of the patron's own reading history: the returned loans that still name
    /// them. `None` when the patron is gone or anonymized, or does not keep a reading
    /// history now: the page exists only under the patron's consent (spec, item 54).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn reading_history(
        &self,
        id: PatronId,
        ask: HistoryAsk,
    ) -> Result<Option<ReadingHistoryPage>, PatronAccountError>;

    /// Everything kept about the patron, as the staff export reads it
    /// (docs/specs/circulation/lgpd.md, item 9): the patron's own copy is the same
    /// document (spec, item 69). `None` when the patron is gone or anonymized. Nothing is
    /// logged.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn own_data(&self, id: PatronId) -> Result<Option<serde_json::Value>, PatronAccountError>;

    /// The whole reading history of the patron since `kept_from`, the latest return
    /// first, for the patron's own copy (spec, item 72); `None` as for
    /// [`PatronAccounts::reading_history`].
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn whole_reading_history(
        &self,
        id: PatronId,
        kept_from: Option<Date>,
    ) -> Result<Option<Vec<ReadLoan>>, PatronAccountError>;

    /// Takes the patron's name off their returned loans, ended holds or both (spec, item
    /// 74); no staff member acts. How many returned loans and ended holds lost it.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails or the patron is gone.
    fn forget_history(
        &self,
        id: PatronId,
        part: crate::patrons::HistoryPart,
    ) -> Result<(usize, usize), PatronAccountError>;

    /// Page `page` (from 1; past the last reads as the last) of the patron's ended holds
    /// since `kept_from`, the latest placed first. `None` as for
    /// [`PatronAccounts::reading_history`]: the page exists only under the patron's
    /// consent (spec, item 75).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn ended_holds(
        &self,
        id: PatronId,
        page: usize,
        kept_from: Option<Date>,
    ) -> Result<Option<EndedHoldsPage>, PatronAccountError>;

    /// Notes that this patron was active on this day, when the library counts `activity` and
    /// the record has no such day yet (docs/specs/circulation/lgpd.md, item 61). It does not
    /// wait for the day to be written.
    ///
    /// # Errors
    /// [`PatronAccountError`] when the record cannot be read or the note asked for.
    fn note_activity(
        &self,
        id: PatronId,
        activity: Activity,
        day: Date,
    ) -> Result<(), PatronAccountError>;

    /// Counts that this patron signed in on this day, without keeping who
    /// (docs/specs/circulation/lgpd.md, item 33b). It does not wait for the count to be
    /// written.
    ///
    /// # Errors
    /// [`PatronAccountError`] when the count cannot be asked for.
    fn count_sign_in(&self, id: PatronId, day: Date) -> Result<(), PatronAccountError>;

    /// Records the patron's own choice about the reading history; no staff member acts.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails or the patron is gone.
    fn set_reading_history(
        &self,
        id: PatronId,
        choice: ReadingHistory,
    ) -> Result<(), PatronAccountError>;

    /// Records the patron's own choice of notices before and on the due date; no staff
    /// member acts.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails, the patron is gone or the days are out of
    /// range.
    fn set_due_notices(
        &self,
        id: PatronId,
        notices: elzevir_domain::due_notice::DueNotices,
    ) -> Result<(), PatronAccountError>;

    /// Records the patron's own choice of automatic renewal; no staff member acts.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails or the patron is gone.
    fn set_auto_renew(&self, id: PatronId, on: bool) -> Result<(), PatronAccountError>;

    /// Records the language the patron reads the library's messages in, `None` for the
    /// library's; no staff member acts.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails or the patron is gone.
    fn set_notice_language(
        &self,
        id: PatronId,
        language: Option<Language>,
    ) -> Result<(), PatronAccountError>;

    /// Records what the patron lets their guarantors see; no staff member acts.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails or the patron is gone.
    fn set_guarantor_view(
        &self,
        id: PatronId,
        view: elzevir_domain::guarantor::GuarantorView,
    ) -> Result<(), PatronAccountError>;

    /// Replaces a password hash brought from Koha by the Argon2id hash of the same password,
    /// once the patron signed in with it; no staff member acts.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails or the patron is gone.
    fn upgrade_password(
        &self,
        id: PatronId,
        password_hash: String,
    ) -> Result<(), PatronAccountError>;
}

/// Why signing in was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatronLoginRefused {
    /// Unknown card, no password or the wrong one; deliberately one answer (spec, item 6).
    #[error("invalid card number or password")]
    InvalidCredentials,
    /// Storage failed.
    #[error(transparent)]
    Unavailable(#[from] PatronAccountError),
}

/// Checks `cardnumber` and `password` (spec, items 5 and 6). An unknown card or a patron
/// without a password costs one hash check all the same, so time tells nothing. The local
/// provider of the identity port ([`crate::identity`]), which the sign-ins ask.
///
/// Koha: `C4::Auth::checkpw`.
///
/// # Errors
/// See [`PatronLoginRefused`].
pub fn log_in(
    accounts: &dyn PatronAccounts,
    cardnumber: &str,
    password: &str,
) -> Result<PatronIdentity, PatronLoginRefused> {
    let found = accounts.credentials(cardnumber.trim())?;
    let hash = found
        .as_ref()
        .and_then(|credentials| credentials.password_hash.as_deref());
    let Some((credentials, hash)) = found.as_ref().zip(hash) else {
        if let Some(decoy) = DECOY_HASH.as_deref() {
            // Spend the same effort as a real check; the result is irrelevant.
            let _same_cost = verify_password(password, decoy);
        }
        return Err(PatronLoginRefused::InvalidCredentials);
    };
    if is_koha_hash(hash) {
        if !verify_koha_password(password, hash) {
            return Err(PatronLoginRefused::InvalidCredentials);
        }
        if let Ok(argon) = hash_password(password) {
            // The patron is in either way; a failed upgrade is tried again at the next sign-in.
            let _retried_next_time = accounts.upgrade_password(credentials.id, argon);
        }
    } else if !verify_password(password, hash) {
        return Err(PatronLoginRefused::InvalidCredentials);
    }
    Ok(PatronIdentity {
        id: credentials.id,
        greeting: credentials.greeting.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staff::hash_password;

    struct One(PatronCredentials, std::sync::Mutex<Vec<String>>);

    impl PatronAccounts for One {
        fn credentials(
            &self,
            cardnumber: &str,
        ) -> Result<Option<PatronCredentials>, PatronAccountError> {
            Ok((cardnumber == "0042").then(|| self.0.clone()))
        }

        fn savings(&self, _: PatronId, _: Option<Date>) -> Result<Money, PatronAccountError> {
            Ok(Money(0))
        }

        fn card_behind(
            &self,
            _: &str,
            _: SignInWith,
        ) -> Result<Option<String>, PatronAccountError> {
            Ok(None)
        }

        fn account(&self, _: PatronId) -> Result<Option<PatronAccount>, PatronAccountError> {
            Ok(None)
        }

        fn home_branch(&self, _: PatronId) -> Result<Option<BranchId>, PatronAccountError> {
            Ok(None)
        }

        fn reading_history(
            &self,
            _: PatronId,
            _: HistoryAsk,
        ) -> Result<Option<ReadingHistoryPage>, PatronAccountError> {
            Ok(None)
        }

        fn whole_reading_history(
            &self,
            _: PatronId,
            _: Option<Date>,
        ) -> Result<Option<Vec<ReadLoan>>, PatronAccountError> {
            Ok(None)
        }

        fn ended_holds(
            &self,
            _: PatronId,
            _: usize,
            _: Option<Date>,
        ) -> Result<Option<EndedHoldsPage>, PatronAccountError> {
            Ok(None)
        }

        fn forget_history(
            &self,
            _: PatronId,
            _: crate::patrons::HistoryPart,
        ) -> Result<(usize, usize), PatronAccountError> {
            Ok((0, 0))
        }

        fn own_data(&self, _: PatronId) -> Result<Option<serde_json::Value>, PatronAccountError> {
            Ok(None)
        }

        fn set_reading_history(
            &self,
            _: PatronId,
            _: ReadingHistory,
        ) -> Result<(), PatronAccountError> {
            Ok(())
        }

        fn set_due_notices(
            &self,
            _: PatronId,
            _: elzevir_domain::due_notice::DueNotices,
        ) -> Result<(), PatronAccountError> {
            Ok(())
        }

        fn set_auto_renew(&self, _: PatronId, _: bool) -> Result<(), PatronAccountError> {
            Ok(())
        }

        fn set_notice_language(
            &self,
            _: PatronId,
            _: Option<Language>,
        ) -> Result<(), PatronAccountError> {
            Ok(())
        }

        fn set_guarantor_view(
            &self,
            _: PatronId,
            _: elzevir_domain::guarantor::GuarantorView,
        ) -> Result<(), PatronAccountError> {
            Ok(())
        }

        fn note_activity(
            &self,
            _: PatronId,
            _: Activity,
            _: Date,
        ) -> Result<(), PatronAccountError> {
            Ok(())
        }

        fn count_sign_in(&self, _: PatronId, _: Date) -> Result<(), PatronAccountError> {
            Ok(())
        }

        fn upgrade_password(&self, _: PatronId, hash: String) -> Result<(), PatronAccountError> {
            self.1.lock().unwrap().push(hash);
            Ok(())
        }
    }

    fn patron(password_hash: Option<String>) -> One {
        One(
            PatronCredentials {
                id: PatronId(7),
                greeting: "Ana".to_owned(),
                password_hash,
            },
            std::sync::Mutex::default(),
        )
    }

    #[test]
    fn the_right_card_and_password_sign_in_and_nothing_else_does() {
        let ana = patron(Some(hash_password("estante-azul").unwrap()));
        let identity = log_in(&ana, " 0042 ", "estante-azul").unwrap();
        assert_eq!(
            (identity.id, identity.greeting.as_str()),
            (PatronId(7), "Ana")
        );
        for (card, password) in [("0042", "errada"), ("9999", "estante-azul")] {
            assert_eq!(
                log_in(&ana, card, password),
                Err(PatronLoginRefused::InvalidCredentials)
            );
        }
        // Without a password, the patron has no OPAC account.
        assert_eq!(
            log_in(&patron(None), "0042", ""),
            Err(PatronLoginRefused::InvalidCredentials)
        );
    }

    /// Koha 26.05 on the oracle: `bcrypt('Senha fictícia 1', '$2a$08$' . en_base64('0123456789abcdef'))`.
    const KOHA_HASH: &str = "$2a$08$KBCwKxOzLha2MUDgW0PjXeL8PLapJrHH7Qyn8x/oWtvIYu16Gx/s2";

    #[test]
    fn a_koha_password_signs_in_once_and_becomes_argon2() {
        let ana = patron(Some(KOHA_HASH.to_owned()));
        assert_eq!(
            log_in(&ana, "0042", "Senha fictícia 2"),
            Err(PatronLoginRefused::InvalidCredentials)
        );
        assert!(ana.1.lock().unwrap().is_empty());
        let identity = log_in(&ana, "0042", "Senha fictícia 1").unwrap();
        assert_eq!(identity.id, PatronId(7));
        let upgraded = ana.1.lock().unwrap().clone();
        assert_eq!(upgraded.len(), 1);
        assert!(verify_password("Senha fictícia 1", &upgraded[0]));
        // A hash that only looks like bcrypt never matches.
        assert!(!verify_koha_password("x", "$2a$08$broken"));
    }

    #[test]
    fn a_password_is_checked_against_either_hash_without_upgrading() {
        assert!(password_matches("Senha fictícia 1", KOHA_HASH));
        assert!(!password_matches("Senha fictícia 2", KOHA_HASH));
        let argon = hash_password("Senha fictícia 1").unwrap();
        assert!(password_matches("Senha fictícia 1", &argon));
        assert!(!password_matches("Senha fictícia 2", &argon));
        assert!(!password_matches("Senha fictícia 1", "not a hash"));
    }

    #[test]
    fn the_history_always_has_a_last_page_and_reads_its_order_from_the_address() {
        assert_eq!(last_history_page(0), 1);
        assert_eq!(last_history_page(1), 1);
        assert_eq!(last_history_page(HISTORY_PAGE), 1);
        assert_eq!(last_history_page(HISTORY_PAGE + 1), 2);
        for order in [
            HistoryOrder::Returned,
            HistoryOrder::Title,
            HistoryOrder::Author,
        ] {
            assert_eq!(HistoryOrder::from_code(order.code()), order);
        }
        assert_eq!(HistoryOrder::from_code("anything"), HistoryOrder::Returned);
    }
}
