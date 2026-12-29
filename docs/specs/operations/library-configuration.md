# How this library is configured

Card W4-18, seventh pull request. The page answers "how is this library set up?" without a
visit to each screen and without a look at the server's file. Its sources are the choice
registry ([policy-choices.md](policy-choices.md)), the catalog's settings, and `elzevir.toml`
([configuration.md](configuration.md)).

Koha has no such page: `preferences.pl` finds system preferences by name and changes them in
place, and `koha-conf.xml` is seen only on the server.

## The page

1. `GET /equipe/admin/configuracao`, in the Administration hub, for whoever may open the page of
   choices. It only reads: each line leads to the page where the value is changed, or says why
   there is none.
2. It lists, in this order: the pages of rules and registers that the operator may open; every
   choice of the library, in the groups of its page, then the choices of the catalog; and the
   keys of the server's file that are not choices. A choice of a module the library turned off
   is left out, as on the page of choices.
3. Each choice shows its value in force and the source: saved by the library, the server's file,
   Koha's default or Elzevir's. Where the operator lacks the permission that changes it, the line
   names the permission.
4. `?busca=` keeps what every typed word starts a word of, without case or accents, as the
   system map does. A choice is found by its question, search words, subject, options, and the
   name of its key in the file; a key of the file by what it sets and by its name; a page by its
   name and search words. So "multa" finds the rules, the policy and its choices. There is no
   index of its own. A search that finds nothing says so and suggests another word.

## The server's file

5. Every key that `elzevir.toml` takes is declared in `FILE_KEYS`
   (`crates/elzevir-app/src/file_keys.rs`) with where its value is changed:
   - a **choice**, for which the file answers only while the library saved nothing. It shows once,
     among the choices;
   - a **page** of its own, which starts from the file (servers to copy from, the AI services, the
     marks of categories and branches, the format of automatic barcodes);
   - **the file alone**, with the reason: a file on the disk, what the server offers to other
     machines, an outside service, a secret, what is deleted for good, an automatic task, data
     from another system, or a value read once at the start.
6. A test asks each section of the file which names it takes and compares them with the list, so
   a key added to the file and not to the page fails the build.
7. The values are those read when the server started, which are the ones in force. The page says
   that a change in the file counts from the next start. A key the file does not set shows what
   holds without it. A period of erasure nobody set shows "Blank: kept forever". The format of
   automatic barcodes shows what the library saved on its page, which stands over the file
   (audit of rules, CFG-15).
8. **Secrets.** A password, a key, and the name of the user or of the variable that leads to one
   show only "Configured" or "Not configured": the value never reaches the web layer. Of a web
   address only the server and the path are shown, since a user, a password or a key may travel in
   the rest. Lists of tables (servers, terminals, AI services) and tables with names chosen by the
   library show only how many entries they have.
9. The file is never changed from the page. Bringing its values into the library's own choices
   stays on the page of choices (policy-choices.md, item 30).

## Out of scope

- The file of the server's installation (address, port, folders), which the control panel shows.
- Changing a value in place: preview, reason, and history belong to the page of choices.
