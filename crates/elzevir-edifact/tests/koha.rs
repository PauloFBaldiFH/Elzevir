// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's own reader and this one take the same from the same files
//! (docs/specs/acquisitions/edifact.md, "Proof"). The files are invented; the values are what
//! `tools/koha-parity/edifact_read.pl` recorded of `Koha::Edifact` reading them. With
//! `ELZEVIR_EDIFACT_SAMPLES` naming a folder of files, each with its recording beside it
//! (`x.edi` and `x.edi.tsv`), those are compared too: Koha's samples name real books and
//! sellers, so they stay out of this repository.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_edifact::{
    Amount, CopyFact, Interchange, Line, Message, MessageKind, NoteSubject, read,
};

const RECORDED: &str = include_str!("data/koha-edifact-oracle.tsv");
const FILES: [(&str, &[u8]); 3] = [
    ("quote.edi", include_bytes!("data/quote.edi")),
    ("response.edi", include_bytes!("data/response.edi")),
    ("invoice.edi", include_bytes!("data/invoice.edi")),
];

/// By message and line, what each thing is.
type Values = BTreeMap<(usize, usize, String), String>;

/// Money and quantities, which Koha keeps as text or as a floating number.
const NUMBERS: [&str; 9] = [
    "quantity",
    "invoiced",
    "delivery",
    "net",
    "gross",
    "information",
    "amount",
    "discount",
    "tax",
];

fn recorded(tsv: &str, file: &str) -> Values {
    (tsv.lines())
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.splitn(5, '\t').collect::<Vec<_>>())
        .filter(|row| row[0] == file)
        .map(|row| {
            let amount = Amount::read(row[4]).filter(|_| NUMBERS.contains(&row[3]));
            let value = amount.map_or(row[4].to_owned(), |amount| amount.0.to_string());
            let at = (row[1].parse().unwrap(), row[2].parse().unwrap());
            ((at.0, at.1, row[3].to_owned()), value)
        })
        // Koha has a delivery of zero for an invoice that charges none.
        .filter(|((_, _, what), value)| what != "delivery" || value != "0")
        .collect()
}

/// Koha takes the envelope of the first interchange and the messages of all.
fn read_here(interchanges: &[Interchange]) -> Values {
    let mut values = Values::new();
    let mut say = |message, line, what: &str, value: &str| {
        if !value.is_empty() {
            values.insert((message, line, what.to_owned()), value.to_owned());
        }
    };
    let first = &interchanges[0];
    say(0, 0, "interchange_control_reference", &first.reference);
    say(0, 0, "application_reference", &first.application);
    let messages = interchanges.iter().flat_map(|one| &one.messages);
    for (number, message) in (1..).zip(messages) {
        for (what, value) in of_message(message) {
            say(number, 0, what, &value);
        }
        for (at, line) in (1..).zip(&message.lines) {
            for (what, value) in of_line(line) {
                say(number, at, &what, &value);
            }
        }
    }
    values
}

fn of_message(message: &Message) -> Vec<(&'static str, String)> {
    let day = |qualifier| {
        let day = message.date(qualifier);
        day.map_or(String::new(), |day| day.strftime("%Y%m%d").to_string())
    };
    let only = |kind, text: String| {
        if message.kind == kind {
            text
        } else {
            String::new()
        }
    };
    let party = |role| message.party(role).map_or("", |party| party.code.as_str());
    vec![
        (
            "type",
            match &message.kind {
                MessageKind::Quote => "QUOTES",
                MessageKind::Order => "ORDERS",
                MessageKind::OrderResponse => "ORDRSP",
                MessageKind::Invoice => "INVOIC",
                MessageKind::Other(other) => other,
            }
            .to_owned(),
        ),
        ("code", message.code.clone()),
        ("number", message.number.clone()),
        ("date", day("137")),
        ("tax_date", only(MessageKind::Invoice, day("131"))),
        ("expires", only(MessageKind::Quote, day("36"))),
        ("buyer", party("BY").to_owned()),
        ("supplier", party("SU").to_owned()),
        (
            "order",
            message.order_number().unwrap_or_default().to_owned(),
        ),
        (
            "delivery",
            (message.delivery()).map_or(String::new(), |amount| amount.0.to_string()),
        ),
    ]
}

fn of_line(line: &Line) -> Vec<(String, String)> {
    let money = |amount: Option<Amount>| amount.map_or(String::new(), |it| it.0.to_string());
    let count = |count: Option<u32>| {
        count.map_or(String::new(), |it| (i64::from(it) * 1_000_000).to_string())
    };
    let text = |subject| {
        let texts: Vec<&str> = (line.notes.iter())
            .filter(|note| note.subject == subject && !note.text.is_empty())
            .map(|note| note.text.as_str())
            .collect();
        texts.join(" ")
    };
    let product = |own: bool| {
        let numbers: Vec<&str> = (line.products.iter())
            .filter(|product| product.function.is_empty() == own)
            .map(|product| product.number.as_str())
            .collect();
        numbers.join(" ")
    };
    let status = (line.notes.iter()).rfind(|note| note.subject == NoteSubject::Line);
    let reference = |code| line.reference(code).unwrap_or_default().to_owned();
    let taxes: Vec<i64> = (line.amounts.iter())
        .filter(|(code, _)| code == "124")
        .map(|(_, amount)| amount.0)
        .collect();
    let taxes = (!taxes.is_empty()).then(|| Amount(taxes.iter().sum()));
    let mut said: Vec<(String, String)> = [
        ("line", line.number.clone()),
        ("action", line.action.clone()),
        ("product", product(true)),
        ("also", product(false)),
        (
            "quantity",
            count(line.quantities.last().map(|(_, many)| *many)),
        ),
        ("invoiced", count(line.quantity("47"))),
        (
            "available",
            (line.date("44")).map_or(String::new(), |day| day.strftime("%Y%m%d").to_string()),
        ),
        ("note", text(NoteSubject::Other)),
        ("internal", text(NoteSubject::Internal)),
        ("line_text", text(NoteSubject::Line)),
        (
            "line_code",
            status.map_or(String::new(), |note| note.code.clone()),
        ),
        (
            "line_list",
            status.map_or(String::new(), |note| note.list.clone()),
        ),
        ("net", money(line.price("AAA"))),
        ("gross", money(line.price("AAB"))),
        ("information", money(line.price("AAE"))),
        ("amount", money(line.amount("203"))),
        ("discount", money(line.amount("52"))),
        ("tax", money(taxes)),
        ("quote", reference("QLI")),
        ("order_line", reference("LI")),
        ("supplier_line", reference("SLI")),
    ]
    .map(|(what, value)| (what.to_owned(), value))
    .into();
    for (code, about) in &line.description {
        said.push((format!("about.{code}"), about.clone()));
    }
    for (at, copy) in line.copies.iter().enumerate() {
        said.push((format!("copy.{at}.copy"), copy.number.clone()));
        for (name, fact) in [
            ("barcode", CopyFact::Barcode),
            ("branch", CopyFact::Branch),
            ("fund_allocation", CopyFact::Fund),
            ("sequence_code", CopyFact::Sequence),
            ("stock_category", CopyFact::StockCategory),
            ("shelfmark", CopyFact::Shelfmark),
            ("copy_value", CopyFact::Value),
            ("library_rotation_plan", CopyFact::RotationPlan),
        ] {
            let value = copy.fact(fact).unwrap_or_default().to_owned();
            said.push((format!("copy.{at}.{name}"), value));
        }
    }
    said
}

#[test]
fn the_same_is_read_from_the_same_files() {
    for (name, bytes) in FILES {
        let interchanges = read(bytes).unwrap();
        assert_eq!(read_here(&interchanges), recorded(RECORDED, name), "{name}");
        for interchange in &interchanges {
            assert_eq!(interchange.warnings, [], "{name}");
            for message in &interchange.messages {
                assert_eq!(message.warnings, [], "{name}");
            }
        }
    }
}

#[test]
fn the_same_is_read_from_the_samples_named_outside() {
    let Some(folder) = std::env::var_os("ELZEVIR_EDIFACT_SAMPLES") else {
        return;
    };
    let mut compared = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "tsv") {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap();
        let recording = std::fs::read_to_string(format!("{}.tsv", path.display())).unwrap();
        let interchanges = read(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            read_here(&interchanges),
            recorded(&recording, name),
            "{name}"
        );
        compared += 1;
    }
    assert!(compared > 0);
}
