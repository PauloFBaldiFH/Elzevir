// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's repositories to harvest (`oai_servers`) for the switch
//! (docs/specs/catalog/oai-harvesting.md, items 21 to 21c).

use std::collections::BTreeMap;

use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, number, text};
use crate::harvest_sources::{HarvestSourceFields, HarvestSourceRefusal, Holds, MAX_SOURCE_NAME};

/// The preference with who hears about each harvest.
const REPORT: &str = "OAI-PMH:HarvestEmailReport";

/// What reading `oai_servers` found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarvestServersRead {
    /// The repositories that come, paused, in Koha's order.
    pub sources: Vec<HarvestSourceFields>,
    /// The names of the ones that had an XSLT over their records.
    pub transformed: Vec<String>,
    /// The ones that cannot be asked as Koha asked them, and why.
    pub left: Vec<(String, HarvestSourceRefusal)>,
    /// Whether the address of the report is no address, so it does not come.
    pub report_left: bool,
}

/// Reads the repositories into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let read = &mut plan.harvest_servers;
    let mut rows: Vec<&Row> = tables
        .get(&Table::HarvestServers)
        .into_iter()
        .flatten()
        .collect();
    if rows.is_empty() {
        return;
    }
    rows.sort_by_key(|row| number(text(row, "oai_server_id").as_deref()));
    let asked = preference(tables, REPORT).filter(|asked| !asked.trim().is_empty());
    // Koha gives the text as it is to the mail server, and nothing here takes two addresses.
    let report = asked
        .clone()
        .filter(|asked| elzevir_domain::acquisitions::vendor::is_email(asked.trim()));
    read.report_left = asked.is_some() && report.is_none();
    for row in rows {
        let name = name(row);
        let holds = match text(row, "recordtype").as_deref() {
            Some("authority") => Holds::Authorities,
            _ => Holds::Records,
        };
        let fields = HarvestSourceFields {
            name: name.clone(),
            address: address(row),
            holds,
            format: text(row, "dataformat").unwrap_or_else(|| "oai_dc".to_owned()),
            set: text(row, "oai_set"),
            own_network: false,
            // A person looks at it first: harvesting is something the library turns on.
            paused: true,
            daily: false,
            report_to: report.clone(),
        };
        match fields.checked() {
            Ok(fields) => {
                if text(row, "add_xslt").is_some() {
                    read.transformed.push(name);
                }
                read.sources.push(fields);
            }
            Err(why) => read.left.push((name, why)),
        }
    }
}

/// The address, which Koha's page asks for as "host + port + path".
fn address(row: &Row) -> String {
    let written = text(row, "endpoint").unwrap_or_default();
    let written = written.trim();
    if written.is_empty() || written.contains("://") {
        written.to_owned()
    } else {
        format!("http://{written}")
    }
}

/// The name on one line, cut to what a repository's name takes. Without a name the address
/// stands for it.
fn name(row: &Row) -> String {
    let line = text(row, "servername")
        .or_else(|| text(row, "endpoint"))
        .unwrap_or_default()
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cut: String = line.chars().take(MAX_SOURCE_NAME).collect();
    cut.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::harvest::RequestProblem;

    const COLUMNS: [&str; 7] = [
        "oai_server_id",
        "endpoint",
        "oai_set",
        "servername",
        "dataformat",
        "recordtype",
        "add_xslt",
    ];

    fn read_rows(rows: &[[&str; 7]], report: &str) -> HarvestServersRead {
        let cell = |value: &str| (!value.is_empty()).then(|| value.as_bytes().to_vec());
        let rows = rows
            .iter()
            .map(|row| {
                COLUMNS
                    .into_iter()
                    .zip(row)
                    .map(|(column, value)| (column, cell(value)))
                    .collect()
            })
            .collect();
        let preference = Row::from([("variable", cell(REPORT)), ("value", cell(report))]);
        let mut plan = KohaPlan::default();
        read(
            &BTreeMap::from([
                (Table::HarvestServers, rows),
                (Table::Preferences, vec![preference]),
            ]),
            &mut plan,
        );
        plan.harvest_servers
    }

    #[test]
    fn repositories_come_paused_with_what_koha_asked() {
        let read = read_rows(
            &[
                [
                    "2",
                    "journals.example/oai",
                    "",
                    "",
                    "oai_dc",
                    "biblio",
                    "dc.xsl",
                ],
                [
                    "1",
                    "https://network.example/oai",
                    "books",
                    "The  network",
                    "marcxml",
                    "biblio",
                    "",
                ],
                [
                    "3",
                    "https://names.example/oai",
                    "",
                    "Names",
                    "marcxml",
                    "authority",
                    "",
                ],
                [
                    "4",
                    "https://old.example/oai?verb=Identify",
                    "",
                    "Old",
                    "oai_dc",
                    "biblio",
                    "",
                ],
            ],
            " catalogue@library.example ",
        );
        let asked: Vec<_> = read
            .sources
            .iter()
            .map(|s| {
                (
                    s.name.as_str(),
                    s.address.as_str(),
                    s.set.as_deref(),
                    s.format.as_str(),
                    s.holds,
                )
            })
            .collect();
        assert_eq!(
            asked,
            [
                (
                    "The network",
                    "https://network.example/oai",
                    Some("books"),
                    "marcxml",
                    Holds::Records
                ),
                (
                    "journals.example/oai",
                    "http://journals.example/oai",
                    None,
                    "oai_dc",
                    Holds::Records
                ),
                (
                    "Names",
                    "https://names.example/oai",
                    None,
                    "marcxml",
                    Holds::Authorities
                ),
            ]
        );
        for source in &read.sources {
            assert!(source.paused && !source.daily);
            assert_eq!(
                source.report_to.as_deref(),
                Some("catalogue@library.example")
            );
        }
        assert_eq!(read.transformed, ["journals.example/oai"]);
        assert_eq!(
            read.left,
            [(
                "Old".to_owned(),
                HarvestSourceRefusal::Request(RequestProblem::Query)
            )]
        );
        assert!(!read.report_left);
    }

    #[test]
    fn a_report_to_more_than_one_address_is_told() {
        let server = [
            "1",
            "https://network.example/oai",
            "",
            "The network",
            "marcxml",
            "biblio",
            "",
        ];
        let read = read_rows(&[server], "a@library.example, b@library.example");
        assert!(read.report_left);
        assert_eq!(read.sources.first().unwrap().report_to, None);
        assert_eq!(
            read_rows(&[], "a@library.example"),
            HarvestServersRead::default()
        );
    }
}
