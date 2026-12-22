// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

/// The recorded Koha OPAC searches and the Elzevir parameters that find the same
/// (docs/specs/catalog/advanced-search.md, items 19 and 44).
const RECORDED: [&str; 2] = [
    include_str!("../../../../tools/advanced-search-recorder/queries.tsv"),
    include_str!("../../../../tools/advanced-search-recorder/queries-b.tsv"),
];

fn pairs(parameters: &str) -> Vec<(String, String)> {
    parameters
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// Fictional codes: the location `FICI` became two places, one per branch.
fn places() -> KohaPlaces {
    let codes = |entries: &[(&str, &[i64])]| {
        entries
            .iter()
            .map(|(code, ids)| ((*code).to_owned(), ids.to_vec()))
            .collect()
    };
    KohaPlaces {
        branches: codes(&[("FICB", &[1])]),
        locations: codes(&[("FICA", &[3]), ("FICI", &[4, 9]), ("FICR", &[5])]),
        collections: codes(&[("FICX", &[6]), ("FICY", &[7])]),
        ..KohaPlaces::default()
    }
}

/// The search Elzevir reads from `parameters`, as the OPAC does.
fn read(parameters: &[(String, String)]) -> KohaSearch {
    let last = |name: &str| {
        parameters
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let mut filters = Filter::parse(
        parameters
            .iter()
            .filter(|(name, _)| name == "f")
            .filter_map(|(_, value)| value.split_once(':')),
    );
    filters.sort_by(|a, b| (a.facet, &a.value).cmp(&(b.facet, &b.value)));
    KohaSearch {
        rows: Rows::from_pairs(parameters, false),
        filters,
        years: YearRange::parse(last("year_from"), last("year_to")),
        sort: last("sort").and_then(Sort::from_name),
    }
}

#[test]
fn every_recorded_koha_search_becomes_the_elzevir_search_that_finds_the_same() {
    let mut checked = 0;
    for line in RECORDED
        .iter()
        .flat_map(|file| file.lines())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let [name, koha, ours] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("bad line {line:?}");
        };
        // A search recorded as two Koha searches has no one Koha address.
        if koha.contains(" | ") {
            continue;
        }
        // The recorder restricts "available" to the fictional branch, which the Elzevir
        // side needs not name: drop that limit before comparing.
        let koha = koha.replace("&limit=branch:FICB", "");
        let ours = ours
            .replace("{location:FICI}", "4&f=location:9")
            .replace("{location:FICA}", "3")
            .replace("{location:FICR}", "5")
            .replace("{collection:FICX}", "6")
            .replace("{collection:FICY}", "7");
        let translated = koha_search(&pairs(&koha), &places(), false);
        assert_eq!(read(&translated.pairs()), read(&pairs(&ours)), "{name}");
        checked += 1;
    }
    assert_eq!(checked, 59);
}

#[test]
fn empty_operands_are_skipped_with_their_operators_in_place() {
    // Koha's buildQuery: the operator before an operand joins it to what came before.
    let search = koha_search(
        &pairs("idx=ti&q=&op=or&idx=au&q=lima&op=not&idx=su&q=mar"),
        &places(),
        false,
    );
    assert_eq!(search.rows.first.text, "lima");
    assert_eq!(search.rows.first.field, RowField::Author);
    assert_eq!(search.rows.first.operator, Operator::And);
    assert_eq!(search.rows.later.len(), 1);
    assert_eq!(search.rows.later[0].operator, Operator::Not);
    // A plain search without an index is any field; an unknown index too.
    let plain = koha_search(&pairs("q=farol azul"), &places(), false);
    assert_eq!(plain.rows.first.field, RowField::Any);
    assert_eq!(plain.rows.first.text, "farol azul");
    let unknown = koha_search(&pairs("idx=Dewey-classification&q=869"), &places(), false);
    assert_eq!(unknown.rows.first.field, RowField::Any);
}

#[test]
fn limits_years_and_orders_without_an_equivalent_are_dropped() {
    let search = koha_search(
        &pairs(
            "q=x&limit=mc-itype,phr:BK&limit=fic:0&limit=mc-loc:NOPE&limit=aud:j&nolimit=aud:j&limit=ln,rtrn:por&sort_by=popularity_dsc",
        ),
        &places(),
        false,
    );
    assert_eq!(
        search.filters,
        [Filter {
            facet: Facet::Language,
            value: "por".to_owned()
        }]
    );
    assert_eq!(search.sort, None);
    let range = |text: &str| koha_search(&pairs(text), &places(), false).years;
    assert_eq!(
        range("limit-yr=1990-2000"),
        YearRange::parse(Some("1990"), Some("2000"))
    );
    assert_eq!(
        range("limit-yr=-2000"),
        YearRange::parse(None, Some("2000"))
    );
    assert_eq!(
        range("limit-yr=1990-"),
        YearRange::parse(Some("1990"), None)
    );
    assert_eq!(
        range("limit-yr=1990"),
        YearRange::parse(Some("1990"), Some("1990"))
    );
    // The address of Koha's next page carries the range as a limit.
    assert_eq!(
        range("limit=yr,st-numeric=1980-1990"),
        YearRange::parse(Some("1980"), Some("1990"))
    );
    assert_eq!(range("limit-yr=noventa"), None);
}

#[test]
fn staff_fields_and_orders_reach_only_the_staff() {
    let asked = pairs("idx=bc&q=0001234&sort_by=call_number_dsc");
    let public = koha_search(&asked, &places(), false);
    assert_eq!(public.rows.first.field, RowField::Any);
    assert_eq!(public.sort, None);
    let staff = koha_search(&asked, &places(), true);
    assert_eq!(staff.rows.first.field, RowField::Barcode);
    assert_eq!(staff.sort, Some(Sort::CallNumberDesc));
    for (koha, ours) in [
        ("title_za", Sort::TitleDesc),
        ("author_az", Sort::Author),
        ("pubdate_asc", Sort::DateAsc),
        ("acqdate_dsc", Sort::AcquiredDesc),
        ("relevance", Sort::Relevance),
    ] {
        let asked = pairs(&format!("q=x&sort_by={koha}"));
        assert_eq!(
            koha_search(&asked, &places(), true).sort,
            Some(ours),
            "{koha}"
        );
    }
}
