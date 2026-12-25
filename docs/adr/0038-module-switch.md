# ADR 0038: A module that is off is absent

- **Status:** accepted (Paulo, 2026-12-24).
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 2.
- **Cards:** `W7-01`, and every module after it. Roadmap work `T-ADR-13`.

## Context

Seven modules are about to enter a system whose first public is the small
library with one person at the desk. Koha switches a module by a preference
that its templates consult. Read in the code: the point of sale answers at its
address with its preference off, because only the menu asks, and bookings are
on in every library.

Elzevir already has two ways to leave something out. The repository is absent
when `AppState.repository` is empty, with each route asking by hand. The
protocols exist when their section is in `elzevir.toml`. Neither covers
commands, reports, choices, permissions, notices, and tasks.

## Decision

1. **Off means absent.** A route of the module answers 404 like an address that
   never existed, for everyone. A command is refused by the writer before it
   reads its data. No hub, menu, shortcut, column, count, notice, task, report
   domain, choice, permission, API path, or SIP2 text of the module is offered,
   and no page queries its tables. The study's table is the contract.
2. **One registry**, `data/elzevir/modules.json`, says what belongs to each
   module, and `check-entries` refuses a route, command, choice, task, or
   domain of a module that it does not list.
3. **One question**, answered from the settings the server holds in memory, so
   the desk pays no query. The router asks for a whole module, the writer beside
   the check of permission.
4. **The switch is a policy choice** of the registry of ADR 0021, by
   institution, off by default, with its preview and its History. Turning it on
   or off needs no restart.
   *As built (2026-12-25):* the choice is a row by module in a table of its own,
   not a column of that registry, so that a new module needs no migration and
   the registry of modules stays the only list of them. The preview, the
   version check, the permission, and the History are those of a policy choice.
5. **Nothing is deleted when a module is switched off.** Backup, the export of
   one patron's data, retention, and anonymization go on covering its tables.
   The History already written stays readable.
6. **Switching off is refused with an open obligation**, and the refusal says
   how many and where.
7. **The Koha switch never turns a module on.** It reports use, with counts, and
   offers the button.
8. **What is too small to be a module has no switch**: it appears with its first
   record (a second desk, a kit).

## Alternatives considered

**A. A preference that screens consult**, as Koha. Cheap, and each forgotten
place is an open door. **B. A Cargo feature or a second binary.** Absent for
sure, but a library would change program to change its mind, and the promise is
one binary. **C. A section of `elzevir.toml` for each module.** It is the way of
the protocols, which are matters of installation. A module is a choice of the
institution, made on screen by who has the permission. **D. The registry above
(recommended).**

## Consequences

- One more line in the definition of done of a module: its rows in the registry,
  and the tests that read them.
- The repository moves to the registry in the same card, which proves the
  mechanism on something that already works. The protocols stay where they are.
- A module cannot be switched off for one branch only. The reach of an account
  (`R-02`) and the choices by branch answer that need.

## Proof required

For every module: each route requested with every permission gives 404; each kind
of command leaves the digest of the store unchanged; the snapshot of screens by
permission, the OpenAPI contract, and the recorded SIP2 and OAI-PMH sessions equal
those of before; the number of queries of the patron record and of the record page
does not change.
