# Modules that can be switched off

> Status: evolution roadmap card `W7-01`, under
> [ADR 0038](../../adr/0038-module-switch.md). Pull request 1 (items 1 to 13)
> adds the registry and the router. Pull request 2 (items 14 to 20) brings the
> writer, the exports, and the filters. Pull request 3 brings the screen where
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
   | `commands` | How the kinds of its commands in the audit log start, each ending in a dot |

5. A new module starts **off**. The repository starts **on**: it was in every
   library before the registry existed, and an update must not take it away.
6. `cargo xtask check-entries` compares the registry with the router and refuses:
   a route declared in a module's sources that the registry does not list; a
   listed route that no source of the module declares; a route listed twice; a
   hub that does not exist; and a staff screen of the module's hub, other than
   the hub's page, whose address is not a route of the module. It also refuses
   a start of commands that no command of the application has, that does not
   end in a dot, or that covers another one.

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

## 5. The writer

14. The writer asks the same switches as the pages, so the two never disagree.
15. A command of a module that is off is refused before anything is read, the
    permission included. The refusal (`ModuleOff`) names the module for whoever
    sent the command. The database stays as it was, and the audit log gains no
    line. This is what holds when a command does not come from a page: the
    assistant, a command line, a request that was already on its way.
16. A command that belongs to the rest of the system is not refused because it
    meets data of the module. Merging records moves their deposits, an Instance
    with a deposit is kept from deletion (item 12), and the backup copies
    everything.

## 6. The exports and the filters

17. MARC, RDF, and OAI-PMH leave out the deposit of the record: its page, its
    files, and its digital collections. Those addresses would lead nowhere.
18. The filters of the deposits in the staff's catalog (state, digital
    collection, and file format) find nothing and are not shown, as in a
    library with no deposits. They are not dropped: a saved search or a batch
    opened before the switch would then cover the whole catalog. The
    Repository scope of the bar is an unknown scope.
19. The search index keeps what it knows of the deposits, and no page shows it.
    Switched on again, the module needs no reindexing.

## 7. What the repository does not have

20. The repository has no scheduled task, report domain, API path, SIP2
    message, choice, or permission of its own, so the registry has no field for
    them yet. Each enters the registry with the first module that has one, with
    its refusal and its test. An API path is a route, and item 9 already covers
    it.

## 8. Out of scope until pull request 3

21. A record whose copies are all hidden by the rules of the OPAC stays visible
    when it has a published deposit
    ([opac-visibility.md](../catalog/opac-visibility.md)). With the repository
    off it has nothing left to offer. The rule is a view of the database, which
    cannot ask the switches in memory; it is settled when the choice is stored.
22. Switching a module changes what the records export. Telling the OAI-PMH
    harvesters so is part of the command that switches it.

## Tests

- `crates/elzevir/tests/modules.rs`: every route of the registry, by GET and
  POST, as an administrator and as a visitor, compared with an address that
  never existed; the pages and exports that mention the repository, with it on
  and off; each kind of command of the repository, refused with the digest of
  the database unchanged; the filters of the deposits and the scope of the bar.
- `xtask/src/modules.rs`: each disagreement that item 6 refuses.
