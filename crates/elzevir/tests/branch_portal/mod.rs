// SPDX-License-Identifier: GPL-3.0-or-later
//! A network of three branches in the OPAC: where a copy is, and where a search looks
//! (docs/specs/opac/branches.md).

use elzevir_app::branch_groups::{BranchGroupChange, GroupContent};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::circulation_settings::ChoiceKey;
use elzevir_app::commands::StaffCommand;
use elzevir_app::contents::{
    ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft, ContentLibrary as _,
    ContentOutput, ContentText, ContentTitle,
};
use elzevir_app::loans::CheckinRequest;
use elzevir_app::registries::{BranchContact, RegistryChange};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use jiff::civil::date;

use super::closed_catalog::{choose, choose_option};
use super::*;

/// At home in the Central branch.
const CENTRAL: &str = "Farol do centro";
/// The Central branch's, now in Vila.
const TRAVELLER: &str = "Farol que viaja";
/// At home in Parque.
const PARK: &str = "Farol do parque";
const ALL: [&str; 3] = [CENTRAL, TRAVELLER, PARK];
const BRANCHES: [&str; 3] = ["Central", "Parque", "Vila"];

fn item_at(store: &ElzevirStore, instance: InstanceId, barcode: &str, home: &str, now: &str) {
    let item = ItemData {
        issue_statement: None,
        enumeration: None,
        chronology: None,
        barcode: Some(barcode.to_owned()),
        inventory_number: None,
        home_branch: home.to_owned(),
        holding_branch: now.to_owned(),
        item_type: "Livros".to_owned(),
        call_number: None,
        location: None,
        collection: None,
        price: None,
        replacement_price: None,
        copy_number: None,
        status: ItemStatus::default(),
        acquired_on: None,
        notes: ItemNotes::default(),
        origin: elzevir_app::catalog::ItemOrigin::default(),
    };
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item,
        }))),
    );
}

/// The three branches, a title in each place, a patron of the Central branch, and two
/// groups: one the public may search and one only for the staff.
fn network(data: &Path) {
    let store = open(data);
    let named = |table, name: &str| NamedCode {
        table,
        code: name.to_owned(),
        name: name.to_owned(),
    };
    let codes = BRANCHES
        .map(|branch| named(CodeTable::Branch, branch))
        .into_iter()
        .chain([named(CodeTable::ItemType, "Livros")])
        .collect();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(codes)),
    );
    for (title, barcode, home, now) in [
        (CENTRAL, "FAROL-1", "Central", "Central"),
        (TRAVELLER, "FAROL-2", "Central", "Vila"),
        (PARK, "FAROL-3", "Parque", "Parque"),
    ] {
        let instance = record(&store, title);
        item_at(&store, instance, barcode, home, now);
    }
    patron(&store, "000001");
    for (name, public_search, branches) in [
        ("Fora do centro", true, vec![BranchId(2), BranchId(3)]),
        ("Só da equipe", false, vec![BranchId(1), BranchId(3)]),
    ] {
        let content = GroupContent {
            name: name.to_owned(),
            holds: false,
            returns: false,
            public_search,
            staff_search: !public_search,
            patrons_seen: false,
            items_changed: false,
            branches,
        };
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::ChangeBranchGroup(
                BranchGroupChange::Create(content),
            )),
        );
    }
    store.shutdown().unwrap();
}

/// The titles `path` shows to `session`.
fn titles(address: SocketAddr, path: &str, session: &str) -> Vec<&'static str> {
    let page = request(address, "GET", path, session, "");
    ALL.into_iter()
        .filter(|title| page.contains(title))
        .collect()
}

/// The titles a search for the word they share finds in `place`, by the page and by the API,
/// which agree.
fn in_place(address: SocketAddr, place: &str) -> Vec<&'static str> {
    let query = format!("search?q=farol&f=place:{place}");
    let by_page = titles(address, &format!("/{query}"), "");
    let by_api = titles(address, &format!("/api/v1/{query}"), "");
    assert_eq!(by_page, by_api, "{place}");
    let count = request(
        address,
        "GET",
        &format!("/search/contagem?q=farol&f=place:{place}"),
        "",
        "",
    );
    let families = format!("\"families\":{}", by_page.len());
    assert!(count.replace(": ", ":").contains(&families), "{count}");
    by_page
}

fn looking_at(data: &Path, place: &str) -> (impl Drop, SocketAddr) {
    choose_option(data, ChoiceKey::PlaceLooksAt, place);
    let (server, address) = start(data);
    indexed(address, "FAROL-3");
    (server, address)
}

#[test]
fn a_search_looks_in_a_branch_or_in_a_group_where_the_library_chose() {
    let data = tempfile::tempdir().unwrap();
    network(data.path());
    let (server, address) = start(data.path());
    indexed(address, "FAROL-3");

    // The Items that belong to the branch, Koha's default.
    assert_eq!(in_place(address, "1"), [CENTRAL, TRAVELLER]);
    assert_eq!(in_place(address, "3"), Vec::<&str>::new());
    assert_eq!(in_place(address, "g1"), [PARK]);
    assert_eq!(in_place(address, "all"), ALL);
    // A place no longer registered finds nothing, instead of everything.
    for gone in ["9", "g9", "x"] {
        assert_eq!(in_place(address, gone), Vec::<&str>::new(), "{gone}");
    }
    let page = request(address, "GET", "/search?q=farol&f=place:g9", "", "");
    assert!(
        page.contains("a place that is no longer registered"),
        "{page}"
    );

    // The page says where it looks and leads everywhere.
    let page = request(address, "GET", "/search?q=farol&f=place:1", "", "");
    assert!(page.contains("Searching only in: Central."), "{page}");
    assert!(
        page.contains("<a href=\"/search?q=farol\">Search every branch</a>"),
        "{page}"
    );
    // The form offers the public's group and not the staff's.
    assert!(page.contains("<option value=\"place:1\" selected>Central<"));
    assert!(page.contains("<option value=\"place:g1\">Fora do centro<"));
    assert!(!page.contains("Só da equipe"), "{page}");
    // It narrows together with the other filters.
    let both = "/search?q=farol&f=place:1&f=branch_now:3";
    assert_eq!(titles(address, both, ""), [TRAVELLER]);
    drop(server);

    let (server, address) = looking_at(data.path(), "holdingbranch");
    assert_eq!(in_place(address, "1"), [CENTRAL]);
    assert_eq!(in_place(address, "3"), [TRAVELLER]);
    assert_eq!(in_place(address, "g1"), [TRAVELLER, PARK]);
    drop(server);

    // A copy returned at another branch is found there, though nothing of its record changed.
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "FAROL-1".to_owned(),
            desk: BranchId(2),
            at: "2026-12-01T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let deadline = Instant::now() + Duration::from_secs(30);
    while in_place(address, "2").len() < 2 {
        assert!(Instant::now() < deadline, "the index never caught up");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(in_place(address, "2"), [CENTRAL, PARK]);
    assert_eq!(in_place(address, "1"), Vec::<&str>::new());
    drop(server);

    let (_server, address) = looking_at(data.path(), "both");
    assert_eq!(in_place(address, "1"), [CENTRAL, TRAVELLER]);
    assert_eq!(in_place(address, "3"), [TRAVELLER]);
}

#[test]
fn a_patron_searches_their_own_branch_first_when_the_library_lets_them() {
    let data = tempfile::tempdir().unwrap();
    network(data.path());
    choose(data.path(), ChoiceKey::OwnBranchFirst, true);
    let (_server, address) = start(data.path());
    indexed(address, "FAROL-3");
    let ana = signed_in(address, "000001");

    assert_eq!(titles(address, "/search?q=farol", ""), ALL);
    assert_eq!(
        titles(address, "/search?q=farol", &ana),
        [CENTRAL, TRAVELLER]
    );
    let page = request(address, "GET", "/search?q=farol", &ana, "");
    assert!(
        page.contains("Searching only in your branch: Central."),
        "{page}"
    );
    assert_eq!(header(&page, "cache-control"), Some("no-store"));
    let wider = "/search?q=farol&f=place%3Aall";
    assert!(
        page.contains(&format!("href=\"{}\"", wider.replace('&', "&#38;"))),
        "{page}"
    );
    // From there the search stays everywhere: the bar's form carries it.
    assert_eq!(titles(address, wider, &ana), ALL);
    let page = request(address, "GET", wider, &ana, "");
    assert!(
        page.contains("<input type=\"hidden\" name=\"f\" value=\"place:all\">"),
        "{page}"
    );
    assert!(!page.contains("Searching only"), "{page}");
    // Asking for nothing lists nothing.
    assert_eq!(titles(address, "/search", &ana), Vec::<&str>::new());
}

#[test]
fn a_copy_says_the_branch_the_library_chose() {
    let data = tempfile::tempdir().unwrap();
    network(data.path());
    let pill = |address| {
        let page = request(address, "GET", "/record/2", "", "");
        between(&page, "<span class=\"item-pill-text\">", '<').to_owned()
    };
    let (server, address) = start(data.path());
    assert_eq!(pill(address), "Vila");
    indexed(address, "FAROL-3");
    let menus = |address| request(address, "GET", "/search?q=farol", "", "");
    let page = menus(address);
    assert!(page.contains("value=\"branch_now:3\""), "{page}");
    assert!(!page.contains("value=\"branch:1\""), "{page}");
    drop(server);

    choose_option(data.path(), ChoiceKey::CopiesShow, "home");
    choose_option(data.path(), ChoiceKey::BranchFacets, "both");
    let (server, address) = start(data.path());
    assert_eq!(pill(address), "Central");
    indexed(address, "FAROL-3");
    let page = menus(address);
    assert!(page.contains("value=\"branch_now:3\""), "{page}");
    assert!(page.contains("value=\"branch:1\""), "{page}");
    drop(server);

    choose_option(data.path(), ChoiceKey::CopiesShow, "both");
    let (_server, address) = start(data.path());
    let said = pill(address);
    assert!(
        said.starts_with("Vila (belongs to") && said.contains("Central"),
        "{said}"
    );
}

/// News of `branch`, or of every branch.
fn news(store: &ElzevirStore, title: &str, branch: Option<BranchId>) -> i64 {
    let draft = ContentDraft {
        dates: ContentDates::news(date(2026, 1, 5), None).unwrap(),
        title: ContentTitle::new(title).unwrap(),
        body: ContentBody::Markdown(ContentText::new("Entrada franca.").unwrap()),
        audience: ContentAudience::Opac,
        branch,
        position: None,
    };
    let created = store.change(
        StaffId(1),
        ContentCommand::Create {
            draft,
            slug: None,
            author: StaffId(1),
            at: Timestamp::from_second(1_796_000_000).unwrap(),
        },
    );
    let Ok(ContentOutput::Created(id)) = created else {
        panic!("no news: {created:?}");
    };
    id.0
}

fn registered(store: &ElzevirStore, change: RegistryChange) {
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::ChangeRegistry(change)),
    );
}

#[test]
fn the_public_reads_where_the_branches_are_and_whose_news_it_chose() {
    let data = tempfile::tempdir().unwrap();
    network(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::NewsAndPages]
                .into_iter()
                .collect(),
        }),
    );
    registered(
        &store,
        RegistryChange::Contact {
            branch: BranchId(3),
            contact: BranchContact {
                address: Some("Rua das Figueiras, 20".to_owned()),
                phone: Some("(11) 5555-0100".to_owned()),
                email: Some("vila@biblioteca.example".to_owned()),
                url: Some("javascript:alert(1)".to_owned()),
            },
            read: None,
        },
    );
    registered(
        &store,
        RegistryChange::InTheOpac {
            branch: BranchId(2),
            shown: false,
        },
    );
    news(&store, "Mutirão de todos", None);
    let of_vila = news(&store, "Sarau da Vila", Some(BranchId(3)));
    store.shutdown().unwrap();
    let get = |address, path: &str, session: &str| request(address, "GET", path, session, "");
    let (server, address) = start(data.path());

    let page = get(address, "/unidades", "");
    assert!(page.contains("Rua das Figueiras, 20"), "{page}");
    assert!(page.contains("href=\"tel:1155550100\""), "{page}");
    assert!(page.contains("mailto:vila@biblioteca.example"), "{page}");
    assert!(!page.contains("javascript:"), "{page}");
    assert!(page.contains(">Central</a>") && !page.contains("Parque"));
    assert!(get(address, "/", "").contains("href=\"/unidades\""));
    assert!(get(address, "/unidades/2", "").starts_with("HTTP/1.0 404 "));
    let search = get(address, "/search?q=farol", "");
    assert!(!search.contains("value=\"place:2\""), "{search}");
    // The news of one branch are for its patrons, until the library says otherwise.
    let vila = get(address, "/unidades/3", "");
    assert!(vila.contains("name=\"f\" value=\"place:3\""), "{vila}");
    assert!(vila.contains("Mutirão de todos") && !vila.contains("Sarau"));
    let list = get(address, "/news?unidade=3", "");
    assert!(!list.contains("Sarau") && !list.contains("name=\"unidade\""));
    let item = format!("/news/{of_vila}");
    assert!(get(address, &item, "").starts_with("HTTP/1.0 404 "));
    drop(server);

    choose(data.path(), ChoiceKey::NewsOfAnyBranch, true);
    let (server, address) = start(data.path());
    assert!(get(address, "/unidades/3", "").contains("Sarau da Vila"));
    let list = get(address, "/news", "");
    assert!(!list.contains("Sarau"), "{list}");
    assert!(list.contains("<option value=\"3\">Vila<"), "{list}");
    assert!(!list.contains("Parque"), "{list}");
    let chosen = get(address, "/news?unidade=3", "");
    assert!(chosen.contains("Sarau da Vila") && chosen.contains("Mutirão de todos"));
    assert!(chosen.contains("<option value=\"3\" selected>"), "{chosen}");
    // A branch out of the public's sight is no choice.
    assert!(!get(address, "/news?unidade=2", "").contains("Sarau"));
    assert!(get(address, &item, "").contains("Sarau da Vila"));
    let ana = signed_in(address, "000001");
    let own = get(address, "/news", &ana);
    assert!(own.contains("<option value=\"1\" selected>"), "{own}");
    drop(server);

    choose(data.path(), ChoiceKey::BranchPages, false);
    let (server, address) = start(data.path());
    for path in ["/unidades", "/unidades/3"] {
        assert!(get(address, path, "").starts_with("HTTP/1.0 404 "));
    }
    assert!(!get(address, "/", "").contains("href=\"/unidades\""));
    drop(server);

    // One branch left, with no address nor phone: its page answers, and no page links it.
    choose(data.path(), ChoiceKey::BranchPages, true);
    let store = open(data.path());
    registered(
        &store,
        RegistryChange::InTheOpac {
            branch: BranchId(3),
            shown: false,
        },
    );
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    assert!(get(address, "/unidades", "").contains("Central"));
    assert!(!get(address, "/", "").contains("href=\"/unidades\""));
}

#[test]
fn the_results_say_at_which_branch_a_copy_is_available() {
    let data = tempfile::tempdir().unwrap();
    network(data.path());
    let store = open(data.path());
    let two = record(&store, "Farol repetido");
    for (barcode, home) in [
        ("FAROL-4", "Vila"),
        ("FAROL-5", "Vila"),
        ("FAROL-6", "Central"),
    ] {
        item_at(&store, two, barcode, home, home);
    }
    store.shutdown().unwrap();
    let said = |address, title: &str| -> String {
        let page = request(address, "GET", "/search?q=farol", "", "");
        let hit = page
            .split("<li class=\"result opac-hit")
            .find(|hit| hit.contains(title))
            .unwrap_or_else(|| panic!("no {title}: {page}"));
        let (_, rest) = hit.split_once("opac-hit-branches muted\">").unwrap();
        rest.split_once('<').unwrap().0.to_owned()
    };
    let (server, address) = start(data.path());
    indexed(address, "FAROL-6");
    // The branch a copy belongs to, Koha's default.
    assert_eq!(said(address, TRAVELLER), "Central");
    assert_eq!(said(address, "Farol repetido"), "Central, Vila (2)");
    drop(server);
    choose_option(data.path(), ChoiceKey::ResultsShow, "holdingbranch");
    let (_server, address) = start(data.path());
    assert_eq!(said(address, TRAVELLER), "Vila");
}
