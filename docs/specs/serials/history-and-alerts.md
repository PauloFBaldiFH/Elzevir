# Collection history and new-issue alerts

> Status: task 10.5 ([doc 03](../../architecture/03-reconstruction-strategy.md), Phase 10), approved by Paulo on 2026-12-06 (PR #536); this specification is proposed. Koha 26.05.05: `C4::Serials::GetSubscriptionHistoryFromSubscriptionId`, `ModSubscriptionHistory`, `NewSubscription` (the history row), `ModSerialStatus`, `NewIssue` and `DelIssue` (the lists under `manualhistory`), `GetLatestSerials`, `GetFullSubscriptionsFromBiblionumber`, `PrepareSerialsData`, `GetSubscriptionsFromBiblionumber`, `serials/subscription-history.pl`, `serials/subscription-detail.pl` (its "Summary" tab), `serials/viewalerts.pl`, `catalogue/detail.pl` and `opac/opac-detail.pl` (their subscriptions tab), `opac/opac-serial-issues.pl` (the simplified and full views), `opac/opac-alert-subscribe.pl`, `opac/opac-alert-subscriptions.pl`, `Koha::Subscription::subscribers`, `add_subscriber` and `remove_subscriber`, `Koha::Patron::alert_subscriptions`, `C4::Letters::SendAlerts` (type `issue`), the `subscriptionhistory` and `alert` tables, the letter `SERIAL_ALERT`, and the preferences `StaffSerialIssueDisplayCount`, `OPACSerialIssueDisplayCount`, `SubscriptionHistory` and `opacSerialDefaultTab`.
>
> Delivered in parts:
> - **10.5a, the history** (items 1 to 17):
>   - a1: the model, storage and staff screens (items 1 to 8);
>   - a2: the staff record and the OPAC (items 9 to 13);
>   - a3: the switch and Koha's preferences (items 14 and 15), then the proof on the oracle (items 16 and 17).
> - **10.5b, alerts** (items 18 to 31):
>   - b1: the requests, the OPAC and staff screens and privacy (items 18 to 25);
>   - b2: sending on arrival, the switch of `alert`, and the proof (items 26 to 31).
> - **10.5c, the boundary** (section 3, item 32): `852`/`866` and RDF, exported and imported back (Paulo's choice, 2026-12-11).

A subscription keeps a **history**: when it started and ended for the library, which issues came and which are missing, and a note for staff and one for the public. Koha keeps it in `subscriptionhistory`, one row per subscription. Receiving already writes the received and missing lists ([receiving](receiving.md), items 9 to 11). This task adds the rest of the history, shows it to staff and on the OPAC, and lets a patron ask to be told when a new issue arrives.

## 1. History (10.5a)

### The model (a1)

1. **What a history holds.** Each subscription has one history with:
   - a start date, which is the subscription's start date when the subscription is created (Koha's `NewSubscription` writes `histstartdate` from `startdate`);
   - an optional end date (`histenddate`; Koha never fills it by itself);
   - the received and missing lists of [receiving](receiving.md), item 9;
   - an optional note for staff (`librariannote`) and an optional note for the public (`opacnote`), each up to 2,000 characters, as the subscription's own notes ([subscriptions](subscriptions.md)).

   A subscription made before this task reads its history start as its start date. The end date may not come before the start date.
2. **Manual history.** A subscription may keep its history by hand (Koha's `manualhistory`, off by default). The subscription form has the box, and the subscription page says whether it is on.
3. **What manual history stops.** With manual history on, changing or deleting issues leaves both lists as they are (Koha's `ModSerialStatus` and `DelIssue` skip them).

   An issue added by staff that the subscription did not expect ([receiving](receiving.md), item 12) still adds its number to the lists, as Koha's `NewIssue` ignores `manualhistory`. This is kept for parity, so the lists match Koha's after the same steps.
4. **Editing the history.** Staff who may edit subscriptions (`edit_subscriptions`, Koha's `serials.edit_subscription`) edit the history on its own form: the two dates, the two lists and the two notes. A history someone else changed while the form was open, by hand or by an issue that arrived, is not saved over ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7).

   A leading `; ` is removed from each list and from the public note, as Koha's `ModSubscriptionHistory` does. Each list is kept up to 100,000 characters (Koha's `longtext` has no practical limit); a longer one is refused with the form kept as typed.

   The form is open whether manual history is on or off, as Koha's page is. With manual history off, the form says that receiving will keep adding to the lists.
5. **How many issues are shown.** Two settings in `elzevir.toml` say how many of the latest issues each view shows:
   - the choice `technical.serials.staff_issue_count` ([policy choices](../operations/policy-choices.md), item 130; `[serials] staff_issue_count` while nothing is saved), for the staff record;
   - the choice `technical.serials.opac_issue_count` (`[opac] serial_issue_count` while nothing is saved), for the OPAC record.

   Each is 3 by default (Koha's `StaffSerialIssueDisplayCount` and `OPACSerialIssueDisplayCount`) and may be 1 to 100. A subscription may set its own count for each view, 1 to 100, in its form (Koha's `staffdisplaycount` and `opacdisplaycount`); an empty field uses the setting.
6. **The latest issues** are the subscription's issues that arrived or are missing in any of the missing states, newest published date first, up to the count. An issue without a published date comes last. Koha: `GetLatestSerials`, whose `ORDER BY publisheddate DESC` also puts `NULL` last in MySQL.
7. **Storage.** One migration adds the two dates and the two notes to `subscription_history`, with the subscription's start date as the start of every history it holds, and adds to `subscriptions` the manual history flag and the two counts. A subscription with no history row yet (one that never received an issue) reads an empty history that starts on its start date; the row is written by the first change or edit, so the Koha switch of issues still finds no history to keep ([receiving](receiving.md), item 24).
8. **The staff screens.** The subscription page (`/equipe/periodicos/assinaturas/{id}`) gets a "History" block:
   - the history's dates, with "to: current" when there is no end date;
   - both lists in full;
   - both notes;
   - whether manual history is on;
   - for staff who may edit, a link to the history form (`/equipe/periodicos/assinaturas/{id}/historico`).

   A refused form keeps what was typed and says why.

### The staff record and the OPAC (a2)

9. **The staff record.** Elzevir's staff catalog has no Instance page: an Instance is a block of the catalog screen. For staff with the staff interface, an Instance block with subscriptions shows how many it has, and that count opens a "Subscriptions" dialog (`/equipe/acervo/instancia/{id}/assinaturas`), as the part count of a host opens its parts ([parts and host](../catalog/parts-and-host.md), item 20). The dialog stands for Koha's `catalogue/detail.pl` subscriptions tab. Each subscription shows:
   - its branch, shelving place and call number;
   - whether it is closed;
   - its staff note and the history's staff note;
   - the missing list;
   - the latest issues (item 6): number, published date and "published on" text, planned date, state and note;
   - a link to the subscription page.
10. **The OPAC record.** A record with subscriptions shows a "Subscriptions" section on the OPAC (Koha's `opac-detail.pl` tab). It says how many subscriptions the title has. Each subscription shows:
    - its branch, shelving place and call number;
    - "closed" when it is closed;
    - its public note;
    - "Subscription from {start} to {end}", or "to: current" without an end date;
    - the missing list;
    - the history's public note;
    - the latest issues, by item 6 with the OPAC's count: number, published date, "published on" text, planned date (Koha's "Received date"), state and the issue's note;
    - the alert button (item 20).

    The staff note, the history's staff note and the received list do not appear, as in Koha's tab. Issue states read in the OPAC's language with the same words as the staff list.
11. **All issues on the OPAC** (`/record/{id}/issues`, Koha's `opac-serial-issues.pl`, linked as "More details" under the section). The page has two parts, one above the other:
    - **The summary, per subscription** (Koha's simplified view): branch, shelving place, public note, the history dates as "The first subscription was started on …" and, with an end date, "The subscription ended on …", the received list as "Available issues", the missing list as "Unavailable issues", the history's public note as "Issues summary", and the alert button.
    - **Every issue by year** (Koha's full view): the years of the issues, newest first, each a section with its issues in Koha's order. That order is by year of the published date (or the planned date without one), then that date descending; issues without either date are left out, as Koha's `manage` group is dropped.

      Each row shows the published date, or the "published on" text when there is one; the branch; the shelving place; the note; the planned date ("Date received") only when the issue arrived; the number; the state; and which subscription, when the title has more than one.

      The newest year is open and the others are collapsed, using `<details>` with no script.
12. **The preference that picks a view** (`SubscriptionHistory`, simplified by default) has no equivalent, since the page shows both. `opacSerialDefaultTab` has none either: the OPAC record shows its sections one under the other, with no tabs. Both are recorded as "fixed" in `tools/sysprefs-triage.json`, with this reason.
13. **Visibility.** The OPAC shows the subscriptions of a record the OPAC shows ([OPAC visibility](../catalog/opac-visibility.md)). A record with no subscriptions shows no section and its issues page answers 404.

### The switch, Koha's preferences and the proof (a3)

14. **The switch** brings, with the history of [receiving](receiving.md), item 24.4, the history's dates and notes (`histstartdate`, `histenddate`, `opacnote`, `librariannote`) and the subscription's `manualhistory`, `staffdisplaycount` and `opacdisplaycount`.

    A note over 2,000 characters is cut and counted. A count of 0 or empty uses the setting, as Koha treats a false value. A count over 100 becomes 100 and is counted.

    The report stops listing these values as "not kept" ([subscriptions](subscriptions.md), item 26; [receiving](receiving.md), item 24.4).
15. **Koha's preferences.** `import-koha-prefs` maps `StaffSerialIssueDisplayCount` and `OPACSerialIssueDisplayCount` to the two settings of item 5 when each is a whole number from 1 to 100. Otherwise it reports the value in `koha_legacy`, as the other preferences do ([Koha preferences](../migration/koha-preferences.md)).
16. **The proof on the oracle.** A recorder in `tools/koha-parity/` creates fictional subscriptions in a transaction that is rolled back. Its steps:
    - one subscription with manual history and one without;
    - received, missing (each reason), not issued, late and deleted issues, plus an issue added by hand;
    - an edit of the history through `ModSubscriptionHistory`.

    It records, for each subscription: the history row, `GetLatestSerials` with counts 1, 3 and 50, and `PrepareSerialsData` over `GetFullSubscriptionsFromBiblionumber` (years and order). The replay test drives the same steps in Elzevir and compares the lists, the latest issues and the years with their order. The recorder restores every `AUTO_INCREMENT` it moved.

    **Result** (recorded on the oracle, Koha 26.05.05, 2026-12-12, with `tools/koha-parity/serials_history.pl`, in `crates/elzevir-store/tests/data/koha-serial-history-oracle.tsv`; replayed by `crates/elzevir-store/tests/serial_history_oracle.rs`). Two monthly subscriptions of one record, A kept by Koha and B by hand, are switched with their first expected issue and go through 22 submissions: arrived, late and later arrived without a published date, each missing reason, not issued, two issues added by hand (one with no date at all), deletions of a missing, a not-issued and an arrived issue, and one history edit each (a leading `; ` on a list and on the public note, an empty end date and notes). After every step both lists match Koha's, B's staying as typed. At the end the histories match, with Koha's empty notes read as none. The latest issues at counts 1, 3 and 50 match, issues with the same date in the order they were made and those without a date last. The issues by year match in years and order, ties across subscriptions by subscription; Koha's `manage` group (the issue with no date) is the one the OPAC leaves out. The expected issue always leaves with a published date in the steps, as Elzevir refuses one without it ([receiving](receiving.md), item 5.3), where Koha would make the next issue without dates.
17. If the oracle is unavailable when part a3 needs it, the work stops and Paulo is told, as the project's oracle rule says.

## 2. New-issue alerts (10.5b)

### The requests (b1)

18. **Which subscriptions offer alerts.** A subscription offers alerts when its form's box "Patrons may ask to be told of new issues" is on (off by default). Koha offers them when the subscription names a letter (`subscription.letter`, usually `SERIAL_ALERT`); Elzevir has one notice text for all subscriptions (item 27), so a box replaces the choice of letter.
19. **A request** ties one patron to one subscription, at most once (Koha's `alert` row whose `externalid` is the subscription; Koha 26.05's `add_subscriber` leaves `type` empty, older versions wrote `issue`). It records when it was made.

    Turning the box off keeps the requests, and they act again when it is turned back on. Koha likewise keeps `alert` rows when the letter is cleared, since `SendAlerts` is only skipped. Deleting the subscription deletes its requests.
20. **On the OPAC.** On the record's section (item 10) and the issues page (item 11), each subscription that offers alerts shows one of these:
    - for a signed-in patron without a request, "Tell me of new issues", which makes one after a confirmation page as Koha's;
    - for a patron with a request, "You will be told of new issues" and "Stop telling me";
    - for a visitor, "Sign in to be told of new issues".

    The request goes through a confirmation page in the account (`/conta/avisos-de-fasciculos/pedir?assinatura={id}`, Koha's `opac-alert-subscribe.pl`). A visitor signs in first and comes back to it, since the sign-in leads back only to a page under `/conta/` ([OPAC lists](../opac/lists.md), item 19). The forms carry the CSRF token, and after confirming or stopping the patron goes back to the record, its issues page or the account page they came from; any other way back leads to the account page, so the parameter cannot send the patron to another site. A page that shows a patron's own buttons is never kept by a cache. A closed subscription still offers alerts, as Koha's.
21. **In the patron's account** (`/conta/avisos-de-fasciculos`, Koha's `opac-alert-subscriptions.pl`). The page lists the patron's requests: the title, the branch, when the request was made, and a button to stop each.
22. **For staff.** The subscription page shows how many patrons asked for alerts, while it offers them or has requests. Staff with the patrons permission see them listed, each with name and card number linking to the patron, as Koha's `viewalerts.pl`.

    The patron's page shows their requests to staff with the patrons permission. Staff may remove one there, as a request the patron no longer wants. That is a command with an audit entry that names no patron data.
23. **Writes.** One command, `serial_alerts.change`, with three actions:
    - **Ask**: a patron for a subscription that offers alerts. A repeated request is no change; a subscription that does not offer them is refused.
    - **Stop**: by the patron, or by staff.
    - **Remove all of a patron's requests.**

    The OPAC's writes are the patron's own, recorded with the patron as actor as other OPAC writes are. The audit entry keeps the subscription and the action, not the patron's name.
24. **Privacy** ([LGPD](../circulation/lgpd.md)). Alert requests are personal data:
    - anonymizing a patron deletes their requests;
    - the patron's export carries them (title, branch and date);
    - merging patrons moves the requests of the merged patron to the one kept, without duplicates.

    Koha keeps `alert` rows on anonymization, since `anonymize` blanks columns of `borrowers` only, so this is a deviation recorded in section 4.
25. **Limits.** A patron may have at most 500 requests, refused beyond that. A blocked, expired or debarred patron may still ask, as Koha does not check, since a request lends nothing.

### Sending on arrival (b2)

26. **When.** An alert goes to every requesting patron when the subscription's **expected** issue becomes **arrived** through a change of the receiving form or the list. Two conditions apply:
    - the subscription offers alerts (item 18);
    - no other expected issue remains, since the alert is part of predicting the next one.

    This is Koha's place in `ModSerialStatus`: inside the block that creates the next expected issue, guarded by `status == ARRIVED && oldstatus != ARRIVED`.

    Which cases send, following Koha's code path (the replay of item 31 proves each):
    - an expected issue received as arrived sends;
    - "generate next" with a count of arrived issues sends once for each expected issue it marks arrived, since Koha's `cud-gennext` calls `ModSerialStatus` with state 2 ([receiving](receiving.md), item 15);
    - "generate next" that marks the expected issue late sends nothing;
    - a late, claimed or missing issue that later arrives sends nothing, since its old state is not expected;
    - an issue added by hand as arrived sends nothing, since Koha's `NewIssue` sends no alert.
27. **The text.** One notice text, "New serial issue" (`SERIAL_ALERT`), editable on the Notices screen like the others ([notices](../circulation/notices.md)). Its placeholders are `{name}`, `{library}`, `{title}`, `{issue}` (the number as the list reads it, [receiving](receiving.md), item 16), `{published}` (said as not given when the issue has no published date) and `{branch}` (the subscription's). It has a built-in text after Koha's letter and a short text for the phone (message preferences, items 21 and 23), shown on the screen while the server has serials. Migration 177 adds the kind to the notices and their texts, and each alert keeps its title, issue, published date and branch as they were when it was queued, as suggestion decisions do.

    Koha's default letter names `<<items.barcode>>`, which `SendAlerts` never fills, since it passes no `items` table. Elzevir has no barcode placeholder.
28. **How it goes: message preferences.** Koha sends an e-mail directly to `notice_email_address`, with no message preference. In Elzevir the alert is an eighth message of [message preferences](../circulation/message-preferences.md), "new serial issue" (no digest, no days), with the patron's transports: e-mail, mobile or both.

    Koha e-mails every requester, so migration 176 gives the message by e-mail to every patron and category, the switch gives it by e-mail to every patron and category it brings, and a new category starts with it, so a new patron does too. A patron may turn it off: the requests stay, and no alert goes to that patron. The message shows on the three screens of the preferences (message preferences, item 6) only when the server has serials; otherwise saving keeps what is stored. That message alone does not keep a category from being deleted. This is the same rule as the purchase suggestion message (item 1 there).

    A transport the patron cannot get is queued as failed, as the checkout notice (items 10 and 19 there). Koha skips a patron with no e-mail address; Elzevir keeps the failed notice so staff see it. The notices go out on the sender's next pass from the patron's branch, as Koha's `SendAlerts` takes the patron's library for the sender and the letter, and their short text for the phone follows item 21 there. The `{branch}` placeholder names the subscription's branch, where the issue is. The receiving form and "generate next" give the command the time of the change; a command logged before the alerts has none and queues none.
29. **In the writer.** The notices are queued in the same transaction as the change that made the issue arrive, so a refused change queues nothing.
30. **The switch** brings `alert` rows of type `issue` or empty (item 19) whose patron and subscription came, with the subscription, in `alertid` order. Others are counted and listed by `alertid`: another type, no patron, an `externalid` that names no subscription that comes, a patron the switch did not bring or that is anonymized, and every row of a subscription the writer refused. A second row of the same patron on the same subscription adds nothing, as item 19 allows one request. Koha's `alert` has no date, so each request records the moment the switch ran. A subscription an earlier switch brought is left as it is, with its requests (subscriptions.md, item 25), so a request the patron removed since does not come back.

    A subscription with a letter (any non-empty `letter`) gets the box of item 18 on, since Koha sends alerts only then. The report lists the letter's code when it is not `SERIAL_ALERT`, so the library can copy its text by hand into the notice of item 27. The report names Koha numbers and codes only, never patrons.
31. **The proof on the oracle.** The recorder subscribes fictional patrons on a fictional subscription. It runs the cases of item 26, with `Koha::Email` overridden to record instead of send. It records who would get a notice at each step, and the replay compares them with Elzevir's queued notices. The rollback and the `AUTO_INCREMENT` restore are the same as in item 16.

    **Result** (recorded on the oracle, Koha 26.05.05, 2026-12-12, with `tools/koha-parity/serials_alerts.pl`, in `crates/elzevir-store/tests/data/koha-serial-alerts-oracle.tsv`; replayed by `crates/elzevir-store/tests/serial_alerts_oracle.rs`). The setup:
    - two monthly subscriptions of one record, A naming the letter `SERIAL_ALERT` and B none;
    - four fictional patrons asking with Koha's `add_subscriber`: three on A (one with no e-mail address) and two on B;
    - `C4::Letters::SendAlerts` wrapped to record each call and `Email::Stuffer::send_or_die` to record each e-mail.

    The tables, the requests included, come through the switch, and the 14 steps go through the cases of item 26:
    - expected issues received as arrived;
    - an expected issue marked late, then arrived;
    - a missing issue later arrived;
    - a late issue claimed, then arrived;
    - an issue added by hand as arrived;
    - "generate next" with two arrived issues and with none (late);
    - B received and generated.

    After every step the issues match Koha's. Koha alerted five issues of A: three received and the two of "generate next". Elzevir queued the same issues in the same order, with e-mails to the same two patrons. The patron with no address gets a failed notice in Elzevir and nothing in Koha (section 4). B alerted nobody. The recording showed that Koha 26.05 writes requests with an empty `type`, which the switch now takes (items 19 and 30). The counts of the tables touched and their next ids were the same before and after the run.

## 3. The boundary (10.5c)

32. **The mapping.** Koha exports no holdings summary, so this part is an addition, not parity (doc 03). Paulo chose on 2026-12-11 to export and import it, with a round-trip test, over exporting only:
    - **MARC.** One `852` and one `866` per subscription with a non-empty received list, linked by `$8` (`852 $8 1`, `866 $8 1.1`, then 2, 3 …).
      - `852`: `$b` branch name, `$c` shelving place, `$h` call number.
      - `866`, first indicator blank, second `0` (no standard notation): `$a` what the library still has of the received list ([receiving](receiving.md), item 9.6), `$z` the history's public note, `$x` the history's staff note.
      - The missing list is not exported. `866` states what the library holds, and MARC holdings have no subfield for gaps.
      - Which exports. The staff's MARC21 and MARCXML exports write the pairs: the command-line export, one record's export and the export of a selection. They are derived when the record is written and never stored in it, like a deposit's `856`. The public readings of a record leave them out, because `866 $x` is a staff note. These are OAI-PMH, citations and OPAC lists, like Items' `952`. UNIMARC leaves them out too, since its bibliographic format has no holdings fields.
      - A received list that is blank gives no pair, and a record without pairs keeps its stored bytes. Both `852` indicators are blank (no shelving scheme given). Each field goes after the fields of its tag already in the record. The link numbers continue after the highest one the record's own `852` and `863` to `868` already use, so a record that keeps holdings of its own never shares a number.
    - **RDF.** One `bf:Item` per subscription on the Instance (`bf:itemOf`), with `bf:heldBy` (the branch), `bf:sublocation` (the shelving place), `bf:shelfMark` (the call number), `bf:enumerationAndChronology` (a `bf:EnumerationAndChronology` whose `rdfs:label` is the same list as `866 $a`) and `bf:note` for the two notes, the staff one with `noteType` `internal`, as Item notes ([item batches](../catalog/item-batches.md), part a3). This is LC's `marc2bibframe2` reading of `852`/`866`.
      - Same subscriptions as the MARC pairs: a blank received list gives no Item. The RDF export is the staff's (one record's and the command-line export of the catalog), so the staff note goes with it.
      - The Item is named under the subscription (`{base}/subscriptions/{id}/holdings`), not as one of the catalog's Items (`{base}/items/{id}`), and the Instance links to it with `bf:hasItem`. Reading the RDF back keeps only the catalog's Items, so the summary never becomes an Item, like a deposit's `bf:Item`.
    - **Import.** An imported `852`/`866` pair attaches to an existing subscription of the same branch and Instance (its received list and notes, when manual history is on). Without one, the pair is kept as the record's summary holdings, read-only, and exported again unchanged. The round-trip test is: export, import into an empty library, export again, with identical fields.
      - A pair is what the export writes and no more: an `852` with a whole `$8` link number, a `$b` and only `$c` and `$h` besides, and one other holdings field (`863` to `868`) of that link, an `866` with an `$a` and only `$z` and `$x` besides, each subfield once. Any other holdings field is the record's own.
      - Attaching happens when the import replaces a stored description (matching's "replace"). The pair's `852 $b` names the branch. When the Instance has several subscriptions there, the one with the same shelving place and call number takes it; when none or several do, nothing attaches. A subscription takes one pair.
      - An attached pair leaves the stored record, so the subscription's own pair is the only one exported. With manual history on, the received list and the two notes replace the history's; the dates and the missing list stay. With it off, receiving keeps the list and the pair is only left out. A list or note over the history's limits (item 4) keeps the pair in the record, unattached.
      - A pair that does not attach stays in the stored record, which keeps every field it does not map, and goes out again as it came. Its link number is the record's, so the exported subscription pairs number after it.

## 4. Deviations from Koha

- **Alerts by message preference** (item 28), not always by e-mail, and a failed notice for a patron without the address, where Koha skips the patron.
- **Requests removed on anonymization** and carried by the export and the merge (item 24).
- **One view of all issues** in place of the simplified/full preference, and no OPAC tabs (item 12).
- **A box offers alerts** in place of choosing a letter per subscription (item 18).
- **Display counts capped at 100** (item 5); Koha accepts any integer.

## 5. Out of scope

- Routing lists and routing notes (task 10.7).
- Renewal, closing and the history end date set on closing (task 10.6; Koha sets none either).
- Koha's `955` "serial collection" display in `opac-detail.pl`, which reads a local MARC field (`955 $r`, `$9`) and is not part of the subscription model; a record that has one keeps it as an ordinary field.
- Alerts for anything but serial issues. Koha's `alert` table has other types in older versions; 26.05 writes an empty type for serial requests and no other kind. A row of another type is listed by the switch (item 30), although Koha's `subscribers` reads every row whose `externalid` is the subscription.

## 6. Tests

1. Domain: a leading `; ` is removed from the lists and the public note, and the end date may not precede the start date (item 4); manual history leaves the lists unchanged on change and delete, but not on an added issue (item 3).
2. Store: the migration gives every subscription a history; the history form's command, with refusals (item 4); the latest issues' order, with issues that have no published date (item 6); alert requests, with a repeat, a refusal, the 500 limit, and deletion with the subscription (items 19 to 25); anonymization, export and merge (item 24); the summary holdings in MARC and RDF, an imported pair attached or kept, and the round trip (item 32); migration 176 and the eighth message, with no digest (item 28); migration 177 and an alert read back with its issue, its library text and its short text (item 27); queued notices on arrival in the cases of item 26, and none after a refused change (item 29).
3. Server: the subscription page's history block and form (item 8); the staff record's section (item 9); the OPAC section, the issues page with its years and its 404 (items 10, 11 and 13); the alert buttons for a visitor, a patron with and without a request, and the account page (items 20 and 21); the new serial issue message on the account page (item 28); the alert's text and short text on the notices screen (item 27); alerts queued by the receiving form and by "generate next" (item 26).
4. Switch: the history's dates, notes and flags, and the cut and capped values (item 14); `alert` rows by subscription and those listed, the letter turning the box on and another letter listed (app); requests written at the switch moment, a repeat, a patron that did not come or is anonymized, and a second switch (store); the report's lines (item 30).
5. Oracle: items 16 and 31 (`serial_history_oracle.rs`, `serial_alerts_oracle.rs`).
