# Reports a Brazilian library delivers (v0)

> Status: v0, card `RS7-06` of the [Report Studio](../../architecture/03-reconstruction-strategy.md), which delivers the first half of `W4-03`. Basis: [ready reports](reports.md#ready-reports). Exit class: N2.

Some numbers a library gives are asked by law or by a public agency, on a form with definitions of its own. This page says which of those forms Elzevir answers, with the text of the official source and the rule that follows from it, and which it does not, with what is missing. No form is answered from memory.

## 1. How a form becomes ready reports

1. **The source first.** Each form names its official document, the day it was read, and the words that define each number. When the agency publishes a new edition, the words are compared again before the note on the page names the new year.
2. **One ready report for each number**, so that what is on the screen is what goes in the field of the form. The report is a definition like any other: the library opens a copy, sees its conditions, and changes them if its case is another.
3. **What the source does not say is said here.** Where the definition leaves a doubt, the rule chosen is on this page as a choice, never as the words of the agency.
4. **What Elzevir does not record is named**, on the page of ready reports too, so that nobody takes a zero for an answer.
5. The ready reports of a form are offered together, with a note of what to answer and in what order, to the accounts that may see what they show.

## 2. Census of Higher Education (Inep): the library

**Who delivers it:** institutions of higher education, each year. Elzevir answers the part of the library, in the module of the institution.

**Source:** Inep, `Coleção de Manuais de Preenchimento do Censo da Educação Superior 2025, Módulo IES`, sections 1.4 and 1.5 and glossary ([PDF](https://download.inep.gov.br/pesquisas_estatisticas_indicadores_educacionais/censo_da_educacao_superior/orientacoes/manuais/manual_ies_2025_1.pdf), read on 2026-12-23). The information takes as its basis December 31 of the year of the Census.

6. **The numbers of each library.** The form has a page for each library, so the reports have a line for each branch.

   | Field of the form | What the glossary says | Ready report |
   |---|---|---|
   | `número de títulos do acervo de livros impressos` | Titles of books in print. Books and leaflets count. Graduation and `lato sensu` completion papers do not. A work of several volumes, or with several copies, counts once. | **Titles of printed books**: Instances of text, in print, with an Item in the branch |
   | `número de títulos do acervo de periódicos impressos` | Titles of printed serials acquired by purchase, donation, or exchange. | **Titles of printed serials**: Instances of a serial, in print, with an Item in the branch, whatever its issues |
   | `número de títulos de outros materiais` | Titles not in the categories before, such as maps, scores, manuscripts, photographs, and sound discs. Completion papers, dissertations, and theses do not count. | **Titles of other materials**: Instances of any other content, not online, with an Item in the branch |
   | `número de empréstimos domiciliares` | Items lent to be used outside the institution. | **Loans to take home**: loans made in the days asked, by the branch that made them, among those the account reads, without those for use inside the library |
   | `número de assentos`, `número de usuários treinados em programas de capacitação`, `números de empréstimos entre bibliotecas`, exchange of copies, wireless network, accessibility | | None: Elzevir does not record them |

7. **The numbers of the whole institution** (section 1.5). **Electronic titles** counts the Instances online, by content. The glossary takes audiobooks as electronic books. The line of audio may have music too, which is not a book: the library looks before it adds. Open access serials and those of the Capes portal do not count, and Elzevir cannot tell them apart: the library takes them out if it catalogs them.
8. **Titles to check before counting** lists the Items whose record does not say its content, or says a text or a serial that is neither in print nor online. They are in none of the counts. The library completes the record, or adds them by hand: the glossary takes a book on a disc as an electronic one.

### Rules that follow from the source

9. **On the day of reference.** An Item counts when the library had it on the day asked: acquired until that day, or with no day of acquisition recorded, and neither withdrawn nor lost until then. One withdrawn or lost later counts. One withdrawn or lost with no day recorded does not. So the report gives the numbers of December 31 when it runs in March.
10. **Theses do not count anywhere.** A Work is an academic thesis when it has a `bf:dissertation` or the genre "Academic theses" of the Library of Congress, which is what the code of a thesis in an imported MARC record becomes. It is the field "Thesis or course completion paper" of a Work, open to any report. A completion paper whose record says neither is counted as a book until the record says it.
11. **The total of the institution is not the sum of the libraries.** A title in two libraries is counted in each, so the counts of titles by library end with no total. The form asks for each library on its own.

### Choices, where the source does not say

12. **Two editions are two titles.** The glossary counts a work once whatever its volumes and copies, and does not mention editions. An edition is a publication of its own (Instance), with its own ISBN.
13. **Loans are those of the year of reference**, from January 1 to December 31. The glossary gives no period.
14. **A renewal is not another loan.** The glossary speaks of lending an Item out, which happens once.
15. **A text in Braille is among the other materials**, because its content is tactile and it is not printed.
16. **What cannot be told is left out and listed** (item 8), not guessed.

## 3. Forms without a ready report

17. | Form | What was found | What is missing |
    |---|---|---|
    | Register of public and community libraries, `BiblioBr` (National System of Public Libraries, Ministry of Culture) | The public guide of the register asks for the types and the amount of the collection, the monthly mean of loans, the number of registered patrons, and the frequency of service, with no definition of any ([guide](https://www.gov.br/cultura/pt-br/assuntos/sistema-nacional-de-bibliotecas-publicas-snbp/publicacoes-2/guias-e-manuais-1/guia-para-cadastro-de-bibliotecas_divulgacao.pdf), read on 2026-12-23) | The form itself, which is behind the sign-in of the federal government, and its definitions: whether the amount is of titles or copies, and which months make the mean. Until then, "Collection by class and content", "Checkouts, returns, renewals, and in-house uses by branch", and "Registered and active patrons by category" give the numbers it seems to ask |
    | Evaluation of undergraduate courses (Inep) | The search found models that universities wrote for the report on the bibliography of each course, and no form of Inep | The relation between a course, its subjects, and their books, which Elzevir does not have |
    | Reports to regional councils of librarians, to states, and to town halls | Each has its own, and no national form was found | The form of each, from a library that delivers it |

18. A library that delivers a form that is not here can assemble its report by blocks, and send the form to the project so that it comes as a ready report.

## 4. Tests

`crates/elzevir-store/src/reports/census_tests.rs` runs each ready report over a fictional library with one case for each rule: copies and editions, two libraries with the same title, a serial with issues, both ways of saying a thesis, an Item acquired, withdrawn, or lost around the day, online titles, a text on a disc, records that do not say what they are, use inside the library, renewals, and a branch the account does not read. One test shows that every title with an Item on the day is in one count, in the list to check, or is a thesis.
