// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of a patron category, of the circulation rules and of the settings
//! (docs/specs/catalog/history.md, section 11; evolution roadmap item W1-15).

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::hold_reasons::{CancellationReasonId, ReasonChange};
use elzevir_app::patrons::{CategoryChange, PatronCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_domain::starting_rules::StartingRules;

use crate::{assert_status, library, open, request, sign_in, start, submit};

/// An administrator who keeps patrons, the library's category renamed and given a rule.
/// Returns the category's id.
fn renamed_with_a_rule(data: &std::path::Path) -> i64 {
    let category: i64 = rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id FROM patron_categories WHERE name = 'Estudante'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "adm".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::System,
                    Permission::CirculationBackOffice,
                    Permission::EditPatrons,
                ]
                .into(),
            ),
        }),
    );
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Update {
            category: PatronCategoryId(category),
            name: "Estudante de graduação".to_owned(),
            enrolment: Enrolment::Months(12),
            read: None,
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::starting(StartingRules::of(None))),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey {
                branch: None,
                category: Some(PatronCategoryId(category)),
                policy: None,
            },
            values: vec![("issuelength".to_owned(), Some("14".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    category
}

#[test]
fn a_category_the_rules_and_the_settings_each_have_a_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let category = renamed_with_a_rule(data.path());
    let history = format!("/equipe/leitores/categorias/{category}/historico");
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let get = |path: &str| request(address, "GET", path, &adm, "");
    let page = get(&history);
    assert_status(&page, 200);
    for said in [
        "Patron category Estudante de graduação",
        "3 entries",
        "Category added: Estudante",
        "Category saved: Estudante de graduação",
        "Circulation rules changed",
        "href=\"/equipe/leitores/categorias\"",
    ] {
        assert!(page.contains(said), "{said}: {page}");
    }
    let rules = get("/equipe/admin/regras/historico");
    assert_status(&rules, 200);
    for said in [
        "2 entries",
        "Starting rule of the new library written by the installation",
        "Circulation rules changed",
    ] {
        assert!(rules.contains(said), "{said}: {rules}");
    }
    // Settings nobody changed yet: an empty History, not a missing entity.
    for (address_of, heading) in [
        ("/equipe/admin/catalogo/historico", "Catalog settings"),
        (
            "/equipe/admin/aparencia/historico",
            "Appearance of the portal",
        ),
    ] {
        let page = get(address_of);
        assert_status(&page, 200);
        assert!(page.contains(heading), "{heading}: {page}");
        assert!(page.contains("0 entries"), "{page}");
    }
    // Each page leads to its History.
    for (own, link) in [
        ("/equipe/leitores/categorias", history.as_str()),
        ("/equipe/admin/regras", "/equipe/admin/regras/historico"),
        ("/equipe/admin/catalogo", "/equipe/admin/catalogo/historico"),
        (
            "/equipe/admin/aparencia",
            "/equipe/admin/aparencia/historico",
        ),
    ] {
        let page = get(own);
        assert!(page.contains(&format!("href=\"{link}\"")), "{link}: {page}");
    }
    // A circulation account administers nothing and keeps no patrons.
    let cir = sign_in(address, "cir");
    for path in [
        history.as_str(),
        "/equipe/admin/regras/historico",
        "/equipe/admin/catalogo/historico",
        "/equipe/admin/aparencia/historico",
    ] {
        assert_status(&request(address, "GET", path, &cir, ""), 403);
    }
    drop(server);
}

#[test]
fn a_register_has_one_history_reached_from_its_screens() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    renamed_with_a_rule(data.path());
    let store = open(data.path());
    for change in [
        ReasonChange::Add {
            name: "Changed their mind".to_owned(),
        },
        ReasonChange::Remove {
            id: CancellationReasonId(1),
        },
    ] {
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::ChangeCancellationReason(change)),
        );
    }
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let get = |path: &str| request(address, "GET", path, &adm, "");
    let history = "/equipe/historico/hold-cancellation-reasons";
    let page = get(history);
    assert_status(&page, 200);
    for said in [
        "2 entries",
        "Added: “Changed their mind”",
        "Removed",
        "href=\"/equipe/circulacao/motivos\"",
    ] {
        assert!(page.contains(said), "{said}: {page}");
    }
    let own = get("/equipe/circulacao/motivos");
    assert!(own.contains(&format!("href=\"{history}\"")), "{own}");
    // Another register nobody touched, and one that is not there.
    assert!(get("/equipe/historico/patron-fields").contains("0 entries"));
    assert_status(&get("/equipe/historico/nothing"), 404);
    // The screens of this one ask for a permission the account does not have.
    assert_status(&get("/equipe/historico/deposits"), 403);
    // Who may not open the register's screen may not read its History.
    let cat = sign_in(address, "cat");
    for path in ["/equipe/circulacao/motivos", history] {
        assert_status(&request(address, "GET", path, &cat, ""), 403);
    }
    assert_status(&request(address, "GET", history, "", ""), 401);
    drop(server);
}
