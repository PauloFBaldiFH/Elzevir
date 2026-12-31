// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_marc::{Field, Record, Subfield, Tag};

use super::*;
use crate::import::harvest::{
    Content, Every, HarvestRequest, Page, PageError, Repository, Sent, harvest,
};

const HOST: &str = "nomes.example";

/// The authorities here: a number, what it said when it came, and its kind.
struct Here(Vec<(&'static str, &'static str, SubjectKind)>);

impl Here {
    fn of(&self, key: &ControlKey) -> Option<&(&'static str, &'static str, SubjectKind)> {
        self.0.iter().find(|(number, ..)| *number == key.number)
    }
}

impl KnownAuthorities for Here {
    fn standing(&self, origin: &str, unit: &Unit) -> Result<(Standing, String), String> {
        assert_eq!(origin, HOST);
        let said = unit.authorized.heading.clone();
        let standing = match unit.key.as_ref().and_then(|key| self.of(key)) {
            None => Standing::New,
            Some((_, before, _)) if *before == said => Standing::Same,
            Some(_) => Standing::Changed,
        };
        Ok((standing, said))
    }

    fn kind(&self, _: &str, key: &ControlKey) -> Result<Option<SubjectKind>, String> {
        Ok(self.of(key).map(|(.., kind)| *kind))
    }
}

struct One(Vec<Sent>);

impl Repository for One {
    fn page(&self, _: &HarvestRequest, _: Option<&str>) -> Result<Page, PageError> {
        Ok(Page {
            records: self.0.clone(),
            token: None,
        })
    }
}

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"1 ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// A person of that number, that leads to the ones in `leads`.
fn person(number: &str, name: &str, leads: &[&str]) -> Sent {
    let control = |tag: [u8; 3], value: &str| Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    };
    let mut fields = vec![
        control(*b"001", number),
        control(*b"003", "rede"),
        data(*b"100", &[(b'a', name)]),
    ];
    for target in leads {
        let target = format!("(rede){target}");
        fields.push(data(*b"500", &[(b'a', "Outro nome"), (b'0', &target)]));
    }
    Sent {
        identifier: Some(format!("oai:rede:{number}")),
        deleted: false,
        content: Content::Marc(Record {
            leader: *b"00000nz  a2200000n  4500",
            fields,
        }),
    }
}

fn sorted(records: Vec<Sent>, here: &Here) -> (Harvested, Result<Vec<String>, AuthoritiesError>) {
    let address = format!("https://{HOST}/oai");
    let request = HarvestRequest::new(&address, "marcxml", None, None).unwrap();
    let mut harvested = harvest(&One(records), &request, &mut Every(|| ())).unwrap();
    let files = sort(HOST, &mut harvested, here);
    (harvested, files)
}

fn left(harvested: &Harvested) -> Vec<(&str, LeftOut)> {
    harvested
        .left_out
        .iter()
        .map(|(identifier, reason)| (identifier.as_str(), *reason))
        .collect()
}

#[test]
fn only_what_is_new_enters_and_the_rest_is_told() {
    let here = Here(vec![
        ("1", "Igual", SubjectKind::Person),
        ("2", "Antes", SubjectKind::Person),
    ]);
    let mut document = person("4", "Um livro", &[]);
    if let Content::Marc(record) = &mut document.content {
        record.leader = *b"00000nam a2200000 a 4500";
    }
    let mut again = person("3", "Mesmo número", &[]);
    again.identifier = Some("oai:rede:outro".to_owned());
    let gone = Sent {
        deleted: true,
        ..person("5", "", &[])
    };
    let (harvested, files) = sorted(
        vec![
            person("1", "Igual", &[]),
            person("2", "Depois", &[]),
            person("3", "Nova", &["1"]),
            document,
            again,
            gone,
        ],
        &here,
    );
    let files = files.unwrap();
    let [file] = files.as_slice() else {
        panic!("{} files", files.len());
    };
    assert!(file.contains("Nova") && !file.contains("Igual") && !file.contains("Depois"));
    assert_eq!((harvested.brought, harvested.unchanged), (1, 1));
    assert_eq!(
        left(&harvested),
        [
            ("oai:rede:4", LeftOut::NotAuthority),
            ("oai:rede:outro", LeftOut::SameNumber),
            ("oai:rede:5", LeftOut::Deleted),
        ]
    );
    let changed: Vec<_> = harvested
        .changed
        .iter()
        .map(|one| (one.numbered.identifier.as_str(), one.heading.as_str()))
        .collect();
    assert_eq!(changed, [("oai:rede:2", "Depois")]);
    // Its number is told once, with the change.
    assert!(harvested.numbers.iter().all(|one| one.number != "2"));
}

/// A file enters whole or not at all, so one that leads nowhere would keep the others out.
#[test]
fn one_that_leads_nowhere_stays_out_with_the_ones_that_lead_to_it() {
    let here = Here(vec![("9", "Um assunto", SubjectKind::Topic)]);
    let (harvested, files) = sorted(
        vec![
            person("1", "Leva a quem sai", &["2"]),
            person("2", "Leva a quem não veio", &["7"]),
            person("3", "Leva a um assunto como se fosse gente", &["9"]),
            person("4", "Fica", &["5"]),
            person("5", "Fica também", &["4"]),
        ],
        &here,
    );
    assert_eq!(files.unwrap().len(), 1);
    assert_eq!(harvested.brought, 2);
    assert_eq!(
        left(&harvested),
        [
            ("oai:rede:1", LeftOut::Unresolved),
            ("oai:rede:2", LeftOut::Unresolved),
            ("oai:rede:3", LeftOut::Unresolved),
        ]
    );
}

#[test]
fn authorities_that_lead_to_each_other_share_a_file() {
    let half = authority::MAX_RECORDS / 2 + 1;
    let number = |place: usize| format!("{place:05}");
    // Two groups of over half a file each, whose members came interleaved.
    let chained = |count: usize| {
        (0..count)
            .map(|place| {
                let before = place.checked_sub(2).map(number);
                let leads: Vec<&str> = before.iter().map(String::as_str).collect();
                person(&number(place), "Nome", &leads)
            })
            .collect::<Vec<_>>()
    };
    let (harvested, files) = sorted(chained(2 * half), &Here(Vec::new()));
    let files = files.unwrap();
    assert_eq!((harvested.brought, files.len()), (2 * half, 2));
    for (file, parity) in files.iter().zip([0, 1]) {
        let odd = file.contains(&format!(">{}<", number(1)));
        assert_eq!(odd, parity == 1);
        assert_eq!(file.matches("<record").count(), half);
    }
    let (_, files) = sorted(chained(4 * half), &Here(Vec::new()));
    assert_eq!(files, Err(AuthoritiesError::TooLarge));
}

#[test]
fn nothing_new_makes_no_file() {
    let here = Here(vec![("1", "Igual", SubjectKind::Person)]);
    let (harvested, files) = sorted(vec![person("1", "Igual", &[])], &here);
    assert_eq!((harvested.brought, files), (0, Ok(Vec::new())));
}
