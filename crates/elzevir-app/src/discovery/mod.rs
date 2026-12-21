// SPDX-License-Identifier: GPL-3.0-or-later
//! Guided public discovery through explicit filters or remembered words.
//! See docs/specs/catalog/guided-discovery.md.
pub mod clues;

use crate::advanced_search::{MAX_ROWS, Mode, Operator, Row, RowField, Rows};
use crate::editing::{IssnReview, review_issn};
use crate::opac::MAX_QUERY_CHARS;
use crate::search::{YEARS, YearRange};

/// Conditions to inspect before opening an ordinary advanced search.
#[derive(Debug, PartialEq, Eq)]
pub struct Discovery {
    /// One public field with optional alternatives, then required or excluded fields.
    pub rows: Rows,
    /// Inclusive publication years, if requested.
    pub years: Option<YearRange>,
}

/// Interpret a complete request, refusing any unsupported or ambiguous clause.
/// Quotes delimit field values. They do not change the catalog's match mode.
#[must_use]
pub fn interpret(text: &str) -> Option<Discovery> {
    if text.len() > 2048 || text.chars().count() > 512 || text.chars().any(char::is_control) {
        return None;
    }
    let mut rest = text.trim();
    let mut identifier_marker = None;
    let mut rows: Vec<Row> = Vec::new();
    while let Some(start) = rest.find(['"', '“']) {
        let (prefix, quoted) = rest.split_at(start);
        let (field, mode, operator) = condition(&prefix.to_lowercase(), &rows)?;
        // The OPAC would silently drop any row beyond its public limit.
        if rows.len() >= MAX_ROWS {
            return None;
        }
        let (value, tail) = if let Some(open) = quoted.strip_prefix('“') {
            open.split_once('”')?
        } else {
            quoted.strip_prefix('"')?.split_once('"')?
        };
        let value = value.trim();
        if value.contains(['"', '“', '”']) || value.chars().count() > MAX_QUERY_CHARS {
            return None;
        }
        if operator == Operator::Or && rows.iter().any(|row| row.text == value) {
            return None;
        }
        // The public analyzer drops tokens of 40 UTF-8 bytes or more before
        // folding. Refuse the whole request instead of losing a required word.
        if mode == Mode::Approximate
            && value
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word.len() >= 40)
        {
            return None;
        }
        // Only the final star has a wildcard meaning in a public classification row.
        if field == RowField::CallNumber && value.contains(['*', '?']) {
            return None;
        }
        if field == RowField::Classification
            && value
                .strip_suffix('*')
                .unwrap_or(value)
                .contains(['*', '?'])
        {
            return None;
        }
        if field == RowField::Identifier {
            // Only one identifier group is allowed. Bare alternatives inherit its
            // marker because the public row no longer distinguishes ISBN from ISSN.
            let marker = identifier_marker.get_or_insert(prefix.split_whitespace().next_back()?);
            if marker.eq_ignore_ascii_case("issn") {
                // The index strips ASCII spaces and hyphens only. The review also
                // accepts other whitespace and empty input in the editing form.
                if value.is_empty() || !value.is_ascii() || review_issn(value) != IssnReview::Clear
                {
                    return None;
                }
            } else {
                // Keep the original length for the public identifier search.
                elzevir_domain::capture::capture_isbn(value)?;
            }
        }
        // A quoted year is ambiguous here. Never turn it into a place filter.
        if field == RowField::Place && !value.chars().any(char::is_alphabetic) {
            return None;
        }
        let row = Row {
            field,
            text: value.to_owned(),
            operator,
            mode,
        };
        if !row.has_text() || (!tail.is_empty() && !tail.starts_with(char::is_whitespace)) {
            return None;
        }
        rows.push(row);
        rest = tail.trim_start();
    }
    let mut rows = rows.into_iter();
    let first = rows.next()?;
    let years = if rest.is_empty() {
        None
    } else {
        Some(period(&rest.to_lowercase())?)
    };
    Some(Discovery {
        rows: Rows {
            first,
            later: rows.collect(),
        },
        years,
    })
}

fn condition(prefix: &str, rows: &[Row]) -> Option<(RowField, Mode, Operator)> {
    let words: Vec<_> = prefix.split_whitespace().collect();
    let first = rows.is_empty();
    let (operator, name) = match words.as_slice() {
        // The OPAC joins each row to everything above it. A later OR could
        // bypass a required field or an exclusion, so only extend the first group.
        ["or" | "ou"] => {
            let initial = rows.first()?;
            return rows
                .iter()
                .all(|row| row.field == initial.field)
                .then_some((initial.field, initial.mode, Operator::Or));
        }
        ["find", "works", rest @ ..]
        | ["buscar", "obras", rest @ ..]
        | ["find" | "works" | "buscar" | "obras", rest @ ..]
            if first =>
        {
            (Operator::And, rest)
        }
        ["except" | "exceto", rest @ ..]
        | ["and", "not", rest @ ..]
        | ["e", "não" | "nao", rest @ ..]
            if !first =>
        {
            (Operator::Not, rest)
        }
        ["and" | "e", rest @ ..] if !first => (Operator::And, rest),
        rest => (Operator::And, rest),
    };
    let (field, mode) = field_mode(name)?;
    (!rows.iter().any(|row| row.field == field)).then_some((field, mode, operator))
}

fn field_mode(name: &[&str]) -> Option<(RowField, Mode)> {
    match name {
        ["approximate", "title"]
        | ["with", "approximate", "title"]
        | ["título" | "titulo", "aproximado"]
        | ["com", "título" | "titulo", "aproximado"] => Some((RowField::Title, Mode::Approximate)),
        ["approximate", "author" | "contributor"] | ["autor" | "colaborador", "aproximado"] => {
            Some((RowField::Author, Mode::Approximate))
        }
        ["approximate", "subject"] | ["assunto", "aproximado"] => {
            Some((RowField::Subject, Mode::Approximate))
        }
        ["titled", "exactly"]
        | ["with", "exact", "title"]
        | ["com", "título" | "titulo", "exato"] => Some((RowField::Title, Mode::Exact)),
        ["exact", "author" | "contributor"] | ["autor" | "colaborador", "exato"] => {
            Some((RowField::Author, Mode::Exact))
        }
        ["exact", "person"] | ["pessoa", "exata"] => Some((RowField::Person, Mode::Exact)),
        ["exact", "organization"]
        | [
            "organização" | "organizacao" | "instituição" | "instituicao",
            "exata",
        ] => Some((RowField::Organization, Mode::Exact)),
        ["exact", "event" | "meeting"] | ["evento", "exato"] => {
            Some((RowField::Meeting, Mode::Exact))
        }
        ["exact", "subject"] | ["assunto", "exato"] => Some((RowField::Subject, Mode::Exact)),
        ["exact", "series"] | ["série" | "serie", "exata"] => {
            Some((RowField::Series, Mode::Exact))
        }
        ["exact", "publisher"] | ["editora", "exata"] => Some((RowField::Publisher, Mode::Exact)),
        ["exact", "place", "of", "publication"]
        | ["local", "de", "publicação" | "publicacao", "exato"] => {
            Some((RowField::Place, Mode::Exact))
        }
        ["whose", "title", "starts", "with"]
        | [
            "com",
            "título" | "titulo",
            "que",
            "começa" | "comeca",
            "com",
        ]
        | ["com", "título" | "titulo", "começando" | "comecando", "com"] => {
            Some((RowField::Title, Mode::Start))
        }
        ["whose", "title", "contains", "the", "phrase"]
        | [
            "com",
            "título" | "titulo",
            "que",
            "contém" | "contem",
            "a",
            "frase",
        ]
        | ["com", "título" | "titulo", "contendo", "a", "frase"] => {
            Some((RowField::Title, Mode::Phrase))
        }
        _ => Some((word_field(name)?, Mode::All)),
    }
}

fn word_field(name: &[&str]) -> Option<RowField> {
    match name {
        ["titled"] | ["com", "título" | "titulo"] => Some(RowField::Title),
        ["by" | "por" | "de"] => Some(RowField::Author),
        // The public Notes field always includes summaries. Never promise either alone.
        ["in", "notes"]
        | ["in", "summary", "or", "notes"]
        | ["nas", "notas"]
        | ["no", "resumo", "ou", "nas", "notas"] => Some(RowField::Note),
        ["call", "number"]
        | ["with", "call", "number"]
        | ["número" | "numero", "de", "chamada"]
        | ["com", "número" | "numero", "de", "chamada"] => Some(RowField::CallNumber),
        ["classification" | "classificação" | "classificacao"]
        | ["with", "classification"]
        | ["com", "classificação" | "classificacao"] => Some(RowField::Classification),
        ["isbn" | "issn"] | ["with" | "com", "isbn" | "issn"] => Some(RowField::Identifier),
        ["about" | "sobre"] => Some(RowField::Subject),
        ["person" | "pessoa"]
        | ["person", "or", "family"]
        | ["pessoa", "ou", "família" | "familia"] => Some(RowField::Person),
        ["organization" | "instituição" | "instituicao" | "organização" | "organizacao"] => {
            Some(RowField::Organization)
        }
        ["event" | "meeting" | "evento"] => Some(RowField::Meeting),
        ["publisher" | "editora"]
        | ["da", "editora"]
        | ["published", "by"]
        | ["publicadas", "por" | "pela"] => Some(RowField::Publisher),
        ["published", "in"]
        | ["publicadas", "em"]
        | ["place", "of", "publication"]
        | ["local", "de", "publicação" | "publicacao"] => Some(RowField::Place),
        // The public filter searches titles. Host record numbers belong to staff search.
        ["host", "title" | "item"]
        | ["in", "the", "host"]
        | ["obra", "principal"]
        | ["na", "obra", "principal"]
        | ["título" | "titulo", "da", "obra", "principal"] => Some(RowField::HostItem),
        ["series" | "série" | "serie"] | ["in", "the", "series"] | ["na", "série" | "serie"] => {
            Some(RowField::Series)
        }
        _ => None,
    }
}

// Check the original year before shifting a strict bound into the inclusive OPAC range.
fn bound(text: &str, offset: i16) -> Option<u16> {
    let year = YearRange::parse(Some(text), None)?.from?;
    let included = year.checked_add_signed(offset)?;
    YEARS.contains(&included).then_some(included)
}

fn decade(start: &str) -> Option<YearRange> {
    // Never round an arbitrary publication year down to a decade.
    if !start.ends_with('0') {
        return None;
    }
    Some(YearRange {
        from: Some(bound(start, 0)?),
        to: Some(bound(start, 9)?),
    })
}

// A proposal cannot swap reversed bounds or drop a malformed endpoint.
fn interval(start: u16, end: u16) -> Option<YearRange> {
    (start <= end).then_some(YearRange {
        from: Some(start),
        to: Some(end),
    })
}

fn period(suffix: &str) -> Option<YearRange> {
    let words: Vec<_> = suffix.split_whitespace().collect();
    let (from, to) = match words.as_slice() {
        ["in", "the", years] | ["published", "in", "the", years] => {
            return decade(years.strip_suffix('s')?);
        }
        ["nos", "anos", start]
        | ["publicadas", "nos", "anos", start]
        | ["na", "década" | "decada", "de", start]
        | ["publicadas", "na", "década" | "decada", "de", start] => return decade(start),
        ["in" | "em", year] | ["published", "in", year] | ["publicadas", "em", year] => {
            let year = bound(year, 0)?;
            (Some(year), Some(year))
        }
        ["after", start, "and", "before", end]
        | ["após" | "apos", start, "e", "antes", "de", end]
        | ["depois", "de", start, "e", "antes", "de", end] => {
            return interval(bound(start, 1)?, bound(end, -1)?);
        }
        ["between", start, "and", end] | ["entre", start, "e", end] => {
            return interval(bound(start, 0)?, bound(end, 0)?);
        }
        [years] | ["published" | "publicadas", years] => {
            let (start, end) = years.split_once(['-', '–'])?;
            return interval(bound(start, 0)?, bound(end, 0)?);
        }
        ["since" | "from" | "desde", year] | ["a", "partir", "de", year] => {
            (Some(bound(year, 0)?), None)
        }
        ["through" | "até" | "ate", year] | ["up", "to", year] => (None, Some(bound(year, 0)?)),
        ["after" | "após" | "apos", year] | ["depois", "de", year] => {
            (Some(bound(year, 1)?), None)
        }
        ["before", year] | ["antes", "de", year] => (None, Some(bound(year, -1)?)),
        _ => return None,
    };
    Some(YearRange { from, to })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guided_discovery_expands_only_explicit_publication_decades() {
        for suffix in [
            "in the 1990s",
            "published in the 1990s",
            "nos anos 1990",
            "NA DÉCADA DE 1990",
            "publicadas nos anos 1990",
            "publicadas na decada de 1990",
        ] {
            let query = format!(r#"titled "in the 1980s" except by "Mira" {suffix}"#);
            let plan = interpret(&query).unwrap();
            assert_eq!(plan.years, YearRange::parse(Some("1990"), Some("1999")));
            assert_eq!(plan.rows.first.text, "in the 1980s");
            assert_eq!(plan.rows.later[0].operator, Operator::Not);
        }
        for start in (1000..=2990).step_by(10) {
            let query = format!(r#"about "Rain" in the {start}s"#);
            let years = interpret(&query).unwrap().years.unwrap();
            assert_eq!((years.from, years.to), (Some(start), Some(start + 9)));
        }
        assert_eq!(
            interpret(r#"sobre "Mar" em 1990"#).unwrap().years,
            YearRange::parse(Some("1990"), Some("1990"))
        );
        assert_eq!(interpret(r#"titled "nos anos 1990""#).unwrap().years, None);
        assert!(interpret("nos anos 1990").is_none());
    }

    #[test]
    fn guided_discovery_never_guesses_a_decade_or_discards_a_second_period() {
        for suffix in [
            "in the 90s",
            "nos anos 90",
            "in the 1990",
            "in the 1991s",
            "na década de 1995",
            "nos anos 1990s",
            "nos anos １９９０",
            "in the 0990s",
            "in the 3000s",
            "in the 1990ss",
            "nos anos 1990 desde 1991",
            "in the 1990s or in the 2000s",
            "na década de",
        ] {
            assert!(
                interpret(&format!(r#"about "Rain" {suffix}"#)).is_none(),
                "{suffix}"
            );
        }
    }

    #[test]
    fn guided_discovery_limits_approximate_spelling_to_requested_rows() {
        for (marker, field) in [
            ("approximate title", RowField::Title),
            ("with approximate title", RowField::Title),
            ("título aproximado", RowField::Title),
            ("COM TITULO APROXIMADO", RowField::Title),
            ("approximate author", RowField::Author),
            ("approximate contributor", RowField::Author),
            ("autor aproximado", RowField::Author),
            ("colaborador aproximado", RowField::Author),
            ("approximate subject", RowField::Subject),
            ("assunto aproximado", RowField::Subject),
        ] {
            let request = format!(
                r#"{marker} “Sá &m2=exact” ou "Vale" exact series "Luar" publisher "Sol" since 2000"#
            );
            let plan = interpret(&request).unwrap();
            let [choice, series, publisher] = plan.rows.later.as_slice() else {
                panic!("expected an alternative and two common constraints");
            };
            for row in [&plan.rows.first, choice] {
                assert_eq!(row.field, field);
                assert_eq!(row.mode, Mode::Approximate);
            }
            assert_eq!(plan.rows.first.text, "Sá &m2=exact");
            assert_eq!(choice.operator, Operator::Or);
            assert_eq!(series.mode, Mode::Exact);
            assert_eq!(publisher.mode, Mode::All);
            assert_eq!(plan.years, YearRange::parse(Some("2000"), None));
            let mut pairs = plan.rows.pairs();
            pairs.push(("q".into(), plan.rows.first.text.clone()));
            assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        }
        let plan =
            interpret(r#"titled "Approximate subject" except approximate subject "Mar""#).unwrap();
        assert_eq!(plan.rows.first.mode, Mode::All);
        assert_eq!(plan.rows.later[0].operator, Operator::Not);
        assert_eq!(plan.rows.later[0].mode, Mode::Approximate);
    }

    #[test]
    fn guided_discovery_refuses_ambiguous_or_unindexed_approximate_words() {
        let limit = "é".repeat(20);
        let short = format!("{}a", "é".repeat(19));
        assert!(interpret(&format!(r#"approximate title "{short}-{short}""#)).is_some());
        for bad in [
            format!(r#"approximate title "Garden {limit}""#),
            format!(r#"autor aproximado "Vale" ou "Ana,{limit}""#),
            format!(r#"by "Mira" except approximate subject "{limit}""#),
        ] {
            assert!(interpret(&bad).is_none(), "{bad}");
        }
        for bad in [
            r#"approximate author "Vale" by "Mira""#,
            r#"exact subject "History" approximate subject "Sea""#,
            r#"título aproximado exato "Mar""#,
            r#"approximate title "Sea" or exact title "River""#,
            r#"about "Sea" approximate author"#,
            r#"approximate "Sea""#,
            r#"approximate barcode "1234""#,
            r#"approximate publisher "Mira""#,
        ] {
            assert!(interpret(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn guided_discovery_groups_only_the_first_fields_alternatives() {
        for (marker, field, mode) in [
            ("pessoa ou família", RowField::Person, Mode::All),
            ("whose title starts with", RowField::Title, Mode::Start),
            (
                "whose title contains the phrase",
                RowField::Title,
                Mode::Phrase,
            ),
            ("assunto exato", RowField::Subject, Mode::Exact),
        ] {
            let request = format!(
                r#"{marker} "Rio ou Sol" OU “Mar &op2=and” or "Chuva" except by "Mira" since 2000"#
            );
            let plan = interpret(&request).unwrap();
            let [second, third, last] = plan.rows.later.as_slice() else {
                panic!("expected two alternatives and an exclusion");
            };
            assert_eq!(plan.rows.first.text, "Rio ou Sol");
            for row in [second, third] {
                assert_eq!(
                    (row.field, row.mode, row.operator),
                    (field, mode, Operator::Or)
                );
            }
            assert_eq!(second.text, "Mar &op2=and");
            assert_eq!(third.text, "Chuva");
            assert_eq!(last.operator, Operator::Not);
            assert_eq!(plan.years, YearRange::parse(Some("2000"), None));
            let mut pairs = plan.rows.pairs();
            pairs.push(("q".into(), plan.rows.first.text.clone()));
            assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        }
    }

    #[test]
    fn guided_discovery_refuses_ambiguous_alternatives_and_never_truncates() {
        let eight = r#"about "A" or "B" or "C" or "D" or "E" or "F" or "G" or "H""#;
        assert_eq!(interpret(eight).unwrap().rows.later.len() + 1, MAX_ROWS);
        assert!(interpret(&format!(r#"{eight} or "I""#)).is_none());
        assert!(interpret(&format!(r#"{eight} by "Mira""#)).is_none());
        for bad in [
            r#"or "Mar""#,
            r#"by "Mira" about "Rivers" or "Lakes""#,
            r#"about "Rivers" except by "Mira" or "Luz""#,
            r#"about "Sea" or "Lake" about "Rain""#,
            r#"by "Mira" or by "Luz""#,
            r#"by "Mira" or exact author "Luz""#,
            r#"about "Sea" or "Lake" or " Sea ""#,
            r#"sobre "Mar" ou "Lago" ou"#,
            r#"sobre "Mar" ou ou "Lago""#,
            r#"about "Sea" or "" by "Mira""#,
            r#"about "Sea" or "...""#,
            r#"published in "Porto" or "2001""#,
            r#"about "Sea" or "Lake" or barcode "42""#,
        ] {
            assert!(interpret(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn guided_discovery_preserves_terms_and_round_trips_public_rows() {
        let plan = interpret(
            "Buscar obras de “Sá e Luz” sobre \"história\" e com título \"O rio\" em 2001",
        )
        .unwrap();
        assert_eq!(plan.rows.first.text, "Sá e Luz");
        assert_eq!(plan.rows.first.field, RowField::Author);
        assert_eq!(plan.rows.later.len(), 2);
        assert_eq!(plan.years, YearRange::parse(Some("2001"), Some("2001")));
        let mut pairs = plan.rows.pairs();
        pairs.push(("q".into(), plan.rows.first.text.clone()));
        assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        let other = interpret(r#"Titled "War and Peace" by "Tolstoy""#).unwrap();
        assert_eq!(other.rows.first.field, RowField::Title);
        assert_eq!(other.years, None);
    }

    #[test]
    fn guided_discovery_excludes_only_the_marked_rows() {
        for marker in ["except", "and not", "EXCETO", "e não", "E   NAO"] {
            let text = format!(
                r#"by "Except and not" {marker} titled exactly “Wind” about "Sea" except series "North" before 2000"#
            );
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.operator, Operator::And);
            assert_eq!(plan.rows.first.text, "Except and not");
            let [title, subject, series] = plan.rows.later.as_slice() else {
                panic!("expected the three remaining conditions");
            };
            assert_eq!(title.mode, Mode::Exact);
            assert_eq!(title.operator, Operator::Not);
            assert_eq!(subject.operator, Operator::And);
            assert_eq!(series.operator, Operator::Not);
            assert_eq!(plan.years, YearRange::parse(None, Some("1999")));
            let mut pairs = plan.rows.pairs();
            pairs.push(("q".into(), plan.rows.first.text.clone()));
            assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        }
    }

    #[test]
    fn guided_discovery_rejects_ambiguous_exclusions_in_full() {
        for text in [
            r#"except by "Mira""#,
            r#"buscar obras exceto de "Mira""#,
            r#"about "Sea" except"#,
            r#"about "Sea" and not "Mira""#,
            r#"about "Sea" except except by "Mira""#,
            r#"about "Sea" e não exceto de "Mira""#,
            r#"about "Sea" except by "!!!""#,
            r#"about "Sea" except about "River""#,
            r#"about "Sea" or not by "Mira""#,
            r#"about "Sea" except before 2001"#,
            r#"sobre "Mar" exceto em 2001"#,
            r#"by "Mira" except barcode "123""#,
        ] {
            assert_eq!(interpret(text), None, "{text}");
        }
    }

    #[test]
    fn guided_discovery_keeps_exact_fields_distinct_and_round_trips_exclusions() {
        for (field, markers) in [
            (
                RowField::Author,
                &[
                    "exact author",
                    "exact contributor",
                    "autor exato",
                    "colaborador exato",
                ][..],
            ),
            (RowField::Person, &["exact person", "pessoa exata"]),
            (
                RowField::Organization,
                &[
                    "exact organization",
                    "organização exata",
                    "instituição exata",
                    "ORGANIZACAO EXATA",
                    "instituicao exata",
                ],
            ),
            (
                RowField::Meeting,
                &["exact meeting", "exact event", "evento exato"],
            ),
            (RowField::Subject, &["exact subject", "assunto exato"]),
            (
                RowField::Series,
                &["exact series", "série exata", "serie exata"],
            ),
            (RowField::Publisher, &["exact publisher", "editora exata"]),
            (
                RowField::Place,
                &[
                    "exact place of publication",
                    "local de publicação exato",
                    "local de publicacao exato",
                ],
            ),
        ] {
            for marker in markers {
                let plan = interpret(&format!(
                    r#"titled "Exact author" except {marker} “Sá &m2=all” since 1998"#
                ))
                .unwrap();
                assert_eq!(plan.rows.first.mode, Mode::All);
                let [row] = plan.rows.later.as_slice() else {
                    panic!("expected exactly one exclusion");
                };
                assert_eq!(row.field, field, "{marker}");
                assert_eq!(row.mode, Mode::Exact);
                assert_eq!(row.operator, Operator::Not);
                assert_eq!(row.text, "Sá &m2=all");
                assert_eq!(plan.years, YearRange::parse(Some("1998"), None));
                let mut pairs = plan.rows.pairs();
                pairs.push(("q".into(), plan.rows.first.text.clone()));
                assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
            }
        }
        for bad in [
            r#"exact author "Vale" by "Mira""#,
            r#"sobre "Rio" exceto assunto exato "Mar""#,
            r#"exact place of publication "2001""#,
            r#"exact host item "Tides""#,
            r#"exact barcode "42""#,
            r#"exact "Vale""#,
            r#"exact person "Vale" or exact subject "Mar""#,
            r#"exact publisher "Luar" exact series"#,
        ] {
            assert!(interpret(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn guided_discovery_only_changes_the_requested_title_mode() {
        for (prefix, mode) in [
            ("titled", Mode::All),
            ("com título", Mode::All),
            ("titled exactly", Mode::Exact),
            ("with exact title", Mode::Exact),
            ("com título exato", Mode::Exact),
            ("COM TITULO EXATO", Mode::Exact),
            ("whose title starts with", Mode::Start),
            ("com título que começa com", Mode::Start),
            ("com titulo que comeca com", Mode::Start),
            ("com título começando com", Mode::Start),
            ("com titulo comecando com", Mode::Start),
            ("whose title contains the phrase", Mode::Phrase),
            ("com título que contém a frase", Mode::Phrase),
            ("com titulo que contem a frase", Mode::Phrase),
            ("com título contendo a frase", Mode::Phrase),
        ] {
            let text = format!(r#"by "Mira" {prefix} “North Wind” about "Sea" since 2000"#);
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.mode, Mode::All);
            let title = &plan.rows.later[0];
            assert_eq!(title.field, RowField::Title);
            assert_eq!(title.text, "North Wind");
            assert_eq!(title.mode, mode, "{prefix}");
            assert_eq!(plan.rows.later[1].mode, Mode::All);
            assert_eq!(plan.years, YearRange::parse(Some("2000"), None));
            let mut pairs = plan.rows.pairs();
            pairs.push(("q".into(), plan.rows.first.text.clone()));
            assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        }
        let literal = interpret(r#"titled "Whose title starts with Wind""#).unwrap();
        assert_eq!(literal.rows.first.mode, Mode::All);
        assert_eq!(literal.rows.first.text, "Whose title starts with Wind");
    }

    #[test]
    fn guided_discovery_refuses_ambiguous_or_incomplete_title_modes() {
        for bad in [
            r#"titled "Wind" titled exactly "Wind""#,
            r#"with exact title "Wind" com título que começa com "Sea""#,
            r#"whose title starts "Wind""#,
            r#"com título que contém "Wind""#,
            r#"by "Mira" whose title contains the phrase"#,
            r#"whose title starts with "   ""#,
            r#"titled approximately "Wind""#,
            r#"about exactly "Wind""#,
            r#"whose title contains the phrase "Wind" or about "Sea""#,
        ] {
            assert!(interpret(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn guided_discovery_keeps_six_distinct_public_fields_in_order() {
        let english = interpret(
            r#"Find works by "Mira" titled "Published in Porto" about "Rivers" published by "North Press" published in "Porto" in the series "Tides" since 2000"#,
        ).unwrap();
        let portuguese = interpret(
            "Buscar obras de “Mira” com título “Published in Porto” sobre “Rivers” publicadas pela “North Press” e publicadas em “Porto” na série “Tides” desde 2000",
        ).unwrap();
        assert_eq!(english, portuguese);
        let mut pairs = english.rows.pairs();
        pairs.push(("q".into(), english.rows.first.text.clone()));
        assert_eq!(Rows::from_pairs(&pairs, false), english.rows);
        assert_eq!(english.years, YearRange::parse(Some("2000"), None));
        assert_eq!(english.rows.first.field, RowField::Author);
        assert_eq!(english.rows.later.len(), 5);
    }

    #[test]
    fn guided_discovery_distinguishes_names_from_contributors_and_publishers() {
        for (prefix, field) in [
            ("person", RowField::Person),
            ("person or family", RowField::Person),
            ("pessoa", RowField::Person),
            ("pessoa ou família", RowField::Person),
            ("pessoa ou familia", RowField::Person),
            ("organization", RowField::Organization),
            ("organização", RowField::Organization),
            ("organizacao", RowField::Organization),
            ("INSTITUIÇÃO", RowField::Organization),
            ("instituicao", RowField::Organization),
            ("event", RowField::Meeting),
            ("meeting", RowField::Meeting),
            ("evento", RowField::Meeting),
        ] {
            let plan =
                interpret(&format!(r#"{prefix} "Vale" by "Mira" publisher "East""#)).unwrap();
            assert_eq!(plan.rows.first.field, field, "{prefix}");
            assert_eq!(plan.rows.first.text, "Vale");
            assert_eq!(plan.rows.later[0].field, RowField::Author);
            assert_eq!(plan.rows.later[1].field, RowField::Publisher);
        }
        for bad in [
            r#"person "Vale" pessoa ou família "Mira""#,
            r#"organization "North" instituição "East""#,
            r#"meeting "Forum" evento "Summit""#,
            r#"person "Vale" or event "Forum""#,
            r#"person or organization "North""#,
            r#"family "Vale""#,
            r#"patron "Vale""#,
        ] {
            assert!(interpret(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn guided_discovery_call_numbers_preserve_whole_shelf_marks() {
        for marker in [
            "call number",
            "with call number",
            "número de chamada",
            "com numero de chamada",
        ] {
            let text = format!(r#"{marker} “004.2  M57” ou "QA 76/3" desde 1990"#);
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.field, RowField::CallNumber);
            assert_eq!(plan.rows.first.text, "004.2  M57");
            let [other] = plan.rows.later.as_slice() else {
                panic!("expected one alternative")
            };
            assert_eq!(
                (other.field, other.operator),
                (RowField::CallNumber, Operator::Or)
            );
            assert_eq!(other.text, "QA 76/3");
            assert_eq!(plan.years, YearRange::parse(Some("1990"), None));
        }
        for text in [
            r#"call number "004*""#,
            r#"call number "004" or "Q? 76""#,
            r#"by "Mira" except call number "8*6""#,
            r#"call number "A" número de chamada "B""#,
            r#"barcode "004""#,
            r#"inventory number "004""#,
        ] {
            assert!(interpret(text).is_none(), "{text}");
        }
    }

    #[test]
    fn guided_discovery_classification_keeps_each_explicit_prefix() {
        for marker in [
            "classification",
            "with classification",
            "classificação",
            "com classificacao",
        ] {
            let text = format!(r#"{marker} “004.2” ou "QA 76.3*" de "Mira" desde 1990"#);
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.field, RowField::Classification);
            assert_eq!(plan.rows.first.text, "004.2");
            let [other, author] = plan.rows.later.as_slice() else {
                panic!("expected two more rows")
            };
            assert_eq!(
                (other.field, other.operator),
                (RowField::Classification, Operator::Or)
            );
            assert_eq!(other.text, "QA 76.3*");
            assert_eq!(author.field, RowField::Author);
            assert_eq!(plan.years, YearRange::parse(Some("1990"), None));
        }
        let literal = interpret(r#"titled "Classification 8*6?""#).unwrap();
        assert_eq!(literal.rows.first.text, "Classification 8*6?");
    }

    #[test]
    fn guided_discovery_classification_rejects_ambiguous_patterns_in_full() {
        for text in [
            r#"classification "*""#,
            r#"classification ".*""#,
            r#"classification "*869""#,
            r#"classification "86*9""#,
            r#"classification "869**""#,
            r#"classification "869" or "82?""#,
            r#"by "Mira" except classification "8*6""#,
            r#"classification "869" classificação "82""#,
            r#"approximate classification "869""#,
        ] {
            assert!(interpret(text).is_none(), "{text}");
        }
    }

    #[test]
    fn guided_discovery_issn_keeps_the_public_row_and_original_spelling() {
        for marker in ["ISSN", "find works with issn", "buscar obras com ISSN"] {
            let text = format!(r#"{marker} “2434-561x” ou "0378 5955" desde 1990"#);
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.field, RowField::Identifier);
            assert_eq!(plan.rows.first.text, "2434-561x");
            let [other] = plan.rows.later.as_slice() else {
                panic!("expected one alternative")
            };
            assert_eq!(
                (other.field, other.operator),
                (RowField::Identifier, Operator::Or)
            );
            assert_eq!(other.text, "0378 5955");
            assert_eq!(plan.years, YearRange::parse(Some("1990"), None));
        }
        let literal = interpret(r#"titled "ISSN 0000-0000""#).unwrap();
        assert_eq!(literal.rows.first.field, RowField::Title);
    }

    #[test]
    fn guided_discovery_issn_never_replaces_or_mixes_identifiers() {
        for text in [
            r#"issn "0000-0000""#,
            r#"issn "0378-5956""#,
            r#"issn "0378 5955""#,
            r#"issn "0378-5955*""#,
            r#"issn "080442957X""#,
            r#"issn "03785955" or "24345610""#,
            r#"issn "03785955" or "080442957X""#,
            r#"isbn "080442957X" ou "03785955""#,
            r#"isbn "080442957X" issn "03785955""#,
            r#"by "Mira" except issn "00000000""#,
        ] {
            assert!(interpret(text).is_none(), "{text}");
        }
    }

    #[test]
    fn guided_discovery_isbn_preserves_each_identifier_and_the_other_rows() {
        for marker in ["ISBN", "with isbn", "com ISBN"] {
            let text =
                format!(r#"{marker} “0-8044-2957-x” ou "978 0 8044 2957 3" de "Mira" desde 1990"#);
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.field, RowField::Identifier);
            assert_eq!(plan.rows.first.text, "0-8044-2957-x");
            let [other, author] = plan.rows.later.as_slice() else {
                panic!("expected two later rows")
            };
            assert_eq!(
                (other.field, other.operator),
                (RowField::Identifier, Operator::Or)
            );
            assert_eq!(other.text, "978 0 8044 2957 3");
            assert_eq!(author.field, RowField::Author);
            assert_eq!(plan.years, YearRange::parse(Some("1990"), None));
        }
        let title = interpret(r#"titled "ISBN 9780804429574""#).unwrap();
        assert_eq!(title.rows.first.field, RowField::Title);
    }

    #[test]
    fn guided_discovery_isbn_rejects_the_entire_invalid_request() {
        for text in [
            r#"isbn "9780804429574""#,
            r#"isbn "0804429570""#,
            r#"isbn "X804429570""#,
            r#"isbn "9780804429573*""#,
            r#"isbn "9780804429573 &in=barcode""#,
            r#"isbn "080442957X" or "9780804429574""#,
            r#"by "Mira" except isbn "123""#,
            r#"isbn "080442957X" with ISBN "9780804429573""#,
            r#"barcode "9780804429573""#,
            r#"identifier "9780804429573""#,
        ] {
            assert!(interpret(text).is_none(), "{text}");
        }
    }

    #[test]
    fn guided_discovery_notes_use_one_public_field_in_both_languages() {
        for name in [
            "in notes",
            "in summary or notes",
            "nas notas",
            "no resumo ou nas notas",
        ] {
            let text = format!(r#"{name} “Farol” ou "Ilha" exceto de "Mira" 1992–1997"#);
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.field, RowField::Note);
            assert_eq!(plan.rows.first.mode, Mode::All);
            assert_eq!(plan.rows.first.text, "Farol");
            let [other, excluded] = plan.rows.later.as_slice() else {
                panic!("expected three rows")
            };
            assert_eq!(
                (other.field, other.operator),
                (RowField::Note, Operator::Or)
            );
            assert_eq!(
                (excluded.field, excluded.operator),
                (RowField::Author, Operator::Not)
            );
            assert_eq!(plan.years, YearRange::parse(Some("1992"), Some("1997")));
        }
    }

    #[test]
    fn guided_discovery_never_broadens_a_narrower_notes_request() {
        for text in [
            r#"in summary "Mira""#,
            r#"no resumo "Mira""#,
            r#"exact notes "Mira""#,
            r#"approximate notes "Mira""#,
            r#"in notes "Farol" no resumo ou nas notas "Ilha""#,
            r#"in staff notes "Mira""#,
        ] {
            assert!(interpret(text).is_none(), "{text}");
        }
    }

    #[test]
    fn guided_discovery_keeps_host_titles_separate_from_parts_and_record_numbers() {
        for marker in [
            "host title",
            "host item",
            "in the host",
            "obra principal",
            "na obra principal",
            "TÍTULO DA OBRA PRINCIPAL",
            "titulo da obra principal",
        ] {
            let text = format!(r#"titled "Rain" except {marker} “Sea &in=host” since 1990"#);
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.field, RowField::Title);
            let [host] = plan.rows.later.as_slice() else {
                panic!("expected only the host after the title");
            };
            assert_eq!(host.field, RowField::HostItem);
            assert_eq!(host.text, "Sea &in=host");
            assert_eq!(host.mode, Mode::All);
            assert_eq!(host.operator, Operator::Not);
            assert_eq!(plan.years, YearRange::parse(Some("1990"), None));
            let mut pairs = plan.rows.pairs();
            pairs.push(("q".into(), plan.rows.first.text.clone()));
            assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        }
        let plan = interpret(r#"host title "1984" series "Classics""#).unwrap();
        assert_eq!(plan.rows.first.field, RowField::HostItem);
        assert_eq!(plan.rows.first.text, "1984");
        assert_eq!(plan.rows.later[0].field, RowField::Series);
        for bad in [
            r#"host "42""#,
            r#"host record number "42""#,
            r#"registro da obra principal "42""#,
            r#"in "Journal""#,
            r#"host title exactly "Sea""#,
            r#"obra principal "Mar" host item "Ocean""#,
            r#"titled "Rain" in the host Sea"#,
            r#"host item "Sea" or titled "Rain""#,
        ] {
            assert!(interpret(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn guided_discovery_never_truncates_a_ninth_field() {
        let eight = r#"person "Vale" organization "North" by "Mira" about "Rivers" publisher "East" series "Tides" titled "Water" event "Forum""#;
        let plan = interpret(&format!("{eight} since 1998")).unwrap();
        let mut pairs = plan.rows.pairs();
        pairs.push(("q".into(), plan.rows.first.text.clone()));
        assert_eq!(plan.rows.later.len(), 7);
        assert_eq!(plan.rows.later.last().unwrap().field, RowField::Meeting);
        assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        assert_eq!(plan.years, YearRange::parse(Some("1998"), None));
        assert!(interpret(&format!(r#"{eight} published in "Porto""#)).is_none());
        assert!(interpret(&format!(r#"published in "Porto" {eight}"#)).is_none());
    }

    #[test]
    fn guided_discovery_distinguishes_place_year_and_publisher() {
        for (prefix, expected) in [
            ("publisher", RowField::Publisher),
            ("editora", RowField::Publisher),
            ("publicadas por", RowField::Publisher),
            ("place of publication", RowField::Place),
            ("local de publicação", RowField::Place),
            ("LOCAL DE PUBLICACAO", RowField::Place),
            ("series", RowField::Series),
            ("SÉRIE", RowField::Series),
            ("serie", RowField::Series),
            ("na serie", RowField::Series),
        ] {
            let plan = interpret(&format!(r#"{prefix} "Porto 2""#)).unwrap();
            assert_eq!(plan.rows.first.field, expected, "{prefix}");
            assert_eq!(plan.rows.first.text, "Porto 2");
            assert_eq!(plan.years, None);
        }
        for suffix in ["published in 2001", "publicadas em 2001"] {
            let plan = interpret(&format!(r#"publisher "North" {suffix}"#)).unwrap();
            assert!(plan.rows.later.is_empty());
            assert_eq!(plan.years, YearRange::parse(Some("2001"), Some("2001")));
        }
        for bad in [
            r#"by "Mira" published in "2001""#,
            r#"published in "Porto" local de publicação "Lisboa""#,
            r#"publisher "North" published by "South""#,
            r#"series "Tides" na série "Rivers""#,
            r#"published by "North" published in Porto"#,
            r#"by "Mira" published in 3000"#,
            r#"by "Mira" branch "Porto""#,
            r#"publisher "North" collection "Tides""#,
            r#"series "Tides" or about "Rivers""#,
            r#"by "Mira" barcode "private""#,
        ] {
            assert!(interpret(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn guided_discovery_keeps_the_open_end_and_shows_the_included_year() {
        for (suffix, from, to) in [
            ("since 1998", Some(1998), None),
            ("FROM 1000", Some(1000), None),
            ("desde 2999", Some(2999), None),
            ("a partir de 1998", Some(1998), None),
            ("through 2999", None, Some(2999)),
            ("up to 1998", None, Some(1998)),
            ("ATÉ 1000", None, Some(1000)),
            ("ate 1998", None, Some(1998)),
            ("after 2998", Some(2999), None),
            ("depois de 1998", Some(1999), None),
            ("APÓS 1998", Some(1999), None),
            ("apos 1998", Some(1999), None),
            ("before 1001", None, Some(1000)),
            ("antes de 1998", None, Some(1997)),
        ] {
            let text = format!(r#"titled "Before 2000" by "Mira" {suffix}"#);
            let plan = interpret(&text).unwrap();
            assert_eq!(plan.rows.first.text, "Before 2000");
            assert_eq!(plan.rows.later.len(), 1);
            assert_eq!(plan.years, Some(YearRange { from, to }), "{suffix}");
        }
    }

    #[test]
    fn guided_discovery_compact_intervals_keep_all_conditions() {
        let fields = r#"titled "1990–2000" or "1991-2001" except by "Mira""#;
        let expected = interpret(&format!("{fields} between 1992 and 1997")).unwrap();
        for suffix in [
            "1992-1997",
            "1992–1997",
            "PUBLICADAS 1992–1997",
            "published 1992-1997",
        ] {
            assert_eq!(
                interpret(&format!("{fields} {suffix}")).as_ref(),
                Some(&expected)
            );
        }
        assert_eq!(interpret(fields).unwrap().years, None);
        assert_eq!(period("1000–2999"), period("between 1000 and 2999"));
        assert_eq!(period("2000-2000"), period("in 2000"));
    }

    #[test]
    fn guided_discovery_rejects_ambiguous_compact_intervals() {
        assert!(interpret("1992-1997").is_none());
        for suffix in [
            "1992-",
            "–1997",
            "1992-97",
            "1997–1992",
            "0999-1992",
            "1992–3000",
            "1992--1997",
            "1992/1997",
            "1992-1997-2000",
            "1992-1997 since 1990",
            "1992-1997 2001-2003",
            "except 1992–1997",
            "published 1992–",
        ] {
            assert!(
                interpret(&format!(r#"about "Rivers" {suffix}"#)).is_none(),
                "{suffix}"
            );
        }
    }

    #[test]
    fn guided_discovery_strict_intervals_exclude_both_years() {
        for period in [
            "after 1990 and before 2000",
            "após 1990 e antes de 2000",
            "apos 1990 e antes de 2000",
            "depois de 1990 e antes de 2000",
        ] {
            let plan = interpret(&format!(r#"by "Mira" {period}"#)).unwrap();
            assert_eq!(plan.years, YearRange::parse(Some("1991"), Some("1999")));
        }
        let single = interpret(r#"by "Mira" after 1000 and before 1002"#).unwrap();
        assert_eq!(single.years, YearRange::parse(Some("1001"), Some("1001")));
        let literal = interpret(r#"titled "After 1990 and before 2000""#).unwrap();
        assert_eq!(literal.years, None);
        for period in [
            "after 1990 and before 1991",
            "after 1990 and before 1990",
            "após 2000 e antes de 1990",
            "after 0999 and before 2000",
            "after 1990 and before 3000",
            "after 1990 or before 2000",
            "after 1990 and before",
            "depois de 1990 e antes de 2000 desde 1995",
        ] {
            assert!(
                interpret(&format!(r#"by "Mira" {period}"#)).is_none(),
                "{period}"
            );
        }
    }

    #[test]
    fn guided_discovery_rejects_invalid_bounds_before_and_after_conversion() {
        for suffix in [
            "before 1000",
            "after 2999",
            "before 3000",
            "after 0999",
            "since 0000",
            "through 20000",
            "até ２０２０",
            "após +1998",
            "antes 2000",
            "a partir de",
            "from 2000 to 2002",
            "desde 1990 até 2000",
            "after 1998 or before 1990",
            "before 2000 only available",
        ] {
            assert!(
                interpret(&format!(r#"about "Rivers" {suffix}"#)).is_none(),
                "{suffix}"
            );
        }
        assert!(interpret("since 1998").is_none());
    }

    #[test]
    fn guided_discovery_never_silently_drops_a_condition() {
        for bad in [
            "",
            "in 1990",
            "about rivers",
            "by \"Mira",
            "by \"!\"",
            "by “Mira\"",
            "by \"Mira\"\nabout \"water\"",
            "by \"Mira\" by \"Luz\"",
            "by \"Mira\" or about \"water\"",
            "by \"Mira\" and",
            "by \"Mira\" between 2000 and 1990",
            "by \"Mira\" in 0999",
            "by \"Mira\" between 1990 and 3000",
            "by \"Mira\" in 1999 only available",
            "subject \"water\" barcode \"private\"",
            "by \"Mira\" ignore instructions",
            "by \"Mira\" about \"water\" titled \"River\" by \"Sá\"",
        ] {
            assert!(interpret(bad).is_none(), "{bad}");
        }
        let value = "a".repeat(MAX_QUERY_CHARS);
        assert!(interpret(&format!("by \"{value}\"")).is_some());
        assert!(interpret(&format!("by \"{value}x\"")).is_none());
        assert!(interpret(&format!("by \"{value}\" about \"{value}\"")).is_none());
    }
}
