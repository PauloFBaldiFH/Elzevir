# The bases of ISIS (step 5e)

Evidence for delivery 5e of
[ADR 0036](../../../adr/0036-import-step-5-review-and-binary-sources.md)
([specification](../../../specs/catalog/universal-import-v4.md#isis-databases-5e)).
Exit class N2.

**The samples.** Two bases that come with the Perl module
[Biblio::Isis 0.24](https://metacpan.org/release/DPAVLIN/Biblio-Isis-0.24) of
Dobrica Pavlinusic, distributed under the same terms as Perl (GPL or Artistic
License). One was written by WinISIS and one by IsisMarc. The five files, 20 KB
in all, are in `crates/elzevir-app/tests/data/isis/` as they came. Each base
was given five records of books of a library in Croatia, and WinISIS deleted one
of its five. They were opened whole on 2026-12-31: they have authors and
publishers of printed books, and no patron.

**Answer key.** Three things stand in for totals printed by the system:

1. The next number that the `.mst` states: 6 in both, so five records were
   given. Elzevir gives 4 rows and 1 deleted record, and 5 rows.
2. The reading of Biblio::Isis itself, a program that is not ours.
   `biblio-isis.pl` prints every field as that module reads it, and
   `oracle.py --fields` prints the same from its own reading. The two outputs
   were equal on 2027-01-01, byte for byte: 76 fields in the base of WinISIS and
   98 in the one of IsisMarc.
3. `oracle.py`, which shares no code with Elzevir, also builds the tables as
   the specification describes. `winisis.tsv` and `isismarc.tsv` have one line for
   each: its name, its columns, its rows, the SHA-256 of its cells with the
   header, and its deleted records. The test
   `the_bases_of_isis_give_the_rows_an_independent_reading_gives` extracts
   every table with Elzevir and compares the lines.

What the second point does not cover: how a table is made from the fields is a
decision of Elzevir, and the same agent wrote both sides of the third.

**What the manual does not say** and the files show:

- The length of a record is negative in many records. Its absolute value is the
  length.
- A record saved again with fewer bytes is written over the old one, and the rest
  of the old bytes stays. It is so in `fdt21.mst`, a file of IsisMarc itself in
  the same module. So the `.mst` cannot be read without the `.xrf`.

**What is not shown.** The bases are written with code page 852, which is
chosen and not proposed. No base in Portuguese and none of a real size was read.

```sh
D=crates/elzevir-app/tests/data/isis
python3 -I oracle.py $D/winisis/BIBL.mst $D/winisis/BIBL.XRF cp852 $D/winisis/BIBL.FDT
python3 -I oracle.py $D/isismarc/BIBL.mst $D/isismarc/BIBL.XRF cp852
python3 -I oracle.py --fields $D/winisis/BIBL.mst $D/winisis/BIBL.XRF
perl -I Biblio-Isis-0.24/lib biblio-isis.pl Biblio-Isis-0.24/data/winisis/BIBL
```
