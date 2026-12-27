// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of what the switch reads of e-mail, lists, self-registration and the table itself.

use super::super::toml_text::{key, string};
use super::*;
use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, OptionName};

#[test]
fn what_needs_e_mail_is_saved_and_the_file_has_its_address() {
    let mut dump = preferences(&[
        ("OpacResetPassword", "1"),
        ("PatronSelfRegistration", "1"),
        ("PatronSelfRegistrationDefaultCategory", "TEMP"),
        ("PatronSelfRegistrationVerifyByEmail", "1"),
        ("OPACBaseURL", "https://opac.example.org/"),
        ("OAI-PMH", "1"),
    ]);
    dump.categories = Some(names(&[("temp", "Waiting")]));
    let config = prefs_config(&dump);
    let expected =
        table("address = \"https://opac.example.org\"\nself_registration_category = \"Waiting\"");
    let toml = table(&config.toml);
    assert_eq!(toml["opac"], expected.into());
    assert_eq!(
        toml["oai"]["base_url"],
        "https://opac.example.org/oai".into()
    );
    assert!(config.toml.contains("# Koha sent e-mail for these."));
    assert!(config.report.opac_to_review);
    for choice in [
        ChoiceKey::PasswordReset,
        ChoiceKey::SelfRegistration,
        ChoiceKey::SelfRegistrationVerify,
    ] {
        let saved = (Choice(choice), ChoiceValue::Boolean(true));
        assert!(config.report.policy_choices.contains(&saved), "{choice:?}");
    }
    let opac_base_url = config
        .report
        .placed
        .iter()
        .filter(|(name, _)| name == "OPACBaseURL");
    assert_eq!(opac_base_url.count(), 1);
}

/// docs/specs/catalog/advanced-search.md, item 10a.
#[test]
fn the_order_a_search_starts_in_reads_field_and_direction_together() {
    let order = |field: &str, direction: &str| {
        let config = prefs_config(&preferences(&[
            ("defaultSortField", field),
            ("defaultSortOrder", direction),
            ("OPACdefaultSortField", field),
            ("OPACdefaultSortOrder", direction),
        ]));
        [ChoiceKey::StaffSearchOrder, ChoiceKey::OpacSearchOrder].map(|key| {
            let saved = config.report.policy_choices.iter();
            saved
                .filter(|(choice, _)| *choice == Choice(key))
                .find_map(|(_, value)| match value {
                    ChoiceValue::Option(name) => Some(name.0),
                    _ => None,
                })
        })
    };
    for (field, direction, staff, opac) in [
        ("relevance", "dsc", Some("relevance"), Some("relevance")),
        ("pubdate", "dsc", Some("date"), Some("date")),
        ("title", "za", Some("title-desc"), Some("title-desc")),
        ("acqdate", "dsc", Some("acquired-desc"), Some("newest")),
        ("acqdate", "asc", Some("acquired"), None),
        ("call_number", "asc", Some("call-number"), None),
        ("popularity", "dsc", None, None),
    ] {
        assert_eq!(
            order(field, direction),
            [staff, opac],
            "{field} {direction}"
        );
    }
}

#[test]
fn the_order_of_parts_reads_field_and_direction_together() {
    for (field, direction, order) in [
        ("title", "asc", Some("title")),
        ("title", "za", Some("title-desc")),
        ("author", "az", Some("author")),
        ("pubdate", "dsc", Some("date")),
        ("call_number", "asc", Some("call-number")),
        ("acqdate", "dsc", Some("acquired-desc")),
        ("biblionumber", "asc", Some("oldest")),
        ("biblionumber", "dsc", Some("newest")),
        ("title", "sideways", None),
    ] {
        let config = prefs_config(&preferences(&[
            ("ComponentSortField", field),
            ("ComponentSortOrder", direction),
        ]));
        let saved = config.report.policy_choices.iter();
        let found = saved
            .filter(|(choice, _)| *choice == Choice(ChoiceKey::PartOrder))
            .find_map(|(_, value)| match value {
                ChoiceValue::Option(name) => Some(name.0),
                _ => None,
            });
        assert_eq!(found, order, "{field} {direction}");
    }
}

#[test]
fn the_code_of_the_library_comes_unless_it_is_the_one_koha_installs() {
    for (koha, brought) in [
        ("XX-Fic", Some("XX-Fic")),
        ("OSt", Some("")),
        ("", Some("")),
        ("(XX)", None),
    ] {
        let config = prefs_config(&preferences(&[("MARCOrgCode", koha)]));
        let saved = config.report.policy_choices.iter();
        let found = saved
            .filter(|(choice, _)| *choice == Choice(ChoiceKey::OrganizationCode))
            .find_map(|(_, value)| match value {
                ChoiceValue::Text(code) => Some(code.clone()),
                _ => None,
            });
        assert_eq!(found.as_deref(), brought, "{koha}");
    }
}

#[test]
fn shared_lists_come_with_the_address_their_links_need() {
    let config = prefs_config(&preferences(&[
        ("OpacAllowSharingPrivateLists", "1"),
        ("OPACBaseURL", "https://opac.example.org/"),
    ]));
    let expected = table("address = \"https://opac.example.org\"");
    assert_eq!(table(&config.toml)["opac"], expected.into());
    assert!(config.report.lists_review.is_empty());
    assert!(
        config
            .report
            .policy_choices
            .contains(&(Choice(ChoiceKey::ListSharing), ChoiceValue::Boolean(true)))
    );
    for base in [
        None,
        Some("opac.example.org"),
        Some("https://opac.example.org/?a"),
    ] {
        let mut rows = vec![("OpacAllowSharingPrivateLists", "1")];
        rows.extend(base.map(|base| ("OPACBaseURL", base)));
        let config = prefs_config(&preferences(&rows));
        assert!(!table(&config.toml).contains_key("opac"), "{base:?}");
        assert_eq!(
            config.report.lists_review,
            [ListReview::SharingWithoutAddress]
        );
    }
}

#[test]
fn list_preferences_elzevir_does_not_follow_are_reported_only() {
    let config = prefs_config(&preferences(&[
        ("OpacAllowPublicListCreation", "1"),
        ("ListOwnershipUponPatronDeletion", "transfer"),
        ("virtualshelves", "0"),
    ]));
    assert!(!table(&config.toml).contains_key("opac"));
    assert_eq!(
        config.report.lists_review,
        [
            ListReview::PatronPublicLists,
            ListReview::OwnershipPassed,
            ListReview::ListsOff
        ]
    );
    let config = prefs_config(&preferences(&[
        ("OpacAllowSharingPrivateLists", "0"),
        ("OpacAllowPublicListCreation", "0"),
        ("ListOwnershipUponPatronDeletion", "delete"),
        ("virtualshelves", "1"),
    ]));
    assert!(config.report.lists_review.is_empty());
    // Koha's defaults, but for patrons publishing, which is the review list's own.
    assert_eq!(config.report.at_default, 3);
    assert_eq!(config.report.legacy, ["OpacAllowPublicListCreation"]);
}

#[test]
fn self_registration_without_a_known_category_is_reviewed() {
    let on = [
        ("PatronSelfRegistration", "1"),
        ("PatronSelfRegistrationDefaultCategory", "TEMP"),
        ("PatronSelfRegistrationLibraryList", "CPL"),
    ];
    let mut dump = preferences(&on);
    dump.categories = Some(names(&[("adult", "Adult")]));
    let config = prefs_config(&dump);
    let toml = table(&config.toml);
    assert!(!toml.contains_key("opac"));
    assert_eq!(
        toml["koha_legacy"]["PatronSelfRegistrationDefaultCategory"],
        "TEMP".into()
    );
    // Without the tables, Koha's codes are written, for the library to rename.
    let config = prefs_config(&preferences(&on));
    let opac = &table(&config.toml)["opac"];
    assert_eq!(opac["self_registration_category"], "TEMP".into());
    assert_eq!(opac["self_registration_branches"], vec!["CPL"].into());
    assert!(config.report.opac_codes);
    assert!(
        !table(&prefs_config(&preferences(&on[..1])).toml).contains_key("opac"),
        "Koha offers nothing without the category"
    );
}

#[test]
fn keys_and_strings_are_escaped() {
    assert_eq!(key("OAI-PMH:archiveID"), "\"OAI-PMH:archiveID\"");
    assert_eq!(key("OPACUserJS"), "OPACUserJS");
    let text = "a\"b\\c\nd\u{1}";
    let toml = table(&format!("x = {}", string(text)));
    assert_eq!(toml["x"], text.into());
}

#[test]
fn the_table_is_read_from_a_dump() {
    let dump = "CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, \
                `value` mediumtext, `options` mediumtext);\n\
                INSERT INTO `systempreferences` VALUES ('OAI-PMH','1',NULL),('LibraryName',NULL,NULL);\n";
    let read = read_preferences(dump.as_bytes()).unwrap();
    assert_eq!(read, preferences(&[("OAI-PMH", "1"), ("LibraryName", "")]));
    let repeated = format!("{dump}INSERT INTO `systempreferences` VALUES ('oai-pmh','0',NULL);\n");
    assert_eq!(
        read_preferences(repeated.as_bytes()).unwrap_err().problem,
        DumpProblem::Duplicate("system preference")
    );
    let whole = format!(
        "{dump}CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);\n\
         INSERT INTO `categories` VALUES ('TEMP',''),('ADULT',' Adult ');\n\
         INSERT INTO `branches` (`branchcode`,`branchname`) VALUES ('CPL','Centerville');\n"
    );
    let read = read_preferences(whole.as_bytes()).unwrap();
    assert_eq!(
        read.categories,
        Some(names(&[("temp", "TEMP"), ("adult", "Adult")]))
    );
    assert_eq!(read.branches, Some(names(&[("cpl", "Centerville")])));
    assert_eq!(
        read_preferences("CREATE TABLE `items` (`itemnumber` int);\n".as_bytes())
            .unwrap_err()
            .problem,
        DumpProblem::MissingPreferences
    );
}

#[test]
fn the_status_of_an_item_not_found_comes_only_from_a_list_that_says_nothing_else() {
    for (text, status) in [
        ("", Some(0)),
        ("itemlost: 1", Some(1)),
        ("---\r\nitemlost: '4'\r\n", Some(4)),
        ("itemlost: 1\nnotforloan: 4", None),
        ("itemlost: lost", None),
        ("itemlost", None),
    ] {
        assert_eq!(lost_status_named(text), status, "{text}");
    }
}

/// docs/specs/acquisitions/suggestions.md, item 5a.
#[test]
fn koha_hears_visitors_only_with_a_patron_to_stand_for_them() {
    let heard = |patron: Option<&str>| {
        let mut written = vec![("AnonSuggestions", "1")];
        written.extend(patron.map(|number| ("AnonymousPatron", number)));
        let config = prefs_config(&preferences(&written));
        let saved = (
            Choice(ChoiceKey::VisitorSuggestions),
            ChoiceValue::Boolean(true),
        );
        config.report.policy_choices.contains(&saved)
    };
    assert!(heard(Some("51")));
    for nobody in [None, Some(""), Some("0")] {
        assert!(!heard(nobody), "{nobody:?}");
    }
}

/// docs/specs/acquisitions/suggestions.md, item 4a: Koha's two lists are one choice for each
/// field, and its limit of zero, which lets nobody suggest, is not no limit here.
#[test]
fn the_rules_of_the_suggestions_come_from_koha() {
    let saved =
        |written: &[(&str, &str)]| prefs_config(&preferences(written)).report.policy_choices;
    let rules = saved(&[
        ("suggestion", "0"),
        ("OPACSuggestionMandatoryFields", "title,author, note"),
        ("OPACSuggestionUnwantedFields", "collectiontitle,note"),
        ("MaxOpenSuggestions", "3"),
        ("MaxTotalSuggestions", "0"),
        ("NumberOfSuggestionDays", "30"),
    ]);
    let field = |key, name| (Choice(key), ChoiceValue::Option(OptionName(name)));
    for expected in [
        (
            Choice(ChoiceKey::PurchaseSuggestions),
            ChoiceValue::Boolean(false),
        ),
        field(ChoiceKey::SuggestionAuthor, "required"),
        field(ChoiceKey::SuggestionSeries, "hidden"),
        field(ChoiceKey::SuggestionNote, "hidden"),
        (
            Choice(ChoiceKey::MaxOpenSuggestions),
            ChoiceValue::WholeNumber(3),
        ),
        (
            Choice(ChoiceKey::SuggestionPeriodDays),
            ChoiceValue::WholeNumber(30),
        ),
    ] {
        assert!(rules.contains(&expected), "{expected:?} in {rules:?}");
    }
    assert!(
        !rules
            .iter()
            .any(|(choice, _)| choice.0 == ChoiceKey::MaxTotalSuggestions),
        "{rules:?}"
    );
}

#[test]
fn the_text_of_the_order_comes_only_from_the_layout_that_printed_it() {
    let text = |format: &str| {
        let written = [
            ("OrderPdfFormat", format),
            ("1PageOrderPDFText", "Quote the number.\r\nThank you."),
        ];
        let saved = prefs_config(&preferences(&written)).report.policy_choices;
        let of = |key| {
            saved
                .iter()
                .find(|(choice, _)| choice.0 == key)
                .map(|(_, value)| value.clone())
        };
        (of(ChoiceKey::OrderText), of(ChoiceKey::OrderColumns))
    };
    let with_taxes = Some(ChoiceValue::Option(OptionName("with_taxes")));
    assert_eq!(
        text("pdfformat::layout1page"),
        (
            Some(ChoiceValue::Text(
                "Quote the number.\nThank you.".to_owned()
            )),
            with_taxes.clone()
        )
    );
    assert_eq!(
        text("pdfformat::layout3pagesfr"),
        (Some(ChoiceValue::Text(String::new())), with_taxes)
    );
    assert_eq!(text("ours").1, None);
}
