# Report Studio: which test proves each acceptance line

> Card `RS8-04` of [doc 03](../../architecture/03-reconstruction-strategy.md), "Report Studio: phases R5 to R8". State of `main` on 2026-12-25. Phases R1 to R7 are whole, and so are `RS8-01` and `RS8-02`. What is missing is at the end.

## How to read it

1. Each line of the plan has the tests that fail when it stops being true. The names are of functions, so `git grep "fn <name>"` finds each one. A test proves execution (N2). Parity with a Koha that runs (N3) is said where it exists, and only there.
2. The tests run in CI on every pull request, and so do the browser scripts of `e2e/`, in Chromium and Firefox. What does not run by itself is marked **by hand**: a measurement, with its record.
3. Every name was checked to exist. Where a name alone left doubt about what it proves, the body of the test was read beside the line; the others were taken from the name and the pull request that brought them.
4. Where a line is proven in part, the part that is not is in "What is not proven".

Short names of the places:

| Short | Place |
|---|---|
| app | `crates/elzevir-app/src/reports/` |
| store | `crates/elzevir-store/src/reports/` |
| studio | `crates/elzevir-web/src/report_studio/` |
| pages | `crates/elzevir/tests/report_questions/` |
| browser | `e2e/` |

## R1: the core

| Card | What was promised | What proves it |
|---|---|---|
| `RS1-01` | The model is the schema | store `model_tests`: `the_model_names_the_schema_as_it_is`, `a_column_a_report_cannot_read_has_a_reason` |
| | It agrees with `personal-data.json` | store `projection_tests`: `no_projection_reads_a_personal_column_it_does_not_declare`; `crates/elzevir-store/tests/personal_data.rs`: `every_column_of_a_declared_table_is_classified` |
| | No MARC tag and no local code in a name | app `model/mod.rs`: `catalog_entities_have_a_bibframe_name_and_are_open_to_the_institution`, `every_declaration_of_the_model_holds` |
| `RS1-02` | Every revision and template converts | app `definition/version_1.rs`: `every_field_of_every_source_has_its_place_in_the_model`, `every_membership_of_every_source_converts`; studio `templates.rs`: `every_template_converts_to_the_version_2_definition` (the 41) |
| | A converted filter lets the same rows in | app `definition/version_1.rs`: `a_converted_filter_lets_the_same_rows_in` (property) |
| | Nothing stored is rewritten | pages `converted.rs`: `a_saved_report_of_every_source_of_version_1_runs_and_opens_in_blocks` |
| `RS1-03` | The text depends only on the structure, and values are bound | app `compiler/tests.rs`: `the_text_of_a_statement_depends_only_on_the_shape_of_the_report` (property); fuzz target `report_compiler` |
| | No row of a branch that was not granted | app `compiler/tests.rs`: `no_report_reads_a_row_without_its_branch`; store `hostile_tests.rs`: `no_question_finds_what_another_branch_has` |
| `RS1-04` | Page and total are of one instant | store `run_tests.rs`: `a_write_between_the_page_and_its_total_does_not_make_them_disagree` |
| | The deadline stops it and says what to narrow | store `run_tests.rs`: `a_run_over_the_deadline_stops_and_says_what_to_narrow` |
| | A third run at once is refused | pages `slots.rs`: `a_third_report_at_once_is_refused_and_runs_when_one_ends` (new with this matrix) |
| `RS1-05` | Questions with JavaScript off | pages `mod.rs`: `a_saved_report_asks_and_runs_with_a_plain_form`; browser `report-page.mjs` (a context with scripts off) |
| | A pasted list is bound | store `compiler_tests.rs`: `a_pasted_list_is_one_value` |
| | A wrong answer is refused at its field | pages `mod.rs`: `a_wrong_answer_is_refused_at_its_field_and_nothing_runs` |
| `RS1-06` | Total, page, sorting, no silent cut | pages `mod.rs`: `every_line_is_reached_by_pages_and_a_column_sorts_the_whole_report` |
| | 300,000 rows in five formats, with flat memory | pages `files.rs`: `a_file_of_300_000_lines_has_them_all_and_takes_no_more_memory` |
| `RS1-07` | Text found without accents, shelf order | store `compiler_tests.rs`: `a_text_is_found_without_its_accents`, `texts_follow_the_alphabet_and_call_numbers_the_shelf` |
| | The plan of each is read | store `compiler_tests.rs`: `each_text_rule_reads_its_own_table_once` |
| `RS1-08` | The population tests on the new engine | store `population_compiled_tests.rs` (4), `compiler_tests.rs`: `every_version_1_report_gives_the_same_rows_on_the_new_engine` |
| | `C-01`, `C-02`, `C-07`, `C-13`, `C-14`, `C-17`, `C-21`, `C-23` | store `corpus_tests.rs`, one test for each, `c_01_…` to `c_23_…` |
| | The cost, over what the compiler emits | **by hand**: `emitted_report_cost`, [record](../../performance/report-engine-cost.md) |

## R2: group and measure

| Card | What was promised | What proves it |
|---|---|---|
| `RS2-01` | Every group, or the first N | store `compiler_tests.rs`: `a_ranking_has_every_group_or_the_first_ones_asked_for` |
| | Three authors do not inflate a count of Works | store `compiler_tests.rs`: `a_work_of_three_contributors_counts_once` |
| `RS2-02` | "Some", "none", and a joined list | store `compiler_tests.rs`: `has_some_and_has_none_part_every_row`, `a_list_is_joined_or_measured_in_one_column_and_multiplies_no_row` |
| `RS2-03` | The total is the sum, and percentages add up to 100 | store `compiler_tests.rs`: `a_total_is_of_the_lines_shown_and_a_percentage_of_every_row`; pages `summaries.rs`: `percentages_add_up_and_the_total_is_of_the_whole_report` |
| `RS2-04` | Weekdays across a change of the clock | store `compiler_tests.rs`: `a_weekday_is_that_of_the_library_across_a_change_of_its_clock` |
| `RS2-05` | The cross has the cells of the fixed report | store `cross_tests.rs`: `a_cross_of_class_by_content_has_the_cells_of_the_fixed_report` |
| `RS2-06` | `C-16` and `C-24` | store `corpus_tests.rs`: `c_16_…`, `c_24_…` |
| | The counts match Koha's | **by hand**, N3 for the catalog counts: [record](rs2-06-koha-counts.md) of 2026-12-22 |

## R3: the block editor

| Card | What was promised | What proves it |
|---|---|---|
| `RS3-01` | The security policy refuses nothing | browser `report-blocks.mjs`, `report-editor.mjs`, `report-page.mjs`: each fails on a `securitypolicyviolation` |
| | The license | `cargo deny check` in CI, and the library's license beside its file |
| `RS3-02` | Every corpus definition opens as blocks and reads back the same | browser `report-editor.mjs` over `report-definitions.json`, which studio `samples.rs` writes: the corpus of R1 and R2, the 41 templates, 60 drawn from the model, and, new with this matrix, the 39 ready reports, which have the corpus of R4 |
| | A field is found by typing | browser `report-editor.mjs`, `report-keys.mjs` |
| `RS3-03` | No English in the Portuguese editor | browser `report-editor.mjs`; studio `vocabulary.rs`: `every_text_is_written_in_both_languages_with_all_its_places`; `cargo xtask ci` |
| `RS3-04` | A mistake is said on the block and in text | studio `vocabulary.rs`: `each_mistake_the_editor_names_has_its_text`; browser `report-page.mjs` |
| | Leaving warns | browser `report-page.mjs` (the dialog is asked once, and the blocks stay) |
| | Two people saving get the conflict | pages `editor.rs`: `blocks_are_saved_over_a_newer_revision_only_when_it_was_seen`; browser `report-page.mjs` |
| `RS3-05` | Saved reports open in blocks | pages `converted.rs`: `a_saved_report_of_every_source_of_version_1_runs_and_opens_in_blocks` |
| | It runs with JavaScript off | browser `report-page.mjs` |
| `RS3-06` | `C-05`, `C-21`, and `C-24` with keys alone, in both browsers | browser `report-keys.mjs` |

## R4: the domains

| Card | What was promised | What proves it |
|---|---|---|
| `RS4-01` | A loan is one row, and a period has the count of the tables | store `loan_tests.rs`: `a_loan_is_one_row_open_or_returned`, `the_loans_of_a_period_are_those_of_the_tables` |
| | The index is used | store `loan_tests.rs`: `each_table_of_loans_is_read_once_and_from_its_index` |
| `RS4-02` | Refused without the permission, on screen, in the file, and by address; one line in History with it | pages `patrons.rs`: `a_report_with_patrons_needs_the_permission_and_is_kept_in_the_history` |
| | An anonymized patron shows nothing personal | store `patron_tests.rs`: `patrons_are_those_of_the_branches_and_an_anonymized_one_shows_nothing_personal` |
| `RS4-03` | `C-05`, and no patron data without the permission | store `patron_tests.rs`: `the_loans_overdue_come_with_whom_to_ask`, `without_the_permission_there_is_no_patron_in_a_report` |
| `RS4-04` | `C-06`, with the totals of the tables | store `hold_tests.rs`: `the_holds_patrons_placed_come_with_the_patron_and_the_place` |
| `RS4-05` | `C-22`, with the sum of the lines | store `account_tests.rs`: `the_patrons_who_owe_the_most_add_up_to_the_lines` |
| `RS4-06` | The other entries with loans | store `corpus_loan_tests.rs`, one test for each, or for each group that differs in a column |
| | The fixed reports rebuilt; sources 101 and 102 | store `branch_tests.rs`: `the_ready_report_of_circulation_has_the_counts_of_the_fixed_one`, `the_ready_report_of_patrons_has_the_counts_of_the_fixed_one`, `a_version_1_report_by_branch_keeps_its_counts` |
| `RS4-07` | Source 103, and the amounts of the budget page | store `purchase_tests.rs`: `a_saved_report_of_the_funds_of_a_budget_still_runs`, `the_ordered_and_the_spent_of_a_fund_are_those_of_the_budget_page` |
| `RS4-08` | The issues of the Serials screens | store `serial_tests.rs`: `the_issues_of_a_subscription_are_those_of_its_list` |
| `RS4-09` | Transfers and notices as in their tables | store `sent_tests.rs`: `a_transfer_is_of_both_its_branches`, `a_notice_says_its_type_its_channel_and_what_became_of_it` |

## R5: results

| Card | What was promised | What proves it |
|---|---|---|
| `RS5-01` | Chart, table, and files show the same numbers, with no inline style | pages `summaries.rs`: `a_chart_has_the_names_and_the_values_of_the_table_and_of_the_files`, `a_chart_has_a_series_for_each_value_of_a_group_or_of_a_column` |
| | Too many groups are said | pages `summaries.rs`: `a_chart_of_more_lines_than_it_draws_says_so_on_every_page` |
| `RS5-02` | A cell opens as many rows as it says | store `compiler_tests.rs`: `a_count_of_a_grouped_report_of_the_corpus_opens_its_rows` |
| | The permission and the History; the list can be saved | pages `numbers.rs`: `the_rows_with_a_patron_ask_for_the_permission_and_are_in_the_history`, `a_number_opens_its_rows_which_can_be_saved` |
| `RS5-03` | Items to the batch and the labels | pages `sending.rs`: `a_whole_result_reaches_the_batch_and_the_labels_in_its_order` |
| | Records to a list, to deletion, and to the MARC batch | pages `sending.rs`: `instances_reach_a_library_list_in_the_order_of_the_report`, `records_are_deleted_after_a_preview_and_the_rest_says_why_it_stayed`, `records_reach_the_batch_that_changes_them` |
| | Patrons to the cards, with permission and History; holds have no tool yet | pages `sending.rs`: `patrons_reach_the_batch_and_the_cards_and_the_history_says_so`, `a_tool_of_patrons_asks_for_its_permission_and_holds_have_none` |
| | Whole, or how many did not arrive | pages `sending.rs`: the first test above (2,300 Items in three parts), and `a_result_over_the_limit_of_a_page_says_how_many_are_not_there` (50,010 Items, new with this matrix) |
| `RS5-04` | Lost Items, exceptions, and sign-ins as in their tables | store `desk_tests.rs`: `the_lost_items_equal_their_table`, `the_ready_reports_of_the_desk_have_the_counts_of_its_tables` |
| | No patron in either | store `desk_tests.rs`: `an_exception_says_what_the_desk_did_and_never_for_whom` |
| `RS5-05` | Each number is the total of its report, and no patron is on the page | pages `panel.rs`: `each_number_is_the_total_of_the_report_it_opens`; app `panel.rs`: `what_asks_or_reads_a_patron_does_not_fit` |
| | Pinned and removed | pages `panel.rs`: `a_library_pins_a_report_at_its_revision_and_takes_it_off`; browser `report-page.mjs` |

## R6: the institution

| Card | What was promised | What proves it |
|---|---|---|
| `RS6-01` | Of a person or of the institution, by group, in the History | store `library/institution_tests.rs` (8); pages `institution.rs`: `the_groups_of_the_reports_are_renamed_joined_and_deleted`, `the_list_has_pages_and_a_sort_order_in_its_address` |
| | The groups of Koha | `crates/elzevir-app/src/koha_migration/report_groups.rs`: `the_groups_of_reports_come_by_name_each_subgroup_in_its_group`; store `library/institution_tests.rs`: `the_groups_of_koha_come_once_and_join_those_already_here` |
| `RS6-02` | Running without the Studio; the patron permission is of whoever runs | pages `institution.rs`: `an_account_that_only_runs_reports_runs_those_of_the_institution_and_writes_none`, `a_report_with_patrons_asks_whoever_runs_it_for_the_permission` |
| | No profile loses a capability | The Studio permission implies the new one, so nothing is migrated; `crates/elzevir/tests/entries/permissions.rs`: `each_permission_opens_the_screens_on_record` |
| `RS6-03` | Opens again without a run, with its answers | store `library/kept_tests.rs`: `a_kept_result_opens_as_it_was_after_the_library_changed`; pages `kept.rs`: `a_result_is_kept_opened_downloaded_and_deleted` |
| | Gone after its validity | store `library/kept_tests.rs`: `the_validity_ends_a_result_and_the_daily_run_deletes_it` |
| | Gone with the patron | store `library/kept_tests.rs`: `whoever_leaves_takes_the_results_they_are_in`; pages `kept.rs`: `a_kept_result_with_patrons_asks_again_and_goes_with_the_patron` |
| `RS6-04` | Once for each period, across a restart and a change of the clock, with the clock injected | app `schedule.rs`: `a_claimed_day_never_runs_twice`, `a_change_of_the_clock_neither_skips_nor_repeats`; store `library/schedules_tests.rs`: `a_day_is_claimed_once` |
| | A missed run is made up once | app `schedule.rs`: `however_many_were_missed_it_runs_once`; pages `schedules.rs`: `the_server_runs_what_was_missed_while_it_was_off` |
| | On the screen of the tasks, with its last result | pages `schedules.rs`: the same test, which opens that screen as two accounts |
| | It never delays the desk | **by hand**: [record](../../performance/reports-beside-the-desk.md) of `RS8-02` |
| `RS6-05` | A result with patrons is not delivered without the permission, and the schedule says why; a link and no file by e-mail; not to a destination without the mark | pages `deliveries.rs`: `a_result_reaches_each_as_it_may`, with a mail server of the test |
| | The permission of the moment of the delivery | store `library/deliveries_tests.rs`: `a_result_sent_says_whether_it_still_opens`, `a_result_waits_for_each_until_it_is_delivered` |
| | An empty result, as the schedule says | store `library/deliveries_tests.rs`: `a_result_without_lines_goes_only_when_it_is_asked` |
| `RS6-06` | JSON at an address, with the key of an account that may run it, from the kept result while it is valid | pages `address.rs`: `a_marked_report_answers_a_key_with_the_same_result_while_it_is_valid`, `a_key_reads_what_its_account_may` |
| | In the OpenAPI contract | `crates/elzevir-web/tests/opac.rs`, which compares the contract with the routes |
| | Public only without a personal field and by an administrator | pages `address.rs`: `a_public_report_answers_anybody_and_only_an_administrator_makes_it`; app `address.rs`: `what_is_of_one_patron_or_names_one_is_not_public` |

## R7: SQL and the switch

| Card | What was promised | What proves it |
|---|---|---|
| `RS7-01` | The cost of publishing | **by hand**: `published_relations_cost`, [record](../../performance/report-publish-cost.md) |
| `RS7-02` | A join gives the rows of the blocks | store `sql_tests.rs`: `relations_of_the_catalog_join`, `a_statement_reads_what_blocks_read` |
| | The isolation of ADR 0009 | store `studio.rs`: `connection_itself_enforces_the_boundary`; `sql_tests.rs`: `only_one_statement_that_reads_the_relations_runs`, `a_run_over_a_limit_stops_and_says_which` |
| | With and without the patron permission | store `sql_tests.rs`: `without_the_permission_a_patron_has_no_personal_column`, `every_personal_column_read_is_named`; pages `statements.rs`: `a_query_shows_a_patron_only_to_who_may_see_patrons_and_the_history_says_what_it_read` |
| `RS7-03` | Four kinds of question, each bound | pages `statement_questions.rs`: `a_query_asks_a_text_a_date_a_choice_and_a_pasted_list`; store `sql_tests.rs`: `an_answer_is_what_the_statement_compares_with` |
| `RS7-04` | Each ready report gives the rows of its corpus test | store `corpus_tests.rs`, `corpus_loan_tests.rs`, `patron_tests.rs`, `hold_tests.rs`, `account_tests.rs`: they run the ready report itself; app `ready.rs`: `each_says_the_permissions_it_needs_and_no_other` |
| `RS7-05` | One destination for each of the 28 | `crates/elzevir-app/src/koha_left_behind/saved_sql_tests.rs`: `each_entry_of_the_corpus_has_one_destination`, `a_ready_report_is_one_elzevir_brings` |
| `RS7-06` | Each indicator as its official source says | store `census_tests.rs` (7); [the source and the forms that are pending](../../specs/operations/official-reports.md) |

## R8: qualification

| Card | What was promised | What proves it |
|---|---|---|
| `RS8-01` | No row outside the granted branches and no personal field without the permission, by any way out | store `hostile_tests.rs`: for blocks and SQL, `no_question_finds_what_another_branch_has`, `no_question_finds_who_a_patron_is_without_the_permission`, `no_question_finds_the_fund_of_someone_else`; for the kept result, `no_kept_result_tells_what_another_branch_has`; for the schedule, `no_schedule_tells_what_another_branch_has`; for the address, `no_answer_by_address_tells_what_another_branch_has`, `no_report_that_can_be_public_tells_who_a_patron_is` |
| | The fuzz targets run with the new blocks | `report_compiler`, `report_statement`, and `guided_report`, every night in `fuzz.yml` |
| `RS8-02` | The desk beside reports, and a file of 2,000,000 rows with flat memory | **by hand**: [record](../../performance/reports-beside-the-desk.md) of 2026-12-25. The 95th percentile of a checkout is at most 11.6 ms at 2,000,000 Items and 33 ms at 30,000, under the 50 ms of its budget |
| `RS8-03` | After an upgrade and a restored backup, reports of before phase R1 open and run, schedules keep their next run, and kept results past their validity do not come back | store `library/upgrade_tests.rs`: `every_report_of_before_the_engine_opens_and_runs`, `a_restored_library_keeps_its_reports_and_the_next_run_of_each_schedule`, `a_kept_result_past_its_validity_does_not_come_back_with_a_backup` |

## What is not proven

1. **Two promises rest on review and not on a test.** That adding a field is one declaration (`RS1-01`), and that no ready report has a local code (`RS7-04`): no list of the local codes of every library exists to test against.
2. **Parity with Koha is of the catalog counts only** (`RS2-06`). The reports with loans, holds, accounts, and patrons are proven over fictional data. Their counts were never compared with a Koha.
3. **Nobody has used it.** The editor, the results, and the manager's page await N4: no session with a person, with or without a screen reader, has happened.
