# Desk exceptions

> Status: evolution roadmap card `W1-8c` (decisions E5 and D2 of the v7.5
> audit). Pull request 1 adds the permission and the register of reasons
> (items 1 to 7). Pull request 2 adds the debt rows of the block matrix and
> the exception at the desk; pull request 3 the renewal of overdue loans;
> pull request 4 the matrix screen. Each extends this specification.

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
   administration, as the matrix does; it is reached from the choices page
   (`/equipe/admin/escolhas`) and returns to it.
5. **Retiring a reason.** A retired reason is no longer offered at the desk,
   but stays in the register, so that every exception that gave it keeps its
   name. Its name becomes free for a new reason. A renamed reason shows its
   new name in the exceptions that gave it: renaming is for fixing a name,
   not for changing what it means.
6. **An empty register.** The register starts empty: the Elzevir does not
   choose the institution's reasons, nor their language. While it is empty,
   the exception asks for the reason as text (pull request 2).
7. **History.** Each change of the register is an audit entry
   (`circulation_settings.exception_reason`) of the circulation choices, and
   shows in their History (`/equipe/admin/escolhas/historico`) with the
   account, the time and the name.

## 2. Out of scope

- Authorization by another account at the same screen (form B of S-SEG-02)
  and requests in a queue (form C): roadmap evolution wave 2 and the network
  study.
- The other rows of the matrix (loan limit, not for loan, lost Item, Item on
  loan to another patron, renewal limit, suspended patron, withdrawn and lost
  Items at check-in): roadmap card `W2-28`.
- The split of the circulation permission into operate the desk, manage
  restrictions and back office (staff profiles, items 40 to 49): `W2-06`.
