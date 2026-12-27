# Renewal and expiry

> Status: task 10.6 ([doc 03](../../architecture/03-reconstruction-strategy.md), Phase 10), approved by Paulo on 2026-12-06 (PR #536); this specification is proposed. Koha 26.05.05: `C4::Serials::ReNewSubscription`, `GetSubscriptionLength`, `GetExpirationDate`, `abouttoexpire`, `HasSubscriptionExpired`, `HasSubscriptionStrictlyExpired`, `countissuesfrom`, `CloseSubscription`, `ReopenSubscription`, `serials/subscription-renew.pl`, `serials/checkexpiration.pl`, `serials/subscription-detail.pl` (`cud-close`, `cud-reopen`), the templates `serials-toolbar.inc`, `subscription-detail.tt`, `serials-collection.tt` and `serials-edit.tt`, the permissions `serials.renew_subscription` and `serials.check_expiration`, the preference `RenewSerialAddsSuggestion`, and `t/db_dependent/Serials/ReNewSubscription.t`.
>
> Delivered in parts:
> - **10.6b, the rules and the commands** (items 1 to 14):
>   - b1: when a subscription expires, renewal, closing and reopening, the two permissions, and storage (items 1 to 9 and 11 to 14);
>   - b2: the suggestion a renewal can add (item 10).
> - **10.6c, the screens** (items 15 to 19):
>   - c1: the subscription page, the renewal form, and the warnings on the page, the list of issues and the receiving screen (items 15 to 17);
>   - c2: the expiry worklist, with renewing several at once (item 18);
>   - c3: the notice on the staff home (item 19).
> - **10.6d, the switch and the proof** (items 20 to 23).

A subscription runs from its start date for a length, and the library renews it when it is about to end. Staff close a subscription the library stopped taking, and reopen it if it comes back. A worklist shows what expires before a chosen date.

## 1. When a subscription expires (10.6b1)

1. **One end date.** A subscription's end date is the one of [subscriptions](subscriptions.md), item 6: the typed one, or the one the length gives. Every answer below reads that date.

   Koha reads two different dates. `HasSubscriptionExpired` and `HasSubscriptionStrictlyExpired` read the stored `enddate`, and compute one only when it is empty. `abouttoexpire` and `checkexpiration.pl` always compute it again from the start and the length (`GetExpirationDate`), and ignore a typed `enddate` while the subscription has a length. The two agree whenever the length gives the end date, which every renewal makes true (item 7). Elzevir keeps one date, so a typed end date never disagrees with itself.
2. **Expired.** A subscription has expired when the latest planned date of any of its issues is on or after its end date ([prediction](prediction.md), item 14). One without issues, or without an end date, has not.

   An irregular frequency predicts no dates. Such a subscription with a length in issues has expired when more issues than the length have a published date after its start. Without a length it never expires. This is Koha's `countissuesfrom`: it counts issues in every state, received or not.
3. **About to expire.** A subscription is about to expire when the next date after the latest planned date of its issues ([prediction](prediction.md), items 8 to 10) is on or after its end date. An irregular one with a length in issues is about to expire when at least the length minus one issues have a published date after its start. One without issues, or without an end date, is not.

   An expired subscription is also about to expire, as in Koha.
4. **Strictly expired.** A subscription has strictly expired when today, in the library's time zone, is after its end date ([prediction](prediction.md), item 14). The subscription list's "expired" state reads this ([subscriptions](subscriptions.md), item 20).
5. **Closed.** A closed subscription shows none of these warnings and stays out of the worklist and the staff home's count (items 17 to 19), as Koha's templates and `checkexpiration.pl` leave closed subscriptions out.

## 2. Renewal (10.6b)

6. **The form.** Renewing asks for:
   - a new start date, which defaults to the current end date, or to today when there is none (`subscription-renew.pl`);
   - a length in issues, weeks or months, which defaults to the current one.

   The rules are those of [subscriptions](subscriptions.md), item 3: a start date is required, the length is from 1 to 9,999, and an irregular frequency takes a length in issues only.

   A regular frequency needs the length, since its end date comes from it. An irregular frequency also asks for an end date, which is required when there is no length, as on the subscription form (item 3.2).

   Koha's form accepts an empty or non-numeric length: `GetSubscriptionLength` then stores no length, and the subscription keeps its old end date. Elzevir refuses it instead.
7. **What renewal changes.** It changes the start date and the length, and records the day of the renewal (Koha: `reneweddate`).

   The new end date is the one Koha's `GetExpirationDate` computes from the new start ([prediction](prediction.md), item 13): the date after as many next dates as the length in issues, or the start plus the weeks or months. It is stored as the subscription's end date, as the switch stores a Koha end date that the form's own rule would not give ([subscriptions](subscriptions.md), item 25.2). For an irregular frequency, the end date is the one typed in the form.

   Renewal leaves everything else as it was:
   - the first issue's date;
   - the expected issue;
   - the counters;
   - the history, whose end date stays empty (Koha's test);
   - the open or closed state.
8. **Refusals.** Renewal is refused:
   - for a subscription that does not exist;
   - for one changed since the form was read (its row version), as editing is;
   - for a closed subscription. Koha hides "Renew" for a closed subscription, although its script would renew it.
   - when the form breaks a rule of item 6. The refusal lists every reason at once.
9. **Several at once.** From the worklist (item 18), staff renew the ticked subscriptions together. Each one starts again on its current end date and keeps its own length (Koha: `cud-multi_renew`).

   A subscription is left as it is, and the preview lists it, when it:
   - is closed;
   - has no end date;
   - has no length;
   - has an irregular frequency, whose end date must be typed.

   Renewing several is a batch ([changing many subscriptions](subscription-batches.md), item W3-21): nothing is renewed before its preview, the batch has a number, and it can be undone as a whole. One that must be left as it is does not stop the others. One that changed after the preview stops them all, and the page shows the preview again. Before that item each renewal was its own command.
10. **The suggestion (10.6b2).** The choice `technical.serials.renewal_adds_suggestion` ([policy choices](../operations/policy-choices.md), item 130), or `[serials] renewal_adds_suggestion` in `elzevir.toml` while nothing is saved (Koha: `RenewSerialAddsSuggestion`) is off by default, as in Koha and on the copy. The switch from Koha saves it.

    When it is on, the renewal form also asks for a branch, which defaults to the subscription's, and a note for the librarian who manages the request. Each renewal then adds a pending purchase suggestion for the library itself, with no patron ([suggestions](../acquisitions/suggestions.md), item 12). It is written in the same transaction as the renewal and holds:
    - the Instance, with its title, its first author and its publisher;
    - the note;
    - the branch.

    Koha records the staff member as the patron who suggested it, because Koha's staff are patrons. In Elzevir, staff are not patrons, so the suggestion has no patron and names the staff member as the account that created it, as the staff form does ([suggestions](../acquisitions/suggestions.md), item 12).

    The suggestion's checks are those of the staff form: its fields' rules and a branch that exists. As in Koha, an identical pending suggestion does not stop it, so each year's renewal adds its own. A note that breaks its rule refuses the renewal, which then changes nothing.

    A renewal of several at once (item 9) adds one suggestion for each subscription, with no note, and with the subscription's branch.
11. **The audit log.** Every renewal, closing and reopening goes through the writer and the audit log (`subscriptions.renew`, `subscriptions.close`, `subscriptions.reopen`), with the staff member. Koha logs `SERIAL RENEW` under `SubscriptionLog`; Elzevir always logs, as for every subscription change ([subscriptions](subscriptions.md), item 15).

## 3. Closing and reopening (10.6b1)

12. **Closing.** Closing marks the subscription closed and turns its expected issue, when it has one, into a stopped issue (Koha: `CloseSubscription`).

    A closed subscription receives and generates nothing ([receiving](receiving.md), item 17). The late run and claims skip it ([late issues](late-issues.md), items 1 and 10).

    It can still be edited and deleted, as in Koha. Closing sets no history end date, as Koha sets none.
13. **Reopening.** Reopening marks the subscription open. If it has no expected issue, its latest stopped issue becomes the expected one again: the latest by planned date, then the one written last.

    Koha's `ReopenSubscription` turns every stopped issue back to expected. An issue that staff stopped by hand before the closing would then be a second expected issue, which Koha's own receiving does not allow for. Elzevir keeps one expected issue per subscription ([subscriptions](subscriptions.md), item 13), so it turns back only the issue that closing stopped.
14. **Permissions.**
    - Closing and reopening need "Edit subscriptions", as Koha's `cud-close` and `cud-reopen` need `edit_subscription`.
    - Renewal needs a new permission, **renew subscriptions** (`renew_subscriptions`; Koha: `serials.renew_subscription`).
    - The worklist and the staff home's count need a new permission, **check expiry** (`check_expiry`; Koha: `serials.check_expiration`).
    - Either permission also opens the subscription list and pages, which the worklist links to.

    The migration that adds both gives them to the staff accounts and profiles that may edit subscriptions, as earlier serials permissions were added ([late issues](late-issues.md), item 15). Koha's `IndependentBranches` limit by library is not modelled, as for every serials permission.

## 4. Screens (10.6c)

15. **The subscription page** ([subscriptions](subscriptions.md), item 24):
    - The state tag beside its heading says "Closed" for a closed subscription (Koha adds "(closed)" to the heading; one marker is enough).
    - It shows the day of the last renewal, when there is one.
    - It offers "Renew" to holders of "renew subscriptions" while the subscription is open.
    - It offers "Close", or "Reopen" for a closed subscription, to holders of "Edit subscriptions". Closing and reopening are posted forms with the session token that come back to the page, as in Koha.

    Each change comes back with a line that says what was done. A refusal shows its reason on the page.
16. **The renewal form** is at `/equipe/periodicos/assinaturas/{id}/renovar`. It shows the fields of item 6, plus those of item 10 when that setting is on, and the end date the renewal will give, computed again as the fields change. A refused form keeps what was typed and lists every reason.
17. **The warnings.** Three pages warn about an open subscription that is about to expire or has expired, with its end date and, for holders of "renew subscriptions", a link to the renewal form:
    - the subscription page, as a line of its situation ([subscriptions](subscriptions.md), item 24.5), which also warns when the end date is one item 19 counts (Koha: `subscription-detail.tt`, "Subscription will expire …");
    - the list of issues (Koha: `serials-collection.tt`, "Subscription expired" and its "Renew" button);
    - the receiving screen (Koha: `serials-edit.tt`, its "Renew" link).

    "Expired" (item 2) takes precedence over "about to expire" (item 3).
18. **The expiry worklist** is at `/equipe/periodicos/vencimentos` (Koha: `checkexpiration.pl`), for holders of "check expiry", and is linked from the Serials menu.
    - **The form.** It asks for a date, "expiring before", which is required to list anything, as in Koha. It also takes the search of the subscription list ([subscriptions](subscriptions.md), item 20: title or ISSN), a branch, and "also show expired" (Koha: `showhistoricexpired`).
    - **What it lists.** Every open subscription whose end date is before the chosen date. Its end date must also be after today, unless "also show expired" is ticked. The list is in title order, then by subscription number.
    - **The columns.** The ISSN, the title (linked to the subscription), the branch, the OPAC note, the staff note and the end date, with a "Renew" link for holders of "renew subscriptions".
    - **How many.** It shows at most 500 subscriptions, says how many match, and asks for an earlier date or a branch to see the others. Koha shows every one.
    - **Renewing several.** Tick boxes and "Renew selected" take the ticked subscriptions to the preview of their renewal (item 9), for holders of "renew subscriptions".
    - **The address.** It carries the form (`ate`, `busca`, `biblioteca`, `vencidas`), so the list can be bookmarked.
19. **The staff home.** For holders of "check expiry", the Serials card on the staff home shows a count of open subscriptions whose end date is in the next 30 days or already past. It links to the worklist with that date and "also show expired". The circulation counts sit inside their card's link, but the Serials card is not a link yet, so the count is the link. A count of zero shows nothing, and a failed count shows nothing either, since the home works without it. Koha has no such notice.

## 5. The switch and the proof (10.6d)

20. **What the switch brings.** It brings Koha's `reneweddate` as the day of the last renewal, so it leaves the report's list of values not kept ([subscriptions](subscriptions.md), item 26). `closed` already comes with the subscription. A closed subscription's stopped issue comes with the issues ([receiving](receiving.md), item 24).
21. **Permissions.** The staff switch maps Koha's `serials.renew_subscription` to "renew subscriptions" and `serials.check_expiration` to "check expiry".
22. **Koha's preferences.** `import-koha-prefs` writes `renewal_adds_suggestion` from `RenewSerialAddsSuggestion` (item 10).
23. **The proof.** A script in `tools/koha-parity/` creates fictional subscriptions on the oracle with Koha's own `NewSubscription`, inside a transaction it rolls back at the end. It resets the `AUTO_INCREMENT` values it moved, as the earlier serials proofs do. The subscriptions cover:
    - lengths in issues, weeks and months;
    - monthly, weekly and several-a-month frequencies;
    - a month-end start;
    - an irregular frequency with a length in issues.

    For each, the script runs `ReNewSubscription` with a new start and length and records `enddate`. With issues added by `NewIssue` at chosen planned and published dates, it records the answers of `abouttoexpire`, `HasSubscriptionExpired` and `HasSubscriptionStrictlyExpired`; the dates are years in the past or future, so the real today decides nothing. It also runs `CloseSubscription` and then `ReopenSubscription` on a subscription with an expected issue, and records the states of its issues after each.

    The recording (`crates/elzevir-store/tests/data/koha-renewal-oracle.tsv`) is replayed by a store test: Elzevir gives the same end dates, the same three answers, and the same states after closing and reopening.

    Recorded on 2026-12-14 with `tools/koha-parity/serials_renewal.pl`. The subscriptions come through the switch, and `crates/elzevir-store/tests/serial_renewal_oracle.rs` renews each here. All 8 end dates after renewal, all 39 answers and the states after closing and reopening are Koha's. The irregular subscription's renewal is given Koha's kept end date, as item 6 asks for one.

## 6. Deviations from Koha

- **One end date** for every answer (item 1), where Koha's `abouttoexpire` and worklist compute it again and ignore a typed one.
- **An irregular subscription's renewal** asks for its new end date (item 6), where Koha keeps the old one, so the subscription would still end on its old date.
- **An empty or non-numeric length is refused** (item 6), where Koha stores no length and keeps the old end date.
- **Renewing a closed subscription is refused** (item 8), where only Koha's interface hides it.
- **Reopening turns back one issue** (item 13), where Koha turns back every stopped issue.
- **The renewal suggestion names no patron** (item 10), since Elzevir's staff are not patrons.
- **A notice on the staff home** (item 19), which Koha does not have.

## 7. Out of scope

- An order line for a renewal (Koha's `subscriptionCurrentlyOnOrder`; Phase 11).
- Koha's `IndependentBranches` limits and the superserials permission.
- Sharing with Mana.
- Routing lists (task 10.7).

## 8. Tests

1. Domain:
   - expired, about to expire and strictly expired for each length type and an irregular frequency, including an expired subscription that is also about to expire, and one with no issues (items 2 to 4);
   - the renewal form's rules and the end date it gives (items 6 and 7).
2. Store:
   - renewal (what changes and what stays), its refusals, and renewing several at once with those left as they are (items 7 to 9);
   - closing and reopening, with an issue stopped by hand before the closing (items 12 and 13);
   - the migration's permissions (item 14);
   - the suggestion when the setting is on and off (item 10).
3. Server:
   - the subscription page's buttons by permission and state (item 15);
   - the renewal form and its refusals (item 16);
   - the warnings on the three pages, and none for a closed subscription (item 17);
   - the worklist's filters, order, "also show expired" and "renew selected" (item 18);
   - the staff home's count by permission (item 19).
4. Switch: the day of the last renewal, and the two permissions (items 20 to 22).
5. Oracle: item 23.
