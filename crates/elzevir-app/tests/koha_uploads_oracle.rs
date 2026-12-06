// SPDX-License-Identifier: GPL-3.0-or-later
//! The switch brings exactly the uploads Koha's OPAC serves (deposit.md, item 28), against
//! `opac-retrieve-file.pl` recorded on the oracle with fictional files.
#![expect(clippy::unwrap_used, reason = "test data is fixed")]

use elzevir_app::koha_migration::{KohaPlan, KohaUpload, media_type};
use elzevir_domain::catalog::InstanceId;

const RECORDED: &str = include_str!("data/koha-uploads-oracle.tsv");

fn hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn the_switch_brings_what_koha_serves() {
    let rows: Vec<Vec<&str>> = RECORDED
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), 5);
    for (id, row) in (1..).zip(&rows) {
        let [
            hash,
            filename,
            public,
            permanent,
            present,
            head,
            served,
            koha_type,
            _,
        ] = row[..]
        else {
            panic!("nine columns: {row:?}");
        };
        let plan = KohaPlan {
            uploads: vec![KohaUpload {
                id,
                hash: hash.to_owned(),
                filename: filename.to_owned(),
                dir: "fictional".to_owned(),
                filesize: None,
                public: public == "1",
                permanent: permanent == "1",
            }],
            ..KohaPlan::default()
        };
        let address = format!("https://opac.example/cgi-bin/koha/opac-retrieve-file.pl?id={hash}");
        let planned = plan.uploads_plan(vec![(InstanceId(1), vec![address])]);
        // The switch reads the file only when it is planned; a missing one is left out then.
        let brought = !planned.deposits.is_empty() && present == "1";
        assert_eq!(brought, served == "1", "{hash}");
        if brought {
            // Koha knows only `.pdf`; Elzevir reads the first bytes, so the PNG gets its
            // own type (item 28) where Koha sends `application/octet-stream`.
            let ours = media_type(&hex(head));
            if koha_type == "application/pdf" {
                assert_eq!(ours, koha_type);
            } else {
                assert_eq!((koha_type, ours), ("application/octet-stream", "image/png"));
            }
        }
    }
}
