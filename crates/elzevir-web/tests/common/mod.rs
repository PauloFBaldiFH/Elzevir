// SPDX-License-Identifier: GPL-3.0-or-later
//! Fakes shared by the HTTP tests.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use elzevir_app::catalog::{
    CatalogReadError, CatalogReader, CodeLists, CopyNow, InstanceView, ItemStatus, ItemView, Named,
    Place, RecentInstance,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::listing::{CatalogListing, Family, FamilyCursor, FamilyHead};
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::search::{
    IndexBatch, SearchError, SearchHit, SearchIndex, SearchResults, SearchScope,
};
use elzevir_domain::catalog::{BranchId, InstanceId, PolicyId, SublocationId, WorkId};

/// One record: its version, the Instance and its Items.
pub(crate) type Record = (i64, InstanceView, Vec<ItemView>);

/// A catalog held in memory, counting how often records are read.
#[derive(Default)]
pub(crate) struct Catalog {
    /// Records by Instance, with their version and Items.
    pub(crate) records: Mutex<BTreeMap<i64, Record>>,
    /// Calls to [`CatalogReader::instance`].
    pub(crate) reads: AtomicUsize,
    /// What [`CatalogReader::deletion_preview`] answers, by its block.
    pub(crate) deletions: Mutex<Vec<elzevir_app::block_deletion::DeletionPreview>>,
    /// What [`CatalogReader::merge_preview`] answers, by the two blocks: the one that stays
    /// first.
    pub(crate) merges: Mutex<
        Vec<(
            [elzevir_domain::statement::EntityRef; 2],
            elzevir_app::record_merge::MergePreview,
        )>,
    >,
}

impl CatalogReader for Catalog {
    fn instance(&self, id: InstanceId) -> Result<Option<InstanceView>, CatalogReadError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self
            .records
            .lock()
            .unwrap()
            .get(&id.0)
            .map(|(_, view, _)| view.clone()))
    }

    fn withdrawn(&self, _: InstanceId) -> Result<bool, CatalogReadError> {
        Ok(false)
    }

    fn standing(&self, id: InstanceId) -> Result<InstanceId, CatalogReadError> {
        Ok(id)
    }

    fn items(&self, instance: InstanceId) -> Result<Vec<ItemView>, CatalogReadError> {
        Ok(self
            .records
            .lock()
            .unwrap()
            .get(&instance.0)
            .map(|(_, _, items)| items.clone())
            .unwrap_or_default())
    }

    fn work_title(&self, id: WorkId) -> Result<Option<String>, CatalogReadError> {
        Ok(self
            .records
            .lock()
            .unwrap()
            .values()
            .find(|(_, view, _)| view.work == id)
            .map(|(_, view, _)| view.work_title.clone()))
    }

    fn public_version(&self, id: InstanceId) -> Result<Option<i64>, CatalogReadError> {
        Ok(self
            .records
            .lock()
            .unwrap()
            .get(&id.0)
            .map(|(version, _, _)| *version))
    }

    fn item_statuses(
        &self,
        instances: &[InstanceId],
        _: OpacSight,
    ) -> Result<Vec<CopyNow>, CatalogReadError> {
        Ok(instances
            .iter()
            .flat_map(|id| {
                self.items(*id)
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |item| CopyNow {
                        instance: *id,
                        home: item.home_branch,
                        holding: item.holding_branch,
                        state: item.state(),
                    })
            })
            .collect())
    }

    fn online_access(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, String>, CatalogReadError> {
        let records = self.records.lock().unwrap();
        Ok(instances
            .iter()
            .filter_map(|id| {
                let (_, view, _) = records.get(&id.0)?;
                let first = view
                    .electronic_locations
                    .iter()
                    .find(|location| location.gives_online_access())?;
                Some((*id, first.address.clone()))
            })
            .collect())
    }

    fn moving_item(
        &self,
        id: elzevir_domain::catalog::ItemId,
    ) -> Result<Option<elzevir_app::item_move::MovingItem>, CatalogReadError> {
        // Item 3 is the one the listing finds by barcode `000123` on Instance 10, with a
        // hold that names it.
        Ok((id.0 == 3).then(|| elzevir_app::item_move::MovingItem {
            item: id,
            instance: InstanceId(10),
            version: 1,
            barcode: Some("000123".to_owned()),
            call_number: Some("869.3 A848d".to_owned()),
            holds: 1,
        }))
    }

    fn moving_instance(
        &self,
        id: InstanceId,
    ) -> Result<Option<elzevir_app::instance_move::MovingInstance>, CatalogReadError> {
        let records = self.records.lock().unwrap();
        Ok(records.get(&id.0).map(|(version, view, items)| {
            elzevir_app::instance_move::MovingInstance {
                instance: id,
                version: *version,
                title: view.title.clone(),
                place: view.place.clone(),
                publisher: view.publisher.clone(),
                date: view.date.clone(),
                items: items.len(),
                from: elzevir_app::instance_move::MoveWork {
                    id: view.work,
                    title: view.work_title.clone(),
                    agent: None,
                    family: FamilyHead::Work(view.work),
                },
                last: records
                    .values()
                    .filter(|(_, other, _)| other.work == view.work)
                    .count()
                    == 1,
                related: false,
            }
        }))
    }

    /// Hub 16 holds Works 202 and 203, volumes of a series.
    fn deletions(
        &self,
        _: &elzevir_app::bin_listing::BinQuery,
    ) -> Result<elzevir_app::bin_listing::BinPage, CatalogReadError> {
        Ok(elzevir_app::bin_listing::BinPage::default())
    }

    fn past_deletions(&self, _: jiff::civil::Date) -> Result<Vec<i64>, CatalogReadError> {
        Ok(Vec::new())
    }

    fn deletion(
        &self,
        _: i64,
    ) -> Result<Option<elzevir_app::bin_listing::BinDeletion>, CatalogReadError> {
        Ok(None)
    }

    fn described(
        &self,
        _: elzevir_domain::statement::EntityRef,
    ) -> Result<Option<elzevir_app::bin_listing::DescribedBlock>, CatalogReadError> {
        Ok(None)
    }

    fn series_hub(
        &self,
        id: elzevir_domain::catalog::HubId,
    ) -> Result<Option<elzevir_app::hub_series::SeriesHub>, CatalogReadError> {
        use elzevir_app::hub_series::{SeriesHub, SeriesWork};
        Ok((id.0 == 16).then(|| SeriesHub {
            hub: id,
            version: 1,
            title: "Diary of a wimpy kid".to_owned(),
            works: vec![
                SeriesWork {
                    work: WorkId(202),
                    version: 1,
                    title: "Diário de um banana : um romance em quadrinhos".to_owned(),
                },
                SeriesWork {
                    work: WorkId(203),
                    version: 1,
                    title: "Diário de um banana : Rodrick é o cara".to_owned(),
                },
            ],
        }))
    }

    /// Work 202 is one of two in Hub 16, Work 204 the last one; any other is in none.
    fn moving_work(
        &self,
        id: WorkId,
    ) -> Result<Option<elzevir_app::work_move::MovingWork>, CatalogReadError> {
        use elzevir_app::work_move::{LeftHub, MovingWork};
        Ok((id.0 != 99).then(|| MovingWork {
            work: id,
            version: 1,
            title: "Dom Casmurro".to_owned(),
            agent: None,
            from: [202, 204].contains(&id.0).then(|| LeftHub {
                hub: elzevir_domain::catalog::HubId(16),
                title: "Diary of a wimpy kid".to_owned(),
                last: id.0 == 204,
                kept_by: None,
            }),
        }))
    }

    fn move_work(
        &self,
        id: WorkId,
    ) -> Result<Option<elzevir_app::instance_move::MoveWork>, CatalogReadError> {
        Ok(self
            .records
            .lock()
            .unwrap()
            .values()
            .find(|(_, view, _)| view.work == id)
            .map(|(_, view, _)| elzevir_app::instance_move::MoveWork {
                id,
                title: view.work_title.clone(),
                agent: None,
                family: FamilyHead::Work(id),
            }))
    }

    fn deletion_preview(
        &self,
        block: elzevir_domain::statement::EntityRef,
    ) -> Result<Option<elzevir_app::block_deletion::DeletionPreview>, CatalogReadError> {
        Ok(self
            .deletions
            .lock()
            .unwrap()
            .iter()
            .find(|preview| preview.block == block)
            .cloned())
    }

    fn merge_preview(
        &self,
        kept: elzevir_domain::statement::EntityRef,
        absorbed: elzevir_domain::statement::EntityRef,
    ) -> Result<Option<elzevir_app::record_merge::MergePreview>, CatalogReadError> {
        Ok(self
            .merges
            .lock()
            .unwrap()
            .iter()
            .find(|(pair, _)| *pair == [kept, absorbed])
            .map(|(_, preview)| preview.clone()))
    }

    fn codes(&self) -> Result<CodeLists, CatalogReadError> {
        let edge = |table, code: &str, name: &str| NamedCode {
            table,
            code: code.to_owned(),
            name: name.to_owned(),
        };
        Ok(CodeLists {
            not_lent_in_koha: BTreeSet::new(),
            contacts: Vec::new(),
            groups: Vec::new(),
            not_public: BTreeSet::new(),
            without_pickup: BTreeSet::new(),
            barcode_prefixes: Vec::new(),
            work_networks: BTreeMap::new(),
            requests_mails: BTreeMap::new(),
            registration_branches: BTreeSet::new(),
            new_item_places: BTreeMap::from([(BranchId(1), SublocationId(1))]),
            read_here: vec![2],
            branches: vec![
                Named {
                    id: BranchId(1),
                    name: "Main Library".to_owned(),
                },
                Named {
                    id: BranchId(2),
                    name: "East Branch".to_owned(),
                },
            ],
            policies: vec![Named {
                id: PolicyId(1),
                name: "Normal loan".to_owned(),
            }],
            locations: vec![Place {
                id: SublocationId(1),
                branch: BranchId(1),
                name: "General stacks".to_owned(),
            }],
            collections: Vec::new(),
            edge: vec![
                edge(CodeTable::Branch, "CENTRAL", "Main Library"),
                edge(CodeTable::Location, "STACKS", "General stacks"),
                edge(CodeTable::ItemType, "T1", "Normal loan"),
            ],
            digital_collections: BTreeMap::new(),
        })
    }

    fn recent_instances(&self, limit: usize) -> Result<Vec<RecentInstance>, CatalogReadError> {
        Ok(self
            .records
            .lock()
            .unwrap()
            .values()
            .rev()
            .filter(|(_, view, _)| !view.opac_hidden)
            .take(limit)
            .map(|(_, view, items)| RecentInstance {
                id: view.id,
                title: view.title.clone(),
                contributor: view.contributors.first().map(|main| main.name.clone()),
                date: view.date.clone(),
                call_number: items.iter().find_map(|item| item.call_number.clone()),
            })
            .collect())
    }
}

/// An index that answers every query with the same hits.
#[derive(Default)]
pub(crate) struct Index(pub(crate) Vec<SearchHit>);

impl SearchIndex for Index {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(0)
    }

    fn apply(&self, _: IndexBatch) -> Result<(), SearchError> {
        Ok(())
    }

    fn search(
        &self,
        asked: &elzevir_app::search::SearchQuery<'_>,
        _: SearchScope,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        if asked.text == "offlinefixture" {
            return Err(SearchError("private index diagnostic".into()));
        }
        // A misspelt word finds nothing; its spelling suggestion is below.
        if asked.text.contains("vemto") {
            return Ok(SearchResults {
                total: 0,
                hits: Vec::new(),
            });
        }
        Ok(SearchResults {
            total: self.0.len(),
            hits: self.0.iter().skip(offset).take(limit).cloned().collect(),
        })
    }

    fn among(
        &self,
        instances: &[InstanceId],
        _: SearchScope,
        _: Option<elzevir_app::search::Sort>,
        offset: usize,
        limit: usize,
    ) -> Result<SearchResults, SearchError> {
        let seen: Vec<_> = instances
            .iter()
            .filter_map(|id| self.0.iter().find(|hit| hit.instance == *id))
            .collect();
        Ok(SearchResults {
            total: seen.len(),
            hits: seen.into_iter().skip(offset).take(limit).cloned().collect(),
        })
    }

    fn browse(
        &self,
        _: elzevir_app::browse::BrowseField,
        _: &elzevir_app::browse::BrowseFrom,
        _: SearchScope,
    ) -> Result<elzevir_app::browse::BrowsePage, SearchError> {
        use elzevir_app::browse::{BrowsePage, Heading};
        // Two headings, with a page on each side.
        let heading = |text: &str, key: &str, instances| Heading {
            text: text.to_owned(),
            key: key.to_owned(),
            instances,
        };
        Ok(BrowsePage {
            headings: vec![
                heading("Machado de Assis", "machado de assis", 3),
                heading("Machado, Ana Maria", "machado ana maria", 1),
            ],
            previous: Some("machado de assis".to_owned()),
            next: Some("maciel".to_owned()),
        })
    }

    fn nearest_word(
        &self,
        _: elzevir_app::field_search::SearchField,
        word: &str,
    ) -> Result<Option<String>, SearchError> {
        Ok((word == "vemto").then(|| "vento".to_owned()))
    }

    fn facets(
        &self,
        asked: &elzevir_app::search::SearchQuery<'_>,
        _: SearchScope,
    ) -> Result<elzevir_app::search::FacetCounts, SearchError> {
        use elzevir_app::search::{Facet, FacetCounts, FacetValue};
        // A search whose facets cannot be counted, for the answers that must not count.
        if asked.text == "uncountedfixture" {
            return Err(SearchError("facets were counted".into()));
        }
        // Every hit is in Portuguese; a third of them also in English.
        let value = |value: &str, families| FacetValue {
            value: value.to_owned(),
            families,
        };
        let n = self.0.len();
        Ok(FacetCounts {
            families: n,
            facets: if n == 0 {
                Vec::new()
            } else {
                vec![(
                    Facet::Language,
                    vec![value("por", n), value("eng", n / 3 + 1)],
                )]
            },
        })
    }
}

/// Families held in memory, in listing order.
#[derive(Default)]
pub(crate) struct Families(pub(crate) Vec<Family>);

impl CatalogListing for Families {
    fn families_after(
        &self,
        after: Option<&FamilyCursor>,
        limit: NonZeroUsize,
    ) -> Result<Vec<Family>, CatalogReadError> {
        Ok(self
            .0
            .iter()
            .filter(|family| after.is_none_or(|after| &family.cursor > after))
            .take(limit.get())
            .cloned()
            .collect())
    }

    fn families(&self, heads: &[FamilyHead]) -> Result<Vec<Family>, CatalogReadError> {
        Ok(heads
            .iter()
            .filter_map(|head| self.0.iter().find(|family| family.cursor.head == *head))
            .cloned()
            .collect())
    }

    /// Barcode `000123` is Item 3 of Instance 10 (Work 1), whose ISBN is 9788535910667.
    fn scanned(
        &self,
        code: elzevir_app::listing::ScanCode<'_>,
    ) -> Result<Option<elzevir_app::listing::Scanned>, CatalogReadError> {
        use elzevir_app::listing::{ScanCode, Scanned};
        let item = match code {
            ScanCode::Barcode("000123") => Some(elzevir_domain::catalog::ItemId(3)),
            ScanCode::Isbn("9788535910667") => None,
            _ => return Ok(None),
        };
        Ok(Some(Scanned {
            head: FamilyHead::Work(WorkId(1)),
            instance: InstanceId(10),
            item,
        }))
    }
}

/// Stored records held in memory, in Instance order.
pub(crate) struct Records(pub(crate) Vec<elzevir_app::export::StoredRecord>);

impl elzevir_app::export::RecordSource for Records {
    fn records_after(
        &self,
        after: Option<InstanceId>,
        limit: NonZeroUsize,
    ) -> Result<Vec<elzevir_app::export::StoredRecord>, CatalogReadError> {
        Ok(self
            .0
            .iter()
            .filter(|stored| after.is_none_or(|after| stored.instance > after))
            .take(limit.get())
            .cloned()
            .collect())
    }

    fn held_items(
        &self,
        _instance: InstanceId,
    ) -> Result<Vec<elzevir_app::rdf::HeldItem>, CatalogReadError> {
        Ok(Vec::new())
    }

    /// Every Instance has one cover, numbered ten times its own number.
    fn cover_ids(
        &self,
        instance: InstanceId,
    ) -> Result<Vec<elzevir_app::covers::CoverId>, CatalogReadError> {
        Ok(vec![elzevir_app::covers::CoverId(instance.0 * 10)])
    }
    fn deposit(
        &self,
        _instance: InstanceId,
    ) -> Result<Option<elzevir_app::export::ExportedDeposit>, CatalogReadError> {
        Ok(None)
    }
}

/// A host row naming record 404, in an edit or a new part, stands for a record removed
/// since the form was read (parts-and-host.md, items 22 and 23).
fn host_refusal(edit: &elzevir_app::editing::Edit) -> Option<elzevir_app::catalog::CatalogRefusal> {
    use elzevir_app::catalog::{CatalogRefusal, InstanceChange};
    use elzevir_app::editing::Edit;
    use elzevir_app::host_editing::{HostProblem, HostRefusal, HostTarget};
    let choices = match edit {
        Edit::Instance(update) => update
            .changes
            .iter()
            .rev()
            .find_map(|change| match change {
                InstanceChange::Hosts(choices) => Some(choices),
                _ => None,
            })?,
        Edit::NewPart(part) => &part.hosts,
        _ => return None,
    };
    let refused: Vec<HostRefusal> = choices
        .iter()
        .enumerate()
        .filter(|(_, choice)| matches!(choice.host, HostTarget::Record(record) if record.0 == 404))
        .map(|(row, _)| HostRefusal {
            row,
            problem: HostProblem::Unknown,
        })
        .collect();
    (!refused.is_empty()).then_some(CatalogRefusal::Hosts(refused))
}

/// Records edits from the screen. An edit read at version 1 is accepted and moves to 2;
/// any other version is stale, as if someone else had edited first. Creations are
/// accepted, except a new Instance of Work 404, which does not exist; a link of an
/// authority named `Linked` is refused as already there; a batch change that sets
/// shelving place 404 is refused for one Item, and otherwise reaches two Items an Instance.
#[derive(Default)]
pub(crate) struct Editor(
    pub(crate) Mutex<Vec<(elzevir_app::staff::StaffId, elzevir_app::editing::Edit)>>,
);

impl elzevir_app::editing::CatalogEditor for Editor {
    fn apply(
        &self,
        actor: elzevir_app::staff::StaffId,
        edit: elzevir_app::editing::Edit,
    ) -> Result<elzevir_app::catalog::CatalogOutput, elzevir_app::editing::EditFailed> {
        use elzevir_app::catalog::CatalogRefusal;
        use elzevir_app::editing::{Edit, EditFailed};
        if let Some(refusal) = refused(&edit) {
            return Err(EditFailed::Refused(refusal));
        }
        let read = match &edit {
            Edit::Work(update) => update.row_version,
            Edit::ConfirmIdentifier(change) => change.version,
            Edit::ConfirmIdentifiers(changes) => changes
                .iter()
                .find(|c| c.version != 1)
                .map_or(1, |c| c.version),
            Edit::Instance(update) => update.row_version,
            Edit::Items(update) => update.row_version,
            Edit::MoveItem(movement) => movement.version,
            Edit::MoveInstance(movement) => movement.version,
            Edit::MoveWork(movement) => movement.version,
            Edit::Unlink(unlink) => unlink_read(unlink)?,
            Edit::NameInWork(change) => name_read(change)?,
            // Version 9 of the kept authority stands for one of another kind by now.
            Edit::Merge(merge) if merge.into_version == 9 => {
                return Err(EditFailed::Refused(CatalogRefusal::MergeKindDiffers));
            }
            Edit::Merge(merge) => merge.from_version,
            Edit::Distinct(marked) => distinct_read(marked.one)?,
            Edit::DeleteUnused(deletion) => unused_read(deletion)?,
            Edit::MakeAuthority(new) => made_read(new)?,
            Edit::DescribeAuthority(written) => written.version,
            Edit::RelateAuthorities(relating) => related_read(relating)?,
            Edit::LinkToRecords(linking) => linking_read(linking),
            Edit::HubToSeries(change) => change.version,
            Edit::Statements(edit) => edit.row_version,
            Edit::Agent(update) => update.row_version,
            Edit::NewInstance(new) if new.work.0 == 404 => {
                return Err(EditFailed::Refused(CatalogRefusal::UnknownWork(new.work)));
            }
            Edit::NewExpression(new) | Edit::NewRelatedWork(new) if new.of.0 == 404 => {
                return Err(EditFailed::Refused(CatalogRefusal::UnknownWork(new.of)));
            }
            Edit::Registry(change) => {
                if let Err(refusal) = elzevir_app::registries::checked(change.clone()) {
                    return Err(EditFailed::Refused(CatalogRefusal::Registry(refusal)));
                }
                1
            }
            Edit::Subject(update) => update.row_version,
            Edit::Link(link) => link_read(link)?,
            Edit::BatchItems(change) => batch_read(change)?,
            Edit::SavedList(_)
            | Edit::SavedSearch(_)
            | Edit::Template(_)
            | Edit::NewRecord(_)
            | Edit::NewPart(_)
            | Edit::NewWork(_)
            | Edit::NewInstance(_)
            | Edit::NewExpression(_)
            | Edit::NewRelatedWork(_)
            | Edit::Inventory(_)
            | Edit::ItemList(_)
            | Edit::DeleteBlock(_)
            | Edit::Restore(_)
            | Edit::RestoreDeletion(_)
            | Edit::FinishCataloging(_)
            | Edit::AddDeskRecord(_)
            | Edit::ReviewDeskRecord(_)
            | Edit::PurgeDeletion(_)
            | Edit::UndoSave(_)
            | Edit::UndoMerge(_)
            | Edit::UndoAuthorityMerge(_)
            | Edit::TellApart(_)
            | Edit::MergeInstances(_)
            | Edit::MergeWorks(_)
            | Edit::MergeHubs(_)
            | Edit::Batch(_)
            | Edit::CallNumbers(_)
            | Edit::KeepNumbers(_)
            | Edit::TellLabels(_)
            | Edit::Import(_)
            | Edit::TemporaryPlace(_)
            | Edit::DeleteItems(_) => 1,
        };
        check_revision(read)?;
        let output = output_of(&edit);
        self.0.lock().unwrap().push((actor, edit));
        Ok(output)
    }
}

/// The version read of a linking; the heading "Linked" is refused, and so is the
/// place "Curitiba (PR)", as if the Instance stated others.
fn link_read(
    link: &elzevir_app::catalog::WorkAuthority,
) -> Result<i64, elzevir_app::editing::EditFailed> {
    use elzevir_app::catalog::{AuthorityRole as Role, CatalogRefusal};
    let (Role::Contribution { heading, .. }
    | Role::EditionContribution { heading, .. }
    | Role::Subject { heading, .. }
    | Role::PublicationPlace { heading, .. }) = &link.role;
    if heading == "Linked" {
        return Err(elzevir_app::editing::EditFailed::Refused(
            CatalogRefusal::AlreadyLinked(heading.clone()),
        ));
    }
    Ok(1)
}

/// The version an unlinking read: refused without a Work, or with one above 2.
fn unlink_read(
    unlink: &elzevir_app::authority_unlink::AuthorityUnlink,
) -> Result<i64, elzevir_app::editing::EditFailed> {
    use elzevir_app::catalog::CatalogRefusal;
    use elzevir_app::editing::EditFailed;
    if let ([], Some(first)) = (unlink.works.as_slice(), unlink.editions.first()) {
        return Ok(i64::from(first.version == 4));
    }
    let Some(first) = unlink.works.first() else {
        return Err(EditFailed::Refused(CatalogRefusal::NothingToUnlink));
    };
    if let Some(other) = unlink.works.iter().find(|w| w.work.0 > 2) {
        return Err(EditFailed::Refused(CatalogRefusal::NotLinked(other.work)));
    }
    Ok(first.version)
}

/// The refusals that depend on what the edit names, not on the version it read.
fn refused(edit: &elzevir_app::editing::Edit) -> Option<elzevir_app::catalog::CatalogRefusal> {
    heading_taken(edit)
        .or_else(|| host_refusal(edit))
        .or_else(|| block_refusal(edit))
        .or_else(|| merge_refusal(edit))
        .or_else(|| saved_refusal(edit))
}

/// The refusals of a saved list or a saved search.
fn saved_refusal(
    edit: &elzevir_app::editing::Edit,
) -> Option<elzevir_app::catalog::CatalogRefusal> {
    use elzevir_app::catalog::CatalogRefusal;
    use elzevir_app::editing::Edit;
    match edit {
        Edit::SavedList(change) => saved_list_refusal(change).map(CatalogRefusal::SavedList),
        Edit::SavedSearch(change) => saved_search_refusal(change).map(CatalogRefusal::SavedSearch),
        _ => None,
    }
}

/// Block 404 is gone, 13 is kept, and one read at another version than 1 changed.
fn block_refusal(
    edit: &elzevir_app::editing::Edit,
) -> Option<elzevir_app::catalog::CatalogRefusal> {
    use elzevir_app::block_deletion::DeletionRefusal;
    use elzevir_app::catalog::CatalogRefusal;
    let elzevir_app::editing::Edit::DeleteBlock(deletion) = edit else {
        return None;
    };
    let refusal = match deletion.block.id {
        404 => DeletionRefusal::Gone(deletion.block),
        13 => DeletionRefusal::Kept(Vec::new()),
        _ => {
            let changed = deletion.read.iter().find(|read| read.version != 1)?;
            DeletionRefusal::Changed(changed.block)
        }
    };
    Some(CatalogRefusal::Deletion(refusal))
}

/// What a merge names: the one that stays, the one that goes, and the versions read of each.
fn merge_pair(
    edit: &elzevir_app::editing::Edit,
) -> Option<([elzevir_domain::statement::EntityRef; 2], [i64; 2])> {
    use elzevir_app::editing::Edit;
    use elzevir_domain::statement::{EntityKind, EntityRef};
    let pair = |entity, ids: [i64; 2]| ids.map(|id| EntityRef { entity, id });
    Some(match edit {
        Edit::MergeInstances(merge) => (
            pair(EntityKind::Instance, [merge.kept.id.0, merge.absorbed.id.0]),
            [merge.kept.version, merge.absorbed.version],
        ),
        Edit::MergeWorks(merge) => (
            pair(EntityKind::Work, [merge.kept.id.0, merge.absorbed.id.0]),
            [merge.kept.version, merge.absorbed.version],
        ),
        Edit::MergeHubs(merge) => (
            pair(EntityKind::Hub, [merge.kept.id.0, merge.absorbed.id.0]),
            [merge.kept.version, merge.absorbed.version],
        ),
        _ => return None,
    })
}

/// A merge into block 13 lacks an answer, and one read at another version than 1 changed.
fn merge_refusal(
    edit: &elzevir_app::editing::Edit,
) -> Option<elzevir_app::catalog::CatalogRefusal> {
    use elzevir_app::catalog::CatalogRefusal;
    use elzevir_app::record_merge::MergeRefusal;
    let ([kept, _], read) = merge_pair(edit)?;
    if let Some(read) = read.into_iter().find(|read| *read != 1) {
        return Some(CatalogRefusal::Stale { read, current: 1 });
    }
    (kept.id == 13).then_some(CatalogRefusal::Merge(MergeRefusal::UndecidedHub))
}

/// A batch of call numbers with nothing to do: no page runs one yet, and the store's own tests
/// prove it.
fn call_batch_output() -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::CallNumbers(elzevir_app::call_batches::CallSlice {
        batch: elzevir_domain::catalog::BatchId(1),
        changed: Vec::new(),
        left: Vec::new(),
        right: 0,
        kept: 0,
        finished: true,
    })
}

/// A batch of records in which every one changes.
fn batch_output(
    command: &elzevir_app::record_batches::RecordBatchCommand,
) -> elzevir_app::catalog::CatalogOutput {
    use elzevir_app::catalog::CatalogOutput;
    use elzevir_app::record_batches::{RecordBatchCommand, RecordSlice};
    CatalogOutput::Batch(match command {
        RecordBatchCommand::Open { .. } => RecordSlice {
            batch: elzevir_domain::catalog::BatchId(1),
            changed: Vec::new(),
            left: Vec::new(),
            right: 0,
            finished: false,
        },
        RecordBatchCommand::Change {
            batch,
            records,
            last,
            ..
        } => RecordSlice {
            batch: *batch,
            changed: records
                .iter()
                .map(|record| elzevir_domain::statement::EntityRef {
                    entity: elzevir_domain::statement::EntityKind::Instance,
                    id: record.id,
                })
                .collect(),
            left: Vec::new(),
            right: 0,
            finished: *last,
        },
        RecordBatchCommand::Undo { batch, .. } | RecordBatchCommand::Empty { batch, .. } => {
            RecordSlice {
                batch: *batch,
                changed: Vec::new(),
                left: Vec::new(),
                right: 0,
                finished: true,
            }
        }
    })
}

/// A merge that moved one Item and two holds, and left block 7 empty.
fn blocks_merged(edit: &elzevir_app::editing::Edit) -> elzevir_app::catalog::CatalogOutput {
    use elzevir_domain::statement::{EntityKind, EntityRef};
    let ([kept, absorbed], _) = merge_pair(edit).unwrap();
    elzevir_app::catalog::CatalogOutput::Merged(elzevir_app::record_merge::Merged {
        batch: elzevir_domain::catalog::BatchId(1),
        entry: 77,
        kept,
        absorbed,
        above: None,
        moved: vec![EntityRef {
            entity: EntityKind::Item,
            id: 20,
        }],
        holds: 2,
        emptied: vec![EntityRef {
            entity: EntityKind::Work,
            id: 7,
        }],
        named: Vec::new(),
    })
}

/// What a deletion took: the blocks it read and, of the Items, one.
fn block_deleted(
    deletion: &elzevir_app::block_deletion::BlockDeletion,
) -> elzevir_app::block_deletion::DeletedBlock {
    use elzevir_domain::statement::EntityKind;
    let of = |kind| {
        deletion
            .read
            .iter()
            .filter(move |read| read.block.entity == kind)
            .map(|read| read.block.id)
    };
    elzevir_app::block_deletion::DeletedBlock {
        hub: None,
        works: of(EntityKind::Work).map(WorkId).collect(),
        instances: of(EntityKind::Instance).map(InstanceId).collect(),
        items: deletion
            .with_items
            .then_some(elzevir_domain::catalog::ItemId(1))
            .into_iter()
            .collect(),
        holds: 1,
        above: Some(elzevir_domain::statement::EntityRef {
            entity: EntityKind::Hub,
            id: 7,
        }),
    }
}

fn check_revision(read: i64) -> Result<(), elzevir_app::editing::EditFailed> {
    use elzevir_app::catalog::CatalogRefusal;
    use elzevir_app::editing::EditFailed;
    if read != 1 {
        return Err(EditFailed::Refused(CatalogRefusal::Stale {
            read,
            current: 2,
        }));
    }
    Ok(())
}

/// Agent 404 stands for one removed since the list was read.
fn distinct_read(
    one: elzevir_app::authority_unlink::LinkedAuthority,
) -> Result<i64, elzevir_app::editing::EditFailed> {
    use elzevir_app::authority_unlink::LinkedAuthority;
    use elzevir_app::catalog::CatalogRefusal;
    if let LinkedAuthority::Agent(id) = one
        && id.0 == 404
    {
        return Err(elzevir_app::editing::EditFailed::Refused(
            CatalogRefusal::UnknownAgent(id),
        ));
    }
    Ok(1)
}

/// The version a name corrected in one Work was read at. "Assis, Machado de, 1839-1908" is
/// the agent's own name, and two others are called "Smith, John".
fn name_read(
    change: &elzevir_app::authority_in_work::NameInWork,
) -> Result<i64, elzevir_app::editing::EditFailed> {
    use elzevir_app::catalog::CatalogRefusal;
    let refusal = match change.heading.as_str() {
        "Assis, Machado de, 1839-1908" => CatalogRefusal::SameName(change.heading.clone()),
        "Smith, John" => CatalogRefusal::SeveralNamed(change.heading.clone()),
        _ => return Ok(change.work.version),
    };
    Err(elzevir_app::editing::EditFailed::Refused(refusal))
}

/// A rename to `Taken`, the heading of agent 2 and subject 2; and an edit of agent 1 that
/// was to change another number of Works than its 3.
fn heading_taken(
    edit: &elzevir_app::editing::Edit,
) -> Option<elzevir_app::catalog::CatalogRefusal> {
    use elzevir_app::catalog::CatalogRefusal;
    use elzevir_app::editing::Edit;
    let heading = "Taken".to_owned();
    match edit {
        Edit::Agent(update) if update.changes.iter().any(is_term_taken) => {
            Some(CatalogRefusal::SearchTermIsAName {
                term: "taken".to_owned(),
                name: heading,
            })
        }
        Edit::Agent(update) if update.changes.iter().any(is_no_identifier) => {
            Some(CatalogRefusal::NotAnIdentifier("12".to_owned()))
        }
        Edit::Agent(update) if renamed_to_taken(&update.changes) => {
            Some(CatalogRefusal::AgentHeadingTaken {
                heading,
                other: elzevir_domain::catalog::AgentId(2),
            })
        }
        Edit::Subject(update) if renamed_to_taken(&update.changes) => {
            Some(CatalogRefusal::SubjectHeadingTaken {
                heading,
                other: elzevir_domain::catalog::SubjectId(2),
            })
        }
        Edit::Agent(update) => update
            .works
            .filter(|read| *read != 3)
            .map(|read| CatalogRefusal::ReachChanged { read, current: 3 }),
        _ => None,
    }
}

/// Whether a change adds the search-only term `taken`, a name of the authority.
fn is_term_taken(change: &elzevir_app::catalog::AgentChange) -> bool {
    matches!(change, elzevir_app::catalog::AgentChange::SearchTerms(terms)
        if terms.iter().any(|term| term == "taken"))
}

/// Whether a change gives the identifier `12`, which says no dataset.
fn is_no_identifier(change: &elzevir_app::catalog::AgentChange) -> bool {
    matches!(change, elzevir_app::catalog::AgentChange::Identifiers(values)
        if values.iter().any(|value| value == "12"))
}

/// Whether an authority edit renames it to `Taken`, the heading of another one.
fn renamed_to_taken(changes: &[elzevir_app::catalog::AgentChange]) -> bool {
    changes.iter().any(
        |change| matches!(change, elzevir_app::catalog::AgentChange::Heading(h) if h == "Taken"),
    )
}

/// One agent, 1, named by three Works with four Instances; one subject, 1, of two Works
/// with two Instances.
pub(crate) struct Authorities;

impl elzevir_app::authorities::AuthorityReader for Authorities {
    fn agent(
        &self,
        id: elzevir_domain::catalog::AgentId,
    ) -> Result<Option<elzevir_app::authorities::AgentView>, CatalogReadError> {
        let other = |heading: &str, kind| elzevir_app::authorities::AgentView {
            id,
            kind,
            heading: heading.to_owned(),
            version: 1,
            works: 1,
            instances: 1,
            identifiers: Vec::new(),
            search_terms: Vec::new(),
            own_identifiers: Vec::new(),
        };
        match id.0 {
            2 => {
                return Ok(Some(other(
                    "Assunção, Maria",
                    elzevir_domain::catalog::AgentKind::Person,
                )));
            }
            3 => {
                return Ok(Some(other(
                    "Academia de Exemplo",
                    elzevir_domain::catalog::AgentKind::Organization,
                )));
            }
            _ => {}
        }
        Ok((id.0 == 1).then(|| elzevir_app::authorities::AgentView {
            id,
            kind: elzevir_domain::catalog::AgentKind::Person,
            heading: "Assis, Machado de, 1839-1908".to_owned(),
            version: 1,
            works: 3,
            instances: 4,
            search_terms: vec!["Machadinho".to_owned()],
            own_identifiers: vec!["http://viaf.org/viaf/49225309".to_owned()],
            identifiers: vec![
                elzevir_app::catalog::AuthorityLink {
                    kind: elzevir_domain::catalog::AuthorityLinkKind::RealWorldObject,
                    value: "http://viaf.org/viaf/27068555".to_owned(),
                },
                elzevir_app::catalog::AuthorityLink {
                    kind: elzevir_domain::catalog::AuthorityLinkKind::AuthorityRecord,
                    value: "(DLC)n  79021164".to_owned(),
                },
            ],
        }))
    }

    fn subject(
        &self,
        id: elzevir_domain::catalog::SubjectId,
    ) -> Result<Option<elzevir_app::authorities::SubjectView>, CatalogReadError> {
        Ok((id.0 == 1).then(|| elzevir_app::authorities::SubjectView {
            id,
            kind: elzevir_domain::catalog::SubjectKind::Topic,
            heading: "Romance brasileiro".to_owned(),
            thesaurus: Some("lcsh".to_owned()),
            version: 1,
            works: 2,
            instances: 2,
            identifiers: Vec::new(),
            search_terms: Vec::new(),
            own_identifiers: Vec::new(),
        }))
    }

    /// Agent 1 names 60 Works, of which the dialog shows Works 1 (dated 1881) and 2 (in
    /// Hub 4); subject 1 names those two only.
    fn works_of(
        &self,
        authority: elzevir_app::authority_unlink::LinkedAuthority,
    ) -> Result<Option<elzevir_app::authority_works::AuthorityWorks>, CatalogReadError> {
        use elzevir_app::authority_unlink::LinkedAuthority;
        use elzevir_app::authority_works::{AuthorityWork, AuthorityWorks};
        let Some(read) = self.unlinking(authority, &[WorkId(1), WorkId(2)])? else {
            return Ok(None);
        };
        let works = read
            .works
            .into_iter()
            .map(|work| AuthorityWork {
                date: (work.work.0 == 1).then(|| "1881".to_owned()),
                hub: (work.work.0 == 2).then_some(elzevir_domain::catalog::HubId(4)),
                work,
            })
            .collect();
        Ok(Some(AuthorityWorks {
            kind: read.kind,
            heading: read.heading,
            total: if matches!(authority, LinkedAuthority::Agent(_)) {
                60
            } else {
                2
            },
            works,
        }))
    }

    /// Agent 1 is the main entry (author) of Work 1 and illustrator of Work 2; subject 1
    /// is a subject of both.
    fn unlinking(
        &self,
        authority: elzevir_app::authority_unlink::LinkedAuthority,
        works: &[WorkId],
    ) -> Result<Option<elzevir_app::authority_unlink::UnlinkingAuthority>, CatalogReadError> {
        use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkingKind, UnlinkingWork};
        let (kind, heading, agent) = match authority {
            LinkedAuthority::Agent(id) if id.0 == 1 => (
                UnlinkingKind::Agent(elzevir_domain::catalog::AgentKind::Person),
                "Assis, Machado de, 1839-1908",
                true,
            ),
            // Named only by one edition of the first Work.
            LinkedAuthority::Agent(id) if id.0 == 3 => {
                return Ok(Some(elzevir_app::authority_unlink::UnlinkingAuthority {
                    kind: UnlinkingKind::Agent(elzevir_domain::catalog::AgentKind::Person),
                    heading: "Ramos, Ana".to_owned(),
                    works: vec![UnlinkingWork {
                        work: WorkId(1),
                        version: 1,
                        title: "Dom Casmurro".to_owned(),
                        roles: Vec::new(),
                        main: false,
                        instances: 2,
                        named: false,
                        editions: vec![elzevir_app::authority_unlink::UnlinkingEdition {
                            instance: InstanceId(10),
                            version: 4,
                            title: "Dom Casmurro".to_owned(),
                            edition: Some("2nd ed.".to_owned()),
                            date: Some("1900".to_owned()),
                            roles: vec!["translator".to_owned()],
                        }],
                    }],
                }));
            }
            LinkedAuthority::Subject(id) if id.0 == 1 => (
                UnlinkingKind::Subject(elzevir_domain::catalog::SubjectKind::Topic),
                "Romance brasileiro",
                false,
            ),
            _ => return Ok(None),
        };
        let named = |work: WorkId| -> Option<UnlinkingWork> {
            let (title, roles, main) = match work.0 {
                1 => ("Dom Casmurro", vec!["author".to_owned()], agent),
                2 => (
                    "Memórias póstumas de Brás Cubas",
                    vec!["illustrator".to_owned()],
                    false,
                ),
                _ => return None,
            };
            Some(UnlinkingWork {
                work,
                version: 1,
                title: title.to_owned(),
                roles: if agent { roles } else { Vec::new() },
                main,
                instances: 2,
                named: true,
                editions: Vec::new(),
            })
        };
        Ok(Some(elzevir_app::authority_unlink::UnlinkingAuthority {
            kind,
            heading: heading.to_owned(),
            works: works.iter().filter_map(|work| named(*work)).collect(),
        }))
    }

    /// Agent 1 wrote three Works and is the subject of one; subject 1 is of two; no other
    /// has a reach.
    fn impact(
        &self,
        authority: elzevir_app::authority_unlink::LinkedAuthority,
        _scope: elzevir_app::authority_impact::ImpactScope,
    ) -> Result<Option<elzevir_app::authority_impact::AuthorityImpact>, CatalogReadError> {
        use elzevir_app::authority_impact::{
            AuthorityImpact, ImpactRole, ImpactRoleName, ImpactWork,
        };
        use elzevir_app::authority_unlink::LinkedAuthority;
        let role = |role, works| ImpactRole { role, works };
        let author = ImpactRoleName::Contributor("author".to_owned());
        Ok(match authority {
            LinkedAuthority::Agent(elzevir_domain::catalog::AgentId(1)) => Some(AuthorityImpact {
                works: 3,
                instances: 4,
                roles: vec![role(author.clone(), 3), role(ImpactRoleName::Subject, 1)],
                subscriptions: 2,
                orders: 1,
                lists: 0,
                same_name: 0,
                sample: vec![ImpactWork {
                    work: WorkId(1),
                    title: "Memórias da vila".to_owned(),
                    date: Some("2000".to_owned()),
                    roles: vec![author, ImpactRoleName::Subject],
                }],
            }),
            LinkedAuthority::Subject(elzevir_domain::catalog::SubjectId(1)) => {
                Some(AuthorityImpact {
                    works: 2,
                    instances: 2,
                    roles: vec![role(ImpactRoleName::Subject, 2)],
                    ..AuthorityImpact::default()
                })
            }
            _ => Some(AuthorityImpact::default()),
        })
    }

    /// Agents 1 and 2 share Work 1.
    fn named_by_both(
        &self,
        _pair: elzevir_app::authority_merge::MergedPair,
    ) -> Result<usize, CatalogReadError> {
        Ok(1)
    }

    /// Agents 1 and 2 each have a record; that of the first is a subject of three Works too.
    fn two_records(
        &self,
        pair: elzevir_app::authority_merge::MergedPair,
    ) -> Result<Option<elzevir_app::authority_merge::TwoRecords>, CatalogReadError> {
        use elzevir_app::authority_merge::{MergedPair, TwoRecords};
        let both = matches!(pair, MergedPair::Agents { from, into } if from.0 + into.0 == 3);
        Ok(both.then_some(TwoRecords {
            other_works: 3,
            same_class: true,
        }))
    }

    /// Agent 20 is named by a record that also lists the spelling of catalog agent 21; two
    /// records share the name of catalog agent 22.
    fn link_input(&self) -> Result<elzevir_app::authority_linking::LinkInput, CatalogReadError> {
        use elzevir_app::authority_linking::{Candidate, LinkInput, RecordHeading};
        use elzevir_app::authority_unlink::LinkedAuthority;
        use elzevir_domain::catalog::AgentId;
        let record = |id, heading: &str, variants: &[&str]| RecordHeading {
            authority: LinkedAuthority::Agent(AgentId(id)),
            kind: 1,
            heading: heading.to_owned(),
            version: 1,
            variants: variants.iter().map(|v| (*v).to_owned()).collect(),
        };
        let candidate = |id, heading: &str| Candidate {
            authority: LinkedAuthority::Agent(AgentId(id)),
            kind: 1,
            heading: heading.to_owned(),
            version: 1,
            works: 3,
        };
        Ok(LinkInput {
            records: vec![
                record(20, "Ribeiro, Lia, 1950-", &["Ribeyro, Lia"]),
                record(23, "Silva, José, 1900-1970", &["Silva, José"]),
                record(24, "Silva, José, 1950-", &["Silva, José"]),
            ],
            candidates: vec![candidate(21, "Ribeyro, Lia"), candidate(22, "Silva, José")],
        })
    }

    fn unrecorded_count(
        &self,
    ) -> Result<elzevir_app::authority_unrecorded::UnrecordedCount, CatalogReadError> {
        Ok(elzevir_app::authority_unrecorded::UnrecordedCount {
            records: 3,
            headings: 102,
        })
    }

    /// 102 headings: page 1 has agent 5, page 2 subject 4.
    fn unrecorded(
        &self,
        page: usize,
    ) -> Result<Vec<elzevir_app::authority_unrecorded::UnrecordedHeading>, CatalogReadError> {
        use elzevir_app::authority_unlink::LinkedAuthority;
        let row = |authority, heading: &str, source: Option<&str>, works| {
            elzevir_app::authority_unrecorded::UnrecordedHeading {
                authority,
                kind: 0,
                heading: heading.to_owned(),
                source: source.map(str::to_owned),
                works,
            }
        };
        Ok(vec![if page == 1 {
            let agent = elzevir_domain::catalog::AgentId(5);
            row(LinkedAuthority::Agent(agent), "Botelho, Ana", None, 9)
        } else {
            let subject = elzevir_domain::catalog::SubjectId(4);
            row(
                LinkedAuthority::Subject(subject),
                "Pomares",
                Some("lcsh"),
                1,
            )
        }])
    }

    /// Agent 5 is unused and has a record; two Works use subject 4, which has none.
    fn authority_page(
        &self,
        authority: elzevir_app::authority_unlink::LinkedAuthority,
    ) -> Result<Option<elzevir_app::authority_page::AuthorityPage>, CatalogReadError> {
        use elzevir_app::authority_page::{AuthorityNote, AuthorityPage, AuthorityText};
        use elzevir_app::authority_unlink::LinkedAuthority;
        use elzevir_domain::authority_note::AuthorityNoteKind;
        use elzevir_domain::catalog::{AgentId, SubjectId, SubjectKind};
        let text = |variant: &str, kind, text: &str| AuthorityText {
            variants: vec![variant.to_owned()],
            notes: vec![AuthorityNote {
                kind,
                text: text.to_owned(),
            }],
        };
        let page = |kind, heading: &str, works, written, record| AuthorityPage {
            authority,
            kind,
            heading: heading.to_owned(),
            thesaurus: None,
            version: 1,
            works,
            text: written,
            record,
        };
        Ok(match authority {
            LinkedAuthority::Agent(AgentId(5)) => Some(page(
                SubjectKind::Person,
                "Botelho, Ana",
                0,
                text("Botelho, A.", AuthorityNoteKind::Staff, "Conferir <a data>"),
                Some(text("Aninha", AuthorityNoteKind::Source, "Capa fictícia")),
            )),
            LinkedAuthority::Subject(SubjectId(4)) => Some(page(
                SubjectKind::Topic,
                "Pomares",
                2,
                AuthorityText::default(),
                None,
            )),
            _ => None,
        })
    }

    /// Agent 5 is above agent 7, which the library wrote, and related to subject 4, which a
    /// record says.
    fn authority_relations(
        &self,
        authority: elzevir_app::authority_unlink::LinkedAuthority,
    ) -> Result<Vec<elzevir_app::authority_own_relations::ShownRelation>, CatalogReadError> {
        use elzevir_app::authority_own_relations::{HeadedAuthority, ShownRelation};
        use elzevir_app::authority_unlink::LinkedAuthority;
        use elzevir_domain::authority_relation::AuthorityRelation;
        use elzevir_domain::catalog::{AgentId, SubjectId};
        if authority != LinkedAuthority::Agent(AgentId(5)) {
            return Ok(Vec::new());
        }
        let shown = |relation, other, heading: &str, own| ShownRelation {
            relation,
            other: HeadedAuthority {
                authority: other,
                heading: heading.to_owned(),
            },
            own,
        };
        let seven = LinkedAuthority::Agent(AgentId(7));
        let four = LinkedAuthority::Subject(SubjectId(4));
        Ok(vec![
            shown(AuthorityRelation::Narrower, seven, "Cardoso, Rui", true),
            shown(AuthorityRelation::Related, four, "Pomares", false),
        ])
    }

    /// "Cardoso, Rui" is agent 7; "Mercúrio" is two subjects.
    fn authorities_named(
        &self,
        name: &str,
    ) -> Result<Vec<elzevir_app::authority_own_relations::NamedAuthority>, CatalogReadError> {
        use elzevir_app::authority_own_relations::{HeadedAuthority, NamedAuthority};
        use elzevir_app::authority_unlink::LinkedAuthority;
        use elzevir_domain::catalog::{AgentId, SubjectId, SubjectKind};
        let named = |authority, kind, thesaurus: Option<&str>| NamedAuthority {
            named: HeadedAuthority {
                authority,
                heading: name.to_owned(),
            },
            kind,
            thesaurus: thesaurus.map(str::to_owned),
        };
        Ok(match name {
            "Cardoso, Rui" => vec![named(
                LinkedAuthority::Agent(AgentId(7)),
                SubjectKind::Person,
                None,
            )],
            "Mercúrio" => vec![
                named(
                    LinkedAuthority::Subject(SubjectId(8)),
                    SubjectKind::Topic,
                    Some("lcsh"),
                ),
                named(
                    LinkedAuthority::Subject(SubjectId(9)),
                    SubjectKind::Topic,
                    None,
                ),
            ],
            _ => Vec::new(),
        })
    }

    /// Agents 5 and 7 and subject 4 are unused; one more is kept by an authority record.
    fn unused(&self) -> Result<elzevir_app::authority_unused::UnusedAuthorities, CatalogReadError> {
        use elzevir_app::authority_unlink::LinkedAuthority;
        use elzevir_app::authority_unused::{UnusedAuthorities, UnusedAuthority};
        use elzevir_domain::catalog::{AgentId, SubjectId};
        let row = |authority, heading: &str, source: Option<&str>, variants| UnusedAuthority {
            authority,
            kind: 0,
            heading: heading.to_owned(),
            version: 1,
            source: source.map(str::to_owned),
            variants,
        };
        Ok(UnusedAuthorities {
            rows: vec![
                row(
                    LinkedAuthority::Subject(SubjectId(4)),
                    "Pomares",
                    Some("lcsh"),
                    0,
                ),
                row(LinkedAuthority::Agent(AgentId(7)), "Cardoso, Rui", None, 0),
                row(LinkedAuthority::Agent(AgentId(5)), "Botelho, Ana", None, 2),
            ],
            recorded: vec![row(
                LinkedAuthority::Agent(AgentId(9)),
                "Dantas, Eva",
                None,
                1,
            )],
        })
    }

    /// Agents 1 and 2 are one heading spelled two ways, agent 3 another kind of the same
    /// words, and subjects 1 and 2 share an identifier.
    fn duplicate_input(
        &self,
    ) -> Result<elzevir_app::authority_duplicates::DuplicateInput, CatalogReadError> {
        use elzevir_app::authority_duplicates::{AuthorityRow, DuplicateInput};
        use elzevir_app::authority_unlink::LinkedAuthority;
        use elzevir_domain::catalog::{AgentId, SubjectId};
        let row = |authority, kind, heading: &str, works| AuthorityRow {
            authority,
            kind,
            heading: heading.to_owned(),
            source: (kind == 0 && heading == "Hortas").then(|| "lcsh".to_owned()),
            works,
        };
        Ok(DuplicateInput {
            rows: vec![
                row(
                    LinkedAuthority::Agent(AgentId(1)),
                    0,
                    "Assis, Machado de",
                    3,
                ),
                row(
                    LinkedAuthority::Agent(AgentId(2)),
                    0,
                    "ASSIS, Machado de.",
                    1,
                ),
                row(
                    LinkedAuthority::Agent(AgentId(3)),
                    1,
                    "Assis, Machado de",
                    1,
                ),
                row(LinkedAuthority::Subject(SubjectId(1)), 0, "Hortas", 1),
                row(
                    LinkedAuthority::Subject(SubjectId(2)),
                    0,
                    "Hortas urbanas",
                    2,
                ),
            ],
            identifiers: vec![
                (
                    "http://id.loc.gov/authorities/subjects/sh0001".to_owned(),
                    LinkedAuthority::Subject(SubjectId(1)),
                ),
                (
                    "http://id.loc.gov/authorities/subjects/sh0001".to_owned(),
                    LinkedAuthority::Subject(SubjectId(2)),
                ),
            ],
            variants: Vec::new(),
            distinct: Vec::new(),
        })
    }

    /// The two subjects of the identifier.
    fn shared_identifiers(
        &self,
    ) -> Result<elzevir_app::authority_duplicates::DuplicateInput, CatalogReadError> {
        let mut input = self.duplicate_input()?;
        input.rows.retain(|row| {
            matches!(
                row.authority,
                elzevir_app::authority_unlink::LinkedAuthority::Subject(_)
            )
        });
        Ok(input)
    }

    /// A merge removed agent 9 and subject 9, keeping agent 1 and subject 1.
    fn merged_into(
        &self,
        removed: elzevir_app::authority_unlink::LinkedAuthority,
    ) -> Result<Option<elzevir_app::authority_unlink::LinkedAuthority>, CatalogReadError> {
        use elzevir_app::authority_unlink::LinkedAuthority;
        use elzevir_domain::catalog::{AgentId, SubjectId};
        Ok(match removed {
            LinkedAuthority::Agent(id) if id.0 == 9 => Some(LinkedAuthority::Agent(AgentId(1))),
            LinkedAuthority::Subject(id) if id.0 == 9 => {
                Some(LinkedAuthority::Subject(SubjectId(1)))
            }
            _ => None,
        })
    }
}

/// Suggests from a fixed list of agents and subjects.
pub(crate) struct Suggestions;

impl elzevir_app::suggestions::AuthoritySuggestions for Suggestions {
    fn agents(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<elzevir_app::suggestions::AgentSuggestion>, CatalogReadError> {
        // Machado de Assis is linked to LC and VIAF; Maria Assunção is a local heading.
        let link = |value: &str| elzevir_app::catalog::AuthorityLink {
            kind: elzevir_domain::catalog::AuthorityLinkKind::AuthorityRecord,
            value: value.to_owned(),
        };
        let assis = vec![
            link("http://id.loc.gov/authorities/names/n79029745"),
            link("https://viaf.org/viaf/49225309"),
        ];
        Ok([
            (1, "Assis, Machado de, 1839-1908", assis, 3),
            (2, "Assunção, Maria", Vec::new(), 1),
        ]
        .into_iter()
        .filter(|(_, heading, _, _)| heading.to_lowercase().starts_with(&prefix.to_lowercase()))
        .take(limit)
        .map(
            |(id, heading, links, works)| elzevir_app::suggestions::AgentSuggestion {
                id: elzevir_domain::catalog::AgentId(id),
                heading: heading.to_owned(),
                kind: elzevir_domain::catalog::AgentKind::Person,
                links,
                works,
            },
        )
        .collect())
    }

    fn subjects(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<elzevir_app::suggestions::SubjectSuggestion>, CatalogReadError> {
        Ok(["Romance brasileiro"]
            .into_iter()
            .filter(|heading| heading.to_lowercase().starts_with(&prefix.to_lowercase()))
            .take(limit)
            .map(|heading| elzevir_app::suggestions::SubjectSuggestion {
                id: elzevir_domain::catalog::SubjectId(5),
                heading: heading.to_owned(),
                kind: elzevir_domain::catalog::SubjectKind::Topic,
                thesaurus: Some("larpcal".to_owned()),
                subdivisions: Vec::new(),
                links: Vec::new(),
                works: 2,
            })
            .collect())
    }
}

/// The grid of Instance 10: one Item, and the codes the cells choose from.
pub(crate) struct ItemGrid;

impl elzevir_app::items::ItemGridSource for ItemGrid {
    fn instance_of(
        &self,
        _: elzevir_domain::catalog::ItemId,
    ) -> Result<Option<InstanceId>, CatalogReadError> {
        Ok(None)
    }

    fn barcodes_starting(&self, head: &str) -> Result<Vec<String>, CatalogReadError> {
        // Item 3 has `000123` and Item 4 `000124`.
        Ok(["000123", "000124"]
            .into_iter()
            .filter(|barcode| barcode.starts_with(head))
            .map(str::to_owned)
            .collect())
    }

    fn listed_items(
        &self,
        list: &elzevir_app::item_list::ItemList,
    ) -> Result<Vec<elzevir_app::item_list::ListLine>, CatalogReadError> {
        use elzevir_app::item_list::{FoundItem, ListLine};
        // Item 3 of Instance 10 answers its barcode, in any case.
        Ok(list
            .entries
            .iter()
            .map(|entry| {
                if entry.eq_ignore_ascii_case("000123") {
                    ListLine::Found {
                        entry: entry.clone(),
                        item: FoundItem {
                            item: elzevir_domain::catalog::ItemId(3),
                            instance: InstanceId(10),
                            barcode: Some("000123".to_owned()),
                            title: "Dom Casmurro".to_owned(),
                            call_number: Some("869.3 A848d".to_owned()),
                            home_branch: BranchId(1),
                            status: ItemStatus::default(),
                            on_loan: false,
                        },
                    }
                } else {
                    ListLine::NotFound(entry.clone())
                }
            })
            .collect())
    }

    fn shelf_matches(
        &self,
        _: InstanceId,
        probes: &[elzevir_app::call_number::ShelfProbe],
    ) -> Result<Vec<Vec<elzevir_app::call_number::ShelfMatch>>, CatalogReadError> {
        Ok(vec![Vec::new(); probes.len()])
    }

    fn shelf_place(
        &self,
        _: &elzevir_app::call_number::ShelfQuery,
    ) -> Result<elzevir_app::call_number::ShelfPlace, CatalogReadError> {
        Ok(elzevir_app::call_number::ShelfPlace::Unknown)
    }

    fn author_numbers(
        &self,
        _: InstanceId,
        _: &elzevir_app::call_number::ShelfProbe,
    ) -> Result<Vec<String>, CatalogReadError> {
        Ok(Vec::new())
    }

    fn class_entries(
        &self,
        _: InstanceId,
        _: &elzevir_app::call_number::ShelfProbe,
        _: &str,
    ) -> Result<Vec<elzevir_app::call_number::ClassEntry>, CatalogReadError> {
        Ok(Vec::new())
    }

    fn kept_numbers(
        &self,
        _: InstanceId,
    ) -> Result<std::collections::HashSet<elzevir_domain::catalog::ItemId>, CatalogReadError> {
        Ok(std::collections::HashSet::new())
    }

    fn hub_title(
        &self,
        _: elzevir_domain::catalog::HubId,
    ) -> Result<Option<String>, CatalogReadError> {
        Ok(None)
    }

    fn volumes(
        &self,
        _: InstanceId,
    ) -> Result<
        std::collections::HashMap<
            elzevir_domain::catalog::ItemId,
            elzevir_app::call_number::SavedVolume,
        >,
        CatalogReadError,
    > {
        Ok(std::collections::HashMap::new())
    }

    fn grid_items(
        &self,
        instance: InstanceId,
    ) -> Result<Vec<elzevir_app::items::GridItem>, CatalogReadError> {
        if instance != InstanceId(10) {
            return Ok(Vec::new());
        }
        // Item 3, which the stub deletion refuses as on loan, and Item 4, which it deletes.
        let item = |id: i64, barcode: &str| elzevir_app::items::GridItem {
            id: elzevir_domain::catalog::ItemId(id),
            fields: elzevir_app::items::ItemFields {
                barcode: Some(barcode.to_owned()),
                inventory_number: (id == 3).then(|| "T-77".to_owned()),
                home_branch: BranchId(1),
                holding_branch: BranchId(1),
                policy: PolicyId(1),
                call_number: Some("869.3 A848d".to_owned()),
                location: None,
                collection: None,
                copy_number: None,
                price: (id == 3).then_some(elzevir_domain::catalog::Money(4590)),
            },
            status: ItemStatus::default(),
            courses: Vec::new(),
            taken: Vec::new(),
            replacement_price: None,
        };
        Ok(vec![item(3, "000123"), item(4, "000124")])
    }
}

/// Item 3 with one note of custodial history and a binding note; every other entity
/// unknown.
pub(crate) struct Statements;

impl elzevir_app::catalog::StatementReader for Statements {
    fn statements(
        &self,
        subject: elzevir_domain::statement::EntityRef,
    ) -> Result<Vec<elzevir_domain::statement::Statement>, CatalogReadError> {
        Ok(self.description(subject)?.statements)
    }

    fn description(
        &self,
        subject: elzevir_domain::statement::EntityRef,
    ) -> Result<elzevir_domain::statement::Description, CatalogReadError> {
        use elzevir_domain::statement::{Description, EntityKind, Statement, Value};
        if subject.entity != EntityKind::Item || subject.id != 3 {
            return Ok(Description::default());
        }
        Ok(Description {
            classes: Vec::new(),
            statements: vec![
                Statement {
                    property: "custodialHistory".to_owned(),
                    value: Value::Literal {
                        text: "Doação da família Baldi".to_owned(),
                        language: None,
                    },
                },
                Statement {
                    property: "note".to_owned(),
                    value: Value::Resource(elzevir_domain::statement::Resource {
                        class: "Note".to_owned(),
                        label: Some("Lombada restaurada".to_owned()),
                        statements: vec![Statement {
                            property: "noteType".to_owned(),
                            value: Value::Literal {
                                text: "binding".to_owned(),
                                language: None,
                            },
                        }],
                    }),
                },
            ],
        })
    }

    fn version(
        &self,
        subject: elzevir_domain::statement::EntityRef,
    ) -> Result<Option<i64>, CatalogReadError> {
        use elzevir_domain::statement::EntityKind;
        Ok((subject.entity == EntityKind::Item && subject.id == 3).then_some(4))
    }
}

/// Instance 10 was imported before the log kept times, then edited by ana; nothing else
/// has a history.
pub(crate) struct History;

impl elzevir_app::history::HistoryReader for History {
    fn history(
        &self,
        entity: elzevir_domain::statement::EntityRef,
        _limit: usize,
    ) -> Result<Vec<elzevir_app::history::LoggedCommand>, CatalogReadError> {
        use elzevir_app::catalog::{CatalogCommand, InstanceChange, InstanceUpdate};
        use elzevir_app::commands::WriteCommand;
        use elzevir_app::history::LoggedCommand;
        use elzevir_domain::statement::EntityKind;

        if entity.entity != EntityKind::Instance || entity.id != 10 {
            return Ok(Vec::new());
        }
        let edit =
            WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
                instance: InstanceId(10),
                row_version: 1,
                changes: vec![
                    InstanceChange::Edition(Some("2. ed.".to_owned())),
                    InstanceChange::Statements {
                        property: "dimensions".to_owned(),
                        statements: Vec::new(),
                    },
                ],
            })));
        Ok(vec![
            LoggedCommand {
                seq: 7,
                at: Some("2026-11-16T15:32:22Z".to_owned()),
                actor: Some("ana".to_owned()),
                kind: "catalog.update_instance".to_owned(),
                command: serde_json::to_string(&edit).unwrap_or_default(),
                deleted_items: Vec::new(),
            },
            LoggedCommand {
                seq: 3,
                at: None,
                actor: None,
                kind: "catalog.import_record".to_owned(),
                command: r#"{"Catalog":{"ImportRecord":{}}}"#.to_owned(),
                deleted_items: Vec::new(),
            },
        ])
    }

    fn last_save(&self, _: &[elzevir_app::undo::Saved]) -> Result<Option<i64>, CatalogReadError> {
        Ok(Some(7))
    }

    fn save(&self, _: i64) -> Result<Option<elzevir_app::undo::KeptSave>, CatalogReadError> {
        Ok(None)
    }

    fn authority_merge(
        &self,
        _: elzevir_app::authority_unmerge::UndoAuthorityMerge,
    ) -> Result<Option<elzevir_app::authority_unmerge::KeptAuthorityMerge>, CatalogReadError> {
        Ok(None)
    }

    fn authority_merges(
        &self,
        _: elzevir_app::authority_unlink::LinkedAuthority,
    ) -> Result<Vec<elzevir_app::authority_unmerge::KeptAuthorityMerge>, CatalogReadError> {
        Ok(Vec::new())
    }

    fn merges_of(
        &self,
        _block: elzevir_domain::statement::EntityRef,
    ) -> Result<Vec<i64>, CatalogReadError> {
        Ok(Vec::new())
    }
}

/// The staff account `n` last touched Work `n`, and before it Works 35 down to 1; nothing
/// was imported today. Saved list 3, "Doações", holds Works 2 and 1; saved search 5,
/// "Poesia do sul", is the genre filter Poesia.
pub(crate) struct WorkLists;

impl elzevir_app::worklist::WorkListReader for WorkLists {
    fn heads(
        &self,
        query: elzevir_app::worklist::WorkListQuery,
        offset: usize,
        limit: NonZeroUsize,
    ) -> Result<Vec<FamilyHead>, CatalogReadError> {
        use elzevir_app::worklist::WorkListQuery;
        let staff = match query {
            WorkListQuery::TouchedBy(staff) => staff,
            WorkListQuery::Saved(list) if list.0 == 3 => {
                return Ok(vec![
                    FamilyHead::Work(WorkId(2)),
                    FamilyHead::Work(WorkId(1)),
                ]);
            }
            _ => return Ok(Vec::new()),
        };
        Ok(std::iter::once(staff.0)
            .chain((1..=35).rev().filter(|n| *n != staff.0))
            .skip(offset)
            .take(limit.get())
            .map(|n| FamilyHead::Work(WorkId(n)))
            .collect())
    }

    fn saved_searches(
        &self,
    ) -> Result<Vec<elzevir_app::saved_searches::SavedSearch>, CatalogReadError> {
        use elzevir_app::saved_searches::{SavedSearch, SavedSearchId};
        Ok(vec![SavedSearch {
            id: SavedSearchId(5),
            name: "Poesia do sul".to_owned(),
            address: "q=&f=genre%3APoesia".to_owned(),
        }])
    }

    fn saved_lists(&self) -> Result<Vec<elzevir_app::worklist::SavedList>, CatalogReadError> {
        use elzevir_app::worklist::{SavedList, SavedListId};
        Ok(vec![SavedList {
            id: SavedListId(3),
            name: "Doações".to_owned(),
            families: 2,
        }])
    }
}

/// A new list named `Taken` repeats a name; list 404 does not exist.
fn saved_list_refusal(
    change: &elzevir_app::worklist::SavedListChange,
) -> Option<elzevir_app::worklist::SavedListRefusal> {
    use elzevir_app::worklist::{SavedListChange, SavedListRefusal};
    match change {
        SavedListChange::Create { name, .. } if name == "Taken" => {
            Some(SavedListRefusal::NameTaken)
        }
        SavedListChange::Add { list, .. }
        | SavedListChange::Remove { list, .. }
        | SavedListChange::Delete { list }
            if list.0 == 404 =>
        {
            Some(SavedListRefusal::Unknown)
        }
        _ => None,
    }
}

/// A new saved search named `Taken` repeats a name; search 404 does not exist.
fn saved_search_refusal(
    change: &elzevir_app::saved_searches::SavedSearchChange,
) -> Option<elzevir_app::saved_searches::SavedSearchRefusal> {
    use elzevir_app::saved_searches::{SavedSearchChange, SavedSearchRefusal};
    match change {
        SavedSearchChange::Create { name, .. } if name == "Taken" => {
            Some(SavedSearchRefusal::NameTaken)
        }
        _ if change.search().is_some_and(|search| search.0 == 404) => {
            Some(SavedSearchRefusal::Unknown)
        }
        _ => None,
    }
}

/// The revision of a change of many Items the editor takes: always the first.
fn batch_read(
    change: &elzevir_app::batch::ItemsChange,
) -> Result<i64, elzevir_app::editing::EditFailed> {
    batch_refusal(change).map_or(Ok(1), |refusal| {
        Err(elzevir_app::editing::EditFailed::Refused(refusal))
    })
}

/// A batch change that sets shelving place 404 is refused for one Item.
fn batch_refusal(
    change: &elzevir_app::batch::ItemsChange,
) -> Option<elzevir_app::catalog::CatalogRefusal> {
    use elzevir_app::batch::{ItemRefusal, ItemSet};
    use elzevir_app::items::{ItemColumn, RowProblem};
    use elzevir_domain::catalog::{ItemId, SublocationId};
    change
        .set
        .contains(&ItemSet::Location(Some(SublocationId(404))))
        .then(|| {
            elzevir_app::catalog::CatalogRefusal::BatchItems(vec![ItemRefusal {
                item: ItemId(7),
                label: "0001234".to_owned(),
                column: ItemColumn::Location,
                problem: RowProblem::NotInBranch,
            }])
        })
}

/// What the fake editor answers to an accepted edit.
/// A merge changes Work 1.
fn merged(
    merge: &elzevir_app::authority_merge::AuthorityMerge,
) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::AuthoritiesMerged {
        kept: merge.pair.into(),
        entry: 70,
        removed: merge.pair.from(),
        works: vec![WorkId(1)],
    }
}

/// Agent 7 stands for one a Work named since the list was read, a version of 0 for one
/// renamed since; the version read is the lowest sent.
fn unused_read(
    deletion: &elzevir_app::authority_unused::AuthorityDeletion,
) -> Result<i64, elzevir_app::editing::EditFailed> {
    use elzevir_app::authority_unlink::LinkedAuthority;
    use elzevir_app::catalog::CatalogRefusal;
    if deletion.authorities.iter().any(|deleted| {
        deleted.authority == LinkedAuthority::Agent(elzevir_domain::catalog::AgentId(7))
    }) {
        return Err(elzevir_app::editing::EditFailed::Refused(
            CatalogRefusal::AuthorityInUse("Cardoso, Rui".to_owned()),
        ));
    }
    Ok(deletion
        .authorities
        .iter()
        .map(|deleted| deleted.version)
        .min()
        .unwrap_or(1))
}

/// "Cardoso, Rui" is agent 7 already.
fn made_read(
    new: &elzevir_app::authority_page::NewAuthority,
) -> Result<i64, elzevir_app::editing::EditFailed> {
    if new.heading == "Cardoso, Rui" {
        return Err(elzevir_app::editing::EditFailed::Refused(
            elzevir_app::catalog::CatalogRefusal::AgentHeadingTaken {
                heading: new.heading.clone(),
                other: elzevir_domain::catalog::AgentId(7),
            },
        ));
    }
    Ok(1)
}

/// Agent 7 is already below agent 5; the other refusals come from the store's tests.
fn related_read(
    relating: &elzevir_app::authority_own_relations::AuthorityRelating,
) -> Result<i64, elzevir_app::editing::EditFailed> {
    use elzevir_app::authority_unlink::LinkedAuthority;
    use elzevir_domain::authority_relation::AuthorityRelation;
    let seven = LinkedAuthority::Agent(elzevir_domain::catalog::AgentId(7));
    if relating.other.authority == seven && relating.relation == AuthorityRelation::Broader {
        return Err(elzevir_app::editing::EditFailed::Refused(
            elzevir_app::catalog::CatalogRefusal::RelationCircle(vec![
                "Cardoso, Rui".to_owned(),
                "Botelho, Ana".to_owned(),
            ]),
        ));
    }
    Ok(relating.version)
}

/// The version of the first link's heading stands for the plan's.
fn linking_read(linking: &elzevir_app::authority_linking::RecordLinking) -> i64 {
    linking.links.first().map_or(1, |link| link.from_version)
}

/// Every link moves Work 1.
fn linked_output(
    linking: &elzevir_app::authority_linking::RecordLinking,
) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::HeadingsLinked {
        links: linking.links.len(),
        works: vec![WorkId(1)],
    }
}

fn deleted_output(
    deletion: &elzevir_app::authority_unused::AuthorityDeletion,
) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::AuthoritiesDeleted {
        count: deletion.authorities.len(),
    }
}

/// A new saved search is number 7; a change of another names it.
fn saved_search_output(
    change: &elzevir_app::saved_searches::SavedSearchChange,
) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::SavedSearchChanged(
        change
            .search()
            .unwrap_or(elzevir_app::saved_searches::SavedSearchId(7)),
    )
}

/// A new list is number 9; a change of another names it.
const fn saved_list_output(
    change: &elzevir_app::worklist::SavedListChange,
) -> elzevir_app::catalog::CatalogOutput {
    use elzevir_app::worklist::{SavedListChange, SavedListId};
    elzevir_app::catalog::CatalogOutput::SavedListChanged(match change {
        SavedListChange::Create { .. } => SavedListId(9),
        SavedListChange::Add { list, .. }
        | SavedListChange::Remove { list, .. }
        | SavedListChange::Delete { list } => *list,
    })
}

const fn apart(
    back: elzevir_app::authority_unlink::LinkedAuthority,
) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::AuthoritiesApart(
        elzevir_app::authority_unmerge::AuthoritiesApart {
            back,
            kept: back,
            works: Vec::new(),
            left: 0,
        },
    )
}

/// What moving an Instance deletes with it, as its emptied Work asks.
const fn removed_by(
    emptied: elzevir_app::instance_move::EmptiedWork,
) -> elzevir_app::instance_move::Removed {
    match emptied {
        elzevir_app::instance_move::EmptiedWork::Remove => {
            elzevir_app::instance_move::Removed::Work
        }
        elzevir_app::instance_move::EmptiedWork::Keep => {
            elzevir_app::instance_move::Removed::Nothing
        }
    }
}

fn updated_instance(instance: InstanceId) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::InstanceUpdated {
        instance,
        row_version: 2,
    }
}

fn work_updated(work: WorkId) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::WorkUpdated {
        work,
        row_version: 2,
    }
}

fn unmerged(batch: elzevir_domain::catalog::BatchId) -> elzevir_app::record_merge::Unmerged {
    use elzevir_domain::statement::{EntityKind, EntityRef};
    let at = |id| EntityRef {
        entity: EntityKind::Instance,
        id,
    };
    elzevir_app::record_merge::Unmerged {
        batch,
        kept: at(11),
        absorbed: at(10),
        above: None,
        moved: Vec::new(),
        restored: Vec::new(),
        named: Vec::new(),
        unfit: Vec::new(),
    }
}

fn expression_added(of: WorkId) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::ExpressionAdded {
        hub: elzevir_domain::catalog::HubId(7),
        hub_title: "Dom Casmurro".to_owned(),
        work: WorkId(of.0 + 902),
        instance: InstanceId(904),
    }
}

/// A Work moved out of the Hub it has in the fictional catalog.
fn work_moved(movement: &elzevir_app::work_move::WorkMove) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::WorkMoved {
        work: movement.work,
        from: Some(elzevir_domain::catalog::HubId(16)),
        to: movement.to,
        removed: movement.emptied == elzevir_app::work_move::EmptiedHub::Remove,
    }
}

/// An Instance moved out of the Work it has in the fictional catalog.
fn instance_moved(
    movement: &elzevir_app::instance_move::InstanceMove,
) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::InstanceMoved {
        instance: movement.instance,
        from: WorkId(2),
        to: movement.to,
        removed: removed_by(movement.emptied),
    }
}

fn authority_related(
    relating: &elzevir_app::authority_own_relations::AuthorityRelating,
) -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::AuthorityWritten {
        authority: relating.one.authority,
        row_version: relating.version + 1,
    }
}

/// A new authority is agent 5; one described gets its next version.
fn authority_written(
    described: Option<&elzevir_app::authority_page::AuthorityDescription>,
) -> elzevir_app::catalog::CatalogOutput {
    use elzevir_app::authority_unlink::LinkedAuthority::Agent;
    elzevir_app::catalog::CatalogOutput::AuthorityWritten {
        authority: described.map_or(Agent(elzevir_domain::catalog::AgentId(5)), |written| {
            written.authority
        }),
        row_version: described.map_or(1, |written| written.version + 1),
    }
}

fn output_of(edit: &elzevir_app::editing::Edit) -> elzevir_app::catalog::CatalogOutput {
    use elzevir_app::catalog::CatalogOutput;
    use elzevir_app::editing::Edit;
    use elzevir_app::kept_numbers::NumbersKept;
    use elzevir_app::record_batches::TemplateId;
    use elzevir_app::spine_labels::LabelsTold;
    match edit {
        Edit::SavedList(change) => saved_list_output(change),
        Edit::SavedSearch(change) => saved_search_output(change),
        Edit::Template(_) => CatalogOutput::TemplateChanged(TemplateId(7)),
        // Its pages are proven with the real program.
        Edit::TemporaryPlace(_) => CatalogOutput::TemporaryPlaces(Vec::new()),
        Edit::Work(update) => work_updated(update.work),
        Edit::ConfirmIdentifier(change) => updated_instance(change.instance),
        Edit::ConfirmIdentifiers(changes) => {
            CatalogOutput::IdentifiersConfirmed(changes.iter().map(|c| c.instance).collect())
        }
        Edit::Instance(update) => updated_instance(update.instance),
        Edit::NewWork(_) => CatalogOutput::WorkAdded { work: WorkId(2) },
        Edit::NewRecord(_) | Edit::NewPart(_) | Edit::NewRelatedWork(_) => CatalogOutput::Record {
            work: WorkId(900),
            instance: InstanceId(901),
            items: Vec::new(),
        },
        Edit::Items(update) => CatalogOutput::ItemsSaved {
            instance: update.instance,
            row_version: 2,
            items: (500..)
                .zip(&update.rows)
                .map(|(new, row)| row.id.unwrap_or(elzevir_domain::catalog::ItemId(new)))
                .collect(),
            automatic: vec![None; update.rows.len()],
        },
        Edit::MoveItem(movement) => CatalogOutput::ItemMoved {
            item: movement.item,
            from: InstanceId(10),
            to: movement.to,
            holds: 1,
        },
        Edit::MoveInstance(movement) => instance_moved(movement),
        Edit::MoveWork(movement) => work_moved(movement),
        Edit::HubToSeries(change) => CatalogOutput::HubTurnedSeries {
            hub: change.hub,
            works: change.volumes.iter().map(|volume| volume.work).collect(),
        },
        Edit::Unlink(unlink) => CatalogOutput::AuthorityUnlinked {
            works: unlink.works.iter().map(|w| w.work).collect(),
            editions: unlink.editions.iter().map(|e| e.instance).collect(),
        },
        Edit::NameInWork(change) => work_updated(change.work.work),
        Edit::Merge(merge) => merged(merge),
        Edit::Distinct(_) => CatalogOutput::MarkedDistinct,
        Edit::TellApart(_) => CatalogOutput::ToldApart,
        Edit::DeleteUnused(deletion) => deleted_output(deletion),
        Edit::MakeAuthority(_) => authority_written(None),
        Edit::DescribeAuthority(written) => authority_written(Some(written)),
        Edit::RelateAuthorities(relating) => authority_related(relating),
        Edit::LinkToRecords(linking) => linked_output(linking),
        Edit::BatchItems(change) => CatalogOutput::ItemsChanged {
            instances: change.instances.clone(),
            items: change.instances.len() * 2,
        },
        Edit::ItemList(change) => item_list_output(change),
        Edit::DeleteItems(deletion) => deletion_output(deletion),
        Edit::DeleteBlock(deletion) => CatalogOutput::BlockDeleted(block_deleted(deletion)),
        Edit::Restore(_) | Edit::RestoreDeletion(_) => {
            CatalogOutput::Restored(elzevir_app::record_bin::Restored::default())
        }
        Edit::FinishCataloging(instance) => CatalogOutput::CatalogingFinished(*instance),
        Edit::AddDeskRecord(_) => desk_record_added(),
        Edit::ReviewDeskRecord(review) => CatalogOutput::DeskRecordReviewed(review.instance),
        Edit::PurgeDeletion(_) => CatalogOutput::Purged(elzevir_app::record_bin::Purged::default()),
        Edit::UndoSave(_) => CatalogOutput::Undone(elzevir_app::undo::Undone::default()),
        Edit::MergeInstances(_) | Edit::MergeWorks(_) | Edit::MergeHubs(_) => blocks_merged(edit),
        Edit::Batch(command) => batch_output(command),
        Edit::CallNumbers(_) => call_batch_output(),
        Edit::KeepNumbers(_) => CatalogOutput::NumbersKept(NumbersKept::default()),
        Edit::TellLabels(_) => CatalogOutput::LabelsTold(LabelsTold::default()),
        Edit::Import(_) => import_ended(),
        Edit::UndoMerge(undo) => CatalogOutput::Unmerged(unmerged(undo.batch)),
        Edit::UndoAuthorityMerge(undo) => apart(undo.removed),
        Edit::Registry(_) => CatalogOutput::RegistryChanged(None),
        Edit::Statements(edit) => CatalogOutput::StatementsSet {
            subject: edit.subject,
            row_version: 2,
        },
        Edit::Subject(update) => CatalogOutput::SubjectUpdated {
            subject: update.subject,
            row_version: 2,
        },
        Edit::Link(link) => work_updated(link.work),
        Edit::Agent(update) => CatalogOutput::AgentUpdated {
            agent: update.agent,
            row_version: 2,
        },
        Edit::NewExpression(new) => expression_added(new.of),
        Edit::NewInstance(new) => CatalogOutput::InstanceAdded {
            work: new.work,
            instance: InstanceId(902),
        },
        Edit::Inventory(scan) => inventoried(scan.barcodes.len()),
    }
}

/// An import that entered nothing: its pages are proven with the real program.
const fn import_ended() -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::Import(elzevir_app::import::register::ImportStep::Closed(
        None,
    ))
}

/// A minimal record of the desk.
const fn desk_record_added() -> elzevir_app::catalog::CatalogOutput {
    elzevir_app::catalog::CatalogOutput::Record {
        work: WorkId(1),
        instance: InstanceId(1),
        items: Vec::new(),
    }
}

/// The report of an inventory that read this many barcodes.
fn inventoried(read: usize) -> elzevir_app::catalog::CatalogOutput {
    let report = elzevir_app::inventory::InventoryReport {
        read,
        ..elzevir_app::inventory::InventoryReport::default()
    };
    elzevir_app::catalog::CatalogOutput::Inventory(Box::new(report))
}

/// The Items of a deletion: Item 3 is on loan and kept, Item 9 is gone, the others are
/// deleted from Instance 1; with `delete_empty`, two records left without Items.
fn deletion_output(
    deletion: &elzevir_app::item_deletion::ItemDeletion,
) -> elzevir_app::catalog::CatalogOutput {
    use elzevir_app::item_deletion::{
        DeleteRefusal, DeletedList, DeletedOutcome, DeletedResult, KeepRecord, RecordOutcome,
        RecordResult,
    };
    elzevir_app::catalog::CatalogOutput::ItemsDeleted(DeletedList {
        items: deletion
            .items
            .iter()
            .map(|&item| DeletedOutcome {
                item,
                instance: (item.0 != 9).then_some(InstanceId(1)),
                label: format!("{:06}", item.0 * 41),
                result: match item.0 {
                    3 => DeletedResult::Refused(DeleteRefusal::OnLoan),
                    9 => DeletedResult::Gone,
                    _ => DeletedResult::Deleted,
                },
            })
            .collect(),
        // With the box of item 31: Instance 1 deleted with its Work, Instance 2 kept.
        records: if deletion.delete_empty {
            vec![
                RecordOutcome {
                    instance: InstanceId(1),
                    title: "Registro fictício".to_owned(),
                    result: RecordResult::Deleted {
                        work: Some(WorkId(1)),
                    },
                },
                RecordOutcome {
                    instance: InstanceId(2),
                    title: "Revista fictícia".to_owned(),
                    result: RecordResult::Kept {
                        reason: KeepRecord::Subscription,
                    },
                },
            ]
        } else {
            Vec::new()
        },
    })
}

/// Every Item of a list change, changed in the fields it sets, on Instance 1.
fn item_list_output(
    change: &elzevir_app::item_list::ItemListChange,
) -> elzevir_app::catalog::CatalogOutput {
    use elzevir_app::item_list::{ItemResult, ListedOutcome};
    let columns: Vec<_> = change
        .set
        .iter()
        .map(elzevir_app::item_list::ListSet::column)
        .collect();
    elzevir_app::catalog::CatalogOutput::ItemListChanged(
        change
            .items
            .iter()
            .map(|&item| ListedOutcome {
                item,
                instance: Some(InstanceId(1)),
                label: item.0.to_string(),
                result: ItemResult::Changed {
                    columns: columns.clone(),
                    circulation: elzevir_app::item_status::ItemStatusChanged::default(),
                    returned: change.loans == elzevir_app::item_list::ListLoans::MarkedReturned,
                },
            })
            .collect(),
    )
}
