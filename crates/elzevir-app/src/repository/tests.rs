// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn hash_uses_canonical_hex() {
    let hash = ObjectHash([0xab; 32]);
    let text = "ab".repeat(32);
    assert_eq!(hash.to_string(), text);
    assert_eq!(text.parse(), Ok(hash));
    assert!(text.to_uppercase().parse::<ObjectHash>().is_err());
    assert!("ab".parse::<ObjectHash>().is_err());
}

use super::memory::{Activity, Crash, MemoryMetadata, MemoryObjects, TestClock};
use crate::staff::{Permission, StaffId, StaffIdentity};
use std::io::{self, Read};

type Pilot = Repository<MemoryMetadata, MemoryObjects, TestClock>;
const THESIS: DepositId = DepositId(17);
const INSTANCE: InstanceId = InstanceId(91);
const PDF: FileId = FileId(1);
const SHEET: FileId = FileId(2);
const FORM: FileId = FileId(3);
const PUBLIC: ReadAudience = ReadAudience::Public;
const DAY: i64 = 86_400;

fn operator() -> Operator {
    Operator::try_from(&StaffIdentity {
        id: StaffId(7),
        login: "cataloguer".into(),
        permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
    })
    .unwrap()
}
fn setup() -> Pilot {
    let repo = Repository {
        metadata: MemoryMetadata::default(),
        objects: MemoryObjects::default(),
        clock: TestClock::default(),
    };
    repo.clock.0.set(100);
    repo.objects.max_bytes.set(1024);
    repo.metadata.instance(INSTANCE, true);
    repo.create_draft(operator(), THESIS, INSTANCE).unwrap();
    for id in [DigitalCollectionId(5), DigitalCollectionId(6)] {
        repo.metadata.collection(id);
        repo.associate_collection(operator(), THESIS, id).unwrap();
    }
    for (id, label, role, access) in [
        (PDF, "Thesis", FileRole::Primary, FileAccess::Public),
        (SHEET, "Data", FileRole::Supplement, FileAccess::Public),
        (
            FORM,
            "Authorization",
            FileRole::Administrative,
            FileAccess::Staff,
        ),
    ] {
        repo.add_file(
            operator(),
            THESIS,
            FileDescription {
                id,
                label: label.into(),
                role,
                access,
            },
        )
        .unwrap();
    }
    repo
}
fn request(file: FileId, operation: u128, seq: Option<u64>) -> Upload {
    let (name, media_type) = if file == SHEET {
        ("data.csv", "text/csv")
    } else {
        ("document.pdf", "application/pdf")
    };
    Upload {
        operation: OperationId(operation),
        deposit: THESIS,
        file,
        expected_current_seq: seq,
        display_name: name.into(),
        media_type: media_type.into(),
    }
}
fn send(
    r: &Pilot,
    file: FileId,
    key: u128,
    expected: Option<u64>,
    mut bytes: &[u8],
) -> Result<UploadReceipt> {
    r.upload(operator(), request(file, key, expected), &mut bytes, None)
}
fn published() -> Pilot {
    let r = setup();
    send(&r, PDF, 1, None, b"shared PDF").unwrap();
    send(&r, SHEET, 2, None, b"1,2").unwrap();
    send(&r, FORM, 3, None, b"shared PDF").unwrap();
    r.publish(operator(), THESIS).unwrap();
    r
}
fn read(r: &Pilot, file: FileId, seq: Option<u64>, audience: ReadAudience) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    r.download(THESIS, file, seq, audience)?
        .reader
        .read_to_end(&mut bytes)
        .unwrap();
    Ok(bytes)
}
#[test]
fn draft_identity_membership_and_publication_preconditions() {
    let r = setup();
    let actor = operator();
    assert_eq!(
        r.create_draft(actor, DepositId(8), InstanceId(0)),
        Err(RepositoryError::InstanceNotFound)
    );
    assert_eq!(
        r.create_draft(actor, DepositId(8), INSTANCE),
        Err(RepositoryError::DepositAlreadyExists)
    );
    assert_eq!(
        r.associate_collection(actor, THESIS, DigitalCollectionId(42)),
        Err(RepositoryError::NotVisible)
    );
    let collection = DigitalCollectionId(5);
    r.associate_collection(actor, THESIS, collection).unwrap();
    r.metadata.instance(InstanceId(92), true);
    r.create_draft(actor, DepositId(18), InstanceId(92))
        .unwrap();
    r.associate_collection(actor, DepositId(18), collection)
        .unwrap();
    assert_eq!(
        r.metadata.ensure_deletable(INSTANCE),
        Err(RepositoryError::InstanceHasDeposit)
    );
    assert_eq!(
        r.page(THESIS, PUBLIC).unwrap_err(),
        RepositoryError::NotVisible
    );
    assert_eq!(r.publish(actor, THESIS), Err(RepositoryError::InvalidState));
    for (role, access) in [
        (FileRole::Administrative, FileAccess::Public),
        (FileRole::Primary, FileAccess::Public),
    ] {
        assert_eq!(
            r.add_file(
                actor,
                THESIS,
                FileDescription {
                    id: FileId(99),
                    label: "other".into(),
                    role,
                    access
                }
            ),
            Err(RepositoryError::InvalidState)
        );
    }
    let primary = send(&r, PDF, 1, None, b"primary").unwrap();
    r.metadata.instance(INSTANCE, false);
    assert_eq!(r.publish(actor, THESIS), Err(RepositoryError::InvalidState));
    r.metadata.instance(INSTANCE, true);
    r.objects.corrupt(primary.object.hash);
    assert_eq!(
        r.publish(actor, THESIS),
        Err(RepositoryError::ObjectUnavailable)
    );
    // Only the two drafts were reindexed, for the staff's state filter; nothing public.
    assert_eq!(r.metadata.counts().2, 2);
}

#[test]
fn two_collections_and_shared_bytes_never_grant_access_to_the_form() {
    let r = published();
    let page = r.page(THESIS, PUBLIC).unwrap();
    assert_eq!(
        (page.id, page.instance, page.collections.len()),
        (THESIS, INSTANCE, 2)
    );
    let files: Vec<_> = page.files.iter().map(|(file, _)| file.id).collect();
    assert_eq!(files, [PDF, SHEET]);
    assert_eq!(r.objects.counts(), (0, 2));
    assert_eq!(read(&r, PDF, None, PUBLIC).unwrap(), b"shared PDF");
    for seq in [None, Some(1)] {
        assert_eq!(
            read(&r, FORM, seq, PUBLIC),
            Err(RepositoryError::NotVisible)
        );
        assert_eq!(
            read(&r, FORM, seq, ReadAudience::Staff(operator())).unwrap(),
            b"shared PDF"
        );
    }
    // The draft's reindex, then publication's.
    assert_eq!(r.metadata.counts().2, 2);
    send(&r, FORM, 4, Some(1), b"restricted v2").unwrap();
    assert_eq!(r.metadata.counts().2, 2);
    for perms in [
        vec![Permission::StaffInterface],
        vec![Permission::Cataloguing],
    ] {
        let staff = StaffIdentity {
            id: StaffId(2),
            login: String::new(),
            permissions: perms.into_iter().collect(),
        };
        assert_eq!(
            Operator::try_from(&staff),
            Err(RepositoryError::PermissionDenied)
        );
    }
}

#[test]
fn replacement_and_retirement_preserve_exact_history_without_fallback() {
    let r = published();
    let v2 = send(&r, PDF, 4, Some(1), b"revision").unwrap();
    assert_eq!(r.page(THESIS, PUBLIC).unwrap().id, THESIS);
    assert_eq!(
        read(&r, PDF, Some(1), PUBLIC),
        Err(RepositoryError::NotVisible)
    );
    assert_eq!(read(&r, PDF, None, PUBLIC).unwrap(), b"revision");
    assert_eq!(read(&r, SHEET, Some(1), PUBLIC).unwrap(), b"1,2");
    assert_eq!(
        read(&r, PDF, Some(1), ReadAudience::Staff(operator())).unwrap(),
        b"shared PDF"
    );
    assert_eq!(
        r.withdraw_version(operator(), v2.version, false),
        Err(RepositoryError::InvalidState)
    );
    let sheet = VersionRef {
        deposit: THESIS,
        file: SHEET,
        seq: 1,
    };
    r.withdraw_version(operator(), sheet, false).unwrap();
    assert_eq!(
        read(&r, SHEET, None, PUBLIC),
        Err(RepositoryError::NotVisible)
    );
    assert_eq!(
        read(&r, SHEET, Some(1), ReadAudience::Staff(operator())).unwrap(),
        b"1,2"
    );
    assert_eq!(send(&r, SHEET, 5, None, b"2,3").unwrap().version.seq, 2);
    r.withdraw_version(operator(), v2.version, true).unwrap();
    assert_eq!(
        r.publish(operator(), THESIS),
        Err(RepositoryError::InvalidState)
    );
    assert_eq!(
        read(&r, PDF, None, ReadAudience::Staff(operator())),
        Err(RepositoryError::NotVisible)
    );
    assert_eq!(
        read(&r, PDF, Some(2), ReadAudience::Staff(operator())).unwrap(),
        b"revision"
    );
}

#[test]
fn tombstone_only_for_public_page_and_hidden_instance_has_precedence() {
    let r = published();
    assert_eq!(
        r.metadata.ensure_deletable(INSTANCE),
        Err(RepositoryError::InstanceHasDeposit)
    );
    r.metadata.instance(INSTANCE, false);
    assert_eq!(
        r.page(THESIS, PUBLIC).unwrap_err(),
        RepositoryError::NotVisible
    );
    assert_eq!(
        read(&r, PDF, None, PUBLIC),
        Err(RepositoryError::NotVisible)
    );
    r.metadata.instance(INSTANCE, true);
    r.withdraw(operator(), THESIS).unwrap();
    assert_eq!(
        r.page(THESIS, PUBLIC).unwrap_err(),
        RepositoryError::Withdrawn
    );
    assert_eq!(
        read(&r, PDF, Some(1), PUBLIC),
        Err(RepositoryError::NotVisible)
    );
    assert_eq!(
        r.metadata.ensure_deletable(INSTANCE),
        Err(RepositoryError::InstanceHasDeposit)
    );
    r.metadata.instance(INSTANCE, false);
    assert_eq!(
        r.page(THESIS, PUBLIC).unwrap_err(),
        RepositoryError::NotVisible
    );
}

#[test]
fn every_state_change_reindexes_for_the_staff_even_on_a_hidden_instance() {
    // docs/specs/repository/deposit.md, stage 5, item 20: the staff filter on drafts and
    // withdrawn deposits, hidden Instances included.
    let r = setup();
    assert_eq!(r.metadata.counts().2, 1, "a new draft is reindexed");
    send(&r, PDF, 1, None, b"thesis").unwrap();
    r.publish(operator(), THESIS).unwrap();
    r.metadata.instance(INSTANCE, false);
    let before = r.metadata.counts().2;
    r.withdraw(operator(), THESIS).unwrap();
    assert_eq!(r.metadata.counts().2, before + 1);
}

#[test]
fn lost_acknowledgement_replays_the_original_receipt_even_after_another_commit() {
    let r = published();
    let before = r.metadata.counts();
    r.metadata.crash(Crash::AfterCommit);
    assert_eq!(
        send(&r, PDF, 4, Some(1), b"second"),
        Err(RepositoryError::CommitUnknown)
    );
    let original = r
        .metadata
        .receipt(VersionRef {
            deposit: THESIS,
            file: PDF,
            seq: 2,
        })
        .unwrap();
    r.clock.0.set(200);
    send(&r, PDF, 5, Some(2), b"third").unwrap();
    assert_eq!(send(&r, PDF, 4, Some(1), b"second").unwrap(), original);
    assert_eq!(
        send(&r, PDF, 4, Some(1), b"different"),
        Err(RepositoryError::OperationConflict)
    );
    assert_eq!(
        send(&r, FORM, 4, Some(1), b"second"),
        Err(RepositoryError::OperationConflict)
    );
    let mut changed = request(PDF, 4, Some(1));
    changed.display_name = "another-name".into();
    assert_eq!(
        r.upload(operator(), changed, &mut b"second".as_slice(), None),
        Err(RepositoryError::OperationConflict)
    );
    assert_eq!(
        send(&r, PDF, 6, Some(1), b"stale"),
        Err(RepositoryError::VersionConflict)
    );
    assert_eq!(
        r.metadata.counts(),
        (before.0 + 2, before.1 + 2, before.2 + 2)
    );
}

struct BrokenStream(bool);
impl Read for BrokenStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.0 {
            return Err(io::Error::other("interrupted transfer"));
        }
        self.0 = true;
        b"incomplete".as_slice().read(buf)
    }
}

#[test]
fn failures_keep_the_previous_version_and_do_not_emit_effects() {
    let r = published();
    let before = r.metadata.counts();
    let put = || send(&r, PDF, 4, Some(1), b"new");
    let guard = r.objects.hold(Activity::Upload).unwrap();
    assert_eq!(put(), Err(RepositoryError::UploadBusy));
    drop(guard);
    r.objects.no_space.set(true);
    assert_eq!(put(), Err(RepositoryError::InsufficientSpace));
    r.objects.no_space.set(false);
    r.objects.max_bytes.set(2);
    assert_eq!(put(), Err(RepositoryError::TooLarge));
    r.objects.max_bytes.set(1024);
    assert_eq!(
        r.upload(
            operator(),
            request(PDF, 4, Some(1)),
            &mut b"new".as_slice(),
            Some(ObjectHash([0; 32]))
        ),
        Err(RepositoryError::ChecksumMismatch)
    );
    assert_eq!(
        r.upload(
            operator(),
            request(PDF, 4, Some(1)),
            &mut BrokenStream(false),
            None
        ),
        Err(RepositoryError::Unavailable)
    );
    assert_eq!(r.objects.counts(), (1, 2));
    r.metadata.crash(Crash::BeforeCommit);
    assert_eq!(put(), Err(RepositoryError::Unavailable));
    assert_eq!(r.objects.counts(), (1, 3));
    assert_eq!(r.metadata.counts(), before);
    assert_eq!(read(&r, PDF, None, PUBLIC).unwrap(), b"shared PDF");
    assert_eq!(put().unwrap().version.seq, 2);
}

#[test]
fn unavailable_bytes_block_download_and_staff_can_identify_all_affected_links() {
    let r = published();
    let v = VersionRef {
        deposit: THESIS,
        file: PDF,
        seq: 1,
    };
    let obj = r.metadata.receipt(v).unwrap().object;
    r.objects.corrupt(obj.hash);
    for state in [Integrity::Corrupt, Integrity::Missing] {
        let (status, mut links) = r.diagnose(operator(), v).unwrap();
        links.sort();
        assert_eq!(status, state);
        assert_eq!(links, [v, VersionRef { file: FORM, ..v }]);
        assert_eq!(
            read(&r, PDF, None, PUBLIC),
            Err(RepositoryError::ObjectUnavailable)
        );
        assert_eq!(
            read(&r, FORM, None, PUBLIC),
            Err(RepositoryError::NotVisible)
        );
        assert_eq!(r.page(THESIS, PUBLIC).unwrap().files.len(), 1);
        if state == Integrity::Corrupt {
            assert_eq!(
                send(&r, PDF, 4, Some(1), b"shared PDF"),
                Err(RepositoryError::ObjectUnavailable)
            );
            r.objects.remove(obj.hash);
        }
    }
}

#[test]
fn grace_periods_and_live_guards_protect_retained_and_in_flight_objects() {
    let r = published();
    let clock = &r.clock.0;
    let collect = || r.objects.collect(clock.get(), &r.metadata);
    r.metadata.crash(Crash::BeforeCommit);
    assert_eq!(
        send(&r, PDF, 4, Some(1), b"orphan"),
        Err(RepositoryError::Unavailable)
    );
    assert_eq!(
        r.upload(
            operator(),
            request(PDF, 5, Some(1)),
            &mut BrokenStream(false),
            None
        ),
        Err(RepositoryError::Unavailable)
    );
    let sheet = VersionRef {
        deposit: THESIS,
        file: SHEET,
        seq: 1,
    };
    r.withdraw_version(operator(), sheet, false).unwrap();
    clock.set(100 + DAY - 1);
    collect().unwrap(); // First observation of the orphan, not its creation date.
    assert_eq!(r.objects.counts(), (1, 3));
    clock.set(100 + DAY);
    collect().unwrap();
    assert_eq!(r.objects.counts(), (0, 3));
    clock.set(100 + 8 * DAY - 2);
    collect().unwrap();
    assert_eq!(r.objects.counts(), (0, 3));
    clock.set(100 + 8 * DAY - 1);
    let download = r.download(THESIS, PDF, None, PUBLIC).unwrap();
    assert_eq!(collect(), Err(RepositoryError::UploadBusy));
    drop(download);
    for activity in [Activity::Upload, Activity::Backup] {
        let guard = r.objects.hold(activity).unwrap();
        assert_eq!(collect(), Err(RepositoryError::UploadBusy));
        drop(guard);
    }
    collect().unwrap();
    assert_eq!(r.objects.counts(), (0, 2));
    assert_eq!(
        read(&r, SHEET, Some(1), ReadAudience::Staff(operator())).unwrap(),
        b"1,2"
    );
}

#[test]
fn writer_serializes_two_replacements_which_observed_the_same_head() {
    let r = published();
    let metadata = &r.metadata;
    let current = VersionRef {
        deposit: THESIS,
        file: PDF,
        seq: 1,
    };
    let object = metadata.receipt(current).unwrap().object;
    let start = std::sync::Barrier::new(2);
    let before = metadata.counts();
    let replace = |key| {
        start.wait();
        metadata.commit_version(operator(), 101, request(PDF, key, Some(1)), object)
    };
    let outcomes = std::thread::scope(|scope| {
        let first = scope.spawn(|| replace(11));
        let second = scope.spawn(|| replace(12));
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert_eq!(outcomes.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(outcomes.contains(&Err(RepositoryError::VersionConflict)));
    assert_eq!(
        metadata.counts(),
        (before.0 + 1, before.1 + 1, before.2 + 1)
    );
    assert_eq!(
        metadata
            .receipt(VersionRef { seq: 2, ..current })
            .unwrap()
            .object,
        object
    );
}

#[test]
fn verifies_standard_sha256_and_a_failed_staff_audit_prevents_delivery() {
    let r = setup();
    let hash: ObjectHash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        .parse()
        .unwrap();
    let receipt = r
        .upload(
            operator(),
            request(PDF, 1, None),
            &mut b"abc".as_slice(),
            Some(hash),
        )
        .unwrap();
    assert_eq!(receipt.object, ObjectInfo { hash, bytes: 3 });
    r.metadata.crash(Crash::BeforeCommit);
    assert_eq!(
        read(&r, PDF, Some(1), ReadAudience::Staff(operator())),
        Err(RepositoryError::Unavailable)
    );
    assert_eq!(
        read(&r, PDF, Some(1), ReadAudience::Staff(operator())).unwrap(),
        b"abc"
    );
}

#[test]
fn a_public_page_lists_the_primary_then_supplements_in_their_order_without_labels() {
    // deposit.md, stage 5, items 9 and 19: a new file goes last among its role.
    let r = setup();
    for (id, label, role) in [
        (FileId(4), "Spine label", FileRole::Label),
        (FileId(5), "Appendix", FileRole::Supplement),
    ] {
        let description = FileDescription {
            id,
            label: label.into(),
            role,
            access: FileAccess::Public,
        };
        r.add_file(operator(), THESIS, description).unwrap();
    }
    for (key, file) in [PDF, SHEET, FORM, FileId(4), FileId(5)]
        .into_iter()
        .enumerate()
    {
        let key = u128::try_from(key).unwrap() + 1;
        send(&r, file, key, None, b"bytes").unwrap();
    }
    r.publish(operator(), THESIS).unwrap();
    let page = r.page(THESIS, PUBLIC).unwrap();
    let shown: Vec<_> = page
        .files
        .iter()
        .map(|(file, current)| {
            let current = current.as_ref().unwrap();
            (file.id, current.media_type.as_str(), current.bytes)
        })
        .collect();
    assert_eq!(
        shown,
        [
            (PDF, "application/pdf", 5),
            (SHEET, "text/csv", 5),
            (FileId(5), "application/pdf", 5)
        ]
    );
    let staff = r.page(THESIS, ReadAudience::Staff(operator())).unwrap();
    let order: Vec<_> = staff.files.iter().map(|(file, _)| file.id).collect();
    assert_eq!(order, [PDF, SHEET, FileId(5), FORM, FileId(4)]);
    // Moving the appendix up puts it before the data, on the public page too.
    r.move_file(operator(), THESIS, FileId(5), Step::Earlier)
        .unwrap();
    let page = r.page(THESIS, PUBLIC).unwrap();
    let order: Vec<_> = page.files.iter().map(|(file, _)| file.id).collect();
    assert_eq!(order, [PDF, FileId(5), SHEET]);
}

#[test]
fn a_file_moves_only_among_its_role_and_never_past_either_end() {
    // deposit.md, stage 5, item 19.
    let r = setup();
    let moved = |file, step| r.move_file(operator(), THESIS, file, step);
    assert_eq!(
        moved(PDF, Step::Earlier),
        Err(RepositoryError::InvalidState)
    );
    assert_eq!(
        moved(SHEET, Step::Later),
        Err(RepositoryError::InvalidState)
    );
    assert_eq!(
        moved(FileId(99), Step::Later),
        Err(RepositoryError::NotVisible)
    );
}

#[test]
fn files_that_share_a_position_keep_their_label_order_when_one_moves() {
    // Files added before positions could be edited all hold 0 (deposit.md, stage 5,
    // item 9): they list by label, and a move numbers the whole role from 0.
    let mut deposit = Deposit::draft(THESIS, INSTANCE);
    for (id, label) in [
        (FileId(1), "Charlie"),
        (FileId(2), "Alpha"),
        (FileId(3), "Bravo"),
    ] {
        deposit.files.insert(
            id,
            FileHead {
                description: FileDescription {
                    id,
                    label: label.into(),
                    role: FileRole::Supplement,
                    access: FileAccess::Public,
                },
                last_seq: 0,
                current: None,
                position: 0,
                text_of: None,
            },
        );
    }
    assert_eq!(
        deposit.of_role(FileRole::Supplement),
        [FileId(2), FileId(3), FileId(1)]
    );
    assert_eq!(
        deposit.apply(&Edit::Move(FileId(1), Step::Earlier), true),
        Ok(false)
    );
    assert_eq!(
        deposit.of_role(FileRole::Supplement),
        [FileId(2), FileId(1), FileId(3)]
    );
    let positions: Vec<_> = [FileId(2), FileId(1), FileId(3)]
        .iter()
        .map(|id| deposit.files[id].position)
        .collect();
    assert_eq!(positions, [0, 1, 2]);
}

#[test]
fn only_pdf_raster_images_and_recordings_are_shown_inline() {
    // deposit.md, stage 5, item 13, and "Audio and video on the record", item 2.
    use Showing::{Audio, Captions, Document, Image, Video};
    for (media_type, name, shown) in [
        ("application/pdf", "a", Some(("application/pdf", Document))),
        (
            "Application/PDF; charset=binary",
            "a",
            Some(("application/pdf", Document)),
        ),
        ("image/png", "a", Some(("image/png", Image))),
        ("image/jpeg", "a", Some(("image/jpeg", Image))),
        ("image/gif", "a", Some(("image/gif", Image))),
        ("image/webp", "a", Some(("image/webp", Image))),
        ("audio/mpeg", "a", Some(("audio/mpeg", Audio))),
        ("audio/x-m4a", "a", Some(("audio/mp4", Audio))),
        ("video/webm", "a", Some(("video/webm", Video))),
        ("text/vtt", "a", Some(("text/vtt", Captions))),
        ("image/svg+xml", "a.mp3", None),
        ("text/html", "a.mp4", None),
        ("text/csv", "a.vtt", None),
        ("video/x-msvideo", "a.avi", None),
        ("application/octet-stream", "a.pdf", None),
        ("application/octet-stream", "mp3", None),
        (
            "application/octet-stream",
            "Entrevista.MP3",
            Some(("audio/mpeg", Audio)),
        ),
        (
            "application/octet-stream",
            "a.b.vtt",
            Some(("text/vtt", Captions)),
        ),
        ("", "a.ogv", Some(("video/ogg", Video))),
    ] {
        assert_eq!(shown_inline(media_type, name), shown, "{media_type} {name}");
    }
    assert_eq!(plays_by_name("entrevista.mp3"), Some(Audio));
    assert_eq!(plays_by_name("entrevista.vtt"), None);
    assert_eq!(plays_by_name("entrevista"), None);
}

/// A deposit with a recording and three supplements, one of them a second recording.
fn recordings() -> Deposit {
    let mut deposit = Deposit::draft(THESIS, INSTANCE);
    for (id, role, name, media_type) in [
        (1, FileRole::Primary, "interview.mp3", "audio/mpeg"),
        (2, FileRole::Supplement, "interview.vtt", "text/vtt"),
        (3, FileRole::Supplement, "interview.pdf", "application/pdf"),
        (4, FileRole::Supplement, "part-2.mp3", "audio/mpeg"),
        (5, FileRole::Label, "label.pdf", "application/pdf"),
    ] {
        let description = FileDescription {
            id: FileId(id),
            label: name.into(),
            role,
            access: FileAccess::Public,
        };
        deposit.apply(&Edit::AddFile(description), true).unwrap();
        version(&mut deposit, FileId(id), None, name, media_type).unwrap();
    }
    deposit
}

fn version(
    deposit: &mut Deposit,
    file: FileId,
    expected: Option<u64>,
    name: &str,
    media_type: &str,
) -> Result<UploadReceipt> {
    let upload = Upload {
        operation: OperationId(file.0),
        deposit: deposit.id,
        file,
        expected_current_seq: expected,
        display_name: name.into(),
        media_type: media_type.into(),
    };
    let object = ObjectInfo {
        hash: ObjectHash([7; 32]),
        bytes: 5,
    };
    deposit.attach(upload, object, operator(), 1)
}

#[test]
fn a_text_goes_with_a_recording_of_its_deposit_and_captions_are_webvtt() {
    // deposit.md, "Audio and video on the record", item 5.
    let mut deposit = recordings();
    let text = |recording, kind| {
        Some(TextOf {
            recording: FileId(recording),
            kind,
        })
    };
    let mut say = |file, text| deposit.apply(&Edit::Accompany(FileId(file), text), true);
    assert_eq!(say(2, text(1, TextKind::Captions)), Ok(false));
    assert_eq!(say(3, text(1, TextKind::Transcript)), Ok(false));
    for (file, text, refusal) in [
        (3, text(1, TextKind::Captions), RepositoryError::NotCaptions),
        (
            3,
            text(3, TextKind::Transcript),
            RepositoryError::InvalidState,
        ),
        (
            3,
            text(2, TextKind::Transcript),
            RepositoryError::InvalidState,
        ),
        (
            3,
            text(99, TextKind::Transcript),
            RepositoryError::NotVisible,
        ),
        (
            99,
            text(1, TextKind::Transcript),
            RepositoryError::NotVisible,
        ),
        (99, None, RepositoryError::NotVisible),
        // The recording has texts, a label is no text, and neither is the primary file.
        (
            1,
            text(4, TextKind::Transcript),
            RepositoryError::InvalidState,
        ),
        (
            5,
            text(1, TextKind::Transcript),
            RepositoryError::InvalidState,
        ),
    ] {
        assert_eq!(say(file, text), Err(refusal), "{file} {text:?}");
    }
    // The next version of the captions has to be captions too.
    assert_eq!(
        version(&mut deposit, FileId(2), Some(1), "a.srt", "text/plain").err(),
        Some(RepositoryError::NotCaptions)
    );
    version(
        &mut deposit,
        FileId(2),
        Some(1),
        "a.vtt",
        "application/octet-stream",
    )
    .unwrap();
    // Anyone's page says which text is of which recording, and no longer when it is untied.
    deposit.state = DepositState::Published;
    let texts = |deposit: &Deposit| deposit.clone().public_page(true, |_| true).unwrap().texts;
    assert_eq!(texts(&deposit).len(), 2);
    deposit
        .apply(&Edit::Accompany(FileId(3), None), true)
        .unwrap();
    assert_eq!(
        texts(&deposit).into_iter().collect::<Vec<_>>(),
        [(FileId(2), text(1, TextKind::Captions).unwrap())]
    );
    // A recording nobody may read takes the tie off the page, and the text stays.
    let mut hidden = deposit.clone();
    hidden.files.get_mut(&FileId(1)).unwrap().description.access = FileAccess::Staff;
    let page = hidden.public_page(true, |_| true).unwrap();
    assert!(page.texts.is_empty());
    assert!(page.files.iter().any(|(file, _)| file.id == FileId(2)));
}

#[test]
fn only_the_public_current_recording_plays() {
    let mut deposit = recordings();
    let play = |deposit: &Deposit, file, seq| {
        let version = VersionRef {
            deposit: THESIS,
            file: FileId(file),
            seq,
        };
        deposit
            .public_playing(true, version, |_| Ok(Box::new(io::empty())))
            .map(|playing| playing.name)
    };
    assert_eq!(
        play(&deposit, 1, 1),
        Err(RepositoryError::NotVisible),
        "a draft"
    );
    deposit.state = DepositState::Published;
    assert_eq!(play(&deposit, 1, 1).as_deref(), Ok("interview.mp3"));
    assert_eq!(play(&deposit, 1, 2), Err(RepositoryError::NotVisible));
    assert_eq!(
        play(&deposit, 3, 1),
        Err(RepositoryError::NotVisible),
        "a PDF"
    );
    deposit
        .files
        .get_mut(&FileId(1))
        .unwrap()
        .description
        .access = FileAccess::Staff;
    assert_eq!(play(&deposit, 1, 1), Err(RepositoryError::NotVisible));
}
