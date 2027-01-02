// SPDX-License-Identifier: GPL-3.0-or-later
//! The administrative metadata of the description (docs/specs/catalog/complete-bibframe.md,
//! item 29, part 5e), after the Library of Congress conversions (`marc2bibframe2`:
//! `main.xsl`, `ConvSpec-001-007.xsl` and `ConvSpec-010-048.xsl`; `bibframe2marc`:
//! `01-001-008.xml` and `02-010-048.xml`).
//!
//! One `bf:AdminMetadata` of the Instance gathers what MARC spreads over the Leader, the
//! control fields and `040`: the record status (Leader/05), the description conventions
//! (Leader/18 and `040 $e`), the control number (`001`) and
//! who assigned it (`003`), the creation date (`008/00-05`), the date of the last change
//! (`005`), and the cataloguing source (`040`).

use elzevir_data::vocabulary;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{Description, Resource, Statement, Value};
use jiff::civil::Date;

use super::{Marc, text};
use crate::host_editing::numbered;
use crate::hosts::{ControlNumber, own_control_number};

/// The statements of the Instance: one `bf:adminMetadata`, or none when the record has
/// nothing of it but the status.
pub(super) fn of_instance(marc: &Marc<'_>) -> Vec<Statement> {
    let mut statements = Vec::new();
    let status = char::from(marc.leader_byte(5)).to_string();
    if known("mstatus", &status) {
        statements.push(concept("status", "mstatus", &status));
    }
    statements.extend(leader_conventions(marc));
    if let Some(number) = control_text(marc, *b"001") {
        let mut local = Vec::new();
        if let Some(assigner) = control_text(marc, *b"003") {
            local.push(agent("assigner", assigner));
        }
        statements.push(resource("identifiedBy", "Local", Some(number), local));
    }
    if let Some(field) = marc.first(b"040") {
        statements.extend(
            field
                .values(b'a')
                .filter_map(text::trimmed)
                .map(|a| agent("assigner", a)),
        );
        statements.extend(
            field
                .values(b'b')
                .filter_map(text::trimmed)
                .map(|b| resource("descriptionLanguage", "Language", None, vec![code(b)])),
        );
        statements.extend(
            field
                .values(b'd')
                .filter_map(text::trimmed)
                .map(|d| agent("descriptionModifier", d)),
        );
        statements.extend(field.values(b'e').filter_map(text::trimmed).map(|e| {
            if known("descriptionConventions", &e) {
                concept("descriptionConventions", "descriptionConventions", &e)
            } else {
                resource(
                    "descriptionConventions",
                    "DescriptionConventions",
                    None,
                    vec![code(e)],
                )
            }
        }));
    }
    if let Some(date) = marc.control(*b"008").and_then(creation_date) {
        statements.push(literal("creationDate", date));
    }
    if let Some(date) = marc.control(*b"005").and_then(change_date) {
        statements.push(literal("changeDate", date));
    }
    // The Leader always has a status; alone it describes nothing.
    if statements.iter().all(|s| s.property == "status") {
        return Vec::new();
    }
    vec![resource("adminMetadata", "AdminMetadata", None, statements)]
}

/// Says in the administrative metadata of a record made here who made it: `code`, in `040`
/// and, when the record has a control number, in `003`
/// (docs/specs/catalog/authority-export.md, item 4a). What the record already says stays.
pub fn sign(description: &mut Description, code: &str) {
    let maker = || agent("assigner", code.to_owned());
    let own = description
        .statements
        .iter_mut()
        .find_map(|statement| match &mut statement.value {
            Value::Resource(admin) if statement.property == "adminMetadata" => Some(admin),
            _ => None,
        });
    let Some(admin) = own else {
        let admin = resource("adminMetadata", "AdminMetadata", None, vec![maker()]);
        description.statements.push(admin);
        return;
    };
    let signed = |statements: &[Statement]| statements.iter().any(|s| s.property == "assigner");
    for statement in &mut admin.statements {
        if let Value::Resource(number) = &mut statement.value
            && statement.property == "identifiedBy"
            && number.class == "Local"
            && !signed(&number.statements)
        {
            number.statements.push(maker());
        }
    }
    if !signed(&admin.statements) {
        admin.statements.push(maker());
    }
}

/// Says in the administrative metadata of a record made here the day it was made, which goes
/// in `008/00-05` (docs/specs/catalog/authority-export.md, item 4c). A day the record already
/// says stays.
pub fn entered(description: &mut Description, day: Date) {
    let made = || literal("creationDate", day.to_string());
    let own = description
        .statements
        .iter_mut()
        .find_map(|statement| match &mut statement.value {
            Value::Resource(admin) if statement.property == "adminMetadata" => Some(admin),
            _ => None,
        });
    match own {
        None => {
            let admin = resource("adminMetadata", "AdminMetadata", None, vec![made()]);
            description.statements.push(admin);
        }
        Some(admin)
            if admin
                .statements
                .iter()
                .any(|s| s.property == "creationDate") => {}
        Some(admin) => admin.statements.push(made()),
    }
}

/// Gives the description of a record with no control number the library's own: `record`, its
/// number here, under `code` (`001` and `003`). What a record already says stays
/// (docs/specs/catalog/authority-export.md, item 4b).
///
/// Koha: `autoControlNumber`, which writes the `biblionumber` in `001` as it saves.
pub fn number(description: &mut Description, record: InstanceId, code: &str) {
    if own_control_number(&description.statements).is_some() {
        return;
    }
    let own = ControlNumber {
        number: record.0.to_string(),
        agency: Some(code.to_owned()),
    };
    description.statements = numbered(std::mem::take(&mut description.statements), &own);
}

/// The conventions Leader/18 names, as `ConvSpec-LDR.xsl` reads them: `a` AACR 2, `c` and
/// `i` ISBD. Like the LC conversion, a record whose `040 $e` says RDA and whose Leader says
/// AACR 2 gets none from the Leader: the `040` is the newer word.
pub(super) fn leader_conventions(marc: &Marc<'_>) -> Option<Statement> {
    let code = match marc.leader_byte(18) {
        b'a' => "aacr",
        b'c' | b'i' => "isbd",
        _ => return None,
    };
    let rda = marc.first(b"040").is_some_and(|field| {
        field
            .values(b'e')
            .any(|e| text::trimmed(e).as_deref() == Some("rda"))
    });
    if rda && code == "aacr" {
        return None;
    }
    Some(concept(
        "descriptionConventions",
        "descriptionConventions",
        code,
    ))
}

/// Whether a convention is one Leader/18 says, which `040 $e` leaves out.
pub(super) fn in_leader(code: &str) -> bool {
    matches!(code, "aacr" | "isbd")
}

fn control_text(marc: &Marc<'_>, tag: [u8; 3]) -> Option<String> {
    marc.control(tag).and_then(text::trimmed)
}

/// `008/00-05`, `yymmdd`, as `yyyy-mm-dd`; a year below 65 is in this century, as in the
/// LC conversion.
pub(super) fn creation_date(fixed: &[u8]) -> Option<String> {
    let digits = std::str::from_utf8(fixed.get(..6)?).ok()?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: u8 = digits.get(..2)?.parse().ok()?;
    let century = if year < 65 { "20" } else { "19" };
    Some(format!(
        "{century}{}-{}-{}",
        digits.get(..2)?,
        digits.get(2..4)?,
        digits.get(4..6)?
    ))
}

/// `005`, `yyyymmddhhmmss.f`, as `yyyy-mm-ddThh:mm:ss`; `None` for an empty date.
pub(super) fn change_date(value: &[u8]) -> Option<String> {
    let digits = std::str::from_utf8(value.get(..14)?).ok()?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) || digits.starts_with("0000") {
        return None;
    }
    Some(format!(
        "{}-{}-{}T{}:{}:{}",
        digits.get(..4)?,
        digits.get(4..6)?,
        digits.get(6..8)?,
        digits.get(8..10)?,
        digits.get(10..12)?,
        digits.get(12..14)?
    ))
}

fn known(scheme: &str, code: &str) -> bool {
    vocabulary::scheme(scheme).is_some_and(|s| s.concept(code).is_some())
}

fn agent(property: &str, code_text: String) -> Statement {
    resource(property, "Agent", None, vec![code(code_text)])
}

fn code(text: String) -> Statement {
    literal("code", text)
}

fn concept(property: &str, scheme: &str, code: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        },
    }
}

fn resource(
    property: &str,
    class: &str,
    label: Option<String>,
    statements: Vec<Statement>,
) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Resource(Resource {
            class: class.to_owned(),
            label,
            statements,
        }),
    }
}

fn literal(property: &str, text: String) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text,
            language: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use elzevir_marc::{Field, Record, Subfield, Tag};

    use super::*;

    #[test]
    fn leader_control_fields_and_040_become_one_admin_metadata() {
        let control = |tag: [u8; 3], value: &str| Field::Control {
            tag: Tag::new(tag),
            value: value.as_bytes().to_vec(),
        };
        let record = Record {
            leader: *b"00000cam a2200000 i 4500",
            fields: vec![
                control(*b"001", "153256"),
                control(*b"003", "BR-RjBN"),
                control(*b"005", "20260823192913.0"),
                control(*b"008", "250321s1995    bl            000 0 por d"),
                Field::Data {
                    tag: Tag::new(*b"040"),
                    indicators: *b"  ",
                    subfields: [
                        (b'a', "BR-X"),
                        (b'b', "por"),
                        (b'c', "BR-X"),
                        (b'd', "BR-Y"),
                        (b'e', "aacr2"),
                        (b'e', "rda"),
                    ]
                    .iter()
                    .map(|(code, value)| Subfield {
                        code: *code,
                        value: value.as_bytes().to_vec(),
                    })
                    .collect(),
                },
            ],
        };
        let statements = of_instance(&Marc(&record));
        let [
            Statement {
                value: Value::Resource(admin),
                ..
            },
        ] = statements.as_slice()
        else {
            panic!("one bf:adminMetadata");
        };
        let properties: Vec<&str> = admin
            .statements
            .iter()
            .map(|s| s.property.as_str())
            .collect();
        assert_eq!(
            properties,
            [
                "status",
                "descriptionConventions",
                "identifiedBy",
                "assigner",
                "descriptionLanguage",
                "descriptionModifier",
                "descriptionConventions",
                "descriptionConventions",
                "creationDate",
                "changeDate"
            ]
        );
        // Leader/18 `i`: ISBD, beside the RDA of `040 $e`.
        assert!(
            matches!(&admin.statements[1].value, Value::Concept { code, .. } if code == "isbd")
        );
        assert!(
            matches!(&admin.statements[6].value, Value::Resource(r) if r.class == "DescriptionConventions")
        );
        assert!(matches!(&admin.statements[7].value, Value::Concept { code, .. } if code == "rda"));
        assert_eq!(
            admin.statements[8],
            literal("creationDate", "2025-03-21".to_owned())
        );
        assert_eq!(
            admin.statements[9],
            literal("changeDate", "2026-08-23T19:29:13".to_owned())
        );
        assert_eq!(creation_date(b"991231"), Some("1999-12-31".to_owned()));
        assert_eq!(change_date(b"00000000000000.0"), None);
    }

    #[test]
    fn a_record_made_here_is_signed_once_and_keeps_what_it_says() {
        let codes = |description: &Description| {
            let Some(Value::Resource(admin)) = description.statements.last().map(|s| &s.value)
            else {
                panic!("no administrative metadata: {description:?}");
            };
            let made = admin.statements.iter().filter(|s| s.property == "assigner");
            let number = admin.statements.iter().find_map(|s| match &s.value {
                Value::Resource(number) if number.class == "Local" => Some(number.clone()),
                _ => None,
            });
            (
                made.cloned().collect::<Vec<_>>(),
                number.map(|number| number.statements),
            )
        };
        let mut description = Description::default();
        sign(&mut description, "XX-Fic");
        sign(&mut description, "XX-Fic");
        let own = agent("assigner", "XX-Fic".to_owned());
        assert_eq!(codes(&description), (vec![own.clone()], None));

        let numbered = |assigner: Vec<Statement>, more: Vec<Statement>| {
            let number = resource("identifiedBy", "Local", Some("7".to_owned()), assigner);
            let mut said = vec![number];
            said.extend(more);
            Description {
                statements: vec![resource("adminMetadata", "AdminMetadata", None, said)],
                ..Description::default()
            }
        };
        let mut description = numbered(Vec::new(), Vec::new());
        sign(&mut description, "XX-Fic");
        assert_eq!(
            codes(&description),
            (vec![own.clone()], Some(vec![own.clone()]))
        );
        let other = agent("assigner", "DLC".to_owned());
        let mut description = numbered(vec![other.clone()], vec![other.clone()]);
        sign(&mut description, "XX-Fic");
        assert_eq!(
            codes(&description),
            (vec![other.clone()], Some(vec![other]))
        );
    }
}
