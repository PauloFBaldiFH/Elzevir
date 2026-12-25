// SPDX-License-Identifier: GPL-3.0-or-later
//! Which loans are not renewed for what the Item has, as Koha answers
//! (docs/specs/circulation/renewal.md, item 9b).

use elzevir_domain::catalog::{CollectionId, PolicyId, SublocationId};
use elzevir_domain::no_renewal::{NoRenewal, RenewalItem, left_out};

fn id(code: &str) -> i64 {
    match code {
        "A" => 1,
        "B" => 2,
        "T" => 3,
        _ => 4,
    }
}

/// `null` and `~` are an Item without one; anything else, `NULL` and `'~'` too, is a code.
fn value(written: &str) -> Option<&str> {
    match written {
        "" | "null" | "~" => None,
        code => Some(code.trim_matches('\'')),
    }
}

fn condition(column: &str, written: &str) -> Option<NoRenewal> {
    let code = value(written);
    let number = || code.map_or(0, |code| code.parse().unwrap_or_default());
    Some(match column {
        "location" => NoRenewal::Location(code.map(id).map(SublocationId)),
        "ccode" => NoRenewal::Collection(code.map(id).map(CollectionId)),
        "itype" => NoRenewal::Policy(PolicyId(id(code.unwrap_or_default()))),
        "itemlost" => NoRenewal::Lost(number()),
        "damaged" => NoRenewal::Damaged(number()),
        "withdrawn" => NoRenewal::Withdrawn(number()),
        "notforloan" => NoRenewal::NotForLoan(number()),
        _ => return None,
    })
}

/// The conditions of a recorded case: `location: [A,null]` or `location:;  - A`.
fn conditions(written: &str) -> Vec<NoRenewal> {
    let mut column = "";
    let mut read = Vec::new();
    for line in written.split(';') {
        if let Some(item) = line.trim().strip_prefix('-') {
            read.extend(condition(column, item.trim()));
        } else if let Some((name, listed)) = line.split_once(':') {
            column = name;
            let listed = listed.trim().strip_prefix('[');
            let listed = listed.and_then(|listed| listed.strip_suffix(']'));
            read.extend(
                listed
                    .into_iter()
                    .flat_map(|listed| listed.split(','))
                    .filter_map(|item| condition(name, item.trim())),
            );
        }
    }
    read
}

/// Every case of `tools/koha-parity/no_renewal.pl`: the list is answered after the on-site
/// loan and before anything the limit override passes over.
#[test]
fn a_loan_is_left_out_where_koha_leaves_it_out() {
    let recorded = include_str!("data/koha-no-renewal-oracle.tsv");
    let mut cases = 0;
    let mut denied = 0;
    for line in recorded.lines().filter(|line| !line.starts_with('#')) {
        let row: Vec<&str> = line.split('\t').collect();
        let [
            rules,
            location,
            collection,
            policy,
            lost,
            damaged,
            withdrawn,
            not_for_loan,
            on_site,
            renewal,
            overridden,
        ] = row[..]
        else {
            panic!("{line}");
        };
        let place = |code: &str| (code != "-").then(|| id(code));
        let number = |written: &str| written.parse().unwrap();
        let item = RenewalItem {
            location: place(location).map(SublocationId),
            collection: place(collection).map(CollectionId),
            policy: PolicyId(id(policy)),
            lost: number(lost),
            damaged: number(damaged),
            withdrawn: number(withdrawn),
            not_for_loan: number(not_for_loan),
        };
        let expected = if on_site == "1" {
            "onsite_checkout"
        } else if left_out(&conditions(rules), &item).is_some() {
            denied += 1;
            "item_denied_renewal"
        } else {
            "yes"
        };
        assert_eq!((renewal, overridden), (expected, expected), "{line}");
        cases += 1;
    }
    assert_eq!((cases, denied), (116, 32));
}
