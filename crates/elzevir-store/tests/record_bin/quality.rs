// SPDX-License-Identifier: GPL-3.0-or-later
//! The bin and what the library expects of a record (docs/specs/catalog/quality-rules.md,
//! items 5 and 10), over the record that has every property filled.

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::quality_rules::{QualityRules, QualityRulesError, QualityRulesStore};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::quality::{QualityRule, offered};
use elzevir_domain::statement::EntityKind;

use crate::library::{Library, at, plain_record};
use crate::whole::strings;

fn missed_by(library: &Library, instance: i64) -> i64 {
    library.number_of(&format!(
        "SELECT count(*) FROM quality_misses WHERE instance_id = {instance}"
    ))
}

/// Puts every rule there is in force.
fn expect_everything(library: &Library) -> QualityRules {
    let every: Vec<QualityRule> = EntityKind::ALL.into_iter().flat_map(offered).collect();
    let version = library.store.quality_rules().unwrap().row_version;
    let save = |staff| {
        library
            .store
            .save_quality_rules(staff, every.clone(), version)
    };
    assert_eq!(
        save(library.staff),
        Err(QualityRulesError::Denied),
        "cataloging does not say what a record must have"
    );
    save(library.account("politica", &[Permission::CatalogPolicy])).unwrap();
    library.store.quality_rules().unwrap()
}

#[test]
fn a_record_with_everything_filled_misses_no_rule() {
    let library = Library::new();
    let rules = expect_everything(&library);
    assert!(rules.rules.iter().all(|rule| rule.measured));
    // The bare copy beside the described one misses what the described one has.
    library.delete(&[library.full.plain]);
    let connection = library.connection();
    let missed: Vec<String> = connection
        .prepare(
            "SELECT r.property FROM quality_misses m JOIN quality_rules r ON r.id = m.rule_id
             WHERE m.instance_id = ?1 ORDER BY r.property",
        )
        .unwrap()
        .query_map([library.full.instance], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    // The full record is a translation and an adaptation, and has no other relation.
    assert_eq!(missed, ["continues", "partOf", "supplementTo"]);

    // The one beside it has little more than a title and a copy.
    assert!(missed_by(&library, library.full.other) > 200);
}

#[test]
fn a_record_leaves_its_marks_in_the_bin_and_returns_to_the_rules_in_force() {
    let library = Library::new();
    expect_everything(&library);
    library.import(&plain_record("9660009", "Registro avulso", "FICT-A1"));
    let item = library.number_of("SELECT id FROM items WHERE barcode = 'FICT-A1'");
    let instance = library.number_of("SELECT instance_id FROM items WHERE barcode = 'FICT-A1'");
    let before = missed_by(&library, instance);
    assert!(before > 200, "an import is read as any other record");
    library.delete(&[item]);
    assert_eq!(missed_by(&library, instance), 0, "gone with the record");

    library.restore(at(EntityKind::Instance, instance));
    assert_eq!(missed_by(&library, instance), before);
}

#[test]
fn a_merge_reads_the_rules_for_the_record_that_stays_and_its_undoing_for_both() {
    let library = Library::new();
    expect_everything(&library);
    let staff = library.merger();
    let (absorbed, kept) = (library.full.instance, library.full.other);
    let before = [absorbed, kept].map(|instance| missed_by(&library, instance));

    let merged = library.merge(staff, library.merging(kept, absorbed));
    assert_eq!(missed_by(&library, absorbed), 0, "gone with the record");
    let after = missed_by(&library, kept);
    assert!(after < before[1], "it received what the other had");

    library.unmerge(staff, merged.batch);
    assert_eq!(
        [absorbed, kept].map(|instance| missed_by(&library, instance)),
        before
    );
}

/// What every record misses, as the marks say.
fn marks(library: &Library) -> Vec<String> {
    strings(
        &library.connection(),
        "SELECT instance_id || ' ' || rule_id FROM quality_misses ORDER BY instance_id, rule_id",
    )
}

/// The marks, and the same after the whole catalog is read again.
fn marks_and_counted_again(library: &Library, politica: StaffId) -> [Vec<String>; 2] {
    let kept = marks(library);
    library.write("DELETE FROM quality_misses; UPDATE quality_rules SET measured_through = 0;");
    let rules = library.store.quality_rules().unwrap();
    let every = rules.rules.into_iter().map(|rule| rule.rule).collect();
    library
        .store
        .save_quality_rules(politica, every, rules.row_version)
        .unwrap();
    [kept, marks(library)]
}

#[test]
fn a_merge_of_works_and_its_undoing_read_the_rules_for_every_record_they_touch() {
    let library = Library::new();
    // A Work named by the other is not merged into it.
    library.write("DELETE FROM work_relations;");
    library.describe(at(EntityKind::Work, library.full.work), Vec::new());
    expect_everything(&library);
    let staff = library.merger();
    let politica = library.account("politica-2", &[Permission::CatalogPolicy]);
    let before = marks(&library);
    let command = library.merging_works(library.full.other_work, library.full.work);
    let merged = library.merge_titles(staff, CatalogCommand::MergeWorks(command));
    let [kept, counted] = marks_and_counted_again(&library, politica);
    assert_eq!(kept, counted);
    assert_ne!(kept, before, "the Work that stayed has what the other had");

    library.unmerge(staff, merged.batch);
    let [kept, counted] = marks_and_counted_again(&library, politica);
    assert_eq!(kept, counted);
    assert_eq!(kept, before);
}
