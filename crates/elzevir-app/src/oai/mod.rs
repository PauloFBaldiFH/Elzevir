// SPDX-License-Identifier: GPL-3.0-or-later
//! The OAI-PMH repository of the public catalog (docs/specs/opac/oai-pmh.md): the request
//! rules, the resumption token, Dublin Core and the response, over a read port.
//!
//! Koha: `Koha::OAI::Server::Repository` and the verbs under `Koha::OAI::Server`.

mod dublin_core;
mod items;
mod request;
mod response;
mod sets;

use std::collections::BTreeMap;

use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Limits, Record, Tag};

use crate::catalog::CatalogReadError;
use crate::export::{RecordExportError, RecordSource, public_marc_record, stored_record};
use crate::rdf::{IriBase, keep_public, rdf_xml_element, record_graph};

pub use dublin_core::{DcElement, dublin_core};
pub use request::{Datestamp, ListState, MetadataFormat, OaiErrorCode, Request, Verb, parse};
pub use response::marcxml_element;
pub use response::{Answer, respond};
pub(crate) use response::{dc_element, escape};
pub use sets::{
    MAX_SET_DESCRIPTION, MAX_SET_NAME, MAX_SETS, MAX_SPEC, OaiSet, OaiSetCommand, OaiSetEditor,
    OaiSetError, OaiSetFields, OaiSetId, OaiSetRefresh, OaiSetRefusal, OaiSetStore, SetFinder,
    SetReader, SetsNotRead, is_spec,
};

/// `[oai]` of `elzevir.toml`, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OaiSettings {
    /// The prefix of the identifiers (`OAI-PMH:archiveID`).
    pub repository_identifier: String,
    /// The public address of `/oai`.
    pub base_url: String,
    /// The repository's name.
    pub repository_name: String,
    /// At least one address.
    pub admin_emails: Vec<String>,
    /// Records per response (`OAI-PMH:MaxCount`).
    pub max_count: usize,
    /// Where the IRIs of the BIBFRAME format start, with the server's address for the
    /// covers and the deposits.
    pub resources: IriBase,
}

/// The header of one record: its Instance, when it last changed, and whether it goes out as
/// deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OaiHeader {
    /// The Instance.
    pub instance: InstanceId,
    /// When its version last moved, or when it was deleted, in UTC.
    pub datestamp: Datestamp,
    /// Deleted from the catalog, or hidden from the OPAC: nothing but this header goes out.
    pub deleted: bool,
}

/// Storage failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("catalog unavailable: {0}")]
pub struct OaiUnavailable(pub String);

/// Port: the records of the repository, with the stored records the export reads. The
/// store implements it.
pub trait OaiCatalog: RecordSource + Send + Sync {
    /// The earliest datestamp; `None` with no records.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn earliest(&self) -> Result<Option<Datestamp>, OaiUnavailable>;

    /// The header of `instance`; `None` when no Instance ever had the number.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn header(&self, instance: InstanceId) -> Result<Option<OaiHeader>, OaiUnavailable>;

    /// Up to `limit` headers from the Instance `from_id` on, in Instance order, with a
    /// datestamp between `from` and `until`, both inclusive; with `set`, only those of the
    /// set of that `setSpec` and of the ones below it, and one that left them goes out as
    /// deleted, dated by its leaving (item 11c).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn headers(
        &self,
        from_id: i64,
        from: Option<&Datestamp>,
        until: Option<&Datestamp>,
        set: Option<&str>,
        limit: usize,
    ) -> Result<Vec<OaiHeader>, OaiUnavailable>;

    /// Whether the library chose to send the Items with the records (item 15a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn sends_items(&self) -> Result<bool, OaiUnavailable>;

    /// Every set, by its `setSpec`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn oai_sets(&self) -> Result<Vec<OaiSet>, OaiUnavailable>;

    /// The `setSpec` of every set each of `instances` is in.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn sets_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, Vec<String>>, OaiUnavailable>;
}

/// The tag of Koha's Items.
const ITEMS: Tag = Tag::new(*b"952");

/// The MARC record of `instance`, as the export writes it, `with_items` or without them
/// (items 15 and 15a); `None` when it does not exist.
///
/// # Errors
///
/// [`OaiRecordError::Unavailable`] when storage fails, [`OaiRecordError::Invalid`] when
/// the record cannot be written.
pub fn marc(
    catalog: &dyn OaiCatalog,
    instance: InstanceId,
    with_items: bool,
) -> Result<Option<Record>, OaiRecordError> {
    match public_marc_record(catalog, instance, &Limits::default()) {
        Ok(record) => Ok(record.map(|mut record| {
            record
                .fields
                .retain(|field| with_items || field.tag() != ITEMS);
            record
        })),
        Err(RecordExportError::Read(error)) => Err(OaiUnavailable(error.to_string()).into()),
        Err(RecordExportError::Failure(error)) => Err(OaiRecordError::Invalid(error.to_string())),
    }
}

/// `instance` as BIBFRAME, the `rdf:RDF` element that goes in a response (item 16a): the
/// record the export writes, without what the public does not see, `with_items` or without
/// them (item 15a). `None` when it does not exist.
///
/// # Errors
///
/// When storage fails.
pub fn bibframe(
    catalog: &dyn OaiCatalog,
    instance: InstanceId,
    base: &IriBase,
    with_items: bool,
) -> Result<Option<String>, OaiUnavailable> {
    let unavailable = |error: CatalogReadError| OaiUnavailable(error.to_string());
    let Some(stored) = stored_record(catalog, instance).map_err(unavailable)? else {
        return Ok(None);
    };
    let covers = catalog.cover_ids(instance).map_err(unavailable)?;
    let deposit = catalog.deposit(instance).map_err(unavailable)?;
    let mut links = catalog.instance_links(instance).map_err(unavailable)?;
    links.hosts = harvested(catalog, links.hosts)?;
    links.parts = harvested(catalog, links.parts)?;
    let items = if with_items {
        items::shown(catalog, instance).map_err(unavailable)?
    } else {
        Vec::new()
    };
    // The summary holdings stay out: their notes are the staff's.
    let mut graph = record_graph(&stored, &items, &covers, deposit.as_ref(), &links, base);
    keep_public(&mut graph);
    Ok(Some(rdf_xml_element(
        &graph,
        MetadataFormat::Bibframe.schema(),
    )))
}

/// The Instances of `linked` that go out whole: a record never points at one the public
/// does not see.
fn harvested(
    catalog: &dyn OaiCatalog,
    linked: Vec<InstanceId>,
) -> Result<Vec<InstanceId>, OaiUnavailable> {
    let mut shown = Vec::with_capacity(linked.len());
    for instance in linked {
        if catalog
            .header(instance)?
            .is_some_and(|header| !header.deleted)
        {
            shown.push(instance);
        }
    }
    Ok(shown)
}

/// The MARC record of `instance` as the export writes it, with the Items, when the OPAC
/// shows it now: `None` when it is hidden or deleted, does not exist or cannot be written. The SRU
/// and Z39.50 servers check each record with it after the search (docs/specs/opac/sru.md,
/// item 15).
///
/// # Errors
///
/// When storage fails.
pub fn visible_marc(
    catalog: &dyn OaiCatalog,
    instance: InstanceId,
) -> Result<Option<Record>, OaiUnavailable> {
    match catalog.header(instance)? {
        Some(header) if !header.deleted => {}
        _ => return Ok(None),
    }
    match public_marc_record(catalog, instance, &Limits::default()) {
        Ok(record) => Ok(record),
        Err(RecordExportError::Read(error)) => Err(OaiUnavailable(error.to_string())),
        Err(RecordExportError::Failure(_)) => Ok(None),
    }
}

/// Why a record's metadata could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OaiRecordError {
    /// Storage failed.
    #[error(transparent)]
    Unavailable(#[from] OaiUnavailable),
    /// The record cannot be written as MARC.
    #[error("record cannot be written: {0}")]
    Invalid(String),
}
