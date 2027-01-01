# Desk exceptions

> Status: evolution roadmap card `W1-8c` (decisions E5 and D2 of the v7.5
> audit). Pull request 1 adds the permission and the register of reasons
> (items 1 to 7). Pull request 2 adds the debt rows of the block matrix and
> the exception at the desk (items 8 to 15); pull request 3 the renewal of
> overdue loans (items 16 to 18); pull request 4 the matrix screen and the
> record of what each permission opens (items 19 and 20). Card `W2-28` adds
> the checkout rows (items 21 to 24). Card `W2-35` adds the authorization of
> another account at the same screen (items 39 to 43).

Koha spreads the confirmations and blocks of the desk over independent
preferences (`AllowFineOverride`, `AllFinesNeedOverride`,
`AllowTooManyOverride` and others) and lets any account with circulation
confirm them, except two that have permissions of their own
(`force_checkout` and `override_renewals`). The Elzevir gathers them into one
**block matrix**: for each situation the library chooses whether it
**blocks**, **needs an exception**, **asks to confirm** or **only warns**
([policy choices](../operations/policy-choices.md)). "Needs an exception"
separates who may go past the rule from the everyday desk, and the reason
becomes data.

## 1. Behavior

1. **The permission.** "Open a desk exception" (`desk_exception`) lets a
   staff account go past a situation that the block matrix sends to an
   exception, giving a reason ([staff profiles](../operations/staff-profiles.md),
   item 41). It is separate from circulation: circulation alone confirms only
   what the matrix sends to a confirmation. Koha: `circulate.force_checkout`
   and `circulate.override_renewals`, and the circulation permission for the
   preferences of the matrix.
2. **Nobody loses anything.** Before the matrix, every account with
   circulation confirmed what Koha's preferences asked to confirm. So that
   nothing changes on the day the permission appears, the migration that
   creates it gives it to every account and every profile that has
   circulation, and `elzevir init` and `elzevir add-staff` give it along with
   circulation (staff profiles, item 10). The switch from Koha gives it to
   every account whose Koha permissions allowed circulation, for the same
   reason: in Koha that account confirmed the debt and the loan limit. The
   library takes it away from whom it wants on the profiles page; from then
   on, those accounts stop at the situations that need an exception.
3. **Never outside the desk.** SIP2 self-service and the OPAC never open an
   exception: a situation that needs one refuses there, whatever the account
   behind the machine holds.
4. **The register of reasons.** The library keeps a register of the reasons
   it accepts for an exception (proposal S-SEG-02 of the v7.5 audit, form A).
   `GET /equipe/admin/escolhas/motivos` lists the reasons the desk offers;
   `POST` adds a reason, renames one or retires one. A name has 1 to 100
   characters, with spaces at the ends trimmed, and is unique among the
   reasons the desk offers, without regard to case. The page needs
   money and patron blocks ([staff profiles](../operations/staff-profiles.md),
   item 43d); it is reached from the choices page
   (`/equipe/admin/escolhas`) and returns to it.
5. **Retiring a reason.** A retired reason is no longer offered at the desk,
   but stays in the register, so that every exception that gave it keeps its
   name. Its name becomes free for a new reason. A renamed reason shows its
   new name in the exceptions that gave it: renaming is for fixing a name,
   not for changing what it means.
6. **An empty register.** The register starts empty: the Elzevir does not
   choose the institution's reasons, nor their language. While it is empty,
   the exception asks for the reason as text (item 12).
7. **History.** Each change of the register is an audit entry
   (`circulation_settings.exception_reason`) of the circulation choices, and
   shows in their History (`/equipe/admin/escolhas/historico`) with the
   account, the time and the name.

8. **The debt rows.** Two choices of the group "Desk blocks"
   ([policy choices](../operations/policy-choices.md), item 24) decide the
   patron's own debt at checkout, as Koha's `CanBookBeIssued` does (`DEBT`):
   - `circulation.desk_blocks.allow_fine_override` (Koha:
     `AllowFineOverride`, default no): whether a debt over the limit
     (`noissuescharge`) can still be lent. Off, it **blocks**; on, it **needs
     an exception**.
   - `circulation.desk_blocks.all_fines_need_override` (Koha:
     `AllFinesNeedOverride`, default yes): whether any debt under the limit
     **asks to confirm**. Off, it **only warns**.
   Both block patrons, so a change needs its reason, and both show in the
   History of the choices. The four combinations, with no debt, a debt under
   the limit and a debt over it, give Koha's twelve answers (item 15).
9. **Only warns.** A debt that neither blocks nor asks to confirm lends at
   once, and the result strip says what the patron owes. Koha says nothing
   there; the Elzevir tells the desk so the debt is not a surprise at the next
   visit. The guarantees' and the family's debt are not named, as they are
   another patron's data.
10. **Needs an exception.** A debt over the limit that the library lets
    through is a confirmation Koha gives any account with circulation; the
    Elzevir asks for an exception instead. The refusal line says what is owed,
    the limit and its source, and the next step: for an account with the
    permission, "open a desk exception"; for one without it, "ask someone with
    the Desk exceptions permission", who may authorize it there (item 39). The
    record shows the barcode with the form: a reason from the register, an
    optional note of up to 500 characters, and "Open the exception and lend".
    The focus goes to the reason, or to the note while the register is empty.
    The same applies to the guarantees' and the family's debt over their
    category's limit.
11. **The server decides.** The checkout command carries the exception. The
    store refuses a confirmed checkout that needs an exception and has none
    (`NeedsException`), and an exception from an account without the
    permission (`ExceptionNotPermitted`), whatever the page showed, before
    anything is written. The command line and the desk-day runner act without
    a staff account and keep access, as for every permission (staff profiles,
    item 10).
12. **The reason.** While the register offers reasons, the exception gives
    one by its id and the name the desk showed: a reason renamed or retired
    since is refused ("no longer offered"), so the desk chooses again. While
    the register is empty, the note is the reason and cannot be empty.
13. **One exception per checkout.** A checkout that meets several situations
    (a debt over the limit and the loan limit, for example) needs one
    exception, which covers them all; each situation still has its line.
14. **History.** The exception goes into the audit entry of the checkout,
    with the account and the time. The patron's and the Item's History show
    the checkout line followed by "through a desk exception:" and the reason,
    with the note when there is one. When the loan's line loses the patron
    ([LGPD](lgpd.md), item 36), the Item's History keeps the exception.
    Since `RS5-04` it is also a row of its own for the
    [reports](../operations/reports.md#desk-exceptions-and-opac-sign-ins-in-a-report),
    without the patron and without the note.
15. **Proof against the oracle.** `tools/koha-parity/debt_matrix.pl` runs
    Koha's `CanBookBeIssued` with both preferences at each value (through
    `OVERRIDE_SYSPREF_<name>`, so nothing is written), `noissuescharge` at
    5.00, and a fictional patron owing nothing, 3.00 and 7.00, inserted in
    one transaction that is undone (12 lines, recorded on Koha 26.05.06 on
    2026-12-21, in `koha-debt-matrix-oracle.tsv`). The domain test replays
    each line through `CirculationPolicy::resolve` with the institution row
    at those values and the checkout's debt check: every answer is Koha's,
    and only the confirmations over the limit need an exception. Exit class:
    N3 for the rows, N2 for the permission and the form.
16. **The overdue row.** The choice
    `circulation.desk_blocks.overdues_block_renewing` (Koha:
    `OverduesBlockRenewing`) takes one of three values: `allow` (Koha's
    default) renews whatever is overdue; `block` refuses the renewal of every
    loan of a patron who has an overdue loan; `blockitem` refuses only the
    renewal of the overdue loan itself ([renewal](renewal.md), item 1). The
    refusal names the value and its source. At the desk, where the value
    refuses, the matrix sends the overdue to an exception: Koha lets any
    account with `override_renewals` go past it, and the Elzevir asks for the
    desk exception permission and a reason. The OPAC, the API, SIP2 and the
    automatic renewal refuse, as in Koha, and never open an exception.
17. **The exception at renewal.** The renewal command carries the exception
    like the checkout (items 11 and 12): the server refuses it from an
    account without the permission ("does not have the Desk exceptions
    permission", nothing renewed) and checks its reason against the
    register. The exception passes the overdue row and those of items 44 and
    45 that the library opened; every other reason still refuses, with its
    own line (item 46). Koha's
    `override_limit`, which the desk never sends, needs the same permission
    when an active staff account sends it; a command run from the command
    line, with no account, keeps it. The renewal line shows the button "Open
    the exception and renew" only to an account with the permission; the
    others read who to ask. The exception goes into the audit entry of the
    renewal and shows in the History like the checkout's (item 14).
18. **Proof against the oracle.** `tools/koha-parity/overdue_renewals.pl`
    runs Koha's `CanBookBeRenewed` with `OverduesBlockRenewing` at each of
    its three values (through `OVERRIDE_SYSPREF_<name>`), for a fictional
    patron with two loans, inserted in one transaction that is undone: this
    loan overdue or not, the other loan overdue or not, and with and without
    `override_limit` (24 lines, recorded on Koha 26.05.06 on 2026-12-21, in
    `koha-overdue-renewals-oracle.tsv`). The domain test replays each line
    through `CirculationPolicy::resolve` with the institution row at that
    value and `can_renew`: every answer is Koha's (24 of 24). Exit class: N3
    for the row, N2 for the exception at renewal.
19. **The matrix screen.** Administration › Policy choices › Block matrix
    (`/equipe/admin/escolhas/matriz`, with either permission of the choices) shows one row per situation: a debt over the checkout limit, a
    debt within it, the loan limit, an Item not for loan, a lost Item, and a
    renewal while the patron has overdue loans. Each row names the answer in force (Blocks, Needs an
    exception, Asks to confirm, Only warns, or Allows; for the overdue row,
    which loans it stops), the answers the library may choose, where the value
    comes from (Koha's default, `elzevir.toml` or the library, with the
    version of the choices), and a link to the choice that holds it, where it
    is changed with its reason, preview and History. The screen reads the
    same single resolution as the desk (`desk_exceptions::block_matrix`), so it
    never shows an answer the server does not give. It says who may open an
    exception, with a link to Staff profiles for an account that manages
    staff. The other rows of the matrix join it with `W2-28`. A patron
    younger than the audience of the work is a row of it too ([checkout](checkout.md),
    items 23d to 23f), and so is a title the patron already borrowed (items 23g to
    23i there).
20. **What each permission opens, on record.** The test
    `entries::permissions` signs in one account per permission (with the
    staff interface only besides it) and opens every staff screen of the
    registry that opens alone; the screens each permission opens are kept in
    `crates/elzevir/tests/snapshots/screens-by-permission.txt`. A change of
    who may open what fails the test until that file changes with it, so the
    pull request shows it permission by permission. `W2-06` (the split of the
    circulation permission) reuses it as its before and after.
21. **The loan limit** (evolution roadmap item `W2-28`). The choice
    `circulation.desk_blocks.allow_too_many_override` (Koha:
    `AllowTooManyOverride`, default yes) decides whether a patron with as
    many loans as the rules allow can still borrow. On, it **needs an
    exception**; off, it **blocks**. Until this item any desk account
    confirmed it with one gesture. The Elzevir now asks for the permission
    and a reason, as it does for the debt over the limit (item 10); every
    account that confirmed it already has the permission (item 2), so nobody
    stops being able to do it. A limit of zero asks the same way, with its
    own line. The limit, like item 22, stops one reading of a sequence, so
    the focus stays in the barcode field, empty, and the next reading is
    handled by itself ([interaction patterns](../interface/interaction-patterns.md),
    1.12), while the form waits below; a debt over the limit stops them all,
    so there the focus goes to the reason (item 10).
22. **An Item not for loan.** The choice
    `circulation.desk_blocks.allow_not_for_loan_override` (Koha:
    `AllowNotForLoanOverride`, default no) decides whether such an Item can
    be lent. Off, it **blocks**; on, it **needs an exception**. The loan
    leaves the Item's status as it is, as in Koha.
23. **A lost Item.** The choice
    `circulation.desk_blocks.lost_item_checkout` (Koha: `IssueLostItem`)
    takes one of three values: `confirm` **asks to confirm**, `alert`
    (Koha's default) lends and **only warns**, and `nothing` lends and says
    nothing. With the three, the loan marks the Item found, as in Koha.
24. **Proof against the oracle.** `tools/koha-parity/checkout_blocks.pl`
    runs Koha's `CanBookBeIssued` with the three preferences at each value
    (through `OVERRIDE_SYSPREF_<name>`), in the situation and out of it, for
    a fictional patron and Item inserted in one transaction that is undone
    (14 lines, recorded on Koha 26.05.06 on 2026-12-22, in
    `koha-checkout-blocks-oracle.tsv`). The domain test replays each line
    through `CirculationPolicy::resolve` with the institution row at that
    value and `check_checkout`: every answer is Koha's. Exit class: N3 for
    the rows, N2 for the exception at the desk. The matrix screen (item 19)
    shows the three rows.
25. **A withdrawn Item at check-in** (evolution roadmap item `W2-28`). The
    choice `circulation.desk_blocks.block_withdrawn_returns` (Koha:
    `BlockReturnOfWithdrawnItems`, default yes) decides whether the return
    is taken. On, it **blocks**: nothing is written, the loan stays open,
    and the refusal says which choice decided it. Off, the desk takes the
    Item back and is **only warned** that it is withdrawn; the status stays
    and the Item answers no hold, as in Koha.
26. **A lost Item at check-in.** The choice
    `circulation.desk_blocks.block_lost_returns` (Koha:
    `BlockReturnOfLostItems`, default no) decides whether the return finds
    the Item. Off, it is found and the desk is told, with the refund rule of
    [lost items](lost-items.md). On, it **blocks**: the Item stays lost, its
    loan stays open, and it is not sent anywhere. The desk reads "Not
    returned" with the reason; it used to read "Returned" with a second line
    that contradicted it. Neither row has an exception, because Koha has
    none: the way out is to take the status off the Item, which the message
    says.
27. **Proof against the oracle.** `tools/koha-parity/checkin_blocks.pl`
    runs Koha's `AddReturn` with the two preferences at each value, for an
    Item with the status and without it, on loan and not, in one transaction
    that is undone (16 lines, recorded on Koha 26.05.06 on 2026-12-22, in
    `koha-checkin-blocks-oracle.tsv`). The domain test replays each line
    through `CirculationPolicy::resolve` and `checkin`: whether the loan
    ended, whether the Item is still lost and which facts the desk is told
    are Koha's. Exit class: N3 for the rows. Over SIP2 a refused return
    answers `99` as in Koha ([SIP2](sip2.md), item 27).
28. **A patron with overdue loans at checkout** (evolution roadmap item
    `W2-28`). The choice `circulation.desk_blocks.overdues_block_checkout`
    (Koha: `OverduesBlockCirc`) takes one of three values: `noblock` (Koha's
    default) lends, `confirmation` **asks to confirm**, and `block` refuses.
    The refusal and the question state how many loans are overdue, the
    choice that decided and the next step. As in Koha, a suspended patron is
    told of the suspension only. A row that stops or asks also shows in the
    patron's situation ([patrons](patrons.md), item 37), because it is the
    same decision.
29. **A suspended patron at renewal.** The choice
    `circulation.desk_blocks.restriction_blocks_renewing` (Koha:
    `RestrictionBlockRenewing`, default no) decides whether a suspended or
    restricted patron renews what they already have. On, the desk, SIP2
    (`restriction`) and the automatic renewal refuse, and the automatic
    renewal tells the patron as Koha's does. The refusal comes after the
    renewal count and before the overdue row, Koha's order. In their own
    account a suspended patron is sent to the desk with either value, as
    before ([renewal](renewal.md)). The staff override of Koha
    (`override_renewals`) is the renewal by exception of `W2-17`; until it,
    the way out is to lift the suspension.
30. **Proof against the oracle.** `tools/koha-parity/patron_blocks.pl` runs
    Koha's `CanBookBeIssued` and `CanBookBeRenewed` with the two preferences
    at each value, for a patron with an overdue loan or not and suspended or
    not, in one transaction that is undone (20 lines, recorded on Koha
    26.05.06 on 2026-12-22, in `koha-patron-blocks-oracle.tsv`). The domain
    test replays each line: every answer is Koha's. Exit class: N3 for the
    rows, N2 for the desk.
31. **An Item on loan to another patron** (evolution roadmap item `W2-28`).
    The checkout returns it and lends it in one step, in one transaction, as
    Koha's `AddIssue` does; it used to refuse even after the staff had
    confirmed. The choice
    `circulation.desk_blocks.auto_return_checked_out` (Koha:
    `AutoReturnCheckedOutItems`, default no) decides only whether the desk is
    asked first: off, it **asks to confirm**; on, it lends and **only warns**
    that the Item was returned.
    - The return is an ordinary one at the desk's branch, now
      ([check-in](check-in.md)): the late loan is charged to whoever had it,
      suspensions and notices follow, and a transfer limit still refuses
      it, and with it the checkout. The Item stays at the desk, so nothing
      sends it to another branch in between, and a lost status does not hold
      the return back, because the lost row (item 23) already answered.
    - A checkout refused for any other reason returns nothing.
    - The History of the patron who had the Item says "Returned …, when it
      was lent to someone else" and names nobody. That line leaves their
      History with their ended loans ([LGPD](lgpd.md), item 35), and the new
      borrower's line stays.
    - A SIP2 terminal does not read this choice: it refuses the Item unless the
      library chose otherwise for its terminals ([SIP2](sip2.md), item 45).
32. **Proof against the oracle.** `tools/koha-parity/auto_return.pl` runs
    Koha's `CanBookBeIssued` and then `AddIssue` with the preference at each
    value, for an Item on loan to another patron and for one that is not, in
    one transaction that is undone (4 lines, recorded on Koha 26.05.06 on
    2026-12-22, in `koha-auto-return-oracle.tsv`). The domain test replays
    each line, and the store test proves the same end: one loan closed, one
    open. Exit class: N3 for the row, N2 for the desk.
33. **A second copy of a title** (evolution roadmap item `W2-28`). The choice
    `circulation.desk_blocks.allow_several_copies` (Koha:
    `AllowMultipleIssuesOnABiblio`, default yes) says what happens when the
    patron already has another Item of the same Instance on loan: on, it is
    **allowed** and nothing is said; off, the checkout **asks to confirm**,
    which suits a library with few copies of each textbook. Any account at
    the desk may confirm; a SIP2 terminal refuses, as it cannot ask.
    - An Instance the library subscribes to never asks: each issue is an Item
      of it, and a reader takes several.
    - Two editions of one Work are two Instances, so they do not ask, as
      Koha's two records do not.
    - A copy the patron already has is renewed, not lent, and its own
      question answers alone.
34. **Proof against the oracle.** `tools/koha-parity/several_copies.pl` runs
    Koha's `CanBookBeIssued` with the preference at each value, with and
    without a subscription, with the other copy, this copy, both or none on
    loan, in one transaction that is undone (16 lines, recorded on Koha
    26.05.06 on 2026-12-22, in `koha-several-copies-oracle.tsv`). The domain
    test replays each line. Exit class: N3 for the row, N2 for the desk.
35. **Withdrawing an Item on loan or in transit** (evolution roadmap item
    `W2-28`). Two rows read one choice,
    `circulation.desk_blocks.block_withdrawing_when` (Koha:
    `PreventWithdrawingItemsStatus`, nothing by default): each situation is
    let through or **blocks**. Neither has an exception, as in Koha. The
    rule, the refusal and the proof are in [lost items](lost-items.md),
    item 6.
36. **An Item held for another patron** (evolution roadmap item `W2-28`). The
    choice `circulation.desk_blocks.allow_held_item_checkout` (Koha:
    `AllowHoldCheckoutOverride`, default yes) decides what the desk does with
    an Item that waits for another patron, is in transit to them, or may fill
    their hold. On, it **asks to confirm** ([holds](holds.md), item 16). Off,
    it **blocks**, and the refusal says how the Item answers the hold, the
    choice that decided, and the next step: lend another copy, or cancel the
    hold if it no longer stands. No exception opens it, as in Koha. A SIP2
    terminal never lends such an Item, with either value and the same
    message. Koha makes the three reasons blocking in `circ/circulation.pl`,
    after `CanBookBeIssued` answers, so there is no function to record: the
    row closes at N2, with the reasons themselves already proved by the
    recorded checkouts ([checkout](checkout.md)).
37. **A hold the rules refuse** (evolution roadmap item `W2-28`). The choice
    `circulation.desk_blocks.allow_hold_policy_override` (Koha:
    `AllowHoldPolicyOverride`, default no) decides whether the staff may
    place a hold against the rules of [holds](holds.md), items 4 to 6: a
    limit, an Item or a patron the rules leave out, an Item on the shelf, a
    pickup branch that does not serve it. Off, it **blocks**; on, it **needs
    an exception**.
    - The exception passes over whatever the rules refuse, except a second
      hold of the patron on the same Item, as Koha's staff page does
      (`reserve/request.pl`: "it should override EVERY restriction ... with
      the exception of itemAlreadyOnHold"). A barcode, a patron or a branch
      that does not exist, and days or a note that are not taken, are still
      refused: they are not rules.
    - The refusal says the rule, that the library lets an exception place
      the hold, and the next step. An account with the permission finds, in
      the hold section, a form with the reason (item 12) and "Open the
      exception and place the hold", which keeps what was asked; the others
      read whom to ask, and the form asks who authorizes it (item 39). In Koha any account that places holds goes past the
      rules with a confirmation of the browser.
    - The exception goes into the audit entry of the hold, and the History
      of the patron, of the Item and of the hold shows it (item 14).
    - The OPAC, the API and SIP2 never open one (item 3).
38. **Proof against the oracle.** `tools/koha-parity/hold_override.pl` asks
    Koha's own `POST /api/v1/holds` for a hold with nothing against it, with
    no holds allowed, for an expired, a restricted and an indebted patron, at
    a branch that is no pickup location, and on an Item the patron already
    holds, with the preference at each value and with and without
    `x-koha-override`, in one transaction that is undone (32 lines, recorded
    on Koha 26.05.06 on 2026-12-22, in `koha-hold-override-oracle.tsv`). The
    store test replays the refusals the staff also meet here. One line
    differs on purpose: the API lets the second hold on the same Item
    through, and Koha's staff page, which this desk follows, does not. Exit
    class: N3 for the row, N2 for the form.
39. **Authorized on the spot** (evolution roadmap item `W2-35`; form B of
    S-SEG-02). When the account at the desk may not open an exception, the
    form of the exception, at a checkout, at a renewal or at a hold, also asks
    for the username and the password of who authorizes it. That person types
    them at the same screen; the session of the desk goes on as it was. An
    account with the permission sees no such fields, and whatever they carry
    is ignored.
40. **Who may authorize.** An active account with the Desk exceptions
    permission, whose reach covers the branch of the desk ([staff
    profiles](../operations/staff-profiles.md), item 42a; a hold belongs to no
    desk). The password is checked as at a sign-in: the same count of refused
    attempts, the same waits and the same audit entry (staff profiles, items
    21 to 25). A missing or refused password, an account without the
    permission and one of another branch each say that nothing was done and
    what comes next, and the form comes back with the reason, the note and the
    username. The password never comes back.
    Whoever enters only by the institution's login has no password here that
    opens, and authorizes there instead ([institution's
    login](../operations/institutional-login.md), item 38).
41. **One operation only.** The username and the password travel with the
    operation they authorize and are kept nowhere: no token, no session and
    nothing for the next reading. An authorization given at the
    institution's login waits in the memory of the session of the desk, for one
    exception and at most 5 minutes. A second exception asks again. The command
    carries who authorized, never the password, and the store reads that
    account's permission and reach again before writing (item 11).
42. **History.** The exception in the audit entry keeps the id and the
    username of who authorized it, beside the account that operated. The
    History of the patron, of the Item and of the hold ends the line with
    "Authorized by" and the username.
43. **Enter in the password field** opens the exception it was typed for, and
    not the button "Lend" that comes first on the page.

44. **The renewal limit** (evolution roadmap item `W2-17`). The choice
    `circulation.desk_blocks.allow_renewal_limit_override` (Koha:
    `AllowRenewalLimitOverride`, default no) decides whether the desk renews
    past what the rules set for a renewal: the number of renewals, the
    earliest date (`norenewalbefore`), the restriction, where the library
    made it stop renewals (item 29), and, for a loan that renews itself, the
    ended enrolment and the end of its automatic renewals ([renewal](renewal.md),
    item 2c). Off, they **block**; on, they **need an exception**. It is
    one choice for these reasons, as in Koha. The row of a suspended patron
    shows the answer that results from the two choices.
45. **The debt and the hold at a renewal.** Two more choices, each off at
    first, as in Koha:
    - `circulation.desk_blocks.allow_renewal_debt_override` (Koha:
      `AllowFineOverrideRenewing`): a patron who owes more than the renewal
      debt limit, for a loan that renews itself too.
    - `circulation.desk_blocks.allow_renewal_on_hold_override` (Koha:
      `AllowRenewalOnHoldOverride`): an Item a hold waits for. The hold stays
      in its queue, as it was.
46. **One exception, only the open rows.** One exception, with one reason,
    goes past every row the library opened, the overdue row included (item
    17). The first reason that no open row covers still refuses, and nothing
    is renewed: with only the debt open, a loan with a debt and a waiting hold
    tells of the hold. Koha asks about the first reason alone and renews
    without a word of the others (DEV-0051).
    - An on-site loan, an Item the library does not renew ([renewal](renewal.md),
      item 9b) and a partner's book wanted back never pass.
    - On the patron's record the refusal of an open row says who renews it
      anyway, and the form of the exception opens under it, as for the
      overdue row (items 17 and 39). The refusal of a closed row offers no
      form.
    - The OPAC, the API, SIP2 and the automatic renewal never open one
      (item 3).
46a. **Koha's way, by choice** (Paulo, 2026-12-27). With the choice
    `circulation.desk_blocks.renewal_exception_passes_rest` on (off at
    first), an exception that passes the first reason passes the others in
    silence, as in Koha: past the limits of item 44, everything but a hold,
    which its own row opens; past the debt or the hold, everything. A first
    reason that is not an open row still refuses, and so does what no
    exception passes (item 46). Koha has no preference for it, so the switch
    leaves it off.
46b. **Until a day the desk chooses.** An account that may choose a due date
    ([staff profiles](../operations/staff-profiles.md), item 41) renews by
    exception until the day in "Return by another date" (`F7`,
    [checkout](checkout.md), item 33): the loan is due at 23:59 of that day,
    whatever the loan period and the calendar say. The form of the exception
    says so. In Koha it is the "Renewal due date" of the renewal past a hold
    (`renewonholdduedate`); here it serves every row an exception passes, so
    that the patron in the queue does not wait a whole period.
    - Without a day, the loan period counts as in any renewal. A plain
      renewal takes no day: the one in the field stays there for the next
      reading.
    - The server refuses a day from an account without the permission, or
      one sent without an exception, and renews nothing.
    - A partner's book is never due later than the partner wants it back
      ([interlibrary loan](interlibrary-loan.md), item 36).
    - Koha takes the day as it is, and so does this: one before today makes
      the loan overdue, under the reason of the exception.
47. **Proof against the oracle.** `tools/koha-parity/renewal_overrides.pl`
    asks Koha to renew a loan with nothing against it, with each of six
    reasons and with six pairs of them: plainly and with `override_limit`
    through `CanBookBeRenewed`, and with the override of the debt through
    Koha's own renewal API, with `AllowFineOverrideRenewing` off and on, in
    one transaction that is undone (52 lines, recorded on Koha 26.05.06 on
    2026-12-27, in `koha-renewal-overrides-oracle.tsv`). The domain test
    replays them. The plain answers and those of `override_limit` are all
    Koha's. Of the answers to the override of the debt, those with a second
    reason behind the debt differ on purpose (DEV-0051), and are Koha's
    where the library chose item 46a. An overdue loan passes as item 17
    says. Koha's override of the hold is a step of
    `circ/renew.pl` with no function to call, so its row is proved by
    execution. Exit class: N3 for the limit and debt rows, N2 for the hold
    row and the form.

## 2. Out of scope

- A due date chosen for a renewal without an exception, which Koha's renewal
  page takes with `SpecifyDueDate` on: the renewal desk has no such field, and
  the desk that needs another date opens an exception with its reason.

- Requests in a queue, answered from another place (form C of S-SEG-02): the
  network study.
- The list of codes, the bar and the renewal desk open no exception; the
  patron's record does.
- The split of the circulation permission into operate the desk, manage
  restrictions and back office (staff profiles, items 40 to 49): `W2-06`.
