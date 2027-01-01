// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded MARC framing shared by independent class projections.
use elzevir_marc::{
    Limits, MarcReader, MarcTextReader, MarcXmlReader, MrkLimits, ReadError, Record, XmlLimits,
};
use serde::{Deserialize, Serialize};
use std::io::BufRead;
/// MARC transport explicitly chosen for this member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// MARCXML, UTF-8.
    Xml,
    /// ISO 2709, with per-record decoding.
    Iso,
    /// `MarcEdit` mnemonic text, UTF-8.
    Mnemonic,
}

pub(super) fn visit(
    input: impl BufRead,
    transport: Transport,
    max_bytes: usize,
    max_records: usize,
    utf8_only: bool,
    mut append: impl FnMut(Record, Vec<u8>, u64, String) -> Result<(), String>,
) -> Result<(), String> {
    match transport {
        Transport::Xml => {
            let mut reader = MarcXmlReader::new(
                input,
                XmlLimits {
                    authorities: true,
                    max_input_bytes: max_bytes,
                    max_records,
                    ..XmlLimits::default()
                },
            );
            while let Some(record) = reader.next() {
                append(
                    record.map_err(|e| e.to_string())?,
                    reader.take_record_bytes(),
                    reader.record_offset(),
                    "UTF-8".into(),
                )?;
            }
        }
        Transport::Mnemonic => {
            let mut reader = MarcTextReader::new(
                input,
                MrkLimits {
                    max_input_bytes: max_bytes,
                    max_records,
                    ..MrkLimits::default()
                },
            )
            .with_authorities();
            while let Some(record) = reader.next() {
                append(
                    record.map_err(|e| e.to_string())?,
                    reader.take_record_bytes(),
                    reader.record_offset(),
                    "UTF-8".into(),
                )?;
            }
        }
        Transport::Iso => {
            let mut input = input.take(max_bytes as u64 + 1);
            let mut reader = MarcReader::new(&mut input, Limits::default());
            while let Some(result) = reader.next_record() {
                let raw = result.map_err(|error| match error {
                    ReadError::Record { offset, .. } => {
                        format!("invalid MARC ISO record at byte {offset}")
                    }
                    ReadError::Io(_) => "cannot read the MARC ISO input".to_owned(),
                })?;
                let mut record = Record::from_ref(&raw);
                let encoding = if utf8_only {
                    for field in &record.fields {
                        match field {
                            elzevir_marc::Field::Control { value, .. } => {
                                std::str::from_utf8(value)
                                    .map_err(|_| "expected UTF-8 MARC control")?;
                            }
                            elzevir_marc::Field::Data { subfields, .. } => {
                                for cell in subfields {
                                    std::str::from_utf8(&cell.value)
                                        .map_err(|_| "expected UTF-8 MARC field")?;
                                }
                            }
                        }
                    }
                    elzevir_marc::DetectedEncoding::Utf8
                } else {
                    record.marc21_to_utf8()
                };
                let bytes = raw.as_bytes().to_vec();
                append(
                    record,
                    bytes,
                    reader.record_offset(),
                    format!("{encoding:?}"),
                )?;
            }
            if input.limit() == 0 {
                return Err("MARC input limit exceeded".into());
            }
        }
    }
    Ok(())
}
