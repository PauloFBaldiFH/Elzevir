# ADR 0046: Controlled extension points in place of plugins

- **Status:** proposed (draft of 2026-12-24, stage 1 of Paulo's request to bring
  in the Koha modules left out of the roadmap). It decides nothing until he
  answers "Aprovo". The merge of the pull request that adds it is not the
  approval.
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 10, "Extensions".
- **Cards:** `W7-17`. Roadmap work `T-ADR-18`.

## Context

Koha runs plugins: Perl code of third parties, unpacked into the server, with the rights of
the program and of the database, called from some forty points, the password check and the
fines among them. It also puts the library's own CSS and JavaScript raw into every page.

Paulo asked whether the need is better served by a controlled extension point.

## Decision

1. **No outside code runs inside Elzevir**, in the server or in its pages.
2. **Outgoing events** are the extension point: a registered address receives a signed
   message when something happens, with the kind, the moment, and identifiers. No name, no
   card number, no title that a person borrowed.
3. **Details are asked for by the API**, by a system account whose reach the library sets
   (`U-04`).
4. **Events come from the queue of effects**, with new attempts, an end, and a list of what
   was not delivered. A slow or dead address never delays a command.
5. **The list of events is closed and documented**, and grows by a card.
6. **Addresses are https.** Those of the internal network are refused unless the operator of
   the server allows them in `elzevir.toml`.
7. **The look of the pages** changes by the options of appearance. A need not met there
   becomes an option.

## Alternatives considered

**A. Plugins as in Koha.** It gives up the patron boundary, the audit trail, and the single
writer to any archive. **B. Code in a sandbox (WebAssembly)** with declared rights. The
right way if code inside ever becomes necessary. Today it is a surface to defend with no
known use. **C. The library's own CSS only.** It can hide a refusal, imitate a button, and
load an address from outside. **D. Events and API (recommended).**

## Consequences

- A library that depends on a Koha plugin has to find it in the study's table or ask for
  the case. The switch lists the plugins installed, by name.
- The page security policy stays as strict as it is.

## Proof required

An event for each kind reaches a test server with a valid signature and without any field
of a patron. With the address stopped, the p95 of the checkout does not move. An address
that resolves to the internal network is refused, also when it changes after registering.
