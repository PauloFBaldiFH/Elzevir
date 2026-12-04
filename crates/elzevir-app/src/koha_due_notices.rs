// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices before and on the due date Koha queued on a copy of the library, against
//! those the Elzevir gives on the same copy after the switch
//! (docs/specs/circulation/due-notices.md, items 18 to 20). Only Koha's numbers and codes.

use std::collections::BTreeMap;

use elzevir_domain::due_notice::DueNoticeKind;
use serde::{Deserialize, Serialize};

/// Koha's letter of a notice.
///
/// Koha: `misc/cronjobs/advance_notices.pl`, letters `PREDUE`, `PREDUEDGST`, `DUE` and
/// `DUEDGST`.
#[must_use]
pub const fn letter_code(kind: DueNoticeKind, digest: bool) -> &'static str {
    match (kind, digest) {
        (DueNoticeKind::Advance, false) => "PREDUE",
        (DueNoticeKind::Advance, true) => "PREDUEDGST",
        (DueNoticeKind::Due, false) => "DUE",
        (DueNoticeKind::Due, true) => "DUEDGST",
    }
}

/// One e-mail notice, by Koha's numbers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KohaDueNotice {
    /// The patron.
    pub borrowernumber: u64,
    /// `PREDUE`, `PREDUEDGST`, `DUE` or `DUEDGST`.
    pub letter_code: String,
    /// The branch of the letter: the loan's for one loan, the patron's home for a digest.
    pub branchcode: String,
    /// The Items, by `itemnumber`, in ascending order.
    pub itemnumbers: Vec<u64>,
    /// `email` or `sms` (the Elzevir's mobile transport); `email` in recordings made
    /// before message preferences.
    #[serde(default = "by_email")]
    pub message_transport_type: String,
}

fn by_email() -> String {
    "email".to_owned()
}

/// What `tools/koha-parity/due_notices.py` records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaDueNoticeList {
    /// The day of Koha's run, `YYYY-MM-DD`.
    pub day: String,
    /// The notices by e-mail and SMS Koha queued that day.
    pub notices: Vec<KohaDueNotice>,
    /// Notices by another transport (phone, print), which the Elzevir does not queue;
    /// counted only.
    #[serde(default, alias = "not_by_email")]
    pub not_compared: usize,
}

/// How one notice compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DueNoticeCheck {
    /// Both queued it, from the same branch.
    Same(KohaDueNotice),
    /// Both queued it for the patron, letter and Items, from other branches.
    Differs {
        /// Koha's.
        koha: KohaDueNotice,
        /// The Elzevir's.
        elzevir: KohaDueNotice,
    },
    /// Only Koha queued it.
    OnlyKoha(KohaDueNotice),
    /// Only the Elzevir queued it.
    OnlyElzevir(KohaDueNotice),
}

impl DueNoticeCheck {
    /// Whether both sides agree.
    #[must_use]
    pub const fn agrees(&self) -> bool {
        matches!(self, Self::Same(_))
    }
}

/// Pairs the notices by patron, letter, transport and Items; a notice queued twice on one side pairs
/// with as many on the other.
#[must_use]
pub fn compare_due_notices(
    koha: &[KohaDueNotice],
    elzevir: &[KohaDueNotice],
) -> Vec<DueNoticeCheck> {
    type Key = (u64, String, String, Vec<u64>);
    let key = |notice: &KohaDueNotice| -> Key {
        let mut items = notice.itemnumbers.clone();
        items.sort_unstable();
        (
            notice.borrowernumber,
            notice.letter_code.clone(),
            notice.message_transport_type.clone(),
            items,
        )
    };
    let mut sides: BTreeMap<Key, (Vec<KohaDueNotice>, Vec<KohaDueNotice>)> = BTreeMap::new();
    for notice in koha {
        sides.entry(key(notice)).or_default().0.push(notice.clone());
    }
    for notice in elzevir {
        sides.entry(key(notice)).or_default().1.push(notice.clone());
    }
    let mut checks = Vec::new();
    for (mut ours_koha, mut ours) in sides.into_values() {
        ours_koha.sort();
        ours.sort();
        let mut ours = ours.into_iter();
        for notice in ours_koha {
            checks.push(match ours.next() {
                Some(elzevir) if elzevir.branchcode == notice.branchcode => {
                    DueNoticeCheck::Same(notice)
                }
                Some(elzevir) => DueNoticeCheck::Differs {
                    koha: notice,
                    elzevir,
                },
                None => DueNoticeCheck::OnlyKoha(notice),
            });
        }
        checks.extend(ours.map(DueNoticeCheck::OnlyElzevir));
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(borrowernumber: u64, letter: &str, branch: &str, items: &[u64]) -> KohaDueNotice {
        KohaDueNotice {
            borrowernumber,
            letter_code: letter.to_owned(),
            branchcode: branch.to_owned(),
            itemnumbers: items.to_vec(),
            message_transport_type: "email".to_owned(),
        }
    }

    #[test]
    fn each_transport_is_its_own_notice() {
        let sms = |notice: KohaDueNotice| KohaDueNotice {
            message_transport_type: "sms".to_owned(),
            ..notice
        };
        let koha = [
            notice(4, "PREDUE", "MAIN", &[12]),
            sms(notice(4, "PREDUE", "MAIN", &[12])),
            sms(notice(7, "DUE", "MAIN", &[15])),
        ];
        let elzevir = [
            sms(notice(4, "PREDUE", "MAIN", &[12])),
            notice(4, "PREDUE", "MAIN", &[12]),
            notice(7, "DUE", "MAIN", &[15]),
        ];
        let checks = compare_due_notices(&koha, &elzevir);
        assert_eq!(checks.iter().filter(|check| check.agrees()).count(), 2);
        assert!(checks.contains(&DueNoticeCheck::OnlyKoha(sms(notice(
            7,
            "DUE",
            "MAIN",
            &[15]
        )))));
        assert!(checks.contains(&DueNoticeCheck::OnlyElzevir(notice(
            7,
            "DUE",
            "MAIN",
            &[15]
        ))));
        // A recording made before message preferences reads as e-mail.
        let old: KohaDueNoticeList = serde_json::from_str(
            r#"{"day":"2026-12-03","notices":[{"borrowernumber":1,"letter_code":"DUE",
               "branchcode":"MAIN","itemnumbers":[2]}],"not_by_email":1}"#,
        )
        .unwrap();
        assert_eq!(old.notices[0].message_transport_type, "email");
        assert_eq!(old.not_compared, 1);
    }

    #[test]
    fn notices_pair_by_patron_letter_and_items() {
        let koha = [
            notice(1, "PREDUE", "MAIN", &[4]),
            notice(1, "PREDUE", "MAIN", &[5]),
            notice(2, "DUEDGST", "MAIN", &[8, 9]),
            notice(3, "DUE", "EAST", &[10]),
        ];
        let elzevir = [
            notice(2, "DUEDGST", "MAIN", &[9, 8]),
            notice(1, "PREDUE", "MAIN", &[4]),
            notice(3, "DUE", "MAIN", &[10]),
            notice(1, "PREDUEDGST", "MAIN", &[5]),
        ];
        let checks = compare_due_notices(&koha, &elzevir);
        assert_eq!(checks.iter().filter(|check| check.agrees()).count(), 2);
        assert!(checks.contains(&DueNoticeCheck::OnlyKoha(notice(1, "PREDUE", "MAIN", &[5]))));
        assert!(checks.contains(&DueNoticeCheck::OnlyElzevir(notice(
            1,
            "PREDUEDGST",
            "MAIN",
            &[5]
        ))));
        assert!(checks.contains(&DueNoticeCheck::Differs {
            koha: notice(3, "DUE", "EAST", &[10]),
            elzevir: notice(3, "DUE", "MAIN", &[10]),
        }));
    }

    #[test]
    fn the_letters_follow_kind_and_digest() {
        assert_eq!(letter_code(DueNoticeKind::Advance, false), "PREDUE");
        assert_eq!(letter_code(DueNoticeKind::Advance, true), "PREDUEDGST");
        assert_eq!(letter_code(DueNoticeKind::Due, false), "DUE");
        assert_eq!(letter_code(DueNoticeKind::Due, true), "DUEDGST");
    }
}
