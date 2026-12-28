// SPDX-License-Identifier: GPL-3.0-or-later
//! What a MARC21 authority record says of a person or an organization: its places (`370`),
//! its address (`371`), what it works on (`372`), its group (`373`) and its occupation
//! (`374`) (docs/specs/catalog/authorities.md, item 85).
//!
//! Koha: `Koha::Authority::get_identifiers_and_information`

use elzevir_marc::Subfield;

use crate::author_facts::{Fact, FactKind, MAX_FACT_CHARS};

/// The facts of a field, and whether they are all it says.
pub(super) fn read(tag: [u8; 3], subfields: &[Subfield]) -> (Vec<Fact>, bool) {
    let mut facts = Vec::new();
    let codes: &[u8] = match &tag {
        b"370" => {
            facts.extend(each(FactKind::BirthPlace, b'a', subfields));
            facts.extend(each(FactKind::DeathPlace, b'b', subfields));
            b"ab"
        }
        b"371" => {
            // The street, the city, the country and the postal code are one address.
            let parts: Vec<&str> = b"abde"
                .iter()
                .flat_map(|code| values(*code, subfields))
                .collect();
            facts.extend(fact(FactKind::Address, &parts.join(", ")));
            facts.extend(each(FactKind::Email, b'm', subfields));
            facts.extend(each(FactKind::Web, b'u', subfields).map(|mut fact| {
                fact.address = web(&fact.text);
                fact
            }));
            b"abdemu"
        }
        b"372" | b"373" | b"374" => {
            let kind = match &tag {
                b"372" => FactKind::Activity,
                b"373" => FactKind::Group,
                _ => FactKind::Occupation,
            };
            let one = |code| values(code, subfields).next().map(str::to_owned);
            let address = values(b'u', subfields).find_map(web);
            facts.extend(each(kind, b'a', subfields).map(|fact| Fact {
                since: one(b's'),
                until: one(b't'),
                address: address.clone(),
                ..fact
            }));
            b"astu"
        }
        _ => return (facts, false),
    };
    let whole = !facts.is_empty() && subfields.iter().all(|s| codes.contains(&s.code));
    (facts, whole)
}

fn values(code: u8, subfields: &[Subfield]) -> impl Iterator<Item = &str> {
    subfields
        .iter()
        .filter(move |subfield| subfield.code == code)
        .filter_map(|subfield| std::str::from_utf8(&subfield.value).ok())
        .map(str::trim)
        .filter(|text| !text.is_empty() && text.chars().count() <= MAX_FACT_CHARS)
}

fn each(kind: FactKind, code: u8, subfields: &[Subfield]) -> impl Iterator<Item = Fact> {
    values(code, subfields).filter_map(move |text| fact(kind, text))
}

fn fact(kind: FactKind, text: &str) -> Option<Fact> {
    (!text.is_empty()).then(|| Fact {
        kind,
        text: text.to_owned(),
        since: None,
        until: None,
        address: None,
    })
}

/// The address of a page, when the text is one: anything else would be a link to nowhere.
fn web(text: &str) -> Option<String> {
    let page = ["https://", "http://"]
        .iter()
        .any(|scheme| text.starts_with(scheme));
    page.then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subfields(parts: &[(char, &str)]) -> Vec<Subfield> {
        parts
            .iter()
            .map(|(code, value)| Subfield {
                code: u8::try_from(*code).unwrap(),
                value: value.as_bytes().to_vec(),
            })
            .collect()
    }

    fn texts(tag: [u8; 3], parts: &[(char, &str)]) -> (Vec<(FactKind, String)>, bool) {
        let (facts, whole) = read(tag, &subfields(parts));
        let texts = facts.into_iter().map(|fact| (fact.kind, fact.text));
        (texts.collect(), whole)
    }

    #[test]
    fn each_field_says_its_facts_and_whether_that_is_all() {
        assert_eq!(
            texts(*b"370", &[('a', "Lagoa Clara"), ('b', "Porto Novo")]),
            (
                vec![
                    (FactKind::BirthPlace, "Lagoa Clara".to_owned()),
                    (FactKind::DeathPlace, "Porto Novo".to_owned())
                ],
                true
            )
        );
        // The place of residence stays in the record only.
        assert!(!texts(*b"370", &[('a', "Lagoa Clara"), ('e', "Serra Alta")]).1);
        assert_eq!(
            texts(
                *b"371",
                &[
                    ('m', "autor@example.org"),
                    ('b', "Serra Alta"),
                    ('a', "Rua das Flores, 5"),
                    ('u', "ftp://example.org"),
                ]
            ),
            (
                vec![
                    (
                        FactKind::Address,
                        "Rua das Flores, 5, Serra Alta".to_owned()
                    ),
                    (FactKind::Email, "autor@example.org".to_owned()),
                    (FactKind::Web, "ftp://example.org".to_owned())
                ],
                true
            )
        );
        assert_eq!(texts(*b"374", &[('s', "1990")]), (Vec::new(), false));
        assert_eq!(texts(*b"375", &[('a', "x")]), (Vec::new(), false));
    }

    #[test]
    fn a_period_and_an_address_go_with_each_term_of_the_field() {
        let parts = [
            ('a', "Escritora"),
            ('a', "Tradutora"),
            ('s', "1990"),
            ('t', "2005"),
            ('u', "https://example.org/escritoras"),
        ];
        let (facts, whole) = read(*b"374", &subfields(&parts));
        assert!(whole);
        assert_eq!(facts.len(), 2);
        for fact in facts {
            assert_eq!(fact.since.as_deref(), Some("1990"));
            assert_eq!(fact.until.as_deref(), Some("2005"));
            assert_eq!(
                fact.address.as_deref(),
                Some("https://example.org/escritoras")
            );
        }
        let (facts, _) = read(*b"371", &subfields(&[('u', "javascript:alert(1)")]));
        assert_eq!(facts[0].address, None);
    }
}
