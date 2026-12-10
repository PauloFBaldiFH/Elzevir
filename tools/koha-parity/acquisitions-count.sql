-- SPDX-License-Identifier: GPL-3.0-or-later
-- Task 11.0 of doc 03: how a Koha library uses acquisitions and purchase suggestions,
-- in aggregate figures only. Run it read-only against a copy of production:
--
--     sudo koha-mysql <instance> < tools/koha-parity/acquisitions-count.sql
--
-- Every query returns counts, sums of counts, or preference values. None returns a name,
-- an address, a note, a title, a vendor, a fund code or any other row content, so the
-- output can be pasted into the repository. Fund and vendor codes stay out on purpose:
-- they are local codes that never enter Elzevir's core (CLAUDE.md, architectural
-- boundary).

-- 1. Preferences that change acquisitions behavior.
SELECT variable, value
FROM systempreferences
WHERE variable IN (
    'suggestion', 'AnonSuggestions', 'OPACViewOthersSuggestions',
    'MaxOpenSuggestions', 'MaxTotalSuggestions', 'NumberOfSuggestionDays',
    'OPACSuggestionMandatoryFields', 'OPACSuggestionUnwantedFields',
    'OPACSuggestionAutoFill', 'suggestionPatronCategoryExceptions',
    'EmailPurchaseSuggestions', 'PurgeSuggestionsOlderThan',
    'PlaceHoldsOnOrdersFromSuggestions', 'FallbackToSMSIfNoEmail',
    'AcqCreateItem', 'AcqWarnOnDuplicateInvoice', 'AcqItemSetSubfieldsWhenReceived',
    'AcqItemSetSubfieldsWhenReceiptIsCancelled', 'AcqEnableFiles', 'AcqViewBaskets',
    'BasketConfirmations', 'CalculateFundValuesIncludingTax', 'OrderPriceRounding',
    'TaxRates', 'CurrencyFormat', 'MarcFieldsToOrder', 'MarcItemFieldsToOrder',
    'ClaimsBccCopy', 'RenewSerialAddsSuggestion', 'CancelOrdersInClosedBaskets',
    'UseACQFrameworkForBiblioRecords'
)
ORDER BY variable;

-- 2. Currencies: how many, how many active or archived, and whether an ISO code is set.
SELECT COUNT(*) AS currencies,
       SUM(active = 1) AS active,
       SUM(archived = 1) AS archived,
       SUM(isocode IS NOT NULL AND isocode <> '') AS with_iso_code
FROM currency;

-- 3. Vendors and their contacts.
SELECT COUNT(*) AS vendors,
       SUM(active = 1) AS active,
       SUM(listincgst = 1) AS list_prices_include_tax,
       SUM(invoiceincgst = 1) AS invoice_prices_include_tax,
       SUM(tax_rate IS NOT NULL AND tax_rate > 0) AS with_tax_rate,
       SUM(discount IS NOT NULL AND discount > 0) AS with_discount,
       SUM(deliverytime IS NOT NULL AND deliverytime > 0) AS with_delivery_time,
       COUNT(DISTINCT listprice) AS distinct_list_currencies,
       COUNT(DISTINCT invoiceprice) AS distinct_invoice_currencies
FROM aqbooksellers;

SELECT COUNT(*) AS contacts,
       COUNT(DISTINCT booksellerid) AS vendors_with_contacts,
       SUM(email IS NOT NULL AND email <> '') AS with_email,
       SUM(orderacquisition = 1) AS for_orders,
       SUM(claimacquisition = 1) AS for_acquisition_claims,
       SUM(claimissues = 1) AS for_serial_claims
FROM aqcontacts;

SELECT (SELECT COUNT(*) FROM aqbookseller_aliases) AS aliases,
       (SELECT COUNT(*) FROM aqcontract) AS contracts,
       (SELECT COUNT(*) FROM aqbookseller_interfaces) AS interfaces,
       (SELECT COUNT(*) FROM aqbookseller_issues) AS vendor_issues;

-- 4. Budgets and the fund tree.
SELECT COUNT(*) AS budgets,
       SUM(budget_period_active = 1) AS active,
       SUM(budget_period_locked = 1) AS locked,
       MIN(budget_period_startdate) AS earliest_start,
       MAX(budget_period_enddate) AS latest_end
FROM aqbudgetperiods;

SELECT COUNT(*) AS funds,
       SUM(budget_parent_id IS NULL) AS top_level,
       SUM(budget_owner_id IS NOT NULL) AS with_owner,
       SUM(budget_encumb > 0 OR budget_expend > 0) AS with_warning_threshold,
       COUNT(DISTINCT budget_branchcode) AS distinct_branches
FROM aqbudgets;

-- Depth of the fund tree: funds by how many ancestors they have (up to five levels).
SELECT CASE
           WHEN f.budget_parent_id IS NULL THEN 1
           WHEN p1.budget_parent_id IS NULL THEN 2
           WHEN p2.budget_parent_id IS NULL THEN 3
           WHEN p3.budget_parent_id IS NULL THEN 4
           ELSE 5
       END AS depth,
       COUNT(*) AS funds
FROM aqbudgets f
LEFT JOIN aqbudgets p1 ON p1.budget_id = f.budget_parent_id
LEFT JOIN aqbudgets p2 ON p2.budget_id = p1.budget_parent_id
LEFT JOIN aqbudgets p3 ON p3.budget_id = p2.budget_parent_id
GROUP BY depth
ORDER BY depth;

SELECT (SELECT COUNT(*) FROM aqbudgetborrowers) AS fund_users,
       (SELECT COUNT(*) FROM aqbudgets_planning) AS planning_rows;

-- 5. Baskets by state and by when Items are created.
SELECT CASE WHEN closedate IS NULL THEN 'open' ELSE 'closed' END AS state,
       is_standing,
       COALESCE(create_items, 'preference') AS create_items,
       basketgroupid IS NOT NULL AS grouped,
       COUNT(*) AS baskets
FROM aqbasket
GROUP BY state, is_standing, create_items, grouped
ORDER BY state, is_standing, create_items, grouped;

SELECT COUNT(*) AS basket_groups, SUM(closed = 1) AS closed FROM aqbasketgroups;

-- 6. Order lines by status, and what they link to.
SELECT orderstatus,
       COUNT(*) AS order_lines,
       SUM(quantity) AS copies,
       SUM(subscriptionid IS NOT NULL) AS for_subscriptions,
       SUM(ordernumber <> parent_ordernumber) AS split_by_partial_receipt,
       SUM(currency IS NOT NULL AND currency <> '') AS with_currency,
       SUM(discount IS NOT NULL AND discount > 0) AS with_discount,
       SUM(tax_rate_on_ordering IS NOT NULL AND tax_rate_on_ordering > 0) AS with_tax,
       SUM(uncertainprice = 1) AS uncertain_price,
       MIN(YEAR(entrydate)) AS first_year,
       MAX(YEAR(entrydate)) AS last_year
FROM aqorders
GROUP BY orderstatus
ORDER BY orderstatus;

SELECT (SELECT COUNT(*) FROM aqorders_items) AS order_items,
       (SELECT COUNT(*) FROM aqorders_claims) AS claims,
       (SELECT COUNT(*) FROM aqorders_transfers) AS transfers,
       (SELECT COUNT(*) FROM aqorder_users) AS order_users;

-- 7. Invoices.
SELECT CASE WHEN closedate IS NULL THEN 'open' ELSE 'closed' END AS state,
       COUNT(*) AS invoices,
       SUM(shipmentcost IS NOT NULL AND shipmentcost <> 0) AS with_shipping
FROM aqinvoices
GROUP BY state;

SELECT COUNT(*) AS adjustments,
       SUM(encumber_open = 1) AS encumber_while_open,
       SUM(budget_id IS NOT NULL) AS charged_to_fund
FROM aqinvoice_adjustments;

-- 8. Purchase suggestions by status and year, and what they carry.
SELECT STATUS AS status,
       YEAR(suggesteddate) AS suggested_year,
       COUNT(*) AS suggestions,
       SUM(archived = 1) AS archived,
       SUM(suggestedby IS NULL) AS without_patron,
       SUM(biblionumber IS NOT NULL) AS linked_to_record,
       SUM(budgetid IS NOT NULL) AS with_fund,
       SUM(price IS NOT NULL AND price <> 0) AS with_price,
       SUM(reason IS NOT NULL AND reason <> '') AS with_reason,
       SUM(managedby IS NOT NULL) AS with_manager
FROM suggestions
GROUP BY STATUS, YEAR(suggesteddate)
ORDER BY STATUS, suggested_year;

-- 9. Registries and notice templates that acquisitions use.
SELECT category, COUNT(*) AS values_defined
FROM authorised_values
WHERE category IN ('SUGGEST', 'OPAC_SUG', 'SUGGEST_STATUS', 'SUGGEST_FORMAT',
                   'ORDER_CANCELLATION_REASON', 'ADJ_REASON', 'VENDOR_TYPE',
                   'VENDOR_PAYMENT_METHOD', 'Asort1', 'Asort2')
GROUP BY category
ORDER BY category;

SELECT module, code, message_transport_type, COUNT(*) AS templates
FROM letter
WHERE module IN ('suggestions', 'orderacquisition', 'claimacquisition')
GROUP BY module, code, message_transport_type
ORDER BY module, code, message_transport_type;

-- 10. Staff who hold acquisitions or suggestions permissions, by sub-permission.
SELECT p.code, COUNT(DISTINCT u.borrowernumber) AS staff
FROM user_permissions u
JOIN permissions p ON p.module_bit = u.module_bit AND p.code = u.code
WHERE u.module_bit IN (11, 12)
GROUP BY p.code
ORDER BY p.code;

SELECT SUM(flags & 1 = 1) AS superlibrarians,
       SUM((flags >> 11) & 1 = 1) AS whole_acquisition_flag,
       SUM((flags >> 12) & 1 = 1) AS whole_suggestions_flag
FROM borrowers
WHERE flags IS NOT NULL AND flags > 0;
