# Modules that can be switched off

> Status: evolution roadmap card `W7-01`, under
> [ADR 0038](../../adr/0038-module-switch.md). Pull request 1 (items 1 to 14)
> adds the registry and the router. Pull request 2 brings the writer, tasks,
> reports, the API, and the assistant; pull request 3 brings the screen where
> the library switches a module, with its History and its refusals. Until then
> no library can switch a module off, and nothing changes for anyone.

## 1. What a module is

1. A **module** is a part of the system that a library may not want at all,
   such as the digital repository. A module that is **off** is absent: whoever
   looks for it finds what they would find in a system that never had it.
2. A capability too small to be a module has no switch. It appears with its
   first record.
3. The protocols (SIP2, SRU, Z39.50, OAI-PMH) are matters of installation.
   They stay in `elzevir.toml` and are not modules.

## 2. The registry

4. The registry is `data/elzevir/modules.json`. `cargo xtask codegen` validates
   it and writes `crates/elzevir-data/src/generated/modules.rs`: the
   enumeration `Module` and the table `MODULES`. Each entry declares:

   | Field | Meaning |
   |---|---|
   | `key` | The stable key, in `snake_case` |
   | `starts_on` | Whether a library that never chose has it on |
   | `hub` | The hub of the staff interface that belongs to the module alone |
   | `sources` | The files and folders (ending in `/`) of the web crate that declare its routes |
   | `routes` | Every route of the module, as the router writes it |

5. A new module starts **off**. The repository starts **on**: it was in every
   library before the registry existed, and an update must not take it away.
6. `cargo xtask check-entries` compares the registry with the router and refuses:
   a route declared in a module's sources that the registry does not list; a
   listed route that no source of the module declares; a route listed twice; a
   hub that does not exist; and a staff screen of the module's hub, other than
   the hub's page, whose address is not a route of the module.

## 3. The question

7. The server keeps in memory which modules are on (`ModuleSwitches`). Asking
   costs no query. The answer is one for the whole server: every language of
   the interface reads the same one, and a change applies from the next request.
8. The web layer reaches the ports of a module only through that question, so
   the page of another part of the system cannot use them while it is off.

## 4. The router

9. With a module off, each of its routes answers, by any method and to anyone,
   an administrator included, what an address that never existed answers: 404,
   with the same headers and the same page. The answer comes before the
   session, the permission, and the body are read, so it never asks for a
   sign-in, names a permission, or says that something is switched off. It
   carries no `Allow` header, which the router would write for a method the
   route does not have, and it is not kept by the browser (`no-store`), as the
   module may come back.
10. The page of the module's hub answers the same way. The hub leaves the map,
    the bar, the "New" menu, and the shortcuts, because each of them asks the
    access test of a screen of the hub.
11. The other screens lose what they show of the module. For the repository:
    the scope of the OPAC and staff searches, the "Digital files" block of the
    record page, the card and the cord of the catalog canvas, the address in
    citations, the showcases of deposits, the topics of the contextual help,
    and the deposits of the assistant.
12. An Instance with a deposit is still kept from deletion while the module is
    off, since its data is kept. The refusal gives the reason without the link
    to the deposit's page, which would lead nowhere.
13. Nothing is deleted. Switched on again, the module shows what it had.

## 5. Out of scope of pull request 1

14. The commands of the writer, the scheduled tasks, the report domains, the
    API, the exports (the address of a deposit in MARC, RDF, and OAI-PMH), the
    choices, and the permissions of a module.

## Tests

- `crates/elzevir/tests/modules.rs`: every route of the registry, by GET and
  POST, as an administrator and as a visitor, compared with an address that
  never existed; the pages that mention the repository, with it on and off.
- `xtask/src/modules.rs`: each disagreement that item 6 refuses.
