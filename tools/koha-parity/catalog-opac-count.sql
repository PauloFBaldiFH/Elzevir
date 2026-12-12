-- SPDX-License-Identifier: GPL-3.0-or-later
--
-- Task 9.0 (doc 03, Phase 9): aggregate count of catalog and OPAC use in a Koha database.
--
-- Run on the machine that holds the database, read only:
--
--     sudo koha-mysql INSTANCE < tools/koha-parity/catalog-opac-count.sql > catalog-opac-count.tsv
--
-- Every line is a count, a setting or a code. No line names a patron, a staff member or a
-- record: titles, headings, list names, the text of news and pages, invitation keys and
-- identifiers are never selected. Branch codes are counted, never printed. The only library
-- text printed is the location of an HTML customization (for example "OpacNav"), which tells
-- where Elzevir must draw it, and the length of `OPACUserCSS` and `OPACUserJS`.
-- Each section starts with a label in its first column, so the output can be read as
-- tab-separated lines.
--
-- Splitting the `$9` values of a record uses MariaDB's Sequence engine (`seq_1_to_N`), which
-- every MariaDB that Koha supports has. Records with more than 400 `$9` values count only
-- their first 400 (the `authority_links_capped` line says how many records reached that).

-- Context: records and Items.
SELECT 'catalog' AS section,
       (SELECT COUNT(*) FROM biblio) AS records,
       (SELECT COUNT(*) FROM items) AS items,
       (SELECT COUNT(*) FROM biblio_metadata WHERE format = 'marcxml' AND `schema` = 'MARC21') AS marc21_records,
       (SELECT COUNT(*) FROM biblio_metadata WHERE format = 'marcxml' AND `schema` = 'UNIMARC') AS unimarc_records;

-- Task 9.1: news, pages and HTML customizations, with how many show today.
SELECT 'contents_by_category' AS section, category,
       COUNT(*) AS contents,
       SUM(published_on IS NULL OR published_on <= CURDATE()) AS published,
       SUM(published_on > CURDATE()) AS future,
       SUM(expirationdate IS NOT NULL AND expirationdate < CURDATE()) AS expired,
       SUM(number IS NOT NULL AND number <> 0) AS with_position,
       SUM(branchcode IS NULL OR branchcode = '') AS every_branch,
       SUM(branchcode IS NOT NULL AND branchcode <> '') AS one_branch,
       COUNT(DISTINCT NULLIF(branchcode, '')) AS branches_named
FROM additional_contents
GROUP BY category
ORDER BY category;

-- Where each content is drawn (the location of an HTML customization, or OPAC/staff for news).
SELECT 'contents_by_location' AS section, category, COALESCE(NULLIF(location, ''), '(none)') AS location,
       COUNT(*) AS contents,
       SUM((published_on IS NULL OR published_on <= CURDATE())
           AND (expirationdate IS NULL OR expirationdate >= CURDATE())) AS shown_today
FROM additional_contents
GROUP BY category, 3
ORDER BY category, 3;

-- Translations: one row per language of each content.
SELECT 'contents_by_language' AS section, c.category, l.lang,
       COUNT(*) AS translations,
       SUM(l.content IS NULL OR TRIM(l.content) = '') AS empty_text
FROM additional_contents c
JOIN additional_contents_localizations l ON l.additional_content_id = c.id
GROUP BY c.category, l.lang
ORDER BY c.category, l.lang;

-- What the HTML carries that the switch drops or must bring as an image (task 9.1, part d).
SELECT 'contents_markup' AS section, c.category,
       COUNT(*) AS translations,
       SUM(l.content LIKE '%<script%') AS with_script,
       SUM(l.content LIKE '%<iframe%' OR l.content LIKE '%<embed%' OR l.content LIKE '%<object%') AS with_frame,
       SUM(l.content LIKE '%<img%') AS with_image,
       SUM(l.content LIKE '%<img%src="http%' OR l.content LIKE '%<img%src=''http%'
           OR l.content LIKE '%<img%src="//%') AS with_outside_image,
       SUM(l.content LIKE '%opac-retrieve-file.pl%') AS with_uploaded_file,
       SUM(l.content LIKE '%style=%' OR l.content LIKE '%<style%') AS with_style,
       SUM(l.content LIKE '%<form%' OR l.content LIKE '%<input%') AS with_form,
       SUM(l.content LIKE '%opac-page.pl%' OR l.content LIKE '%opac-main.pl?news_id%') AS links_to_koha_pages
FROM additional_contents c
JOIN additional_contents_localizations l ON l.additional_content_id = c.id
GROUP BY c.category
ORDER BY c.category;

-- Task 9.2: local covers.
SELECT 'covers' AS section,
       COUNT(*) AS images,
       COUNT(DISTINCT biblionumber) AS records,
       SUM(itemnumber IS NOT NULL) AS on_an_item,
       MAX(per_record) AS most_on_one_record
FROM cover_images
JOIN (SELECT biblionumber AS b, COUNT(*) AS per_record FROM cover_images GROUP BY biblionumber) AS counted
  ON counted.b = cover_images.biblionumber;

SELECT 'covers_by_type' AS section, COALESCE(mimetype, '(none)') AS mimetype, COUNT(*) AS images
FROM cover_images
GROUP BY 2
ORDER BY 2;

-- Task 9.8: lists, public (1) and private (0).
SELECT 'lists_by_kind' AS section, public,
       COUNT(*) AS lists,
       SUM(entries = 0) AS empty,
       COALESCE(SUM(entries), 0) AS entries,
       COALESCE(MAX(entries), 0) AS most_entries,
       SUM(owner IS NULL) AS without_owner,
       COUNT(DISTINCT owner) AS owners,
       SUM(allow_change_from_others = 1) AS others_may_change,
       SUM(allow_change_from_staff = 1) AS staff_may_change,
       SUM(allow_change_from_permitted_staff = 1) AS permitted_staff_may_change
FROM (SELECT s.*, (SELECT COUNT(*) FROM virtualshelfcontents c WHERE c.shelfnumber = s.shelfnumber) AS entries
      FROM virtualshelves s) AS counted
GROUP BY public
ORDER BY public;

SELECT 'lists_by_sort' AS section, public, COALESCE(NULLIF(sortfield, ''), '(none)') AS sortfield, COUNT(*) AS lists
FROM virtualshelves
GROUP BY public, 3
ORDER BY public, 3;

-- Entries added by someone other than the list's owner, and entries of records now deleted.
SELECT 'list_entries' AS section,
       COUNT(*) AS entries,
       SUM(c.borrowernumber IS NOT NULL AND c.borrowernumber <> s.owner) AS added_by_another,
       SUM(c.borrowernumber IS NULL) AS added_by_nobody,
       SUM(b.biblionumber IS NULL) AS record_gone
FROM virtualshelfcontents c
JOIN virtualshelves s ON s.shelfnumber = c.shelfnumber
LEFT JOIN biblio b ON b.biblionumber = c.biblionumber;

-- Shares of private lists: accepted (a patron) or still an invitation (a key).
SELECT 'list_shares' AS section,
       COUNT(*) AS shares,
       SUM(borrowernumber IS NOT NULL) AS accepted,
       SUM(borrowernumber IS NULL AND invitekey IS NOT NULL) AS pending_invitations,
       COUNT(DISTINCT shelfnumber) AS lists_shared
FROM virtualshelfshares;

-- Task 9.4: authorities by type.
SELECT 'authorities_by_type' AS section, authtypecode,
       COUNT(*) AS authorities,
       SUM(heading IS NULL OR heading = '') AS without_heading
FROM auth_header
GROUP BY authtypecode
ORDER BY authtypecode;

-- Headings that repeat within a type: exactly, and ignoring case and accents (the
-- column's collation), as the duplicates worklist of task 9.4, part b, folds them.
SELECT 'authority_repeated_headings' AS section, authtypecode,
       COUNT(*) AS headings_repeated,
       COALESCE(SUM(copies), 0) AS authorities_in_them,
       COALESCE(MAX(copies), 0) AS most_copies
FROM (SELECT authtypecode, COUNT(*) AS copies FROM auth_header
      WHERE heading IS NOT NULL AND heading <> ''
      GROUP BY authtypecode, CAST(heading AS BINARY) HAVING COUNT(*) > 1) AS exact
GROUP BY authtypecode
ORDER BY authtypecode;

SELECT 'authority_repeated_headings_folded' AS section, authtypecode,
       COUNT(*) AS headings_repeated,
       COALESCE(SUM(copies), 0) AS authorities_in_them,
       COALESCE(MAX(copies), 0) AS most_copies
FROM (SELECT authtypecode, COUNT(*) AS copies FROM auth_header
      WHERE heading IS NOT NULL AND heading <> ''
      GROUP BY authtypecode, heading HAVING COUNT(*) > 1) AS folded
GROUP BY authtypecode
ORDER BY authtypecode;

-- Links from records to authorities by `$9` in the heading fields (100 to 899).
CREATE TEMPORARY TABLE elzevir_count_links AS
SELECT biblionumber,
       ExtractValue(metadata, '//datafield[@tag>=100 and @tag<900]/subfield[@code="9"]') AS nines
FROM biblio_metadata
WHERE format = 'marcxml';

CREATE TEMPORARY TABLE elzevir_count_link_values AS
SELECT l.biblionumber, SUBSTRING_INDEX(SUBSTRING_INDEX(l.nines, ' ', s.seq), ' ', -1) AS value
FROM elzevir_count_links l
JOIN seq_1_to_400 s
  ON s.seq <= 1 + LENGTH(l.nines) - LENGTH(REPLACE(l.nines, ' ', ''))
WHERE l.nines <> '';

SELECT 'authority_links' AS section,
       (SELECT COUNT(*) FROM elzevir_count_links WHERE nines <> '') AS records_with_a_9,
       COUNT(*) AS values_9,
       SUM(a.authid IS NOT NULL) AS naming_an_authority,
       SUM(a.authid IS NULL) AS naming_none,
       COUNT(DISTINCT a.authid) AS authorities_linked,
       COUNT(DISTINCT CASE WHEN a.authid IS NOT NULL THEN v.biblionumber END) AS records_linking
FROM elzevir_count_link_values v
LEFT JOIN auth_header a ON v.value REGEXP '^[0-9]+$' AND a.authid = CAST(v.value AS UNSIGNED);

SELECT 'authority_links_capped' AS section, COUNT(*) AS records
FROM elzevir_count_links
WHERE LENGTH(nines) - LENGTH(REPLACE(nines, ' ', '')) >= 400;

SELECT 'authorities_unused' AS section, authtypecode, COUNT(*) AS authorities
FROM auth_header a
WHERE NOT EXISTS (SELECT 1 FROM elzevir_count_link_values v
                  WHERE v.value REGEXP '^[0-9]+$' AND CAST(v.value AS UNSIGNED) = a.authid)
GROUP BY authtypecode
ORDER BY authtypecode;

DROP TEMPORARY TABLE elzevir_count_link_values;
DROP TEMPORARY TABLE elzevir_count_links;

-- Tasks 9.3 and 9.5: records with local subjects, index terms, a host or parts.
SELECT 'records_with_tags' AS section,
       SUM(ExtractValue(metadata, 'count(//datafield[@tag="773"])') > 0) AS with_773,
       SUM(ExtractValue(metadata, 'count(//datafield[@tag="773"]/subfield[@code="w"])') > 0) AS with_773_w,
       SUM(ExtractValue(metadata, 'count(//datafield[@tag="774"])') > 0) AS with_774,
       SUM(ExtractValue(metadata, 'count(//datafield[@tag="690"])') > 0) AS with_690,
       SUM(ExtractValue(metadata, 'count(//datafield[@tag="653"])') > 0) AS with_653
FROM biblio_metadata
WHERE format = 'marcxml' AND `schema` = 'MARC21';

-- Settings that the tasks read. Free text settings give only their length.
SELECT 'settings' AS section, variable, value
FROM systempreferences
WHERE variable IN ('LocalCoverImages', 'OPACLocalCoverImages', 'AllowMultipleCovers',
                   'OpenLibraryCovers', 'GoogleJackets', 'OPACAmazonCoverImages',
                   'AmazonCoverImages', 'virtualshelves', 'OpacAllowPublicListCreation',
                   'OpacAllowSharingPrivateLists', 'AuthorityMergeLimit', 'AuthorityMergeMode',
                   'AutoCreateAuthorities', 'LinkerModule', 'BiblioAddsAuthorities',
                   'UseControlNumber', 'ShowComponentRecords', 'MaxComponentRecords',
                   'EasyAnalyticalRecords', 'OPACISBD', 'ISBD')
ORDER BY variable;

SELECT 'settings_length' AS section, variable, CHAR_LENGTH(COALESCE(value, '')) AS characters
FROM systempreferences
WHERE variable IN ('OPACUserCSS', 'OPACUserJS', 'IntranetUserCSS', 'IntranetUserJS')
ORDER BY variable;
