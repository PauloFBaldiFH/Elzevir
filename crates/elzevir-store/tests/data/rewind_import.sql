-- Undo migration 549 (the classification of an Item without a call number).
ALTER TABLE technical_settings DROP COLUMN call_number_from;
-- Undo migration 548 (where an Item came from).
ALTER TABLE technical_settings DROP COLUMN koha_item_prices;
ALTER TABLE items DROP COLUMN came_from;
ALTER TABLE items DROP COLUMN replacement_price_on;
ALTER TABLE deleted_items DROP COLUMN came_from;
ALTER TABLE deleted_items DROP COLUMN replacement_price_on;
-- Undo migration 547 (names for the numbers of "restricted").
CREATE TABLE item_status_names_before (
    kind   TEXT NOT NULL CHECK (kind IN ('lost', 'damaged', 'withdrawn', 'not_for_loan')),
    number INTEGER NOT NULL CHECK (number BETWEEN 1 AND 99),
    label  TEXT NOT NULL,
    PRIMARY KEY (kind, number),
    UNIQUE (kind, label)
) STRICT;
INSERT INTO item_status_names_before
    SELECT kind, number, label FROM item_status_names WHERE kind <> 'restricted';
DROP TABLE item_status_names;
ALTER TABLE item_status_names_before RENAME TO item_status_names;
-- Undo migration 546 (where the staff took Items for some days).
DROP TABLE item_temporary_places;
-- Undo migration 545 (the rules for MARC files of orders).
DROP TABLE edi_order_rules;
-- Undo migration 544 (the authority records set aside by a merge).
DROP VIEW authority_record_keys;
DROP TABLE authority_records_aside;
-- Undo migration 543 (the servers of vendors).
DROP TABLE edi_servers;
-- Undo migration 542 (the files that come and go by themselves).
DROP TABLE edi_faults;
DROP INDEX edi_connections_by_folder;
ALTER TABLE edi_connections DROP COLUMN folder;
ALTER TABLE edi_connections DROP COLUMN applies_quotes;
ALTER TABLE edi_connections DROP COLUMN applies_responses;
ALTER TABLE edi_connections DROP COLUMN applies_invoices;
ALTER TABLE edi_connections DROP COLUMN orders_quotes;
ALTER TABLE edi_connections DROP COLUMN in_name_of;
ALTER TABLE edi_orders DROP COLUMN by_itself;
ALTER TABLE edi_orders DROP COLUMN sent_at;
-- Undo migration 541 (what was made of quotes and invoices).
DROP TABLE edi_outcomes;
DROP TABLE order_line_vendor_refs;
ALTER TABLE edi_connections DROP COLUMN marks_answers;
ALTER TABLE edi_connections DROP COLUMN delivery_fund_id;
-- Undo migration 540 (the orders by EDIFACT).
DROP TABLE order_line_vendor_says;
DROP TABLE edi_orders;
ALTER TABLE edi_messages DROP COLUMN applied;
ALTER TABLE edi_connections DROP COLUMN orders;
ALTER TABLE edi_connections DROP COLUMN order_number;
ALTER TABLE edi_connections DROP COLUMN copy_sequence;
ALTER TABLE edi_connections DROP COLUMN copy_sublocation;
-- Undo migration 539 (the books taken home).
DROP TABLE home_delivery_visit_helpers;
DROP TABLE home_delivery_visits;
DROP TABLE home_delivery_helpers;
DROP TABLE home_delivery_profiles;
ALTER TABLE circulation_settings DROP COLUMN consent_months;
ALTER TABLE circulation_settings DROP COLUMN past_visit_days;
-- Undo migration 538 (the connections with vendors and their messages).
DROP TABLE edi_messages;
DROP TABLE edi_files;
DROP TABLE edi_own_codes;
DROP TABLE edi_connections;
-- Undo migration 537 (the relations between authorities the library writes).
DROP TABLE authority_own_relations;
-- Undo migration 536 (the notes and facts of authorities).
DROP TABLE authority_notes;
DROP TABLE subject_notes;
DROP TABLE agent_notes;
-- Undo migration 535 (the places of publication of one edition).
DROP TRIGGER authority_index_edition_place_moved;
DROP TRIGGER authority_index_edition_place_removed;
DROP TRIGGER authority_index_edition_place_changed;
DROP TRIGGER authority_index_edition_place_added;
DROP VIEW subject_uses;
DROP TABLE instance_place_identifiers;
DROP TABLE instance_places;
-- Undo migration 534 (the copies of articles from our own shelves).
DROP TABLE koha_article_copy_keys;
DROP TABLE article_copies;
ALTER TABLE interlibrary_requests DROP COLUMN shelf;
ALTER TABLE opac_account_settings DROP COLUMN copies_link;
ALTER TABLE opac_account_settings DROP COLUMN copies_follow_host;
ALTER TABLE opac_account_settings DROP COLUMN copies_formats;
ALTER TABLE opac_account_settings DROP COLUMN copies_wanted_of_item;
ALTER TABLE opac_account_settings DROP COLUMN copies_wanted_of_title;
ALTER TABLE opac_account_settings DROP COLUMN copies_wanted;
-- Undo migration 533 (the rotations, and the limits of Items by branch).
DROP TABLE rotation_items;
DROP TABLE rotation_stages;
DROP TABLE rotations;
DROP TABLE item_limits;
ALTER TABLE circulation_settings DROP COLUMN item_limits;
-- Undo migration 532 (the contributors of one edition).
DROP TRIGGER authority_index_edition_moved;
DROP TRIGGER authority_index_edition_contribution_removed;
DROP TRIGGER authority_index_edition_contribution_changed;
DROP TRIGGER authority_index_edition_contribution_added;
DROP TABLE authority_merge_instances;
DROP VIEW authority_uses;
DROP TABLE instance_contribution_identifiers;
DROP TABLE instance_contributions;
-- Undo migration 531 (the notices about the works sent).
DROP TABLE notice_works;
DELETE FROM notice_texts WHERE kind LIKE 'WORK_%';
-- Undo migration 530 (what the library decided about the works sent).
DROP TABLE submission_decisions;
-- Undo migration 529 (the works authors send).
DROP TABLE submission_files;
DROP TABLE submissions;
ALTER TABLE opac_account_settings DROP COLUMN sent_work_kinds;
ALTER TABLE opac_account_settings DROP COLUMN sent_embargo_months;
ALTER TABLE opac_account_settings DROP COLUMN sent_file_megabytes;
ALTER TABLE opac_account_settings DROP COLUMN sent_only_pdf;
ALTER TABLE opac_account_settings DROP COLUMN sent_declaration;
ALTER TABLE patron_categories DROP COLUMN sends_works;
-- Undo migration 528 (the sales, and account lines with no patron).
CREATE TABLE account_lines_old (
    id              INTEGER PRIMARY KEY,
    patron_id       INTEGER NOT NULL REFERENCES patrons (id),
    debit_type      TEXT,
    credit_type     TEXT,
    status          TEXT,
    amount          INTEGER NOT NULL,
    outstanding     INTEGER NOT NULL,
    item_id         INTEGER,
    loan_id         INTEGER,
    branch_id       INTEGER,
    staff_id        INTEGER,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    note            TEXT,
    send_id         TEXT,
    payment_method  TEXT,
    receipt_number  TEXT,
    counts_to_loans INTEGER CHECK (counts_to_loans IN (0, 1)),
    CHECK ((debit_type IS NULL) <> (credit_type IS NULL))
);
INSERT INTO account_lines_old
SELECT id, patron_id, debit_type, credit_type, status, amount, outstanding, item_id, loan_id,
       branch_id, staff_id, created_at, updated_at, note, send_id, payment_method,
       receipt_number, counts_to_loans
FROM account_lines;
DROP TABLE sale_lines;
DROP TABLE account_lines;
ALTER TABLE account_lines_old RENAME TO account_lines;
CREATE INDEX account_lines_by_patron ON account_lines (patron_id);
CREATE UNIQUE INDEX account_lines_by_send ON account_lines (send_id) WHERE send_id IS NOT NULL;
DROP TABLE sales;
DROP TABLE sale_article_branches;
DROP TABLE sale_articles;
-- Undo migration 527 (the mark of sensitive data of an additional patron field).
ALTER TABLE patron_fields DROP COLUMN purpose;
-- Undo migration 526 (the embargo and the licence of a deposit).
DROP TRIGGER repo_embargo_stays_hidden;
DROP TRIGGER repo_embargo_goes_along;
DROP TRIGGER repo_embargo_not_published;
DROP TABLE repo_embargoes;
ALTER TABLE repo_deposits DROP COLUMN licence;
-- Undo migration 525 (the format of an additional patron field).
ALTER TABLE patron_fields DROP COLUMN latest;
ALTER TABLE patron_fields DROP COLUMN earliest;
ALTER TABLE patron_fields DROP COLUMN longest;
ALTER TABLE patron_fields DROP COLUMN shortest;
ALTER TABLE patron_fields DROP COLUMN format;
-- Undo migration 524 (the self-service stations).
DROP TABLE self_service_acts;
DROP TABLE self_service_several;
DROP TABLE self_service_stations;
ALTER TABLE circulation_settings DROP COLUMN own_device_with_debt;
ALTER TABLE circulation_settings DROP COLUMN own_device_loans;
-- Undo migration 523 (what other systems asked to write).
DROP TABLE system_requests;
-- Undo migration 522 (the accounts of other systems).
DROP TABLE system_call_patrons;
DROP TABLE system_calls;
DROP TABLE system_keys;
DROP TABLE system_accounts;
ALTER TABLE technical_settings DROP COLUMN staff_api_call_days;
-- Undo migration 521 (the categories of an additional field and the template of the patron form).
DROP TABLE patron_template_fields;
DROP TABLE patron_template_sections;
DROP TABLE patron_templates;
ALTER TABLE patron_fields ADD COLUMN category_id INTEGER REFERENCES patron_categories (id);
DROP TABLE patron_field_categories;
-- Undo migration 520 (the second factor of the staff).
DROP TABLE staff_recovery_codes;
DROP TABLE staff_second_factors;
DROP TABLE profiles_with_second_factor;
ALTER TABLE staff_settings DROP COLUMN second_factor;
ALTER TABLE staff_settings DROP COLUMN second_factor_after_institution;
-- Undo migration 518 (the Items kept in a kit).
-- Undo migration 519 (the Items kept in a kit).
DROP TRIGGER kit_item_added;
DROP TRIGGER kit_item_removed;
DROP VIEW items_out;
CREATE VIEW items_out (item_id, due) AS
    SELECT item_id, due FROM loans
    UNION ALL
    SELECT item_id, due FROM interlibrary_sendings WHERE ended_at IS NULL;
DROP TABLE kit_items;
ALTER TABLE circulation_settings DROP COLUMN hold_item_in_kit;
-- Undo migration 518 (the lists of values and the sources of the record templates).
ALTER TABLE form_template_fields DROP COLUMN list_id;
ALTER TABLE form_template_fields DROP COLUMN source;
DROP TABLE value_list_values;
DROP TABLE value_lists;
-- Undo migration 517 (who has no record at the library).
ALTER TABLE patron_sign_in_providers DROP COLUMN newcomers;
ALTER TABLE patron_sign_in_providers DROP COLUMN newcomer_branch;
ALTER TABLE patron_sign_in_providers DROP COLUMN newcomer_category;
ALTER TABLE patron_sign_in_providers DROP COLUMN brings_names;
ALTER TABLE patron_sign_in_providers DROP COLUMN brings_email;
-- Undo migration 516 (the messages about a booking).
DROP TABLE koha_booking_keys;
DROP TABLE notice_bookings;
-- Undo migration 515 (the institution's sign-in alone).
ALTER TABLE staff_settings DROP COLUMN staff_by_institution_only;
ALTER TABLE opac_account_settings DROP COLUMN patrons_by_institution_only;
-- Undo migration 514 (the library's own style).
DROP TABLE library_style;
DROP TABLE library_style_versions;
DELETE FROM staff_permissions WHERE permission = 'opac_style';
DELETE FROM staff_profile_permissions WHERE permission = 'opac_style';
-- Undo migration 513 (the holds by volume).
ALTER TABLE circulation_settings DROP COLUMN hold_by_volume;
ALTER TABLE ended_holds DROP COLUMN volume;
ALTER TABLE holds DROP COLUMN volume;
DROP VIEW item_volumes;
-- Undo migration 512 (the patrons by the institution's sign-in).
DROP TABLE patron_sign_in_links;
DROP TABLE patron_sign_in_providers;
-- Undo migration 511 (the captions and transcripts of recordings).
DROP TABLE repo_file_texts;
ALTER TABLE technical_settings DROP COLUMN player_sites;
-- Undo migration 510 (what a record template demands and starts with).
ALTER TABLE form_template_fields DROP COLUMN starting;
ALTER TABLE quality_rules DROP COLUMN for_all;
-- Undo migration 509 (the titles without a record in the public search).
DROP TABLE online_shown_packages;
-- Undo migration 508 (the staff by the institution's sign-in).
DROP TABLE staff_link_invitations;
DROP TABLE staff_sign_in_links;
DROP TABLE staff_sign_in_providers;
-- Undo migration 507 (the bookings).
DROP TABLE ended_bookings;
DROP TABLE bookings;
DROP TABLE booking_items;
DROP TABLE booking_policies;
-- Undo migration 506 (what was chosen for the form of a record).
DROP TABLE instance_form_templates;
-- Undo migration 505 (what was paid for the packages).
DROP TABLE online_package_payments;
-- Undo migration 504 (the usage of the online collection).
DROP TABLE online_usage;
DROP TABLE online_usage_months;
DROP TABLE online_usage_loads;
DROP TABLE online_usage_titles;
-- Undo migration 503 (the documents of an agreement); its table goes with migration 368.
DROP INDEX purchase_files_of_agreement;
-- Undo migration 502 (the providers of the institution's sign-in).
DROP TABLE sign_in_providers;
-- Undo migration 501 (loans by the hour and the closing time).
ALTER TABLE circulation_settings DROP COLUMN opening_hours;
-- Undo migration 500 (the record templates).
DROP TABLE form_template_fields;
DROP TABLE form_template_sections;
DROP TABLE form_template_uses;
DROP TABLE form_templates;
-- Undo migration 499 (the message of a loan asked back).
DELETE FROM due_notice_preferences WHERE kind = 'RECALL';
-- Undo migration 498 (who reads the online collection).
DROP TABLE online_open_instances;
DROP TABLE online_package_branches;
DROP TABLE online_package_categories;
DROP TABLE online_package_audiences;
-- Undo migration 496 (the lists of titles of the online collection).
DROP TABLE online_title_rows;
DROP TABLE online_title_lists;
DROP TABLE online_titles;
-- Undo migration 495 (the recall of a hold).
DROP INDEX holds_by_recall;
ALTER TABLE holds DROP COLUMN recall_loan_id;
ALTER TABLE holds DROP COLUMN recall_asked_at;
ALTER TABLE holds DROP COLUMN recall_due_before;
ALTER TABLE circulation_settings DROP COLUMN recall_goes_first;
DELETE FROM staff_permissions WHERE permission = 'manage_recalls';
DELETE FROM staff_profile_permissions WHERE permission = 'manage_recalls';
-- Undo migrations 494 and 497 (the repositories to harvest).
DROP TABLE harvest_records;
DROP TABLE harvest_runs;
DROP TABLE harvest_sources;
-- Undo migration 493 (the desks of a branch).
ALTER TABLE holds DROP COLUMN branch_desk_id;
DROP TABLE branch_desks;
-- Undo migration 492 (what is missing of the kits).
DROP TABLE missing_pieces;
-- Undo migration 491 (the online collection).
ALTER TABLE technical_settings DROP COLUMN online_notice_days;
DROP TABLE online_package_agreements;
DROP TABLE online_packages;
DROP TABLE online_platforms;
DROP TABLE online_agreement_relations;
DROP TABLE online_agreement_people;
DROP TABLE online_agreement_terms;
DROP TABLE online_agreement_periods;
DROP TABLE online_agreements;
-- Undo migration 490 (the emergency access).
DROP TABLE emergency_staff;
-- Undo migration 489 (the hosts linked again): nothing to undo.
-- Undo migration 488 (the debts that do not count to the limit of loans).
ALTER TABLE account_lines DROP COLUMN counts_to_loans;
ALTER TABLE circulation_settings DROP COLUMN debts_not_counted;
-- Undo migration 487 (the branches without pickup).
DROP TABLE branches_without_pickup;
-- Undo migration 486 (active hold numbers). The keys and index go with koha_keys below.
DROP TRIGGER koha_active_hold_ended;
-- Undo migration 485 (what the partners say by their systems).
DROP TABLE interlibrary_messages;
-- Undo migration 484 (the systems of the partner libraries): the number a request went by
-- goes with `interlibrary_asks`, below.
DROP TABLE partner_systems;
-- Undo migration 483 (the fields an import treats apart).
ALTER TABLE technical_settings DROP COLUMN import_keeps_missing;
ALTER TABLE technical_settings DROP COLUMN import_joins;
ALTER TABLE technical_settings DROP COLUMN import_fills;
ALTER TABLE technical_settings DROP COLUMN import_protected;
-- Undo migration 482 (the next result and the last patrons opened).
ALTER TABLE staff_settings DROP COLUMN last_patrons;
ALTER TABLE staff_settings DROP COLUMN browse_results;
-- Undo migration 481 (what an authority record says of its heading and of a person).
DROP TABLE authority_facts;
ALTER TABLE opac_account_settings DROP COLUMN author_information;
ALTER TABLE technical_settings DROP COLUMN show_heading_use;
ALTER TABLE technical_settings DROP COLUMN consider_heading_use;
ALTER TABLE authority_nodes DROP COLUMN heading_use;
-- Undo migration 480 (the broader and narrower terms); the wider check of the links
-- stays, and refuses none of those from before.
ALTER TABLE technical_settings DROP COLUMN related_terms_in_search;
ALTER TABLE technical_settings DROP COLUMN authority_hierarchy;
-- Undo migration 479 (the content warnings' field and the help for the fields).
ALTER TABLE technical_settings DROP COLUMN field_help_address;
ALTER TABLE technical_settings DROP COLUMN content_warning_field;
-- Undo migration 478 (the fields the copy of a subscription leaves empty).
ALTER TABLE technical_settings DROP COLUMN copy_leaves_empty;
-- Undo migration 477 (what the library asks of who catalogs).
ALTER TABLE technical_settings DROP COLUMN existing_headings_only;
ALTER TABLE technical_settings DROP COLUMN unique_inventory_number;
-- Undo migration 476 (what the OPAC leaves out): its columns go with
-- `opac_account_settings`, below.
-- Undo migration 475 (the parts of an Item).
ALTER TABLE circulation_settings DROP COLUMN confirm_parts;
-- Undo migration 474 (who hears of the registrations on the OPAC): its columns go with
-- `opac_account_settings`, below.
DROP TABLE registration_mails;
-- Undo migration 473 (what a return tells of the patron).
ALTER TABLE circulation_settings DROP COLUMN tell_debt_at_checkin;
ALTER TABLE circulation_settings DROP COLUMN tell_waiting_holds_at_checkin;
-- Undo migration 472 (batches of requests): the batch of each goes with
-- `interlibrary_requests`, below.
DROP TABLE interlibrary_batches;
-- Undo migration 471 (the copy of a patron's notices to their guarantors).
ALTER TABLE notices DROP COLUMN guarantors;
ALTER TABLE circulation_settings DROP COLUMN copy_to_guarantors;
-- Undo migration 470 (the library's own names for where a request is, and the address of a
-- branch for the messages about requests): its other columns go with
-- `opac_account_settings` and `interlibrary_requests`, below.
ALTER TABLE branches DROP COLUMN requests_email;
-- Undo migration 469 (what a desk exception renews past).
ALTER TABLE circulation_settings DROP COLUMN renewal_exception_passes_rest;
ALTER TABLE circulation_settings DROP COLUMN allow_renewal_on_hold_override;
ALTER TABLE circulation_settings DROP COLUMN allow_renewal_debt_override;
ALTER TABLE circulation_settings DROP COLUMN allow_renewal_limit_override;
-- Undo migration 468 (the last two choices of a network).
ALTER TABLE circulation_settings DROP COLUMN send_when_cancelled;
ALTER TABLE opac_account_settings DROP COLUMN results_show;
-- Undo migration 467 (the copies of an order line shared out among branches).
DROP TABLE order_line_branches;
-- Undo migration 466 (the terms to accept and what a request costs): its columns go with
-- `opac_account_settings` and `interlibrary_requests`, below.
DROP TABLE interlibrary_charges;
DROP TABLE interlibrary_terms;
-- Undo migration 465 (what the staff of a group of branches see and change together).
ALTER TABLE branch_groups DROP COLUMN items_changed;
ALTER TABLE branch_groups DROP COLUMN patrons_seen;
-- Undo migration 464 (the profiles applied).
DROP TABLE IF EXISTS library_profile_applications;
-- Undo migration 463 (how each partner was asked): its columns go with `interlibrary_asks`,
-- below.
-- Undo migration 462 (the branches in the OPAC).
DROP TABLE branches_not_public;
ALTER TABLE opac_account_settings DROP COLUMN news_of_any_branch;
ALTER TABLE opac_account_settings DROP COLUMN branch_pages;
-- Undo migration 461 (the choices about the printed order).
ALTER TABLE technical_settings DROP COLUMN order_text;
ALTER TABLE technical_settings DROP COLUMN order_columns;
-- Undo migration 460 (where a search looks).
ALTER TABLE opac_account_settings DROP COLUMN own_branch_first;
ALTER TABLE opac_account_settings DROP COLUMN place_looks_at;
ALTER TABLE branch_groups DROP COLUMN staff_search;
ALTER TABLE branch_groups DROP COLUMN public_search;
-- Undo migration 459 (the notices of a request to another library; the kinds of notices,
-- texts and preferences keep no list, so the older rebuilds take back what they know).
DROP TABLE notice_requests;
DELETE FROM notice_texts WHERE kind LIKE 'ILL_%';
DELETE FROM notice_short_texts WHERE kind LIKE 'ILL_%';
DELETE FROM due_notice_preferences WHERE kind = 'REQUEST';
-- Undo migration 458 (the choices about serials).
ALTER TABLE technical_settings DROP COLUMN claims_reply_to;
ALTER TABLE technical_settings DROP COLUMN claims_from;
ALTER TABLE technical_settings DROP COLUMN opac_issue_count;
ALTER TABLE technical_settings DROP COLUMN staff_issue_count;
ALTER TABLE technical_settings DROP COLUMN routing_adds_holds;
ALTER TABLE technical_settings DROP COLUMN routing_lists;
ALTER TABLE technical_settings DROP COLUMN renewal_adds_suggestion;
ALTER TABLE technical_settings DROP COLUMN previous_issue_loanable;
ALTER TABLE technical_settings DROP COLUMN carry_notes;
-- Undo migration 457 (the branch that stands for an Item).
DROP TRIGGER availability_branch_changed;
ALTER TABLE opac_account_settings DROP COLUMN branch_facets;
ALTER TABLE opac_account_settings DROP COLUMN copies_show;
-- Undo migration 456 (the library's choices about the technical services).
DROP TABLE technical_settings;
-- Undo migration 455 (what patrons ask of other libraries on the OPAC). Two columns go
-- with `opac_account_settings`, and four with `interlibrary_requests`, below.
-- Undo migration 454 (the branch an overdue notice is of).
ALTER TABLE staff_settings DROP COLUMN notice_texts_at_session_branch;
ALTER TABLE circulation_settings DROP COLUMN overdue_notice_of;
-- Undo migration 452 (the rules of the patrons' purchase suggestions; its choices go with
-- `opac_account_settings`, below).
ALTER TABLE patron_categories DROP COLUMN may_suggest;
-- Undo migration 451 (telling the library of each new suggestion; its columns go with
-- `opac_account_settings`, below).
DROP TABLE suggestion_mails;
-- Undo migration 450 (the groups of branches).
DROP TABLE branch_group_members;
DROP TABLE branch_groups;
-- Undo migration 449 (our books that went to partner libraries).
DROP VIEW items_out;
DROP TABLE interlibrary_sendings;
ALTER TABLE partner_libraries DROP COLUMN borrow_days;
-- Undo migration 448 (what others suggested, and suggestions without an account: the
-- columns go with `opac_account_settings`, below).
-- Undo migration 447 (the statuses whose Items are read at the library).
DROP TABLE statuses_read_here;
-- Undo migration 446 (the code the library signs its records with).
-- What is not dropped here goes with its table, below.
-- Undo migration 445 (when a transfer is late).
ALTER TABLE circulation_settings DROP COLUMN late_after_days;
-- Undo migration 444 (the books of partner libraries that arrived).
DROP TRIGGER interlibrary_arrival_takes_no_key;
DROP TRIGGER interlibrary_arrival_stays_hidden;
DROP TABLE interlibrary_arrivals;
-- Undo migration 443 (the order of a host's parts).
-- What is not dropped here goes with its table, below.
-- Undo migration 442 (the shipments).
DROP TABLE shipment_items;
DROP TABLE shipments;
-- Undo migration 441 (the order a search starts in).
-- What is not dropped here goes with its table, below.
-- Undo migration 440 (the Items not found).
DROP TRIGGER found_by_loan;
DROP TRIGGER found_by_transfer;
DROP TRIGGER found_by_inventory;
DROP TRIGGER not_found_no_more;
DROP TABLE items_not_found;
-- Undo migration 439 (the day a patron was last active).
ALTER TABLE patrons DROP COLUMN last_active_on;
ALTER TABLE circulation_settings DROP COLUMN patron_activity;
-- Undo migration 438 (the order of the branches that pull).
DROP TABLE hold_pull_order;
ALTER TABLE circulation_settings DROP COLUMN pull_skips_closed;
ALTER TABLE circulation_settings DROP COLUMN pull_shuffled;
-- Undo migration 437 (who returned each Item last).
DROP TABLE item_last_borrowers;
ALTER TABLE circulation_settings DROP COLUMN last_borrowers_days;
ALTER TABLE circulation_settings DROP COLUMN last_borrowers;
-- Undo migration 436 (the requests between libraries).
DELETE FROM staff_permissions WHERE permission IN ('interlibrary_view', 'interlibrary_requests');
DELETE FROM staff_profile_permissions WHERE permission IN ('interlibrary_view', 'interlibrary_requests');
DROP TABLE interlibrary_comments;
DROP TABLE interlibrary_asks;
DROP TABLE interlibrary_requests;
-- Undo migration 435 (the branch that pulls for each hold).
DROP TRIGGER designation_ends;
DROP TRIGGER designation_hold_added;
DROP TRIGGER designation_hold_changed;
DROP TRIGGER designation_hold_removed;
DROP TRIGGER designation_item_added;
DROP TRIGGER designation_item_changed;
DROP TRIGGER designation_item_removed;
DROP TRIGGER designation_loan_added;
DROP TRIGGER designation_loan_removed;
DROP TRIGGER designation_transfer_added;
DROP TRIGGER designation_transfer_changed;
DROP TRIGGER designation_transfer_removed;
DROP TABLE designation_changes;
DROP TABLE hold_designations;
ALTER TABLE circulation_settings DROP COLUMN pull_by;
-- Undo migration 434 (what of a patron the staff see).
ALTER TABLE staff_settings DROP COLUMN staff_see_history;
ALTER TABLE staff_settings DROP COLUMN hide_patron_contacts;
-- Undo migration 433 (the partner libraries).
DELETE FROM staff_permissions WHERE permission = 'interlibrary_partners';
DELETE FROM staff_profile_permissions WHERE permission = 'interlibrary_partners';
DROP TABLE partner_libraries;
-- Undo migration 432 (the searches patrons keep on their accounts).
DROP TABLE patron_searches;
DROP TABLE patron_search_keepers;
-- Undo migration 431 (where who enrols on the OPAC waits, and the branches they choose).
DROP INDEX patron_categories_registration;
ALTER TABLE patron_categories DROP COLUMN registration_waits;
ALTER TABLE branches DROP COLUMN registration_offered;
-- Undo migration 430 (the exceptions of a choice by branch or patron category).
DROP TABLE circulation_exceptions;
-- Undo migration 429 (the fields each staff account last searched by).
DROP TABLE staff_search_combinations;
-- Undo migration 428 (accounts people create themselves: the columns go with
-- `opac_account_settings`, below).
-- Undo migration 427 (holds between branches kept apart).
ALTER TABLE circulation_settings DROP COLUMN hold_other_branches;
-- Undo migration 426 (the end of a period of a course).
ALTER TABLE course_item_rules DROP COLUMN put_back_on;
ALTER TABLE circulation_settings DROP COLUMN course_end_notice_days;
-- Undo migration 425 (new passwords by e-mail and shared lists: the columns go with
-- `opac_account_settings`, below).
-- Undo migration 424 (whether the OPAC lists a visitor's searches, whose column goes with
-- `catalog_settings` below).
-- Undo migration 423 (the branch a renewal is counted for).
ALTER TABLE loan_renewals DROP COLUMN counted_id;
ALTER TABLE circulation_settings DROP COLUMN api_renewals_for;
ALTER TABLE circulation_settings DROP COLUMN opac_renewals_for;
-- Undo migration 422 (the computers of the library: the column goes with
-- `opac_account_settings`, below).
-- Undo migration 421 (the cancelled and wrong numbers): the statements stay, and running it
-- again adds none twice.
-- Undo migration 420 (whose rules charge a lost Item and give the charge back).
ALTER TABLE circulation_settings DROP COLUMN refund_rules_of;
ALTER TABLE circulation_settings DROP COLUMN loss_rules_of;
-- Undo migration 419 (the reading lists of the courses).
ALTER TABLE opac_account_settings DROP COLUMN reading_list_instructors;
ALTER TABLE opac_account_settings DROP COLUMN public_reading_lists;
DROP TABLE course_entries;
-- Undo migration 418 (the pages only for who signed in: the column goes with `contents`,
-- below).
-- Undo migration 417 (the bins of the sorters).
DROP TABLE sip_sort_rules;
-- Undo migration 416 (whether patrons say where they pick a hold up).
ALTER TABLE circulation_settings DROP COLUMN patrons_choose_pickup;
-- Undo migration 415 (whether a patron may hold any edition of a Work).
ALTER TABLE circulation_settings DROP COLUMN any_edition_fee_each;
ALTER TABLE circulation_settings DROP COLUMN any_edition;
-- Undo migration 414 (where an Item is returned and where it goes then).
ALTER TABLE circulation_settings DROP COLUMN send_back_at_once;
ALTER TABLE circulation_settings DROP COLUMN return_at;
ALTER TABLE circulation_settings DROP COLUMN return_rules_of;
-- Undo migration 413 (what a course says of each period, and who works with it).
DELETE FROM staff_permissions WHERE permission IN ('course_reserves', 'course_items_add', 'course_items_remove');
DELETE FROM staff_profile_permissions WHERE permission IN ('course_reserves', 'course_items_add', 'course_items_remove');
DROP TABLE course_instructors;
ALTER TABLE course_offerings DROP COLUMN is_on;
ALTER TABLE course_offerings DROP COLUMN public_note;
ALTER TABLE course_offerings DROP COLUMN staff_note;
ALTER TABLE course_offerings DROP COLUMN places;
ALTER TABLE course_offerings DROP COLUMN class;
ALTER TABLE course_offerings DROP COLUMN term;
-- Undo migration 412 (the virtual card and the savings: the columns go with
-- `opac_account_settings`, below).
-- Undo migration 411 (the choices about the self-service terminals).
ALTER TABLE circulation_settings DROP COLUMN terminal_lends_held_items;
ALTER TABLE circulation_settings DROP COLUMN terminal_lends_lent_items;
ALTER TABLE circulation_settings DROP COLUMN terminal_asks_to_cancel;
ALTER TABLE circulation_settings DROP COLUMN terminal_tells_messages;
ALTER TABLE circulation_settings DROP COLUMN terminal_tells_location;
-- Undo migration 410 (the requests for any edition of a Work: each hold becomes an ordinary
-- one).
DROP INDEX holds_by_request;
ALTER TABLE holds DROP COLUMN request_id;
DROP TABLE hold_request_exclusions;
DROP TABLE hold_requests;
-- Undo migration 409 (whose rules decide a hold).
ALTER TABLE circulation_settings DROP COLUMN hold_rules_of;
-- Undo migration 408 (the courses and what they change about an Item).
DROP TABLE course_item_rules;
DROP TABLE course_offerings;
DROP TABLE courses;
-- Undo migration 407 (the problems the public reports in the pages; the choice's column
-- goes with `catalog_settings` below).
DROP TABLE page_problems;
-- Undo migration 406 (what patrons type to sign in: the column goes with
-- `opac_account_settings`, below).
-- Undo migration 405 (whose rules decide a loan).
ALTER TABLE circulation_settings DROP COLUMN item_branch;
ALTER TABLE circulation_settings DROP COLUMN loan_rules_of;
-- Undo migration 404 (the mistakes the staff reports, whose columns go with
-- `record_reports` below).
-- Undo migration 403 (the numbers of the receipts).
ALTER TABLE circulation_settings DROP COLUMN open_receipt_after_payment;
ALTER TABLE circulation_settings DROP COLUMN numbered_credits;
ALTER TABLE circulation_settings DROP COLUMN receipt_numbering;
DROP TABLE receipt_series;
ALTER TABLE account_lines DROP COLUMN receipt_number;
-- Undo migration 402 (the self-check terminals).
DROP TABLE sip_terminal_entry;
DROP TABLE sip_terminals;
DELETE FROM staff_permissions WHERE permission = 'self_check_terminals';
DELETE FROM staff_profile_permissions WHERE permission = 'self_check_terminals';
-- Undo migration 401 (the other catalogs, whose column goes with `appearance` below).
-- Undo migration 400 (the question of a title the patron had before).
ALTER TABLE circulation_settings DROP COLUMN previous_loan_days;
ALTER TABLE circulation_settings DROP COLUMN ask_previous_loan;
-- Undo migration 399 (the renewals and the holds of the OPAC: the columns go with
-- `opac_account_settings`, below).
-- Undo migration 398 (the permissions and the choices of the cash register).
ALTER TABLE circulation_settings DROP COLUMN require_cash_session;
ALTER TABLE circulation_settings DROP COLUMN difference_closed_alone;
-- Undo migration 397 (the age the audience of a Work starts at).
ALTER TABLE circulation_settings DROP COLUMN younger_than_audience;
-- Undo migration 396 (the Items a branch keeps to who works there).
ALTER TABLE staff_settings DROP COLUMN branches_kept_apart;
-- Undo migration 395 (the catalog only for who signed in, and an OPAC without accounts: the
-- columns go with `opac_account_settings`, below).
-- Undo migration 394 (who uses the library on site and the box kept).
ALTER TABLE circulation_settings DROP COLUMN keep_on_site;
ALTER TABLE circulation_settings DROP COLUMN on_site_when_blocked;
-- Undo migration 393 (the cash registers and their sessions).
DROP TABLE cash_session_lines;
DROP TABLE cash_movements;
DROP TABLE cash_counts;
DROP TABLE cash_sessions;
DROP TABLE cash_registers;
ALTER TABLE patron_payment_methods DROP COLUMN is_cash;
-- Undo migration 392 (the ways to the full text, whose columns go with `appearance` below).
-- Undo migration 391 (what an account of some branches does not do for the others).
ALTER TABLE staff_settings DROP COLUMN transfers_need_every_branch;
ALTER TABLE staff_settings DROP COLUMN requests_of_own_branches;
-- Undo migration 390 (what on-site loans count for and become).
ALTER TABLE circulation_settings DROP COLUMN switch_on_site;
ALTER TABLE circulation_settings DROP COLUMN on_site_counts_in_limit;
-- Undo migration 389 (the choices about the fees of loans).
ALTER TABLE circulation_settings DROP COLUMN list_asks_debt_once;
ALTER TABLE circulation_settings DROP COLUMN confirm_rental_fee;
ALTER TABLE circulation_settings DROP COLUMN rental_skips_closed_days;
-- Undo migration 388 (the next shelf, whose column goes with `catalog_settings` below).
-- Undo migration 387 (the permission and the choices of the offline desks).
DROP INDEX offline_lines_by_file;
ALTER TABLE circulation_settings DROP COLUMN offline_payments;
ALTER TABLE circulation_settings DROP COLUMN offline_oldest_days;
DELETE FROM staff_permissions WHERE permission = 'offline_operations';
DELETE FROM staff_profile_permissions WHERE permission = 'offline_operations';
-- Undo migration 386 (the holds for each Item above which a queue is long).
ALTER TABLE circulation_settings DROP COLUMN holds_per_item;
-- Undo migration 385 (the suggestions in the search of patrons).
ALTER TABLE staff_settings DROP COLUMN patron_suggestions;
-- Undo migration 384 (which screens of rules open at the branch of the session).
ALTER TABLE staff_settings DROP COLUMN overdue_notices_at_session_branch;
ALTER TABLE staff_settings DROP COLUMN loan_rules_at_session_branch;
-- Undo migration 383 (the choices about the fees of holds).
ALTER TABLE circulation_settings DROP COLUMN title_hold_fee;
ALTER TABLE circulation_settings DROP COLUMN hold_fee_mode;
-- Undo migration 382 (the page of the most used titles, whose column goes with
-- `catalog_settings` below).
-- Undo migration 381 (the last discovery of servers to copy records from).
DROP TABLE discovered_servers;
DROP TABLE server_discovery;
-- Undo migration 380 (the network of each branch and where a staff session starts).
DROP TABLE branch_work_networks;
ALTER TABLE staff_settings DROP COLUMN branch_only_from_network;
ALTER TABLE staff_settings DROP COLUMN branch_by_network;
ALTER TABLE staff_settings DROP COLUMN ask_branch;
-- Undo migration 379 (the Items of one's own branch in the catalog; the accounts' column
-- goes with `staff_preferences` below).
ALTER TABLE staff_settings DROP COLUMN own_branch_items;
-- Undo migration 378 (who gets the results of a schedule).
DROP TABLE report_deliveries;
DROP TABLE report_sent_empty;
DROP TABLE report_recipients;
DROP TABLE report_account_mail;
DROP TABLE report_destinations;
-- Undo migration 377 (what was confirmed to be written at once from a staged set).
DROP TABLE IF EXISTS recipe_confirmation_changes;
DROP TABLE IF EXISTS recipe_confirmations;
-- Undo migration 376 (the fields of an Item a limited account changes).
ALTER TABLE staff_settings DROP COLUMN limited_item_fields;
-- Undo migration 375 (the library's own fields on purchases).
DROP TABLE purchase_field_values;
DROP TABLE purchase_field_options;
DROP TABLE purchase_fields;
-- Undo migration 374 (the mistakes the public reports; the choice's column goes with
-- `catalog_settings` below).
DROP TABLE record_reports;
-- Undo migration 373 (what the desks did while the server was out).
DROP TABLE offline_lines;
DROP TABLE offline_files;
-- Undo migration 372 (the reports on a schedule).
DROP TABLE report_scheduled_results;
DROP TABLE report_schedules;
-- Undo migration 371 (the first day of the week; the accounts' column goes with
-- `staff_preferences` below).
ALTER TABLE staff_settings DROP COLUMN first_weekday;
-- Undo migration 370 (holds on several titles or Items in one step).
ALTER TABLE circulation_settings DROP COLUMN several_items;
ALTER TABLE circulation_settings DROP COLUMN several_titles;
-- Undo migration 369 (what the library tells search engines, whose columns go with
-- `appearance` below).
-- Undo migration 368 (the documents of purchases).
DROP TABLE purchase_files;
-- Undo migration 367 (its column goes with `catalog_settings` below).
DROP TRIGGER harvest_items_changed;
-- Undo migration 366 (the reports that answer by address).
DROP TABLE report_answers;
DROP TABLE report_keys;
DROP TABLE report_addresses;
-- Undo migration 365 (the Works with no Instance, in an index of their own).
DROP TRIGGER lone_work_contributor_renamed;
DROP TRIGGER lone_work_contributor_removed;
DROP TRIGGER lone_work_contributor_changed;
DROP TRIGGER lone_work_contributor_added;
DROP TRIGGER lone_work_instance_moved;
DROP TRIGGER lone_work_last_instance;
DROP TRIGGER lone_work_first_instance;
DROP TRIGGER lone_work_removed;
DROP TRIGGER lone_work_retitled;
DROP TRIGGER lone_work_stored;
DROP TABLE lone_work_changes;
-- Undo migration 364 (which modules the library switched). The view stands empty until the
-- migration makes it again: the triggers that read it must find one.
DROP VIEW IF EXISTS opac_hidden_instances;
DROP TABLE IF EXISTS module_settings;
CREATE VIEW opac_hidden_instances (id) AS SELECT NULL WHERE 0;
-- Undo migration 363 (the choices about holds at the desk).
ALTER TABLE circulation_settings DROP COLUMN print_slip_when_set_aside;
ALTER TABLE circulation_settings DROP COLUMN pass_expired_hold_on;
ALTER TABLE holds DROP COLUMN passed_on;
ALTER TABLE circulation_settings DROP COLUMN allow_hold_policy_override;
-- Undo migration 362 (whether accounts start with the sounds of the desk).
ALTER TABLE staff_settings DROP COLUMN desk_sounds;
-- Undo migration 361 (the permission to see the patrons of other branches).
DELETE FROM staff_permissions WHERE permission = 'see_other_branch_patrons';
DELETE FROM staff_profile_permissions WHERE permission = 'see_other_branch_patrons';
-- Undo migration 360 (the reports on the manager's page).
DROP TABLE report_pins;
-- Undo migration 359 (the results of reports that are kept).
DROP TABLE report_result_patrons;
DROP TABLE report_result_lines;
DROP TABLE report_results;
ALTER TABLE circulation_settings DROP COLUMN kept_patron_reports;
ALTER TABLE circulation_settings DROP COLUMN kept_reports;
-- Undo migration 358 (what an Item has when its loan is not renewed).
DROP TABLE items_without_renewal;
-- Undo migration 357 (whether a hold filled at a terminal waits for the staff).
ALTER TABLE circulation_settings DROP COLUMN terminal_holds_wait;
-- Undo migration 356 (where an Item is kept once it passes the desk).
DROP TABLE items_in_passing;
DROP TABLE shelf_rules;
-- Undo migration 355 (the closed OPAC: its column goes with `opac_account_settings`, and
-- the rebuilt `contents` is dropped, below).
-- Undo migration 354 (the language and the sound of the staff accounts, whose columns go
-- with `staff_preferences` below).
-- Undo migration 353 (its place goes with `contents` and its column with `catalog_settings`
-- below).
-- Undo migration 352 (the statuses whose Items fill no hold).
DROP TABLE statuses_without_holds;
-- Undo migration 351 (where a hold is picked up and its note).
ALTER TABLE circulation_settings DROP COLUMN patron_notes;
ALTER TABLE holds DROP COLUMN note;
ALTER TABLE patron_categories DROP COLUMN shelf_pickup_allowed;
ALTER TABLE circulation_settings DROP COLUMN pickup_where_on_shelf;
-- Undo migration 350 (the column models of the baskets' spreadsheets).
DROP TABLE order_sheet_models;
-- Undo migration 349 (the groups of the reports of the institution; its columns go with
-- the reports below).
DROP TABLE report_groups;
-- Undo migration 348 (the terms marked as noise).
DROP TABLE missed_search_noise;
-- Undo migration 347 (the desk exceptions and the sign-ins to the OPAC).
DROP TABLE opac_sign_ins;
DROP TABLE desk_exceptions;
-- Undo migration 346 (how each staff account sees each list).
DROP TABLE staff_list_hidden_columns;
DROP TABLE staff_list_views;
-- Undo migration 345 (what each account saw of what changed).
DROP TRIGGER staff_account_starts_at_version;
DROP TABLE staff_changes_seen;
-- Undo migration 344 (the choices about an ended enrolment and about renewals).
ALTER TABLE circulation_settings DROP COLUMN renew_when_fine_is_paid;
ALTER TABLE circulation_settings DROP COLUMN staff_set_automatic_renewal;
ALTER TABLE circulation_settings DROP COLUMN expired_patron_may_not;
ALTER TABLE circulation_settings DROP COLUMN credits_lower_renewal_debt;
-- Undo migration 343 (what the public searched for and did not find).
DROP TABLE missed_searches;
-- Undo migration 342 (the sets offered for harvest).
DROP TABLE oai_sets_read;
DROP TABLE oai_set_records;
DROP TABLE oai_sets;
-- Undo migration 341 (one column: `author_table_versions` is dropped below).
-- Undo migration 340 (what each version of the installation had).
DROP TABLE release_entries;
DROP TABLE release_photographs;
-- Undo migration 339 (the days of a hold).
ALTER TABLE circulation_settings DROP COLUMN later_day;
ALTER TABLE circulation_settings DROP COLUMN patrons_choose_later_day;
ALTER TABLE circulation_settings DROP COLUMN required_days;
ALTER TABLE circulation_settings DROP COLUMN count_days_ahead;
ALTER TABLE circulation_settings DROP COLUMN later_day_blocks_renewal;
ALTER TABLE holds DROP COLUMN starts_on;
ALTER TABLE circulation_settings DROP COLUMN default_end;
ALTER TABLE circulation_settings DROP COLUMN default_end_after;
ALTER TABLE circulation_settings DROP COLUMN default_end_unit;
ALTER TABLE holds DROP COLUMN wanted_until;
-- Undo migration 338 (each renewal of a loan).
DROP TABLE loan_renewals;
-- Undo migration 337 (the statements that a patron owes nothing; the columns of their choices
-- go with `circulation_settings` below).
DROP TABLE patron_discharges;
-- Undo migration 336 (the interface preferences of the staff accounts).
DROP TABLE staff_preferences;
-- Undo migration 335 (how dates, times and amounts are written, whose columns go with
-- `appearance` below).
-- Undo migration 334 (the pickup branch a hold starts with).
ALTER TABLE circulation_settings DROP COLUMN default_pickup;
-- Undo migration 333 (the status an Item gets at the desk).
DROP TABLE desk_status_rules;
-- Undo migration 332 (what a circulation policy says of its lost Items).
DROP TABLE policy_loss_charges;
-- Undo migration 331 (the spine labels to replace).
DROP TABLE spine_labels;
-- Undo migration 330 (which servers records are copied from may be on the library's own network).
DROP TABLE source_server_own_network;
-- Undo migration 329 (its columns go with `circulation_settings` below).
-- Undo migration 328 (the numbers of the imports).
DROP TABLE import_batch_made;
DROP TABLE import_batch_rows;
DROP TABLE import_batches;
DROP INDEX statements_of_named;
DROP INDEX import_identities_by_instance;
DROP INDEX item_origins_by_item;
-- Undo migration 327 (the language of the notices).
DROP TABLE notice_short_text_translations;
DROP TABLE notice_text_translations;
ALTER TABLE patrons DROP COLUMN notice_language;
-- Undo migration 326 (the changes refused by a full write queue).
DROP TABLE write_refusals;
-- Undo migration 325 (the choices about held Items, sign-ins, long overdues and scanned barcodes).
ALTER TABLE circulation_settings DROP COLUMN barcode_filter;
ALTER TABLE patron_categories DROP COLUMN long_overdue_spared;
ALTER TABLE staff_settings DROP COLUMN session_minutes;
ALTER TABLE staff_settings DROP COLUMN wrong_passwords_before_wait;
ALTER TABLE circulation_settings DROP COLUMN allow_held_item_checkout;
-- Undo migration 324 (`subscription_batch_rows`; the domain goes with `operation_batches`).
DROP TABLE subscription_batch_rows;
-- Undo migration 323 (its columns go with `circulation_settings` below).
-- Undo migration 322 (the enrolment fee; its choice goes with `circulation_settings` below).
ALTER TABLE patron_batch_rows DROP COLUMN fee_id;
-- Undo migration 321 (the call numbers the library keeps).
DROP TABLE kept_call_numbers;
-- Undo migration 320 (the templates of changes). The rows of the batches stay as they are:
-- the next statements drop them.
DROP TABLE change_templates;
-- Undo migration 319 (the texts of the contents in other languages).
DROP TABLE content_translations;
-- Undo migration 318 (how the servers records are copied from have been answering).
DROP TABLE source_server_days;
DROP TABLE source_server_health;
-- Undo migration 317 (the choices about closed days, overdue restrictions, renewals and withdrawing).
ALTER TABLE circulation_settings DROP COLUMN block_withdrawing_when;
ALTER TABLE circulation_settings DROP COLUMN renew_when_copies_fill_holds;
ALTER TABLE circulation_settings DROP COLUMN overdue_restriction_end;
ALTER TABLE circulation_settings DROP COLUMN debt_blocks_automatic_renewal;
ALTER TABLE circulation_settings DROP COLUMN expire_holds_on_closed_days;
ALTER TABLE circulation_settings DROP COLUMN pickup_skips_closed_days;
-- Undo migration 316 (the batches of call numbers).
DROP TABLE call_batch_rows;
DROP TABLE call_batches;
-- Undo migration 315 (its columns go with `circulation_settings` below).
-- Undo migration 314 (the permission of the tasks).
DELETE FROM staff_permissions WHERE permission = 'tasks';
DELETE FROM staff_profile_permissions WHERE permission = 'tasks';
-- Undo migration 313 (the languages of the OPAC, whose columns go with `appearance` below).
-- Undo migration 312 (the message of a renewed enrolment). The rebuilt tables stay: run again,
-- it gives the same ones.
-- Undo migration 311 (the choices about staff accounts).
DROP TABLE staff_settings;
-- Undo migration 310 (the second copy of a title, holds filled at check-in and what may be held).
ALTER TABLE circulation_settings DROP COLUMN holds_on_damaged_items;
ALTER TABLE circulation_settings DROP COLUMN holds_on_own_loans;
ALTER TABLE circulation_settings DROP COLUMN fill_holds_at_checkin;
ALTER TABLE circulation_settings DROP COLUMN allow_several_copies;
-- Undo migration 309 (the lost Items).
DROP INDEX IF EXISTS items_lost;
-- Undo migration 308 (the history of the server's tasks).
DROP TABLE task_runs;
-- Undo migration 307 (what enters without a purchase).
DROP TRIGGER gift_notes_erased;
DROP TABLE item_sources;
DROP TABLE gift_titles;
DROP TABLE gift_entries;
-- Undo migration 306 (the change of category by age).
ALTER TABLE circulation_settings DROP COLUMN category_change_by_age;
-- Undo migration 305 (the channel of a hold).
DROP INDEX IF EXISTS ended_holds_by_instance;
ALTER TABLE ended_holds DROP COLUMN channel;
ALTER TABLE holds DROP COLUMN channel;
-- Undo migration 304 (the choices about the money of a lost Item and about credits).
ALTER TABLE circulation_settings DROP COLUMN auto_use_credits;
ALTER TABLE circulation_settings DROP COLUMN paid_lost_refund_days;
ALTER TABLE circulation_settings DROP COLUMN lost_refund_days;
ALTER TABLE circulation_settings DROP COLUMN forgive_lost_item_fine;
ALTER TABLE circulation_settings DROP COLUMN charge_lost_items;
-- Undo migration 303 (the choices about the patron's account in the OPAC).
DROP TABLE opac_account_settings;
-- Undo migration 302 (the ages of the patron categories).
DROP INDEX patrons_by_category_and_birth;
ALTER TABLE patron_categories DROP COLUMN next_category_id;
ALTER TABLE patron_categories DROP COLUMN age_from;
ALTER TABLE patron_categories DROP COLUMN age_to;
-- Undo migration 301 (the donors and the permission `gifts`).
DROP TABLE donors;
DELETE FROM staff_permissions WHERE permission = 'gifts';
DELETE FROM staff_profile_permissions WHERE permission = 'gifts';
-- Undo migration 300 (what undoes a merge of authorities).
DROP TABLE authority_merge_works;
DROP TABLE authority_merge_undo;
-- Undo migration 299 (the login of the servers records are copied from).
DROP TABLE source_server_logins;
-- Undo migration 298 (the claims; its choices go with `circulation_settings` below).
DROP TABLE return_claims;
-- Undo migration 297 (the batches of records).
DROP TABLE record_batch_rows;
DROP TABLE record_batches;
-- Undo migration 296 (records told apart).
DROP TABLE records_apart;
-- Undo migration 295 (the renewal by the patron).
ALTER TABLE patron_categories DROP COLUMN self_renewal;
ALTER TABLE patron_categories DROP COLUMN self_renewal_before;
ALTER TABLE patron_categories DROP COLUMN self_renewal_after;
ALTER TABLE patron_categories DROP COLUMN self_renewal_debt;
ALTER TABLE patron_categories DROP COLUMN self_renewal_questions;
ALTER TABLE patron_categories DROP COLUMN self_renewal_refusal;
-- Undo migration 294 (what arrived of what a staff member ordered).
DROP TABLE order_arrivals;
-- Undo migration 293 (its columns go with `circulation_settings` and `notice_suggestions`
-- below).
-- Undo migration 292 (the rows of the block matrix).
ALTER TABLE circulation_settings DROP COLUMN auto_return_checked_out;
ALTER TABLE circulation_settings DROP COLUMN restriction_blocks_renewing;
ALTER TABLE circulation_settings DROP COLUMN overdues_block_checkout;
ALTER TABLE circulation_settings DROP COLUMN block_lost_returns;
ALTER TABLE circulation_settings DROP COLUMN block_withdrawn_returns;
ALTER TABLE circulation_settings DROP COLUMN lost_item_checkout;
ALTER TABLE circulation_settings DROP COLUMN allow_not_for_loan_override;
ALTER TABLE circulation_settings DROP COLUMN allow_too_many_override;
-- Undo migration 291 (its column goes with `catalog_settings` below).
-- Undo migration 290 (the loan, enrolment and hold choices that elzevir.toml could already set).
ALTER TABLE circulation_settings DROP COLUMN total_holds_limit;
ALTER TABLE circulation_settings DROP COLUMN expire_waiting_holds;
ALTER TABLE circulation_settings DROP COLUMN patrons_suspend_holds;
ALTER TABLE circulation_settings DROP COLUMN enrolment_renewal_base;
ALTER TABLE circulation_settings DROP COLUMN record_local_use;
ALTER TABLE circulation_settings DROP COLUMN on_site_checkouts;
ALTER TABLE circulation_settings DROP COLUMN patrons_control_automatic_renewal;
ALTER TABLE circulation_settings DROP COLUMN automatic_renewal_notices;
ALTER TABLE circulation_settings DROP COLUMN automatic_renewal_base;
ALTER TABLE circulation_settings DROP COLUMN renewal_base;
-- Undo migration 289 (its column goes with `circulation_settings` below).
-- Undo migration 288 (`patron_batch_rows`).
DROP TABLE patron_batch_rows;
-- Undo migration 287 (the loans by the day they were made).
DROP INDEX IF EXISTS returned_loans_by_issue_day;
DROP INDEX IF EXISTS loans_by_issue_day;
-- Undo migration 286 (why a rule restricted a patron).
ALTER TABLE patron_restrictions DROP COLUMN origin;
-- Undo migration 285 (the choice to require a payment method).
ALTER TABLE circulation_settings DROP COLUMN require_payment_method;
-- Undo migration 284 (the methods payments are received in).
DROP TABLE IF EXISTS patron_payment_methods;
ALTER TABLE account_lines DROP COLUMN payment_method;
-- Undo migration 283 (its column goes with `circulation_settings` below).
-- Undo migration 282 (its other column goes with `circulation_settings` below).
ALTER TABLE patrons DROP COLUMN password_set_by_staff;
-- Undo migration 281 (the permissions to discount and to refund a charge).
DELETE FROM staff_permissions WHERE permission IN ('discount', 'refund');
DELETE FROM staff_profile_permissions WHERE permission IN ('discount', 'refund');
-- Undo migration 280 (the permission to post manual charges and credits).
DELETE FROM staff_permissions WHERE permission = 'manual_charges';
DELETE FROM staff_profile_permissions WHERE permission = 'manual_charges';
-- Undo migration 279 (its columns go with `patron_erasure_requests` and
-- `circulation_settings` below).
DROP TABLE patron_policy_answers;
-- Undo migration 278 (its choice goes with `circulation_settings` below).
ALTER TABLE patrons DROP COLUMN second_email;
-- Undo migration 277 (its choice goes with `circulation_settings` below).
DROP TRIGGER patron_names_changed;
DROP VIEW patron_name_words;
-- The other triggers name the view, and SQLite reads them when a column goes.
CREATE VIEW patron_name_words AS SELECT id AS patron_id, surname AS name, '' AS fields FROM patrons;
ALTER TABLE patrons DROP COLUMN preferred_name;
-- Undo migration 276 (its columns go with `circulation_settings` below).
-- Undo migration 275 (the inventory sessions at the shelf).
DROP TABLE inventory_readings;
DROP TABLE inventory_sessions;
-- Undo migration 274 (what the library expects of a record).
DROP TABLE IF EXISTS record_defaults;
DROP TABLE IF EXISTS instances_to_catalog;
DROP TABLE IF EXISTS quality_misses;
DROP TABLE IF EXISTS quality_rules;
DROP TABLE IF EXISTS quality_settings;
-- Undo migration 273 (questions about patrons; its column goes with `ai_center` below).
-- Undo migration 272. The kind of a failed notice in `patron_restrictions` rebuilds the table:
-- run again, it gives the same one. Its columns go with `circulation_settings` below.
DROP TABLE notice_loan_notes;
DROP TABLE loan_notes;
-- Undo migration 271 (its columns go with `circulation_settings` below).
-- Undo migration 270 (its column goes with `circulation_settings` below).
-- Undo migration 269 (its columns go with `circulation_settings` below).
-- Undo migration 268 (batches and merges of records).
DROP TABLE record_merges;
DROP TABLE operation_batches;
-- Undo migration 267 (the list of servers records are copied from).
DROP TABLE source_server_entry;
DROP TABLE source_server_marks;
DROP TABLE source_server_fields;
DROP TABLE source_servers;
DELETE FROM staff_permissions WHERE permission = 'catalog_servers';
DELETE FROM staff_profile_permissions WHERE permission = 'catalog_servers';
-- Undo migration 266 (restrictions placed by the staff).
DROP TABLE IF EXISTS restriction_types;
DROP TABLE IF EXISTS patron_restrictions_new;
CREATE TABLE patron_restrictions_new (
    id         INTEGER PRIMARY KEY,
    patron_id  INTEGER NOT NULL REFERENCES patrons (id),
    kind       TEXT NOT NULL CHECK (kind IN ('SUSPENSION', 'OVERDUES')),
    expires    TEXT,
    created_at TEXT NOT NULL
);
INSERT INTO patron_restrictions_new
    SELECT id, patron_id, kind, expires, created_at FROM patron_restrictions
    WHERE kind <> 'MANUAL';
DROP TABLE patron_restrictions;
ALTER TABLE patron_restrictions_new RENAME TO patron_restrictions;
CREATE UNIQUE INDEX patron_restrictions_one_per_kind ON patron_restrictions (patron_id, kind);
-- Undo migration 265 (the identifiers a library gives to an authority or takes from it).
DROP TABLE authority_withdrawn_identifiers;
DROP TABLE agent_own_identifiers;
DROP TABLE subject_own_identifiers;
-- Undo migration 264 (the permission to choose the due date).
DELETE FROM staff_permissions WHERE permission = 'choose_due_date';
DELETE FROM staff_profile_permissions WHERE permission = 'choose_due_date';
-- Undo migration 263 (where the new Items of a branch start).
DROP TABLE IF EXISTS branch_new_item_places;
-- Undo migration 262 (its column goes with `circulation_settings` below).
-- Undo migration 261 (the words staff find a patron by).
DROP TRIGGER IF EXISTS patron_names_added;
DROP TRIGGER IF EXISTS patron_names_changed;
DROP TRIGGER IF EXISTS patron_names_removed;
DROP TRIGGER IF EXISTS patron_names_value_added;
DROP TRIGGER IF EXISTS patron_names_value_removed;
DROP TRIGGER IF EXISTS patron_names_value_changed;
DROP TRIGGER IF EXISTS patron_names_option_renamed;
DROP TRIGGER IF EXISTS patron_names_field_changed;
DROP VIEW IF EXISTS patron_name_words;
DROP TABLE IF EXISTS patron_names;
-- Undo migration 260 (its columns go with `circulation_settings` below).
DROP TABLE notice_placed_holds;
-- Undo migration 259 (`koha_external_id_type`; its audit entries are data only).
DROP TABLE koha_external_id_type;
DROP INDEX patrons_by_external_id;
ALTER TABLE patrons DROP COLUMN external_id;
-- Undo migration 258 (`opening_hours`).
DROP TABLE opening_hours;
-- Undo migration 257 (the AI key of each person; its column goes with `ai_center`).
DROP TABLE ai_own_keys;
-- Undo migration 256 (each account's own navigation).
DROP TABLE staff_hub_order;
DROP TABLE staff_pins;
DROP TABLE staff_navigation;
-- Undo migration 255 (the search-only terms of authorities).
DROP TABLE agent_search_terms;
DROP TABLE subject_search_terms;
-- Undo migration 254 (the privacy policy; its column goes with `circulation_settings`).
DELETE FROM staff_permissions WHERE permission = 'privacy_policy';
DELETE FROM staff_profile_permissions WHERE permission = 'privacy_policy';
-- Undo migration 253 (the last save of each block).
DROP TRIGGER last_saves_hub_deleted;
DROP TRIGGER last_saves_work_deleted;
DROP TRIGGER last_saves_instance_deleted;
DROP TRIGGER last_saves_item_deleted;
DROP TABLE last_saves;
DROP TRIGGER last_renamings_agent_deleted;
DROP TRIGGER last_renamings_subject_deleted;
DROP TABLE last_renamings;
DROP INDEX deleted_hubs_by_deletion;
DROP INDEX deleted_works_by_deletion;
DROP INDEX deleted_instances_by_deletion;
DROP INDEX deleted_items_by_deletion;
-- Undo migration 252 (its columns go with `circulation_settings` below).
-- Undo migration 251 (the rules that hide copies from the public).
DROP TRIGGER IF EXISTS opac_rules_item_changed;
DROP TRIGGER IF EXISTS opac_rules_item_added;
DROP TRIGGER IF EXISTS opac_rules_item_moved;
DROP TRIGGER IF EXISTS opac_rules_item_removed;
DROP TRIGGER IF EXISTS opac_rules_item_removing;
DROP TRIGGER IF EXISTS opac_rules_deposit_changed;
DROP TRIGGER IF EXISTS opac_rules_branch_removed;
DROP TRIGGER IF EXISTS opac_rules_sublocation_removed;
DROP TRIGGER IF EXISTS opac_rules_collection_removed;
DROP TRIGGER IF EXISTS opac_rules_policy_removed;
DROP VIEW IF EXISTS opac_hidden_instances;
DROP VIEW IF EXISTS opac_hidden_items;
DROP TABLE IF EXISTS opac_copy_changes;
DROP TABLE IF EXISTS opac_record_changes;
DROP TABLE IF EXISTS opac_settings;
DROP TABLE IF EXISTS opac_exempt_categories;
DROP TABLE IF EXISTS opac_item_rules;
-- Undo migration 250 (the AI Center).
DROP TABLE ai_center;
-- Undo migration 249 (the name of the form a payment came from).
DROP INDEX IF EXISTS account_lines_by_send;
ALTER TABLE account_lines DROP COLUMN send_id;
-- Undo migration 248 (its columns go with `circulation_settings` below).
DROP TABLE notice_payment_lines;
DROP TABLE notice_payments;
-- Undo migration 247 (its column goes with `circulation_settings` below).
-- Undo migration 246 (patrons' requests to erase their data).
DROP TABLE patron_erasure_requests;
-- Undo migration 245 (the index of the linking entries).
DROP TABLE work_link_keys;
DROP TABLE instance_link_keys;
-- Undo migration 244 (the reach of a staff account).
DROP TABLE IF EXISTS staff_reach_branches;
DROP TABLE IF EXISTS staff_reach;
-- Undo migration 243 (titles in order without their article).
DROP INDEX hubs_by_title;
ALTER TABLE hubs DROP COLUMN title_key;
ALTER TABLE hubs DROP COLUMN nonsort;
ALTER TABLE instances DROP COLUMN nonsort;
ALTER TABLE works DROP COLUMN nonsort;
-- Undo migration 242 (`patron_messages`).
DROP TABLE patron_messages;
-- Undo migration 241 (what the notice of a cancelled hold says).
DROP TABLE notice_cancelled_holds;
-- Migration 240 (the linking entries) has nothing to undo: run again, it adds only what is missing.
-- Undo migration 239 (data only: `appearance` is dropped below).
-- Undo migration 238 (the split of the administration permission): the broad permission
-- goes back to whoever holds any of its parts.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'administration' FROM staff_permissions
    WHERE permission IN
        ('system', 'circulation_policy', 'money_policy', 'notices_policy', 'catalog_policy',
         'opac_appearance');
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'administration' FROM staff_profile_permissions
    WHERE permission IN
        ('system', 'circulation_policy', 'money_policy', 'notices_policy', 'catalog_policy',
         'opac_appearance');
DELETE FROM staff_permissions WHERE permission IN
    ('system', 'circulation_policy', 'money_policy', 'notices_policy', 'catalog_policy',
         'opac_appearance');
DELETE FROM staff_profile_permissions WHERE permission IN
    ('system', 'circulation_policy', 'money_policy', 'notices_policy', 'catalog_policy',
         'opac_appearance');
-- Undo migration 237 (the patrons' requests to cancel a waiting hold).
DROP TABLE hold_cancellation_requests;
-- Undo migration 236 (the rebuilt notices, texts and preferences are dropped or rebuilt
-- again below; its choice goes with `circulation_settings`).
DELETE FROM notices WHERE kind = 'MEMBERSHIP_EXPIRY';
ALTER TABLE notices DROP COLUMN expires;
ALTER TABLE patron_categories DROP COLUMN tell_enrolment_end;
DROP INDEX patrons_by_expiry;
-- Undo migration 235 (its columns go with `appearance` below).
-- Undo migration 234 (the bin of the catalog, with its permission; the retention columns
-- go with `catalog_settings` below).
DROP TABLE deleted_instance_files;
DROP TABLE deleted_works;
DROP TABLE deleted_hubs;
DROP INDEX deleted_items_by_instance;
ALTER TABLE deleted_items DROP COLUMN image;
ALTER TABLE deleted_items DROP COLUMN audit_seq;
ALTER TABLE deleted_items DROP COLUMN purged_at;
ALTER TABLE deleted_instances DROP COLUMN image;
ALTER TABLE deleted_instances DROP COLUMN audit_seq;
ALTER TABLE deleted_instances DROP COLUMN was_hidden;
ALTER TABLE deleted_instances DROP COLUMN purged_at;
DELETE FROM staff_permissions WHERE permission = 'delete_records';
DELETE FROM staff_profile_permissions WHERE permission = 'delete_records';
-- Undo migration 233 (the split of the patrons permission): the broad permission goes
-- back to whoever holds any of its parts.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'patrons' FROM staff_permissions
    WHERE permission IN
        ('see_patrons', 'edit_patrons', 'merge_patrons', 'anonymize_patrons', 'patron_privacy');
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'patrons' FROM staff_profile_permissions
    WHERE permission IN
        ('see_patrons', 'edit_patrons', 'merge_patrons', 'anonymize_patrons', 'patron_privacy');
DELETE FROM staff_permissions WHERE permission IN
    ('see_patrons', 'edit_patrons', 'merge_patrons', 'anonymize_patrons', 'patron_privacy');
DELETE FROM staff_profile_permissions WHERE permission IN
    ('see_patrons', 'edit_patrons', 'merge_patrons', 'anonymize_patrons', 'patron_privacy');
-- Undo migration 232 (the split of the circulation and fines permissions): each broad
-- permission goes back to whoever holds any of its parts.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'circulation' FROM staff_permissions
    WHERE permission IN ('operate_desk', 'manage_restrictions', 'circulation_back_office');
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'fines' FROM staff_permissions
    WHERE permission IN ('receive_payments', 'write_off');
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'circulation' FROM staff_profile_permissions
    WHERE permission IN ('operate_desk', 'manage_restrictions', 'circulation_back_office');
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'fines' FROM staff_profile_permissions
    WHERE permission IN ('receive_payments', 'write_off');
DELETE FROM staff_permissions WHERE permission IN
    ('operate_desk', 'manage_restrictions', 'circulation_back_office', 'receive_payments', 'write_off');
DELETE FROM staff_profile_permissions WHERE permission IN
    ('operate_desk', 'manage_restrictions', 'circulation_back_office', 'receive_payments', 'write_off');
-- Undo migration 231 (its columns go with `circulation_settings` below).
-- Undo migration 229 (its column goes with `circulation_settings` below).
-- Undo migration 228 (Studio runs index).
DROP INDEX audit_report_runs;
-- Undo migration 227 (author tables).
DROP TABLE author_table_events;
DROP TABLE author_table_versions;
-- Undo migrations 226 (its columns go with `circulation_settings` below), 225 (`desk_exception_reasons`, with its permission), 224 (its columns go with `circulation_settings` below), 223 (`report_shares`), 222 (`report_categories`), 221 (`circulation_settings`), 220 (`report_favorites`), 219 (shelf index), 218 (call number profiles), 217 (its two indexes), 216 (data only), 215 (data only), 214 and 213 (`koha_keys` is dropped below), 212 (`order_line_subscriptions`), 211 (invoice index triggers use IF NOT EXISTS), 210 (`basket_groups` and `basket_group_baskets`, with its permission), 209 (`order_line_receipts`), 208 (Work link kinds), 207 (order line index triggers use IF NOT EXISTS), 206 (Work link index), 205 (`order_line_transfers`), 204 (nothing to undo: migrating again rebuilds `notice_texts`), 203 (its permission), 202 (its permission), 201 (`invoice_adjustments` and `adjustment_reasons`), 200 (`order_line_claims`, with its permission), 199 (`invoices`, with its permissions), 198 (`order_cancel_reasons` and `order_line_cancellations`), 197 (`basket_order_mails`; migrating again rebuilds `notice_texts`), 196 (`import_source_rows` and `import_activities`), 195 (`order_line_items`), 194 (`contents` is dropped below), 193 (`order_line_suggestions`), 192 (`routing_lists` and `routing_list_patrons`, with its permission), 191 (`order_lines`), 190 (`baskets` and `basket_users`, with their permissions), 189 (`koha_keys` is dropped below), 187 (`capture_settings`), 186 (`vendor_contracts`, with its permission), 185 (`payment_methods`), 184 (`vendor_purchasing`, `vendor_payment_methods`, `vendor_other_names` and `vendor_contact_acquisitions`), 183 (`koha_keys` is dropped below), 182 (`subscription_renewals`, with its permissions), 180 (`card_batches`, `card_batch_entries` and `card_print_defaults`), 179 (`koha_keys` is dropped below), 178 (`catalog_settings`), 177 (`notice_serial_issues`; the rebuilt notices and texts are dropped or rebuilt again below), 176 (`due_notice_preferences` is dropped below), 175 (`card_designs` and `card_printed_fields`), 174 (`print_images`), 173 (`serial_alerts`; its column goes with `subscriptions` below), 172 (`koha_keys` is dropped below), 170 (its columns go with `appearance` below), 169 (its triggers go with `covers` and `cover_links` below), 168 (its columns go with `subscription_history` and `subscriptions` below), 167 (`label_batches`), 166, 165 and 163 (`koha_keys` is dropped below), 162 (`record_list_invitations`), 161 (`record_list_sharees`), 160 (nothing to undo: migrating again rebuilds `notice_texts`), 159 (with its permission; its columns go with `serial_issues` below), 158 (`koha_keys` is dropped below), 157 (data only), 156 (with its permission), 155 (with its permission), 154 (`koha_keys` is dropped below), 153, 152 (with its permission), 151, 150, 149, 148, 147 (`koha_keys` is dropped below), 146, 145 (`contents` is dropped below), 144 (with its permission; `serial_issues` is dropped below), 143, 142 (with its permissions), 141 (`koha_keys` is dropped below), 140, 139 (with its permissions), 138, 137, 136 (`koha_keys` is dropped below), 135, 133 (with its permissions), 132 (`notice_suggestions`; the rebuilt notices and texts are dropped or rebuilt again below), 131, 130 (data only), 129 (`contents` is dropped below), 127 (`koha_keys` is dropped below), 126 (its column and index are undone first), 125, 124 (`contents` is dropped below), 123 (`covers` is dropped below), 122, 121 (its columns go with their tables), 120 (with its permissions), 119 and 118 (`contents` is dropped below), 117 (with its permissions), 116, 115, 114 and 110 (`koha_keys` is dropped below), 113, 112 (`contents` is dropped below), 111, 109, 108 (with its permissions), 107, 106, 105, 104, 102, 101, 100, 99, 98, 97, 95, 92, 91 (data only), 90, 89, 88, 87, 85, 84, 83, 82 and 81 (their rebuilt tables are dropped below or rebuilt again), then 73, 72, 70, 69, 68, 67, 66, 65 and 64, then 63 and 62, for fixtures that reconstruct an older catalog schema.
DROP TABLE desk_exception_reasons;
DELETE FROM staff_permissions WHERE permission = 'desk_exception';
DELETE FROM staff_profile_permissions WHERE permission = 'desk_exception';
DROP TABLE report_shares;
DROP TABLE report_categories;
DROP TABLE circulation_settings;
DROP TABLE report_favorites;
DROP INDEX items_by_shelf_mark;
DROP INDEX loans_by_due;
DROP INDEX holds_by_item;
DROP TABLE call_number_profiles;
DROP TABLE order_line_receipts;
DROP INDEX work_relations_by_kind;
DROP INDEX work_relations_by_related;
CREATE INDEX work_relations_by_related ON work_relations(related_work_id);
DROP TABLE import_source_rows;
DROP TABLE import_activities;
DROP TABLE routing_list_patrons;
DROP TABLE routing_lists;
DELETE FROM staff_permissions WHERE permission = 'routing_lists';
DELETE FROM staff_profile_permissions WHERE permission = 'routing_lists';
DROP TABLE capture_settings;
DROP TABLE catalog_settings;
DROP TABLE card_print_defaults;
DROP TABLE card_batch_entries;
DROP TABLE card_batches;
DROP TABLE card_printed_fields;
DROP TABLE card_designs;
DROP TABLE print_images;
DROP TABLE label_print_defaults;
DROP TABLE label_batch_entries;
DROP TABLE label_batches;
DROP TABLE label_designs;
DROP TABLE subscription_renewals;
DELETE FROM staff_permissions WHERE permission IN ('renew_subscriptions', 'check_expiry');
DELETE FROM staff_profile_permissions WHERE permission IN ('renew_subscriptions', 'check_expiry');
DELETE FROM staff_permissions WHERE permission = 'claim_issues';
DELETE FROM staff_profile_permissions WHERE permission = 'claim_issues';
DROP TABLE print_sheets;
DROP TABLE printer_adjustments;
DELETE FROM staff_permissions WHERE permission = 'labels_and_cards';
DELETE FROM staff_profile_permissions WHERE permission = 'labels_and_cards';
DROP TABLE record_list_invitations; DROP TABLE record_list_sharees;
DROP TABLE record_list_entries;
DROP TABLE record_lists;
DELETE FROM staff_permissions WHERE permission = 'public_lists';
DELETE FROM staff_profile_permissions WHERE permission = 'public_lists';
DROP TABLE order_line_subscriptions;
DROP TABLE order_line_transfers;
DELETE FROM staff_permissions WHERE permission = 'merge_invoices';
DELETE FROM staff_profile_permissions WHERE permission = 'merge_invoices';
DROP TABLE adjustment_reasons;
DROP TABLE invoice_adjustments;
DELETE FROM staff_permissions WHERE permission = 'receive';
DELETE FROM staff_profile_permissions WHERE permission = 'receive';
DROP TABLE order_line_claims;
DROP TABLE invoices;
DELETE FROM staff_permissions WHERE permission IN ('invoices', 'reopen_invoices', 'delete_invoices');
DELETE FROM staff_profile_permissions WHERE permission IN ('invoices', 'reopen_invoices', 'delete_invoices');
DROP TABLE order_line_cancellations;
DROP TABLE basket_group_baskets;
DROP TABLE basket_groups;
DELETE FROM staff_permissions WHERE permission = 'basket_groups';
DELETE FROM staff_profile_permissions WHERE permission = 'basket_groups';
DROP TABLE order_cancel_reasons;
DROP TABLE basket_order_mails;
DROP TABLE order_line_items;
DROP TABLE order_line_suggestions;
DROP TABLE order_lines;
DROP TABLE basket_users;
DROP TABLE baskets;
DELETE FROM staff_permissions WHERE permission IN ('orders', 'all_orders');
DELETE FROM staff_profile_permissions WHERE permission IN ('orders', 'all_orders');
DROP TABLE vendor_contracts;
DELETE FROM staff_permissions WHERE permission = 'contracts';
DELETE FROM staff_profile_permissions WHERE permission = 'contracts';
DROP TABLE payment_methods;
DROP TABLE vendor_contact_acquisitions;
DROP TABLE vendor_other_names;
DROP TABLE vendor_payment_methods;
DROP TABLE vendor_purchasing;
DROP TABLE subscription_vendors;
DROP TABLE vendor_contacts;
DROP TABLE vendors;
DELETE FROM staff_permissions WHERE permission = 'vendors';
DELETE FROM staff_profile_permissions WHERE permission = 'vendors';
DROP TABLE suggestion_costs;
DROP TABLE instance_parts;
DROP TABLE part_keys;
DROP TABLE instance_hosts;
DROP TABLE host_keys;
DROP TABLE control_numbers;
DROP TABLE fund_users; DROP TABLE funds; DROP TABLE budgets;
DELETE FROM staff_permissions WHERE permission IN ('budgets', 'funds', 'all_funds');
DROP TABLE koha_currencies;
DROP TABLE currencies;
DELETE FROM staff_permissions WHERE permission = 'currencies';
DROP TABLE saved_searches;
DROP TRIGGER authority_index_agent_added; DROP TRIGGER authority_index_agent_renamed; DROP TRIGGER authority_index_agent_removed; DROP TRIGGER authority_index_subject_added; DROP TRIGGER authority_index_subject_renamed; DROP TRIGGER authority_index_subject_removed; DROP TRIGGER authority_index_agent_variant_added; DROP TRIGGER authority_index_agent_variant_changed; DROP TRIGGER authority_index_agent_variant_removed; DROP TRIGGER authority_index_subject_variant_added; DROP TRIGGER authority_index_subject_variant_changed; DROP TRIGGER authority_index_subject_variant_removed; DROP TRIGGER authority_index_record_variant_added; DROP TRIGGER authority_index_record_variant_changed; DROP TRIGGER authority_index_record_variant_removed; DROP TRIGGER authority_index_record_moved; DROP TRIGGER authority_index_contribution_added; DROP TRIGGER authority_index_contribution_changed; DROP TRIGGER authority_index_contribution_removed; DROP TRIGGER authority_index_work_subject_added; DROP TRIGGER authority_index_work_subject_changed; DROP TRIGGER authority_index_work_subject_removed; DROP TABLE authority_changes;
DROP TABLE authority_distinct;
DROP TABLE authority_merges;
DROP TABLE subject_variants;
DROP TABLE agent_variants;
DROP INDEX subjects_identity;
ALTER TABLE subjects DROP COLUMN uncontrolled;
CREATE UNIQUE INDEX subjects_identity ON subjects(kind,heading,coalesce(thesaurus,0),subdivisions,identity);
DROP TRIGGER availability_loan_added;
DROP TRIGGER availability_loan_removed;
DROP TRIGGER availability_status_changed;
DROP TRIGGER availability_item_moved;
DROP TRIGGER availability_hold_added;
DROP TRIGGER availability_hold_changed;
DROP TRIGGER availability_hold_removed;
DROP TRIGGER availability_transfer_added;
DROP TRIGGER availability_transfer_changed;
DROP TRIGGER availability_transfer_removed;
DROP TABLE notice_serial_issues;
DROP TABLE notice_suggestions;
DROP TABLE availability_changes;
DROP TABLE suggestion_reasons;
DROP TABLE suggestions;
DELETE FROM staff_permissions WHERE permission = 'purchase_suggestions';
DELETE FROM staff_profile_permissions WHERE permission = 'purchase_suggestions';
DROP TABLE serial_items;
DROP TABLE subscription_policies;
DROP TABLE subscription_history;
DELETE FROM staff_permissions WHERE permission = 'receive_issues';
DELETE FROM staff_profile_permissions WHERE permission = 'receive_issues';
DROP TABLE serial_issues;
DROP TABLE subscription_irregular;
DROP TABLE serial_alerts;
DROP TABLE subscriptions;
DELETE FROM staff_permissions WHERE permission IN ('create_subscriptions', 'edit_subscriptions', 'delete_subscriptions');
DELETE FROM staff_profile_permissions WHERE permission IN ('create_subscriptions', 'edit_subscriptions', 'delete_subscriptions');
DROP TABLE serial_pattern_counters;
DROP TABLE serial_patterns;
DROP TABLE serial_frequencies;
DELETE FROM staff_permissions WHERE permission = 'serial_settings';
DELETE FROM staff_profile_permissions WHERE permission = 'serial_settings';
DROP TABLE cover_searches;
DROP TABLE cover_links;
DROP TABLE cover_lookups;
DROP TABLE covers;
DROP TABLE appearance;
DROP TABLE content_images;
DROP TABLE import_catalog_cursors; DROP TABLE content_versions;
DROP TABLE page_former_slugs;
DROP TABLE contents;
DELETE FROM staff_permissions WHERE permission = 'news_and_pages';
DROP TABLE patron_detail_requests;
DROP TABLE patron_former_cards;
DROP TABLE patron_registration_requests;
DROP TABLE patron_password_recovery;
DROP TABLE capture_confirmations;
DROP TABLE capture_institution;
DROP TABLE disabled_staff;
DROP TABLE staff_profile_members;
DROP TABLE staff_profile_permissions;
DROP TABLE staff_profiles;
DROP TABLE transfer_limits;
DROP TABLE local_uses;
DROP INDEX ended_holds_by_patron;
DROP TABLE hold_cancellation_reasons;
ALTER TABLE ended_holds DROP COLUMN cancellation_reason;
ALTER TABLE account_lines DROP COLUMN note;
ALTER TABLE notice_items DROP COLUMN renewal;
ALTER TABLE loans DROP COLUMN auto_renew;
ALTER TABLE loans DROP COLUMN auto_renew_result;
ALTER TABLE patrons DROP COLUMN auto_renew;
ALTER TABLE patrons DROP COLUMN guarantor_sees_checkouts;
ALTER TABLE patrons DROP COLUMN guarantor_sees_fines;
ALTER TABLE patron_categories DROP COLUMN guarantees_limit;
ALTER TABLE patron_categories DROP COLUMN family_limit;
DROP TABLE patron_guarantors;
DROP TABLE patron_relationships;
ALTER TABLE patron_categories DROP COLUMN guarantee;
ALTER TABLE patron_categories DROP COLUMN may_guarantee;
DROP TABLE telegram_offset;
DROP TABLE telegram_links;
DROP TABLE notice_short_texts;
ALTER TABLE patrons DROP COLUMN mobile_number;
DROP TABLE due_notice_preferences;
DROP TABLE movement_receipts;
DROP INDEX returned_loans_by_item;
ALTER TABLE returned_loans DROP COLUMN renewed_at;
DROP TABLE IF EXISTS authority_evidence;
DROP TABLE IF EXISTS authority_identifiers;
DROP TABLE IF EXISTS authority_variants;
DROP TABLE IF EXISTS authority_relations;
DROP TABLE IF EXISTS authority_sources;
DROP TABLE IF EXISTS authority_nodes;
DROP TABLE IF EXISTS authority_documents;
DROP TRIGGER IF EXISTS forget_patron_origins;
DROP TABLE IF EXISTS patron_origins;
ALTER TABLE returned_loans DROP COLUMN loan_id;
DROP TABLE item_status_names;
ALTER TABLE items DROP COLUMN withdrawn_on;
ALTER TABLE items DROP COLUMN damaged_on;
ALTER TABLE items DROP COLUMN lost_on;
DROP TABLE patron_field_values;
DROP TABLE patron_field_options;
DROP TABLE patron_fields;
ALTER TABLE holds DROP COLUMN suspended_until;
ALTER TABLE holds DROP COLUMN suspended;
ALTER TABLE patrons DROP COLUMN last_issued_on;
ALTER TABLE returned_loans DROP COLUMN category_id;
ALTER TABLE items DROP COLUMN last_seen;
ALTER TABLE patrons DROP COLUMN anonymized_at;
DROP TABLE koha_keys;
DROP TRIGGER instance_datestamp_added;
DROP TRIGGER instance_datestamp_changed;
DROP TABLE instance_datestamps;
DROP TRIGGER repo_instance_retained;
DROP TABLE repo_versions;
DROP TABLE repo_files;
DROP TABLE repo_objects;
DROP TABLE repo_collection_members;
DROP TABLE repo_collections;
DROP TABLE repo_deposits;
-- SPDX-License-Identifier: GPL-3.0-or-later
UPDATE contributions SET agent_id = (SELECT min(b.id) FROM agents a JOIN agents b ON b.heading=a.heading AND b.kind=a.kind WHERE a.id=contributions.agent_id);
DELETE FROM agents WHERE id NOT IN (SELECT min(id) FROM agents GROUP BY kind,heading);
UPDATE work_subjects SET subject_id=(SELECT min(b.id) FROM subjects a JOIN subjects b ON a.kind=b.kind AND a.heading=b.heading AND a.thesaurus IS b.thesaurus AND a.subdivisions=b.subdivisions WHERE a.id=work_subjects.subject_id);
DELETE FROM subjects WHERE id NOT IN (SELECT min(id) FROM subjects GROUP BY kind,heading,thesaurus,subdivisions);
DROP TABLE instance_origins;
DROP TABLE original_records;
DROP TABLE item_origins;
DROP TABLE item_issues;
DROP TABLE note_visibility;
DROP TABLE import_identities;
