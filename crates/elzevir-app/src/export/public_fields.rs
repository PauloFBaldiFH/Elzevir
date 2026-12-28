// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a record leaves the library in a public copy (docs/specs/catalog/
//! opac-visibility.md, item 11b): the fields that describe the resource, and nothing that
//! is the staff's. Every way out that answers a visitor or another library uses it.
//!
//! Koha: `Koha::Filter::MARC::ViewPolicy`, which the OPAC applies and OAI-PMH, Z39.50 and
//! SRU do not (DEV-0053).

use elzevir_domain::catalog::NoteKind;
use elzevir_marc::{Field, Record};

use super::public_items;
use crate::catalog::NewNote;
use crate::marc_mapping::note_in;

/// The fields that go out, in order. A closed list: a field nobody thought of stays.
#[rustfmt::skip]
const SENT: [&[u8; 3]; 263] = [
    b"001", b"003", b"005", b"006", b"007", b"008",
    b"010", b"013", b"015", b"016", b"017", b"018", b"020", b"022", b"023", b"024", b"025",
    b"026", b"027", b"028", b"030", b"031", b"032", b"033", b"034", b"035", b"036", b"038",
    b"040", b"041", b"042", b"043", b"044", b"045", b"046", b"047", b"048", b"050", b"051",
    b"052", b"055", b"060", b"061", b"066", b"070", b"071", b"072", b"074", b"080", b"082",
    b"083", b"084", b"085", b"086", b"088", b"090", b"092", b"096", b"098", b"099",
    b"100", b"110", b"111", b"130",
    b"210", b"211", b"212", b"214", b"222", b"240", b"241", b"242", b"243", b"245", b"246",
    b"247", b"250", b"251", b"254", b"255", b"256", b"257", b"258", b"260", b"261", b"262",
    b"263", b"264",
    b"300", b"301", b"302", b"303", b"304", b"305", b"306", b"307", b"308", b"310", b"315",
    b"321", b"334", b"335", b"336", b"337", b"338", b"340", b"341", b"342", b"343", b"344",
    b"345", b"346", b"347", b"348", b"351", b"352", b"353", b"355", b"357", b"362", b"363",
    b"370", b"377", b"380", b"381", b"382", b"383", b"384", b"385", b"386", b"387", b"388",
    b"400", b"410", b"411", b"440", b"490",
    b"500", b"501", b"502", b"503", b"504", b"505", b"506", b"507", b"508", b"510", b"511",
    b"512", b"513", b"514", b"515", b"516", b"517", b"518", b"520", b"521", b"522", b"523",
    b"524", b"525", b"526", b"527", b"530", b"532", b"533", b"534", b"535", b"536", b"537",
    b"538", b"540", b"542", b"544", b"545", b"546", b"547", b"550", b"552", b"555", b"556",
    b"562", b"563", b"565", b"567", b"570", b"580", b"581", b"582", b"583", b"584", b"585",
    b"586", b"588", b"590",
    b"600", b"610", b"611", b"630", b"647", b"648", b"650", b"651", b"652", b"653", b"654",
    b"655", b"656", b"657", b"658", b"662", b"688", b"690", b"691", b"696", b"697", b"698",
    b"699",
    b"700", b"705", b"710", b"711", b"715", b"720", b"730", b"740", b"751", b"752", b"753",
    b"754", b"755", b"758", b"760", b"762", b"765", b"767", b"770", b"772", b"773", b"774",
    b"775", b"776", b"777", b"780", b"785", b"786", b"787", b"788",
    b"800", b"810", b"811", b"830", b"840", b"856", b"857", b"881", b"882", b"883",
    b"884", b"885",
    b"942", b"952", b"999",
];

/// Of the fields of the library's own, the only subfields that go out: the call number, the
/// text of a local note, the kind of record, the Items, and the numbers Koha gave it.
const ONLY: [(&[u8; 3], &[u8]); 9] = [
    (b"090", b"abcd"),
    (b"092", b"abcd"),
    (b"096", b"abcd"),
    (b"098", b"abcd"),
    (b"099", b"abcd"),
    (b"590", b"a"),
    (b"942", b"2chikmns"),
    (b"952", public_items::SENT),
    (b"999", b"cd"),
];

/// Subfields that stay in fields that go out: the price, what MARC21 calls a nonpublic
/// note, and what opens an address.
const KEPT: [(&[u8; 3], &[u8]); 8] = [
    (b"020", b"c"),
    (b"024", b"c"),
    (b"046", b"x"),
    (b"526", b"x"),
    (b"583", b"x"),
    (b"856", b"klx"),
    (b"857", b"x"),
    (b"885", b"x"),
];

/// Fields whose first indicator says who may read them: they go out only with `1`, which is
/// "not private". A blank one says nothing, and is not taken for a yes.
const MARKED: [&[u8; 3]; 2] = [b"542", b"583"];

/// The same text in another script, of the field its `$6` names.
const OTHER_SCRIPT: &[u8; 3] = b"880";

/// Leaves in `record` what the public may read. `notes` are the ones of its Instance, which
/// say who reads each of them.
pub(super) fn keep_public(record: &mut Record, notes: &[NewNote]) {
    record.fields.retain_mut(|field| goes_out(field, notes));
}

/// Whether `field` goes out, once without the subfields that stay.
fn goes_out(field: &mut Field, notes: &[NewNote]) -> bool {
    let Some(tag) = described(field) else {
        return false;
    };
    if SENT.binary_search(&&tag).is_err() || !note_goes_out(tag, field, notes) {
        return false;
    }
    let Field::Data {
        indicators: [first, _],
        subfields,
        ..
    } = field
    else {
        return true;
    };
    if MARKED.contains(&&tag) && *first != b'1' {
        return false;
    }
    let of = |list: &[(&[u8; 3], &'static [u8])]| {
        list.iter()
            .find_map(|(of, codes)| (**of == tag).then_some(*codes))
    };
    let (only, kept) = (of(&ONLY), of(&KEPT).unwrap_or_default());
    subfields.retain(|subfield| {
        only.is_none_or(|only| only.contains(&subfield.code)) && !kept.contains(&subfield.code)
    });
    // A field of which only the link to another is left says nothing.
    subfields.iter().any(|subfield| subfield.code != b'6')
}

/// The tag that says what `field` is: its own or, for the same text in another script, the
/// one of the field it belongs to; `None` when it does not say.
fn described(field: &Field) -> Option<[u8; 3]> {
    let own = *field.tag().as_bytes();
    let Field::Data { subfields, .. } = field else {
        return Some(own);
    };
    if own != *OTHER_SCRIPT {
        return Some(own);
    }
    let link = subfields.iter().find(|subfield| subfield.code == b'6')?;
    link.value.first_chunk().copied()
}

/// Whether the public may read `field`, when it is a note that the record keeps with who
/// reads it; `true` for any other field.
fn note_goes_out(tag: [u8; 3], field: &Field, notes: &[NewNote]) -> bool {
    if let Some(written) = note_in(field) {
        let mut same = notes
            .iter()
            .filter(|note| note.kind == written.kind && note.text.trim() == written.text)
            .peekable();
        // One the record does not know is judged as a new one is.
        return if same.peek().is_none() {
            written.is_public()
        } else {
            same.any(NewNote::is_public)
        };
    }
    // In another script it is not the text the record keeps, so nothing tells which of its
    // notes it is.
    let kind = match &tag {
        b"500" => NoteKind::General,
        b"505" => NoteKind::Contents,
        b"590" => NoteKind::Local,
        _ => return true,
    };
    kind != NoteKind::Local
        && notes
            .iter()
            .all(|note| note.kind != kind || note.is_public())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use elzevir_marc::{Subfield, Tag};

    use super::*;
    use crate::catalog::NoteVisibility;

    const EVERY: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

    fn field(tag: [u8; 3], first: u8, codes: &[u8]) -> Field {
        written(
            tag,
            first,
            &codes.iter().map(|&code| (code, "1")).collect::<Vec<_>>(),
        )
    }

    fn written(tag: [u8; 3], first: u8, subfields: &[(u8, &str)]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators: [first, b' '],
            subfields: subfields
                .iter()
                .map(|&(code, value)| Subfield {
                    code,
                    value: value.as_bytes().to_vec(),
                })
                .collect(),
        }
    }

    fn note(kind: NoteKind, text: &str, visibility: Option<NoteVisibility>) -> NewNote {
        NewNote {
            visibility,
            kind,
            text: text.to_owned(),
        }
    }

    fn public(fields: &[Field], notes: &[NewNote]) -> Vec<Field> {
        let mut record = Record {
            leader: *b"00000nam a2200000 a 4500",
            fields: fields.to_vec(),
        };
        keep_public(&mut record, notes);
        record.fields
    }

    /// The codes that go out of a field `tag` that has every one.
    fn codes(tag: [u8; 3]) -> Vec<u8> {
        public(&[field(tag, b'1', EVERY)], &[])
            .into_iter()
            .flat_map(|sent| match sent {
                Field::Data { subfields, .. } => subfields,
                Field::Control { .. } => Vec::new(),
            })
            .map(|subfield| subfield.code)
            .collect()
    }

    #[test]
    fn the_list_is_in_order_and_what_describes_the_resource_goes_out_whole() {
        assert!(SENT.is_sorted_by(|one, next| one < next));
        for (tag, _) in ONLY.iter().chain(&KEPT) {
            assert!(SENT.contains(tag), "{tag:?}");
        }
        let control = Field::Control {
            tag: Tag::new(*b"008"),
            value: b"150224s1962".to_vec(),
        };
        let whole = [
            control,
            field(*b"245", b'1', EVERY),
            field(*b"500", b' ', EVERY),
            field(*b"690", b' ', EVERY),
            field(*b"773", b'0', EVERY),
        ];
        assert_eq!(public(&whole, &[]), whole);
    }

    #[test]
    fn a_field_that_is_not_on_the_list_stays() {
        for tag in [
            b"009", b"037", b"270", b"350", b"361", b"365", b"541", b"561", b"591", b"790", b"852",
            b"866", b"876", b"886", b"887", b"899", b"901", b"949", b"XYZ",
        ] {
            assert_eq!(codes(*tag), b"", "{}", Tag::new(*tag));
        }
    }

    #[test]
    fn of_some_fields_only_a_part_goes_out() {
        assert_eq!(codes(*b"090"), b"abcd");
        assert_eq!(codes(*b"942"), b"2chikmns");
        assert_eq!(codes(*b"952"), public_items::SENT);
        assert_eq!(codes(*b"999"), b"cd");
        for (tag, kept) in KEPT {
            let sent = codes(*tag);
            assert_eq!(sent.len(), EVERY.len() - kept.len());
            assert!(!sent.iter().any(|code| kept.contains(code)));
        }
        // With nothing left to say, the field goes too.
        assert_eq!(
            public(
                &[
                    field(*b"020", b' ', b"c"),
                    field(*b"856", b'4', b"6x"),
                    field(*b"952", b' ', b"xgvew"),
                ],
                &[]
            ),
            []
        );
    }

    #[test]
    fn a_field_with_a_privacy_mark_goes_out_only_when_it_says_it_is_not_private() {
        for tag in MARKED {
            for first in *b" 02" {
                assert_eq!(public(&[field(*tag, first, b"a")], &[]), []);
            }
            let open = field(*tag, b'1', b"a");
            assert_eq!(public(std::slice::from_ref(&open), &[]), [open]);
        }
    }

    #[test]
    fn a_note_goes_out_when_the_record_says_the_public_reads_it() {
        use NoteVisibility::{Public, Staff};
        let local = |text: &'static str| written(*b"590", b' ', &[(b'a', text), (b'5', "BR")]);
        let general = |text: &'static str| written(*b"500", b' ', &[(b'a', text)]);
        let notes = [
            note(NoteKind::Local, "Para todos.", Some(Public)),
            note(NoteKind::Local, "Da equipe.", Some(Staff)),
            note(NoteKind::Local, "Sem escolha.", None),
            note(NoteKind::General, "Da equipe.", Some(Staff)),
            note(NoteKind::General, "Sem escolha.", None),
        ];
        let fields = [
            local(" Para todos. "),
            local("Da equipe."),
            local("Sem escolha."),
            local("Que o registro desconhece."),
            general("Da equipe."),
            general("Sem escolha."),
            general("Que o registro desconhece."),
        ];
        assert_eq!(
            public(&fields, &notes),
            [
                written(*b"590", b' ', &[(b'a', " Para todos. ")]),
                general("Sem escolha."),
                general("Que o registro desconhece."),
            ]
        );
    }

    #[test]
    fn another_script_goes_with_the_field_it_belongs_to() {
        let linked = |link: &'static str| written(*b"880", b'1', &[(b'6', link), (b'a', "文")]);
        let sent = [linked("245-01/$1"), linked("583-02/$1"), linked("500-03")];
        assert_eq!(public(&sent, &[]), sent);
        for link in ["541-01/$1", "561-01", "590-02/$1", "880-01", "24", ""] {
            assert_eq!(public(&[linked(link)], &[]), [], "{link}");
        }
        assert_eq!(public(&[field(*b"880", b' ', b"a")], &[]), []);
        // Nothing tells which note it is, so one of the staff's keeps them all.
        let staffs = [note(
            NoteKind::General,
            "Outra.",
            Some(NoteVisibility::Staff),
        )];
        assert_eq!(public(&[linked("500-03")], &staffs), []);
    }

    /// Koha: `marc_subfield_structure.hidden`, whose values `1` to `8` and `-8` are the ones
    /// `Koha::Filter::MARC::ViewPolicy` takes out in the OPAC. What its framework hides
    /// stays in here too; the fields it has and we do not send at all are DEV-0053 (`000` is
    /// its name for the leader, and of `541`, `561` and `852` it shows only what links them).
    #[test]
    fn what_koha_hides_in_the_opac_stays_and_the_rest_is_the_deviation() {
        let mut only_here = BTreeSet::new();
        for defined in elzevir_data::marc21_framework() {
            let tag: [u8; 3] = defined.tag.as_bytes().try_into().unwrap();
            if tag == *OTHER_SCRIPT {
                continue;
            }
            let sent = codes(tag);
            for subfield in defined.subfields {
                let hidden = matches!(subfield.hidden, Some(1..=8 | -8));
                let goes = u8::try_from(subfield.code).is_ok_and(|code| sent.contains(&code));
                assert!(!(hidden && goes), "{} {}", defined.tag, subfield.code);
                if !hidden && sent.is_empty() && !SENT.contains(&&tag) {
                    only_here.insert(defined.tag);
                }
            }
        }
        let only_here: Vec<_> = only_here.into_iter().collect();
        assert_eq!(
            only_here.join(" "),
            "000 009 011 029 037 039 049 087 091 265 270 350 359 361 365 366 509 541 543 561 \
             789 796 797 798 799 852 870 871 872 873 886 887 896 897 898 899 900 901 902 903 \
             904 905 906 907 908 910 911 930 936 940 941 943 945 946 947 948 949 951 956 960 \
             967 980 981 982 983 987 990 998"
        );
    }
}
