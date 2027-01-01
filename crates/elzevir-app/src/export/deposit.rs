// SPDX-License-Identifier: GPL-3.0-or-later
//! The published deposit of a record in the MARC exports (docs/specs/repository/deposit.md,
//! stage 5, item 26): one `856 40` with the stable page, derived at the boundary and never
//! stored in the record.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::ops::Deref;

use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Field, Record, Subfield, Tag};

use super::{ExportedDeposit, HeldItem, InstanceLinks, RecordSource, StoredRecord};
use crate::catalog::CatalogReadError;
use crate::covers::CoverId;
use crate::oai::{Datestamp, OaiCatalog, OaiHeader, OaiSet, OaiUnavailable};
use crate::repository::DepositId;

/// A record source with the server's public address, such as `https://library.example`,
/// which the MARC exports write the deposit's `856` with. Without an address they write
/// none: a record never names a server it cannot reach.
#[derive(Debug, Clone)]
pub struct Addressed<S> {
    source: S,
    address: Option<String>,
    preserved: bool,
}

impl<S> Addressed<S> {
    /// `source` with `address` (`None` writes no `856`); a trailing `/` is dropped.
    #[must_use]
    pub fn new(source: S, address: Option<String>) -> Self {
        let address = address.map(|address| address.trim_end_matches('/').to_owned());
        Self {
            source,
            address,
            preserved: true,
        }
    }

    /// The same source without the imports' preserved cells, for a reader who may not see
    /// them (docs/specs/catalog/import-recipe.md, Keeping preserved cells and lineage,
    /// points 7 and 8: they are for cataloguers).
    #[must_use]
    pub fn without_preserved(self) -> Self {
        Self {
            preserved: false,
            ..self
        }
    }
}

impl<S> RecordSource for Addressed<S>
where
    S: Deref,
    S::Target: RecordSource,
{
    fn records_after(
        &self,
        after: Option<InstanceId>,
        limit: NonZeroUsize,
    ) -> Result<Vec<StoredRecord>, CatalogReadError> {
        self.source.records_after(after, limit)
    }

    fn held_items(&self, instance: InstanceId) -> Result<Vec<HeldItem>, CatalogReadError> {
        self.source.held_items(instance)
    }

    fn cover_ids(&self, instance: InstanceId) -> Result<Vec<CoverId>, CatalogReadError> {
        self.source.cover_ids(instance)
    }

    fn deposit(&self, instance: InstanceId) -> Result<Option<ExportedDeposit>, CatalogReadError> {
        self.source.deposit(instance)
    }

    fn opens_on(
        &self,
        instance: InstanceId,
    ) -> Result<Option<jiff::civil::Date>, CatalogReadError> {
        self.source.opens_on(instance)
    }

    fn instance_links(&self, instance: InstanceId) -> Result<InstanceLinks, CatalogReadError> {
        self.source.instance_links(instance)
    }

    fn holdings(
        &self,
        instance: InstanceId,
    ) -> Result<Vec<super::HoldingsSummary>, CatalogReadError> {
        self.source.holdings(instance)
    }

    fn preserved_cells(&self, instance: InstanceId) -> Result<Vec<[String; 2]>, CatalogReadError> {
        if self.preserved {
            self.source.preserved_cells(instance)
        } else {
            Ok(Vec::new())
        }
    }

    fn of_partner(&self, instance: InstanceId) -> Result<bool, CatalogReadError> {
        self.source.of_partner(instance)
    }

    fn hidden_items(
        &self,
        instance: InstanceId,
    ) -> Result<std::collections::BTreeSet<usize>, CatalogReadError> {
        self.source.hidden_items(instance)
    }

    fn public_address(&self) -> Option<&str> {
        self.address.as_deref()
    }
}

impl<S> OaiCatalog for Addressed<S>
where
    S: Deref + Send + Sync,
    S::Target: OaiCatalog,
{
    fn earliest(&self) -> Result<Option<Datestamp>, OaiUnavailable> {
        self.source.earliest()
    }

    fn header(&self, instance: InstanceId) -> Result<Option<OaiHeader>, OaiUnavailable> {
        self.source.header(instance)
    }

    fn headers(
        &self,
        from_id: i64,
        from: Option<&Datestamp>,
        until: Option<&Datestamp>,
        set: Option<&str>,
        limit: usize,
    ) -> Result<Vec<OaiHeader>, OaiUnavailable> {
        self.source.headers(from_id, from, until, set, limit)
    }

    fn sends_items(&self) -> Result<bool, OaiUnavailable> {
        self.source.sends_items()
    }

    fn oai_sets(&self) -> Result<Vec<OaiSet>, OaiUnavailable> {
        self.source.oai_sets()
    }

    fn sets_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, Vec<String>>, OaiUnavailable> {
        self.source.sets_of(instances)
    }
}

/// What the `856` of one record's deposit says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DepositLocator {
    /// The path of the stable page, which marks an `856` as this deposit's.
    path: String,
    /// The stable page's address.
    page: String,
    /// The media type and size in bytes of the primary file, when it is sound.
    primary: Option<(String, u64)>,
}

/// The `856` of `instance`'s published deposit, when the source knows the server's
/// address and the Instance has one.
pub(super) fn locator<S: RecordSource + ?Sized>(
    source: &S,
    instance: InstanceId,
) -> Result<Option<DepositLocator>, CatalogReadError> {
    let Some(address) = source.public_address() else {
        return Ok(None);
    };
    Ok(source.deposit(instance)?.map(|deposit| {
        let path = deposit.page_path();
        DepositLocator {
            page: format!("{address}{path}"),
            path,
            primary: deposit
                .primary
                .map(|primary| (primary.media_type, primary.bytes)),
        }
    }))
}

/// Puts the deposit's `856` in `record`, in tag order, after taking out any `856` that
/// already names the deposit's page (a record imported back from this catalog's export).
/// MARC21 writes `40`: HTTP, the resource itself; UNIMARC defines only the access method.
pub(super) fn place(record: &mut Record, locator: &DepositLocator, unimarc: bool) {
    record
        .fields
        .retain(|field| !names_page(field, &locator.path));
    let mut subfields = vec![subfield(b'u', &locator.page)];
    if let Some((media_type, bytes)) = &locator.primary {
        subfields.push(subfield(b'q', media_type));
        subfields.push(subfield(b's', &bytes.to_string()));
    }
    let field = Field::Data {
        tag: Tag::new(*b"856"),
        indicators: if unimarc { *b"4 " } else { *b"40" },
        subfields,
    };
    let at = record
        .fields
        .iter()
        .position(|present| present.tag().as_bytes() > b"856")
        .unwrap_or(record.fields.len());
    record.fields.insert(at, field);
}

fn subfield(code: u8, value: &str) -> Subfield {
    Subfield {
        code,
        value: value.as_bytes().to_vec(),
    }
}

/// Whether `field` is an `856` with a `$u` that ends with `path`.
fn names_page(field: &Field, path: &str) -> bool {
    match field {
        Field::Data { tag, subfields, .. } if tag.as_bytes() == b"856" => subfields
            .iter()
            .any(|subfield| subfield.code == b'u' && subfield.value.ends_with(path.as_bytes())),
        _ => false,
    }
}

/// The deposit whose stable page `address` is: a web address whose path ends with
/// `/repository/` and the deposit's 32 lowercase hexadecimal digits, the shape the exports
/// write (item 26). The host is not compared: the server may have moved.
#[must_use]
pub fn deposit_of_page(address: &str) -> Option<DepositId> {
    let address = address.trim();
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))?;
    let (_, digits) = rest.rsplit_once("/repository/")?;
    let hex = digits.len() == 32
        && digits
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !hex {
        return None;
    }
    u128::from_str_radix(digits, 16).ok().map(DepositId)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locator(primary: Option<(&str, u64)>) -> DepositLocator {
        let path = format!("/repository/{:032x}", 0xabc_u128);
        DepositLocator {
            page: format!("https://library.example{path}"),
            path,
            primary: primary.map(|(media, bytes)| (media.to_owned(), bytes)),
        }
    }

    fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators,
            subfields: subfields
                .iter()
                .map(|(code, value)| subfield(*code, value))
                .collect(),
        }
    }

    fn record(fields: Vec<Field>) -> Record {
        Record {
            leader: *b"00000nam a2200000 a 4500",
            fields,
        }
    }

    #[test]
    fn the_field_goes_in_tag_order_and_replaces_the_one_of_the_same_page() {
        let old = "http://old.example/repository/00000000000000000000000000000abc";
        let mut marc = record(vec![
            data(*b"245", *b"00", &[(b'a', "Title")]),
            data(
                *b"856",
                *b"4 ",
                &[(b'u', "https://elsewhere.example/a.pdf")],
            ),
            data(*b"856", *b"40", &[(b'u', old)]),
            data(*b"952", *b"  ", &[(b'p', "1")]),
        ]);
        place(&mut marc, &locator(Some(("application/pdf", 1234))), false);
        let tags: Vec<_> = marc.fields.iter().map(|f| *f.tag().as_bytes()).collect();
        assert_eq!(tags, [*b"245", *b"856", *b"856", *b"952"]);
        assert_eq!(
            marc.fields[2],
            data(
                *b"856",
                *b"40",
                &[
                    (
                        b'u',
                        "https://library.example/repository/00000000000000000000000000000abc"
                    ),
                    (b'q', "application/pdf"),
                    (b's', "1234"),
                ]
            )
        );
    }

    #[test]
    fn a_deposit_without_a_sound_primary_file_gives_only_the_page() {
        let mut marc = record(Vec::new());
        place(&mut marc, &locator(None), true);
        let Field::Data {
            indicators,
            subfields,
            ..
        } = &marc.fields[0]
        else {
            panic!("a data field");
        };
        assert_eq!(indicators, b"4 ");
        assert_eq!(subfields.len(), 1);
    }

    #[test]
    fn only_the_shape_of_a_stable_page_names_a_deposit() {
        let page = "https://a.example/lib/repository/00000000000000000000000000000abc";
        assert_eq!(deposit_of_page(page), Some(DepositId(0xabc)));
        assert_eq!(
            deposit_of_page(&page.replace("https", "http")),
            Some(DepositId(0xabc))
        );
        for other in [
            "ftp://a.example/repository/00000000000000000000000000000abc",
            "https://a.example/repository/00000000000000000000000000000ABC",
            "https://a.example/repository/0abc",
            "https://a.example/repository/00000000000000000000000000000abc/files",
            "https://a.example/repository/00000000000000000000000000000abc?x=1",
            "https://a.example/record/1",
        ] {
            assert_eq!(deposit_of_page(other), None, "{other}");
        }
    }
}
