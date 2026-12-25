# ADR 0046: Controlled extension points in place of plugins

- **Status:** accepted (Paulo, 2026-12-24). He refused plugins and asked for the
  library's own CSS and HTML to be possible if done safely, so items 7 to 9
  were rewritten that day.
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 10, "Extensions".
- **Cards:** `W7-17` (events) and `W7-18` (style and HTML). Roadmap work `T-ADR-18`.

## Context

Koha runs plugins: Perl code of third parties, unpacked into the server, with the rights of
the program and of the database, called from some forty points, the password check and the
fines among them. It also puts the library's own CSS and JavaScript raw into every page.

Paulo asked whether the need is better served by a controlled extension point.

## Decision

1. **No outside code runs inside Elzevir**, in the server or in its pages. A style and a
   piece of HTML are not code, and enter by items 7 to 9.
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
7. **A style of the library**, for the public pages of the OPAC only. The server reads it
   with a CSS parser, keeps what a closed list allows, and says line by line what it left
   out. It never reaches the staff pages, the sign-in, the patron's account, or a page
   that asks for consent.
   - Selectors name a **published list of parts** of the page ("record title", "result
     card", "header"), kept stable between versions. What is not on the list cannot be
     named, so an update does not break a library's style, and a warning, a refusal, or
     the availability of a copy cannot be hidden.
   - No address in it but an image the server keeps (`/media/{id}`): no `@import`, no font
     or picture from outside, which would tell a third party who reads what.
   - No property that takes a part out of its place over the others.
   - It is served as a file of the server, so the page security policy does not loosen.
8. **A piece of HTML of the library** is one more block of the page builder. The server
   keeps the tags and attributes of a closed list and drops the rest, showing what it
   dropped. No script, form, frame, event, or style attribute. Links and images follow the
   rules the other blocks have.
9. **Nobody is locked out.** Both have a preview before publishing, a history with a way
   back to any version, a check of contrast that warns, and an address that opens the OPAC
   without the library's style. They ask for a permission of their own.

## Alternatives considered

**A. Plugins as in Koha.** It gives up the patron boundary, the audit trail, and the single
writer to any archive. **B. Code in a sandbox (WebAssembly)** with declared rights. The
right way if code inside ever becomes necessary. Today it is a surface to defend with no
known use. **C. The library's own CSS and HTML as they are written**, as in Koha. They can hide a
refusal, imitate a button, and load an address from outside. The checked form of items 7
to 9 keeps what is useful and leaves those out. **D. No style and no HTML.** The first
draft of this decision, changed by Paulo. **E. Events and API, with checked style and HTML
(chosen).**

## Consequences

- A library that depends on a Koha plugin has to find it in the study's table or ask for
  the case. The switch lists the plugins installed, by name.
- The page security policy stays as strict as it is.
- The published list of parts is a promise: changing it asks for a note in the release and
  a way for the old names to go on working.
- The parser of CSS and the cleaner of HTML are dependencies to be justified in their pull
  request, with their license, and each has a fuzzing target.
- A Koha's `OPACUserCSS` is shown for review beside the editor and never applied by itself:
  its selectors name Koha's pages. Its JavaScript does not come.

## Proof required

An event for each kind reaches a test server with a valid signature and without any field
of a patron. With the address stopped, the p95 of the checkout does not move. An address
that resolves to the internal network is refused, also when it changes after registering.

A list of hostile styles and pieces of HTML (scripts, addresses in every disguise, parts
covering others, unclosed tags) passes through without any of it reaching the page. With
the strictest style possible, the browser script still finds the availability, the refusals
and the sign-in, and the staff pages are byte for byte the same.
