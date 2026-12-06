-- SPDX-License-Identifier: GPL-3.0-or-later
--
-- Task 10.0 (doc 03, Phase 10): aggregate count of serials use in a Koha database.
--
-- Run on the machine that holds the database, read only:
--
--     sudo koha-mysql INSTANCE < tools/koha-parity/serials-count.sql > serials-count.tsv
--
-- Every line is a count or a rule. No line names a patron, a staff member, a vendor or a
-- record: titles, names, e-mail addresses, notes and identifiers are never selected. The
-- only library text printed is the numbering pattern's method (for example
-- "Vol. {X}, No. {Y}"), which the prediction parity of task 10.2 needs.
-- Each section starts with a label in its first column, so the output can be read as
-- tab-separated lines.

-- Subscriptions: open or closed, and how their length is counted.
SELECT 'subscriptions' AS section,
       COUNT(*) AS total,
       SUM(closed = 0) AS open,
       SUM(closed = 1) AS closed,
       SUM(closed = 0 AND enddate IS NOT NULL AND enddate < CURDATE()) AS open_past_end_date,
       SUM(numberlength > 0) AS length_in_issues,
       SUM(weeklength > 0) AS length_in_weeks,
       SUM(monthlength > 0) AS length_in_months,
       SUM(COALESCE(numberlength, 0) = 0 AND COALESCE(weeklength, 0) = 0
           AND COALESCE(monthlength, 0) = 0) AS no_length
FROM subscription;

-- Subscription options that change prediction, receiving or display.
SELECT 'subscription_options' AS section,
       SUM(irregularity IS NOT NULL AND irregularity <> '') AS with_irregularities,
       SUM(skip_serialseq = 1) AS skip_serialseq,
       SUM(manualhistory = 1) AS manual_history,
       SUM(serialsadditems = 1) AS adds_items,
       SUM(graceperiod > 0) AS with_grace_period,
       SUM(locale IS NOT NULL AND locale <> '') AS with_locale,
       SUM(published_on_template IS NOT NULL AND published_on_template <> '') AS with_published_on_template,
       SUM(letter IS NOT NULL AND letter <> '') AS with_new_issue_notice,
       SUM(aqbooksellerid IS NOT NULL) AS with_vendor,
       SUM(aqbudgetid IS NOT NULL AND aqbudgetid <> 0) AS with_fund,
       SUM(previousitemtype IS NOT NULL AND previousitemtype <> '') AS with_previous_item_type,
       SUM(reneweddate IS NOT NULL) AS renewed_at_least_once
FROM subscription;

-- Grace periods in use, in days.
SELECT 'grace_period_days' AS section, graceperiod, COUNT(*) AS subscriptions
FROM subscription
GROUP BY graceperiod
ORDER BY graceperiod;

-- Subscription languages (locale) in use.
SELECT 'subscription_locale' AS section, COALESCE(NULLIF(locale, ''), '(none)') AS locale,
       COUNT(*) AS subscriptions
FROM subscription
GROUP BY 2
ORDER BY 2;

-- Issues by status (1 expected, 2 arrived, 3 late, 4 and 41 to 44 missing, 5 not issued,
-- 7 claimed, 8 stopped).
SELECT 'issues_by_status' AS section, status, COUNT(*) AS issues
FROM serial
GROUP BY status
ORDER BY status;

-- Subscriptions with more than one expected issue, which Koha's model does not expect.
SELECT 'subscriptions_with_several_expected' AS section, COUNT(*) AS subscriptions
FROM (SELECT subscriptionid FROM serial WHERE status = 1
      GROUP BY subscriptionid HAVING COUNT(*) > 1) AS several;

-- Issues with Items, and Items per issue.
SELECT 'issues_with_items' AS section,
       COUNT(DISTINCT serialid) AS issues,
       COUNT(*) AS items
FROM serialitems;

-- Claims: issues claimed at least once, and the most claims on one issue.
SELECT 'claims' AS section,
       SUM(claims_count > 0) AS issues_claimed,
       COALESCE(SUM(claims_count), 0) AS claims_sent,
       COALESCE(MAX(claims_count), 0) AS most_claims_on_one_issue
FROM serial;

-- Issue dates entered as free text.
SELECT 'issues_with_published_text' AS section, COUNT(*) AS issues
FROM serial
WHERE publisheddatetext IS NOT NULL AND publisheddatetext <> '';

-- Frequencies: each rule, and how many subscriptions use it.
SELECT 'frequencies' AS section, f.id, COALESCE(f.unit, '(irregular)') AS unit,
       f.unitsperissue, f.issuesperunit, COUNT(s.subscriptionid) AS subscriptions
FROM subscription_frequencies f
LEFT JOIN subscription s ON s.periodicity = f.id
GROUP BY f.id, f.unit, f.unitsperissue, f.issuesperunit
ORDER BY f.id;

SELECT 'subscriptions_without_frequency' AS section, COUNT(*) AS subscriptions
FROM subscription
WHERE periodicity IS NULL;

-- Numbering patterns: each rule, and how many subscriptions use it.
SELECT 'numbering_patterns' AS section, p.id, p.numberingmethod,
       p.add1, p.every1, p.whenmorethan1, p.setto1, COALESCE(p.numbering1, '') AS numbering1,
       p.add2, p.every2, p.whenmorethan2, p.setto2, COALESCE(p.numbering2, '') AS numbering2,
       p.add3, p.every3, p.whenmorethan3, p.setto3, COALESCE(p.numbering3, '') AS numbering3,
       COUNT(s.subscriptionid) AS subscriptions
FROM subscription_numberpatterns p
LEFT JOIN subscription s ON s.numberpattern = p.id
GROUP BY p.id
ORDER BY p.id;

SELECT 'subscriptions_without_numbering_pattern' AS section, COUNT(*) AS subscriptions
FROM subscription
WHERE numberpattern IS NULL;

-- History: kept by hand or computed, and how many carry notes.
SELECT 'history' AS section,
       COUNT(*) AS rows_total,
       SUM(recievedlist <> '') AS with_received_list,
       SUM(missinglist <> '') AS with_missing_list,
       SUM(opacnote IS NOT NULL AND opacnote <> '') AS with_opac_note,
       SUM(librariannote IS NOT NULL AND librariannote <> '') AS with_staff_note
FROM subscriptionhistory;

-- Routing lists: subscriptions with a list, and list sizes.
SELECT 'routing_lists' AS section,
       COUNT(*) AS lists,
       COALESCE(SUM(members), 0) AS members,
       COALESCE(MAX(members), 0) AS largest_list
FROM (SELECT subscriptionid, COUNT(*) AS members
      FROM subscriptionroutinglist GROUP BY subscriptionid) AS lists;

-- Patron requests to be told of new issues.
SELECT 'new_issue_alerts' AS section,
       COUNT(*) AS requests,
       COUNT(DISTINCT externalid) AS subscriptions
FROM alert;

-- Vendors linked to subscriptions, and their contacts for serial claims.
SELECT 'vendors' AS section,
       (SELECT COUNT(*) FROM aqbooksellers) AS vendors_total,
       (SELECT COUNT(DISTINCT aqbooksellerid) FROM subscription
         WHERE aqbooksellerid IS NOT NULL) AS vendors_with_subscriptions,
       (SELECT COUNT(*) FROM aqcontacts WHERE claimissues = 1) AS contacts_for_serial_claims,
       (SELECT COUNT(*) FROM aqcontacts WHERE serialsprimary = 1) AS primary_serials_contacts,
       (SELECT COUNT(DISTINCT booksellerid) FROM aqcontacts
         WHERE claimissues = 1 AND email IS NOT NULL AND email <> '') AS vendors_claimable_by_email;

-- Serials notices defined, by module and code.
SELECT 'notices' AS section, module, code, COUNT(*) AS templates
FROM letter
WHERE module IN ('serial', 'claimissues')
GROUP BY module, code
ORDER BY module, code;

-- Serials notices queued or sent.
SELECT 'notices_queued' AS section, letter_code, status, COUNT(*) AS messages
FROM message_queue
WHERE letter_code IN (SELECT code FROM letter WHERE module IN ('serial', 'claimissues'))
GROUP BY letter_code, status
ORDER BY letter_code, status;

-- Serials sub-permissions given to staff, and staff with the whole serials module.
SELECT 'serials_permissions' AS section, code, COUNT(*) AS staff
FROM user_permissions
WHERE module_bit = 15
GROUP BY code
ORDER BY code;

SELECT 'serials_module_flag' AS section, COUNT(*) AS staff
FROM borrowers
WHERE flags IS NOT NULL AND (flags & (1 << 15)) <> 0;

-- Additional fields defined for subscriptions.
SELECT 'subscription_additional_fields' AS section, COUNT(*) AS fields
FROM additional_fields
WHERE tablename = 'subscription';

-- Records flagged as serials, and records whose leader says serial.
SELECT 'serial_records' AS section,
       (SELECT COUNT(*) FROM biblio WHERE serial = 1) AS biblio_serial_flag,
       (SELECT COUNT(*) FROM biblio_metadata
         WHERE SUBSTRING(ExtractValue(metadata, '//leader'), 8, 1) = 's') AS leader_serial,
       (SELECT COUNT(DISTINCT biblionumber) FROM subscription) AS records_with_subscriptions;

-- Items with enumeration and chronology.
SELECT 'items_with_enumchron' AS section, COUNT(*) AS items
FROM items
WHERE enumchron IS NOT NULL AND enumchron <> '';

-- Serials preferences.
SELECT 'preference' AS section, variable, value
FROM systempreferences
WHERE variable IN ('RoutingSerials', 'RoutingListAddReserves', 'SubscriptionHistory',
                   'PreserveSerialNotes', 'makePreviousSerialAvailable',
                   'SubscriptionDuplicateDroppedInput', 'SerialsDefaultEmailAddress',
                   'SerialsDefaultReplyTo', 'OPACSerialIssueDisplayCount',
                   'StaffSerialIssueDisplayCount', 'SubscriptionLog',
                   'RenewSerialAddsSuggestion', 'opacSerialDefaultTab',
                   'SerialsSearchResultsLimit', 'IndependentBranches')
ORDER BY variable;
