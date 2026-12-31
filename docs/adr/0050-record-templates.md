# ADR 0050: A record template chooses what the form shows, and never what the record keeps

- **Status:** accepted (Paulo, 2026-12-31: question 1 of the cataloging study, "1 a 13, como recomenda").
- **Changes:** decision 5 of [ADR 0003](0003-complete-bibframe.md), which removed collapsed sections and profiles from the forms. Its other decisions stay.
- **Spec:** [record templates](../specs/catalog/record-templates.md).

## Context

ADR 0003 made the form show every property of the ontology, always, so that none could be lost. It worked: the model, the form and the export are complete, and a test watches them.

The cost is the length. A new Work with its first Instance shows 255 fields, the same for a novel, a thesis and a record. The library cannot say which ones it uses, in what order, under what name, or which it requires of a thesis and not of a book. The rules of [what the library expects](../specs/catalog/quality-rules.md) hold for every material, and the [default values](../specs/catalog/record-creation.md) are one set for each content type, so a book and a thesis share them.

Koha answers with MARC frameworks. There the framework **is** the record: on saving, the record is rebuilt from what the form had, and a subfield the framework does not describe is lost unless overlay rules keep it (read in its source, `TransformHtmlToMarc`; the scenarios of the implementation confirm it on the oracle).

## Decision

1. **A library may have record templates** ("modelos de cadastro"). A template says which properties of BIBFRAME the form shows, in which sections and order, under which name and help, with which starting value, and which are required or recommended.
2. **A template is a lens over the form.** The model, the database, the exports and the protocols do not know it. Changing the template of a record and saving nothing else changes no byte of an export.
3. **Every field stays one step away.** "Show all fields" is on the screen for whoever catalogs, always. The template "Complete" is the form of today: it comes with the program and cannot be changed or deleted. A library without templates works as it does now.
4. **Nothing hidden is lost or silent.** A field that has a value and is not in the template is named in a notice with a button that opens it, and saving does not touch it.
5. **"Required" binds a person at the form, and only there.** It stops creating without the value and removing the last one. A record that already lacked it is saved and marked as incomplete. Imports, batches, merges, the API and the protocols are never stopped.
6. **Templates speak of BIBFRAME.** Editable MARC frameworks stay out of scope, as doc 03 says.
7. **The program brings suggestions, turned off,** to be copied after a librarian checks their fields.

## Alternatives considered

- **Keep the complete form only.** Nothing to build, and cataloging stays slow for a library that uses thirty fields.
- **Fixed profiles for each material, written in the program.** What ADR 0003 removed, for a good reason: the program would decide for every library.
- **Frameworks as in Koha.** The description of the form would become the format of the record, and hidden data could be lost.
- **Templates as a lens (chosen).**

## Consequences

- The coverage test of the form goes on measuring the template "Complete".
- The rules of what the library expects and the default values gain "of which template". Those of today hold for every record.
- A test watches the boundary: the modules that write MARC and BIBFRAME cannot depend on templates.
- Small migrations, each in the pull request that uses it: the templates first, then what the form remembers and starts with, what is required, and the source of the values.
- The same mechanism serves the form of patrons later, with its own rules for sensitive data.
