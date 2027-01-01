// SPDX-License-Identifier: GPL-3.0-or-later
//! The permissions the switch gives to Koha's staff, against what Koha's own
//! `C4::Auth::haspermission` answered on the oracle for the same flags and sub-permissions
//! (docs/specs/operations/staff-profiles.md, items 17 and 48; recorded by
//! `tools/koha-parity/staff_permissions.pl`).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::koha_migration::koha_permissions;
use elzevir_app::staff::Permission;

const RECORDED: &str = include_str!("data/koha-staff-permissions-oracle.tsv");

/// The Koha pages of each permission: it is given when Koha answers yes to every page of
/// one of its lines.
const PAGES: &[(Permission, &[&[&str]])] = &[
    (
        Permission::OperateDesk,
        &[&["1:circulate_remaining_permissions"]],
    ),
    (
        Permission::CirculationBackOffice,
        &[&["1:circulate_remaining_permissions"]],
    ),
    (
        Permission::ManageRestrictions,
        &[&["1:manage_restrictions"]],
    ),
    (
        Permission::DeskException,
        &[
            &["1:circulate_remaining_permissions"],
            &["1:force_checkout"],
            &["1:override_renewals"],
        ],
    ),
    // With `SpecifyDueDate` on, as the switch reads it below (item 41).
    (
        Permission::ChooseDueDate,
        &[&["1:circulate_remaining_permissions"]],
    ),
    (
        Permission::ReceivePayments,
        &[&["10:remaining_permissions", "4:edit_borrowers"]],
    ),
    (
        Permission::WriteOff,
        &[&["10:writeoff", "4:edit_borrowers"]],
    ),
    (
        Permission::SeePatrons,
        &[&["4:list_borrowers"], &["4:edit_borrowers"]],
    ),
    (Permission::EditPatrons, &[&["4:edit_borrowers"]]),
    (Permission::MergePatrons, &[&["4:merge_borrowers"]]),
    (
        Permission::AnonymizePatrons,
        &[&["4:delete_borrowers", "13:delete_anonymize_patrons"]],
    ),
    (
        Permission::PatronPrivacy,
        &[&["4:view_checkout_history", "4:view_holds_history"]],
    ),
    (
        Permission::System,
        &[&["3:parameters_remaining_permissions"]],
    ),
    (
        Permission::CirculationPolicy,
        &[&[
            "3:manage_circ_rules",
            "3:manage_transfers",
            "13:edit_calendar",
        ]],
    ),
    (
        Permission::MoneyPolicy,
        &[&["3:manage_circ_rules", "3:manage_sysprefs"]],
    ),
    (
        Permission::NoticesPolicy,
        &[&["13:edit_notices", "13:edit_notice_status_triggers"]],
    ),
    (
        Permission::CatalogPolicy,
        &[&["3:manage_sysprefs", "3:manage_classifications"]],
    ),
    (Permission::PrivacyPolicy, &[&["3:manage_sysprefs"]]),
    (Permission::OpacAppearance, &[&["3:manage_sysprefs"]]),
    (Permission::OpacStyle, &[&["3:manage_sysprefs"]]),
];

/// The answers of one case, by page.
type Answers<'a> = BTreeMap<&'a str, bool>;

#[test]
fn an_account_gets_what_koha_allowed_and_nothing_else() {
    let mut cases: BTreeMap<(u64, &str), Answers<'_>> = BTreeMap::new();
    for line in RECORDED.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [flags, granted, page, answer] = fields[..] else {
            panic!("malformed line: {line}");
        };
        cases
            .entry((flags.parse().unwrap(), granted))
            .or_default()
            .insert(page, answer == "1");
    }
    assert_eq!(cases.len(), 37, "the recording has every case");
    let mut given = BTreeSet::new();
    for ((flags, granted), answers) in &cases {
        let subs: BTreeSet<(u32, String)> = granted
            .split(',')
            .filter(|code| *code != "-")
            .map(|code| {
                let (bit, name) = code.split_once(':').unwrap();
                (bit.parse().unwrap(), name.to_owned())
            })
            .collect();
        let ours = koha_permissions(*flags, &subs, true);
        for (permission, ways) in PAGES {
            let koha = ways
                .iter()
                .any(|pages| pages.iter().all(|page| *answers.get(page).unwrap()));
            assert_eq!(
                ours.contains(permission),
                koha,
                "{} with flags {flags} and {granted}",
                permission.as_str()
            );
            if koha {
                given.insert(*permission);
            }
        }
    }
    // Every permission is given in some case, so no line of the table is idle.
    assert_eq!(given.len(), PAGES.len());
}
