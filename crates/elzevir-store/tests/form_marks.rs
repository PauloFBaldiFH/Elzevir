// SPDX-License-Identifier: GPL-3.0-or-later
//! Two people open the same form, and the second to save does not undo what the first did
//! (docs/specs/interface/interaction-patterns.md, item 1.10; audit of the code, B8).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader, CatalogRefusal};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationRefusal, NoticeRules, OverdueNoticeRule, RuleBook,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteRefusal};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patrons::{
    CategoryChange, Patron, PatronCategory, PatronCommand, PatronDesk, PatronRefusal, notices_mark,
};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::record_lists::{
    LibraryListChange, LibraryListCommand, LibraryListRefusal, LibraryLists, ListId, list_mark,
};
use elzevir_app::registries::{BranchContact, RegistryChange, RegistryRefusal};
use elzevir_app::rotations::{ItemLimitsChange, item_limits_mark};
use elzevir_app::staff::Permission;
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileId, ProfileName, ProfileRefusal, StaffProfiles,
};
use elzevir_app::transfers::{TransferLimitsChange, limits_mark};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::category_ages::{AgeRange, CategoryAges};
use elzevir_domain::due_notice::{self, DueNotice, DueNotices};
use elzevir_domain::guarantor::{Guarantor, GuarantorView};
use elzevir_domain::language::Language;
use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::record_list::{ListName, ListSort};
use elzevir_domain::self_renewal::SelfRenewal;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const CENTRAL: BranchId = BranchId(1);
const ADULTS: PatronCategoryId = PatronCategoryId(1);
const ANA: PatronId = PatronId(1);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Biblioteca Central'), (2, 'Filial Norte');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Livros');
             INSERT INTO patron_categories (id, name, enrolment_months, guarantee, may_guarantee)
                 VALUES (1, 'Adulto', 12, 1, 1);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                  expires)
                 VALUES (1, 'L1', 'Silva', 1, 1, '2026-01-31', '2099-12-31'),
                        (2, 'L2', 'Souza', 1, 1, '2026-01-31', '2099-12-31');
             INSERT INTO record_lists (id, name, sort, created_at, changed_at)
                 VALUES (1, 'Novidades', 'title', 1796000000, 1796000000);",
        )
        .unwrap();
    Library { _dir: dir, store }
}

impl Library {
    fn send(&self, command: WriteCommand) -> Result<(), WriteRefusal> {
        match self.store.submit(command).unwrap().wait() {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(refusal)) => Err(refusal),
            Err(other) => panic!("{other:?}"),
        }
    }

    /// Two people open the form at the same time. What the first saves stays when the second
    /// saves over the older form, and the second goes on from a form opened again.
    fn keeps_the_first(
        &self,
        read: impl Fn(&ElzevirStore) -> ReadMark,
        [first, second]: [&dyn Fn(Option<ReadMark>) -> WriteCommand; 2],
        stale: impl Into<WriteRefusal>,
    ) {
        let opened = read(&self.store);
        self.send(first(Some(opened.clone()))).unwrap();
        let kept = read(&self.store);
        assert_ne!(kept, opened, "the form shows what the first changed");
        assert_eq!(self.send(second(Some(opened))), Err(stale.into()));
        assert_eq!(read(&self.store), kept, "nothing of the second was stored");

        self.send(second(Some(kept.clone()))).unwrap();
        assert_ne!(read(&self.store), kept);
        // What sends no mark is not checked: the switch, and a page opened before the update.
        self.send(first(None)).unwrap();
    }
}

fn category(store: &ElzevirStore) -> PatronCategory {
    let mut all = store.categories().unwrap().into_iter();
    all.find(|one| one.id == ADULTS).unwrap()
}

fn ana(store: &ElzevirStore) -> Patron {
    store.patron(ANA).unwrap().unwrap()
}

fn notices(store: &ElzevirStore) -> NoticeRules {
    store.notice_rules().unwrap()
}

fn by_email() -> DueNotice {
    DueNotice {
        digest: false,
        by: due_notice::Transports {
            email: true,
            ..due_notice::Transports::default()
        },
    }
}

#[test]
fn a_staff_profile() {
    let library = library();
    let save = |profile, name: &str, permissions: &[Permission], read| {
        WriteCommand::Staff(StaffCommand::Profile(ProfileCommand::Save {
            profile,
            name: ProfileName::new(name).unwrap(),
            permissions: permissions.iter().copied().collect(),
            second_factor: None,
            read,
        }))
    };
    let desk = [Permission::StaffInterface, Permission::OperateDesk];
    library.send(save(None, "Balcão", &desk, None)).unwrap();
    let id = |store: &ElzevirStore| -> ProfileId {
        let all = store.profiles().unwrap();
        all.iter()
            .find(|one| one.name.starts_with("Balc"))
            .unwrap()
            .id
    };
    let profile = Some(id(&library.store));
    library.keeps_the_first(
        |store| {
            let all = store.profiles().unwrap();
            all.iter()
                .find(|one| Some(one.id) == profile)
                .unwrap()
                .mark()
        },
        [&|read| save(profile, "Balcão", &desk[..1], read), &|read| {
            save(profile, "Balcão da manhã", &desk, read)
        }],
        ProfileRefusal::Stale,
    );
}

/// A form of one field that holds a whole list: who saves from an older page puts the whole
/// older list back.
#[test]
fn the_list_of_relationships() {
    let library = library();
    let list = |names: &[&str], read| {
        WriteCommand::Patrons(PatronCommand::SetRelationships {
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            read,
        })
    };
    library.send(list(&["mãe"], None)).unwrap();
    library.keeps_the_first(
        |store| ReadMark::of(&store.relationships().unwrap()),
        [&|read| list(&["mãe", "pai"], read), &|read| {
            list(&["mãe", "tutora"], read)
        }],
        PatronRefusal::FormStale,
    );
    assert_eq!(library.store.relationships().unwrap(), ["mãe", "pai"]);
}

#[test]
fn a_patron_category_its_ages_and_its_renewal() {
    let library = library();
    let change = |change| WriteCommand::Patrons(PatronCommand::ChangeCategory(change));
    let update = |name: &str, months, read| {
        change(CategoryChange::Update {
            category: ADULTS,
            name: name.to_owned(),
            enrolment: Enrolment::Months(months),
            read,
        })
    };
    library.keeps_the_first(
        |store| category(store).mark(),
        [&|read| update("Adulto", 24, read), &|read| {
            update("Adultos", 12, read)
        }],
        PatronRefusal::FormStale,
    );

    let ages = |from, to, read| {
        change(CategoryChange::SetAges {
            category: ADULTS,
            ages: CategoryAges {
                range: AgeRange { from, to },
                next: None,
            },
            read,
        })
    };
    library.keeps_the_first(
        |store| ReadMark::of(&category(store).ages),
        [&|read| ages(Some(18), None, read), &|read| {
            ages(None, Some(99), read)
        }],
        PatronRefusal::FormStale,
    );

    let renewal = |days_after, refusal: &str, read| {
        change(CategoryChange::SetSelfRenewal {
            category: ADULTS,
            rule: SelfRenewal {
                offered: true,
                days_after,
                refusal: refusal.to_owned(),
                ..SelfRenewal::default()
            },
            read,
        })
    };
    library.keeps_the_first(
        |store| ReadMark::of(&category(store).self_renewal),
        [&|read| renewal(30, "", read), &|read| {
            renewal(0, "Procure o balcão.", read)
        }],
        PatronRefusal::FormStale,
    );
}

#[test]
fn the_guarantors_of_a_patron_and_what_they_see() {
    let library = library();
    let guarantors = |name: &str, relationship: &str, read| {
        WriteCommand::Patrons(PatronCommand::SetGuarantors {
            patron: ANA,
            guarantors: vec![Guarantor::Outside {
                name: name.to_owned(),
                relationship: relationship.to_owned(),
            }],
            read,
        })
    };
    library.keeps_the_first(
        |store| ana(store).guarantors.mark(),
        [&|read| guarantors("Rosa Lima", "", read), &|read| {
            guarantors("Rui Lima", "", read)
        }],
        PatronRefusal::FormStale,
    );

    let view = |checkouts, fines, read| {
        WriteCommand::Patrons(PatronCommand::SetGuarantorView {
            patron: ANA,
            view: GuarantorView { checkouts, fines },
            read,
        })
    };
    library.keeps_the_first(
        |store| ReadMark::of(&ana(store).guarantors.view),
        [&|read| view(true, false, read), &|read| {
            view(false, true, read)
        }],
        PatronRefusal::FormStale,
    );
}

#[test]
fn the_notices_of_a_patron_and_their_language() {
    let library = library();
    let mark = |store: &ElzevirStore| {
        let patron = ana(store);
        notices_mark(&patron.due_notices, patron.notice_language)
    };
    let set = |notices, read| {
        WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron: ANA,
            notices,
            read,
        })
    };
    let none = DueNotices::default();
    let due = DueNotices {
        due: Some(by_email()),
        ..none
    };
    let checkout = DueNotices {
        checkout: Some(by_email()),
        ..none
    };
    library.keeps_the_first(
        mark,
        [&|read| set(due, read), &|read| set(checkout, read)],
        PatronRefusal::FormStale,
    );

    // The language is on the same form.
    let opened = mark(&library.store);
    let language = PatronCommand::SetNoticeLanguage {
        patron: ANA,
        language: Some(Language::English),
    };
    library.send(WriteCommand::Patrons(language)).unwrap();
    assert_eq!(
        library.send(set(checkout, Some(opened))),
        Err(PatronRefusal::FormStale.into())
    );
}

#[test]
fn the_contact_of_a_branch() {
    let library = library();
    let contact = |phone: Option<&str>, url: Option<&str>, read| {
        WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::Contact {
            branch: CENTRAL,
            contact: BranchContact {
                address: None,
                phone: phone.map(str::to_owned),
                email: None,
                url: url.map(str::to_owned),
            },
            read,
        }))
    };
    library.keeps_the_first(
        |store| {
            let contacts = store.codes().unwrap().contacts;
            let found = contacts.into_iter().find(|(id, _)| *id == CENTRAL);
            ReadMark::of(&found.map(|(_, contact)| contact).unwrap_or_default())
        },
        [&|read| contact(Some("3333-0000"), None, read), &|read| {
            contact(None, Some("https://example.org"), read)
        }],
        CatalogRefusal::Registry(RegistryRefusal::Stale),
    );
}

#[test]
fn the_name_and_the_sort_of_a_library_list() {
    let library = library();
    let list = ListId(1);
    let change = |change| {
        WriteCommand::LibraryLists(LibraryListCommand {
            change,
            at: Timestamp::from_second(1_796_000_000).unwrap(),
        })
    };
    let rename = |name: &str, read| {
        change(LibraryListChange::Rename {
            list,
            name: ListName::parse(name).unwrap(),
            read,
        })
    };
    let sort = |sort, read| change(LibraryListChange::SetSort { list, sort, read });
    let mark = |store: &ElzevirStore| {
        let stored = store.library_list(list).unwrap().unwrap();
        list_mark(&stored.name, stored.sort)
    };
    library.keeps_the_first(
        mark,
        [&|read| rename("Novos livros", read), &|read| {
            sort(ListSort::Author, read)
        }],
        LibraryListRefusal::Stale,
    );
    library.keeps_the_first(
        mark,
        [&|read| sort(ListSort::Title, read), &|read| {
            rename("Chegaram", read)
        }],
        LibraryListRefusal::Stale,
    );
}

#[test]
fn the_texts_of_a_notice_of_each_branch_and_language() {
    let library = library();
    let kind = NoticeTextKind::Checkout;
    for (branch, language) in [
        (None, None),
        (None, Some(Language::English)),
        (Some(CENTRAL), None),
        (Some(CENTRAL), Some(Language::English)),
    ] {
        let text = |subject: &str, body: &str, read| {
            WriteCommand::Circulation(CirculationCommand::SetNoticeText {
                kind,
                branch,
                language,
                text: Some(NoticeText {
                    subject: subject.to_owned(),
                    body: body.to_owned(),
                }),
                read,
            })
        };
        library.keeps_the_first(
            |store| ReadMark::of(&notices(store).text_at(branch, language, kind)),
            [&|read| text("Empréstimo", "{items}", read), &|read| {
                text("Seus livros", "{library}: {items}", read)
            }],
            CirculationRefusal::Stale,
        );
        let short = |text: &str, read| {
            WriteCommand::Circulation(CirculationCommand::SetShortNoticeText {
                kind,
                branch,
                language,
                text: Some(text.to_owned()),
                read,
            })
        };
        library.keeps_the_first(
            |store| ReadMark::of(&notices(store).short_text_at(branch, language, kind)),
            [&|read| short("{items}", read), &|read| {
                short("{library}: {items}", read)
            }],
            CirculationRefusal::Stale,
        );
    }
}

#[test]
fn the_transfer_limits_of_a_policy() {
    let library = library();
    let policy = library.store.codes().unwrap().policies[0].id;
    let north = BranchId(2);
    let limit = |blocked, read| {
        WriteCommand::Circulation(CirculationCommand::SetTransferLimits(
            TransferLimitsChange {
                policy,
                blocked,
                read,
            },
        ))
    };
    library.keeps_the_first(
        |store| limits_mark(&store.transfer_limits(policy).unwrap()),
        [&|read| limit(vec![(CENTRAL, north)], read), &|read| {
            limit(vec![(north, CENTRAL)], read)
        }],
        CirculationRefusal::Stale,
    );
}

#[test]
fn the_limits_of_items_by_branch() {
    let library = library();
    let policy = library.store.codes().unwrap().policies[0].id;
    let limit = |most, read| {
        WriteCommand::Circulation(CirculationCommand::SetItemLimits(ItemLimitsChange {
            policy,
            limits: vec![(CENTRAL, most)],
            read,
        }))
    };
    library.keeps_the_first(
        |store| item_limits_mark(&store.item_limits(policy).unwrap()),
        [&|read| limit(3, read), &|read| limit(4, read)],
        CirculationRefusal::Stale,
    );
}

#[test]
fn an_overdue_rule_and_the_messages_of_a_category() {
    let library = library();
    for branch in [None, Some(CENTRAL)] {
        let rule = |delay, restrict, read| {
            WriteCommand::Circulation(CirculationCommand::SetOverdueNoticeRule(
                OverdueNoticeRule {
                    branch,
                    category: ADULTS,
                    levels: vec![OverdueLevel {
                        level: NoticeLevel::First,
                        delay,
                        transports: Transports {
                            email: true,
                            ..Transports::default()
                        },
                        restrict,
                    }],
                    read,
                },
            ))
        };
        library.keeps_the_first(
            |store| ReadMark::of(&notices(store).levels_at(branch, ADULTS)),
            [&|read| rule(3, false, read), &|read| rule(7, true, read)],
            CirculationRefusal::Stale,
        );
    }

    let due = |notices, read| {
        WriteCommand::Circulation(CirculationCommand::SetDueNotices {
            category: ADULTS,
            notices,
            read,
        })
    };
    let none = DueNotices::default();
    library.keeps_the_first(
        |store| ReadMark::of(&notices(store).due_of(ADULTS)),
        [
            &|read| {
                let due_day = DueNotices {
                    due: Some(by_email()),
                    ..none
                };
                due(due_day, read)
            },
            &|read| {
                let checkin = DueNotices {
                    checkin: Some(by_email()),
                    ..none
                };
                due(checkin, read)
            },
        ],
        CirculationRefusal::Stale,
    );
}
