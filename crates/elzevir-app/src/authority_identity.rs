// SPDX-License-Identifier: GPL-3.0-or-later
//! The identifiers of an authority in the open datasets of names
//! (docs/specs/catalog/authority-export.md, items 31 to 35): the one address each number
//! is compared and stored by, whichever way a source writes it.

use std::borrow::Cow;

use elzevir_domain::catalog::AuthorityLinkKind;

use crate::catalog::AuthorityLink;

/// Most characters of an identifier read from an authority record.
pub const MAX_IDENTIFIER_CHARS: usize = 256;

/// A dataset whose addresses are known: its code in the MARC list of standard identifier
/// sources, the hosts and path its numbers come under, the address they are kept by, and
/// what they identify.
struct Dataset {
    code: &'static str,
    hosts: &'static [&'static str],
    path: &'static str,
    address: &'static str,
    kind: AuthorityLinkKind,
    number: fn(&str) -> Option<String>,
}

const DATASETS: &[Dataset] = &[
    Dataset {
        code: "viaf",
        hosts: &["viaf.org", "www.viaf.org"],
        path: "viaf/",
        address: "http://viaf.org/viaf/",
        kind: AuthorityLinkKind::RealWorldObject,
        number: digits,
    },
    Dataset {
        code: "wikidata",
        hosts: &["www.wikidata.org", "wikidata.org"],
        path: "entity/",
        address: "http://www.wikidata.org/entity/",
        kind: AuthorityLinkKind::RealWorldObject,
        number: wikidata,
    },
    Dataset {
        code: "isni",
        hosts: &["isni.org", "www.isni.org"],
        path: "isni/",
        address: "https://isni.org/isni/",
        kind: AuthorityLinkKind::RealWorldObject,
        number: isni,
    },
    Dataset {
        code: "orcid",
        hosts: &["orcid.org", "www.orcid.org"],
        path: "",
        address: "https://orcid.org/",
        kind: AuthorityLinkKind::RealWorldObject,
        number: orcid,
    },
    Dataset {
        code: "gnd",
        hosts: &["d-nb.info"],
        path: "gnd/",
        address: "https://d-nb.info/gnd/",
        kind: AuthorityLinkKind::AuthorityRecord,
        number: gnd,
    },
];

fn digits(number: &str) -> Option<String> {
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| number.to_owned())
}

fn wikidata(number: &str) -> Option<String> {
    let rest = number.strip_prefix(['Q', 'q'])?;
    digits(rest).map(|rest| format!("Q{rest}"))
}

fn gnd(number: &str) -> Option<String> {
    let number = number.strip_prefix("(DE-588)").unwrap_or(number);
    let valid = number
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'X'));
    (valid && number.bytes().any(|b| b.is_ascii_digit())).then(|| number.to_owned())
}

/// The sixteen characters of an ISNI or an ORCID whose check character is right
/// (ISO 7064 MOD 11-2).
fn sixteen(number: &str) -> Option<String> {
    let number = number.strip_prefix("ISNI").unwrap_or(number);
    let plain: String = number
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let (body, check) = plain.split_at_checked(15)?;
    let mut sum = 0_u32;
    for c in body.chars() {
        sum = (sum + c.to_digit(10)?) * 2 % 11;
    }
    let expected = match (12 - sum) % 11 {
        10 => "X".to_owned(),
        digit => digit.to_string(),
    };
    (check == expected).then_some(plain)
}

fn isni(number: &str) -> Option<String> {
    sixteen(number)
}

fn orcid(number: &str) -> Option<String> {
    let plain = sixteen(number)?;
    let groups: Vec<&str> = [0, 4, 8, 12]
        .into_iter()
        .filter_map(|start| plain.get(start..start + 4))
        .collect();
    Some(groups.join("-"))
}

/// The address split into its host and path, when `value` is one.
fn address(value: &str) -> Option<(&str, &str)> {
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))?;
    Some(rest.split_once('/').unwrap_or((rest, "")))
}

fn known(value: &str) -> Option<AuthorityLink> {
    let (host, path) = address(value)?;
    let dataset = DATASETS.iter().find(|d| d.hosts.contains(&host))?;
    let number = path.strip_prefix(dataset.path)?.trim_end_matches('/');
    Some(AuthorityLink {
        kind: dataset.kind,
        value: format!("{}{}", dataset.address, (dataset.number)(number)?),
    })
}

/// The one spelling an identifier is compared by: the address of a known dataset without
/// the differences of scheme, host and final slash; any other value as it is.
#[must_use]
pub fn canonical(value: &str) -> Cow<'_, str> {
    known(value).map_or(Cow::Borrowed(value), |link| Cow::Owned(link.value))
}

/// The identifier `number` is in the dataset the MARC source `code` names; `None` when
/// the dataset is not known here or the number is not one of its own.
#[must_use]
pub fn numbered(code: &str, number: &str) -> Option<AuthorityLink> {
    let dataset = DATASETS.iter().find(|d| d.code == code)?;
    Some(AuthorityLink {
        kind: dataset.kind,
        value: format!("{}{}", dataset.address, (dataset.number)(number)?),
    })
}

/// The identifier a web address is: that of a known dataset in its one spelling, or the
/// address as it is, which names the entity itself when `entity`.
#[must_use]
pub fn addressed(value: &str, entity: bool) -> Option<AuthorityLink> {
    if let Some(link) = known(value) {
        return Some(link);
    }
    let (host, _) = address(value)?;
    // An address in a known dataset with no number of its own is misspelt.
    if host.is_empty()
        || value.chars().count() > MAX_IDENTIFIER_CHARS
        || DATASETS.iter().any(|d| d.hosts.contains(&host))
        || oxrdf::NamedNode::new(value).is_err()
    {
        return None;
    }
    Some(AuthorityLink {
        kind: if entity {
            AuthorityLinkKind::RealWorldObject
        } else {
            AuthorityLinkKind::AuthorityRecord
        },
        value: value.to_owned(),
    })
}

/// The identifier a cataloguer typed: a web address, a control number with its agency
/// between parentheses, or a number only one dataset writes so (`Q…` of Wikidata, the four
/// groups of an ORCID joined by hyphens, an ISNI with its name or spaces). A bare number
/// of digits says no dataset, so it is none.
#[must_use]
pub fn typed(value: &str) -> Option<AuthorityLink> {
    let value = value.trim();
    if value.chars().count() > MAX_IDENTIFIER_CHARS || value.chars().any(char::is_control) {
        return None;
    }
    if let Some((_, path)) = address(value) {
        // The Library of Congress writes the entity itself, apart from its record, so.
        return addressed(value, path.starts_with("rwo/"));
    }
    if let Some((agency, number)) = value
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(')'))
    {
        if agency == "DE-588" {
            return numbered("gnd", number);
        }
        let (agency, number) = (agency.trim(), number.trim());
        let plain = !agency.is_empty() && !number.is_empty() && !agency.contains('(');
        return plain.then(|| AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: format!("({agency}){number}"),
        });
    }
    if let Some(link) = numbered("wikidata", value) {
        return Some(link);
    }
    let groups = |separator| {
        let groups: Vec<&str> = value.split(separator).collect();
        groups.len() == 4 && groups.iter().all(|group| group.chars().count() == 4)
    };
    if groups('-') {
        numbered("orcid", value)
    } else if groups(' ') || value.starts_with("ISNI") {
        numbered("isni", value)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_identifier_says_its_dataset() {
        for (value, expected) in [
            (
                " https://www.viaf.org/viaf/49225309/ ",
                "http://viaf.org/viaf/49225309",
            ),
            ("Q311145", "http://www.wikidata.org/entity/Q311145"),
            (
                "0000-0002-1825-0097",
                "https://orcid.org/0000-0002-1825-0097",
            ),
            (
                "0000 0001 2103 2683",
                "https://isni.org/isni/0000000121032683",
            ),
            (
                "ISNI 0000 0001 2103 2683",
                "https://isni.org/isni/0000000121032683",
            ),
            ("(DE-588)118577166", "https://d-nb.info/gnd/118577166"),
            ("(XX-Lib) 12", "(XX-Lib)12"),
            (
                "http://id.loc.gov/authorities/names/n79021164",
                "http://id.loc.gov/authorities/names/n79021164",
            ),
        ] {
            assert_eq!(
                typed(value).map(|link| link.value).as_deref(),
                Some(expected),
                "{value}"
            );
        }
        let entity = typed("http://id.loc.gov/rwo/agents/n79021164").map(|link| link.kind);
        assert_eq!(entity, Some(AuthorityLinkKind::RealWorldObject));
        for refused in [
            "",
            "49225309",
            "Machado de Assis",
            "0000-0002-1825-0098",
            "0000 0001 2103 2684",
            "http://viaf.org/viaf/abc",
            "https://",
            "()12",
            "(XX-Lib)",
        ] {
            assert_eq!(typed(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_number_is_kept_by_the_address_of_its_dataset() {
        for (code, number, expected) in [
            ("viaf", "49225309", "http://viaf.org/viaf/49225309"),
            ("wikidata", "q42", "http://www.wikidata.org/entity/Q42"),
            (
                "isni",
                "0000 0001 2103 2683",
                "https://isni.org/isni/0000000121032683",
            ),
            (
                "orcid",
                "0000-0002-1825-0097",
                "https://orcid.org/0000-0002-1825-0097",
            ),
            (
                "gnd",
                "(DE-588)118540238",
                "https://d-nb.info/gnd/118540238",
            ),
        ] {
            assert_eq!(numbered(code, number).unwrap().value, expected);
        }
    }

    #[test]
    fn a_misspelt_number_is_no_identifier() {
        for (code, number) in [
            ("viaf", "49225309x"),
            ("viaf", ""),
            ("wikidata", "42"),
            ("isni", "0000 0001 2103 2684"),
            ("orcid", "0000-0002-1825-009"),
            ("orcid", "é000-0002-1825-0097"),
            ("gnd", "abc"),
            ("another", "1"),
        ] {
            assert_eq!(numbered(code, number), None, "{code} {number}");
        }
        assert_eq!(addressed("http://viaf.org/viaf/abc", true), None);
        assert_eq!(addressed("http://example.org/a b", true), None);
        assert_eq!(addressed("49225309", true), None);
    }

    #[test]
    fn two_spellings_of_one_address_compare_equal() {
        assert_eq!(
            canonical("https://www.viaf.org/viaf/49225309/"),
            canonical("http://viaf.org/viaf/49225309")
        );
        assert_eq!(
            canonical("http://www.isni.org/isni/0000000121032683"),
            canonical("https://isni.org/isni/0000000121032683")
        );
        assert_eq!(canonical("(DLC)n 79021164"), "(DLC)n 79021164");
        assert_eq!(
            canonical("https://example.org/viaf/1"),
            "https://example.org/viaf/1"
        );
    }
}
