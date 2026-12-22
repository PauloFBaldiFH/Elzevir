# Call number cases that need a cataloger

> Status: provisional. No cataloger was available to answer these cases, so Paulo asked for the
> most suitable rule to be presumed and the doubts to be written down (2026-12-21).
> Nobody trained in cataloging has reviewed this page.

The [call number](call-number.md) preview has to decide, for each case below, which
text it looks up in the author table. Each case gives the rule in force, what it
rests on, and how sure we are. Read it before changing a rule of the entry or the
title, and update it when a cataloger answers.

**How sure:**

- **Good:** published guidance agrees with the rule.
- **Fair:** the guidance supports it in part, or allows other practices.
- **Low:** sources disagree, or we found none. Do not build on it without a review.

No saved call number depends on these answers. A preview always shows the entry it
used, and a person applies it or types another.

## People and families

| Case | Rule in force | Basis | How sure |
| --- | --- | --- | --- |
| 1. Two people with one name (`Silva, José, 1950-` and `Silva, José, 1972-`) | Same notation. The shelf check warns when the whole number is taken, and a person decides | Cutter adds a decimal digit [C, 3], NLM a digit from 1 to 9 [N, 4.1.4], FURG a letter after the title mark [F, pp. 22-23]. No single practice | **Low** on what to add. Roadmap item CN-13 must offer the options, not pick one |
| 2. Pseudonym (`Tristão de Ataíde` and `Lima, Alceu Amoroso`) | Each Work follows its own main entry, so the books may stand apart | The notation follows the main entry chosen in cataloging [S, p. 6]. UFES marks a book under the pseudonym João de Barro as `J623h` [S, p. 11] | **Fair.** A library may want both names together |
| 3. Person known by a forename (`Teresa, de Ávila, Santa`) | Looks up the forename | The first name mentioned, for names without a surname [S, p. 11] | **Good** |
| 4. Family (`Andrada (Família)`) | Looks up the family name | No source found. It follows the recorded heading | **Low** |
| 5. Compound surname (`Castelo Branco, Camilo`) | Looks up the whole surname | UFES and FURG use the first word of the surname: `B662i` for Boa Morte [S, p. 11; F]. In most tables both give the same row; they can differ where the table splits a surname by a second initial | **Fair** |
| 6. Name with a particle (`Andrade, Carlos Drummond de`, `La Fontaine, Jean de`) | Follows the order of the heading: A and L | Only a prefix that is part of the name counts [S, p. 11] | **Good** |

## Organizations and events

| Case | Rule in force | Basis | How sure |
| --- | --- | --- | --- |
| 7. Government body (`Brasil. Ministério da Saúde`) | Looks up the jurisdiction, `Brasil` | A subordinate body takes the notation of the body or jurisdiction above it. UFES marks a Ministry of Health book as `B823h` [S, pp. 12-13] | **Good** |
| 8. Unit of an institution (`Universidade de São Paulo. Sistema de Bibliotecas`) | Looks up the first word, `Universidade`, by default. The profile can use the first element of the name or the whole heading | The name of the larger institution [S, pp. 12-13]. The first word alone comes from the PHA explanation behind the original rule (section 1 of the specification) | **Good** on the institution, **low** on the first word alone for Cutter-Sanborn |
| 9. Conference (`Congresso Brasileiro de Biblioteconomia (25. : 2013 : Florianópolis)`) | Follows the cataloged main entry. An event entered as main looks up `Congresso` by default; its number and year stay out | Sources disagree. UFES enters event proceedings under the title, with no title mark [S, pp. 9 and 14]. The Library of Congress uses the name of the conference and adds its year [L] | **Low** |

## Titles

| Case | Rule in force | Basis | How sure |
| --- | --- | --- | --- |
| 10. Work without an author (`As mil e uma noites`) | First word after the article, no title mark | [S, pp. 9 and 14; F, pp. 19-20] | **Good** |
| 11. Several authors, none recorded as main (`Química geral`) | The title | More than three authors, or only organizers: the title. Up to three: the first author [S, pp. 9-10; F, p. 20] | **Fair.** With two or three authors the record should name a main entry; the preview says it has none |
| 12. Title in digits, no author (`100 dias entre céu e mar`) | No suggestion until a person types how the title is read | UFES says the usual practice is to turn the number into words, and IFRO requires it [S, p. 8; I, 9.3]. NLM uses `Z999` [N, 4.1.5] | **Good** on using words, **low** on Elzevir choosing them: the reading depends on the language and the title |
| 13. Title in digits, with an author (`1984`) | The same. The title mark may also be left out | Words are the usual practice; the UFES text itself prefers to leave the mark out, because digits file before letters [S, p. 8] | **Fair.** Either is accepted, but a library must keep to one |
| 14. The Bible and other sacred texts | Follows the cataloged main entry and the profile's title rule. No special rule | Sources disagree. UFES gives them the notation of the translator [S, pp. 9 and 17]; FURG catalogs them under the uniform title `Bíblia` [F] | **Low** |
| 15. Translation | The title of the book in hand. The profile can use the preferred title of the Work | Lehnus, cited by UFES, puts a translation beside the original and lets a library treat books in the national language as originals [S, pp. 14-15]. NLM marks it by the original title [N, 4.1.7] | **Fair** |

## Other scripts

| Case | Rule in force | Basis | How sure |
| --- | --- | --- | --- |
| 16. Name or title in another script (`Достоевский, Федор`) | No suggestion until a person types it in Latin letters | No Brazilian source found | **Low** on which transliteration to use |

## What a review should settle first

1. Case 9: whether proceedings go under the event or the title, and whether the
   year of the event belongs in the number.
2. Case 1: what a library adds when two people share a notation.
3. Case 14: translator or uniform title.
4. Case 8: whether new profiles should start with the full name of an institution.

A confirmed answer becomes an example in the tests. Where two libraries differ, it
becomes a choice in the profile, and the default changes only for a stated reason.

## Sources

Read on 2026-12-22. They are teaching and procedure manuals and original
explanations, not the printed tables.

- **[S]** Marcelo Nair dos Santos, [O número de chamada](https://biblioteconomia.ufes.br/sites/biblioteconomia.ufes.br/files/field/anexo/2_1_0_NoChamada.pdf),
  UFES, version 2011/2. It cites Lehnus (1978), which we did not read.
- **[F]** FURG, library system, [Manual de processos](https://biblioteca.furg.br/images/Manual_Processo_fev2021docx.pdf), 2021.
  Much of its author notation section compiles [S], so the two are not independent.
- **[I]** IFRO, [Manual de Serviços da Biblioteca](https://portal.ifro.edu.br/images/Biblioteca_IFRO/Manual_de_Serviços_da_Biblioteca_IFRO.PDF),
  read through an automatic extract. It also refers to [S].
- **[C]** C. A. Cutter, [Explanation of the Cutter-Sanborn author marks](https://archive.org/details/explanationofcut00cutt).
- **[N]** National Library of Medicine, [Shelflisting Procedures](https://www.nlm.nih.gov/tsd/cataloging/shelf.html),
  read through an automatic extract.
- **[L]** Library of Congress, [Shelflisting Manual G 230](https://loc.gov/aba/publications/FreeCSM/G230.pdf),
  read through an automatic extract.
