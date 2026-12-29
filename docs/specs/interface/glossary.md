# Interface glossary

> Status: v2, item `W1-5c` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), pull requests 1 and 1b (component CMP-9). Based on the vocabulary decisions of the v7.5 audit (Pass 2, document 51, and Pass 3, document 40, section 7, decision E7) and on decision D4 (Patrons, Serials, Acquisitions, Staff).

The interface says one name for each concept, in each language. The glossary is data, `data/elzevir/glossary.json`, and `cargo xtask check-terms` keeps the interface text to it.

## The glossary

1. Each concept has its term in English, its term in Brazilian Portuguese, and a one-line definition in English. The English term comes first, as for every interface text (`CLAUDE.md`).
2. A concept may list, per language, the words and phrases the interface does not use for it (`avoid`), and the messages where such a word still appears with another meaning (`except`), each with its reason. A reason names the other meaning: a file parser is not a person, an entry of a list on a portal page is not a `bf:Item`, Koha's item type is read only at the migration boundary.
3. The BIBFRAME classes keep the ontology's names next to the screen's (Work and "Obra", Instance and "Instância", Item and "exemplar", Hub). The glossary renames no class of the model.
4. A concept without words to avoid is still recorded, so that new text finds its term: the definition says what it names and what it does not.

4a. The [assistant](assistant.md#55-explain-explain) explains the terms from the same file, which `cargo xtask codegen` turns into the table `TERMS` of `elzevir-data`. A definition is therefore written for the staff to read, not only for who writes interface text.

## The check

5. `cargo xtask check-terms` reads the Fluent packs of the staff interface and the OPAC (`crates/elzevir-web-templates/locales/`), the panel (`crates/elzevir-panel/locales/`) and the desktop shell (`desktop/locales/`), in both languages. `cargo xtask ci` runs it.
6. It reads the text people read: the words of each message, each attribute and each variant of a selector. It does not read message keys, variable names, selectors, routes or code, so an avoided word inside an identifier (`funds-users-count`, `bar-scope-checkin`) is not a finding.
7. Words are compared whole and without case: "reader" does not match "readers", and a phrase ("checked in") matches only its words in that order. A hyphen joins a word ("check-in").
8. A finding names the pack, the message, the word and the concept's term. An exception that no longer uses its word is also a finding, so the list of exceptions cannot keep stale entries.

## Decisions this version applies

9. **Patron** ("leitor"). In English, "reader" names only the import's file parser; a person the library serves is a patron, on the OPAC too. In Portuguese, "usuário" no longer names a patron: the module and the bar scope are "Leitores".
10. **Staff account** ("conta da equipe"). The staff sign-in asks for the account ("Conta"), not for a user. The staff who may change a basket or a fund besides its creator or owner (Koha's basket and fund users) are its **managers** ("gestores"). "User" stays only for an account on another system (SSH, SFTP, WebDAV, the tunnel service).
11. **Serials** ("Periódicos"). The module card leads to the Serials hub and is named for it; Acquisitions has its own hub.
12. **Fee** ("tarifa"), **fine** ("multa"), **exchange rate** ("câmbio") and **tax rate** ("alíquota") are four concepts. "Taxa" no longer appears: a charge for a service is a "tarifa" and a currency's value is its "câmbio" (P2-GLO-04, D10).
13. **Return** ("devolução"). English says "return", never "check-in": the bar scope, the notices and the e-mails.
14. **ID number** ("CPF"). English text never says "CPF".
15. **Item** ("exemplar"). Portuguese messages about a copy say "exemplar"; "item" stays for other things called items (an entry of a portal list, a record of the Internet Archive, a backup in the panel).
16. **Status** ("situação") and **invoice** ("nota fiscal") replace "status" and "fatura" in Portuguese.
17. **Circulation policy** ("política de circulação"). Koha's "item type" appears only where the text speaks of Koha data (the import of a Koha export, the report of a switch from Koha). A label part that prints the material type says "Material type".
18. **Catalog** in English is spelled catalog, cataloging, cataloged: the dominant form of the interface. The `[printing] cataloguer` key of `elzevir.toml` keeps its name.

19. **Delete, remove, discard** ("apagar", "retirar", "descartar"). To delete is to make the data stop existing (a saved search, a staff profile, a cover, a portal page, an import batch); to remove is to take something out of a list, a selection or an unsaved form while it goes on existing (an entry of a label batch, a filter, a block of a page, a reason from a list of reasons); to discard is to leave what was typed and not saved. English already says delete, remove and discard; the texts where "remove" made data stop existing now say "delete" (a cover, a portal page, a profile, a note on the board, a backup plan of the panel). Portuguese no longer says "excluir" or "remover": "excluir" stays only where it means to leave out (a search exclusion, a record left out of an import).

19a. **One name for a withdrawn item, a branch, a card and the others of the audit of rules (ACQ-10 and ACQ-11).** A **withdrawn** item is `baixado`, and no longer `retirado` (what a patron does with a hold, and what a list loses) nor `descartado` (what was typed and not saved). A **lost** item is `perdido`, never `extraviado`. A **branch** is `unidade`: `biblioteca` is the institution or another one outside it, and `filial` stays only among the words the search of the choices finds. The **library card** and its number are `carteirinha`; `cartão` is the printed support a card design draws, a bank card, or a card of a page. An **enrolment** is `inscrição`, never `matrícula`, and it is the enrolment that expires, not the `cadastro`, which is the patron record. The total a patron owes is `dívida`; a line of the account is a `débito`. A **fund** is `fundo`, never `verba`; a budget is `travado`. A **guarantor** is `fiador`; `responsável` takes care of a fund or a suggestion. What is paid back is `reembolsado`; `devolvido` is a book.

## Out of scope of this version

20. The verbs save and apply, and the remaining nouns of Pass 2, document 51 (library card and its printed support, Instance and "edição", the loan noun and the checkout verb in English) join in later pull requests of `W1-5c`, each with its corrections, so that every word the glossary lists is enforced from the pull request that lists it.
