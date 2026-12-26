# Library profiles

> Status: evolution roadmap card `W4-19`. Pull request 1 (items 1 to 8) keeps the
> profiles as data, which `elzevir init` and the setup screens read. The next
> ones bring applying and undoing a profile on a screen, the staff profiles and
> patron categories of each kind of library, and the export and import of a
> library's choices. The card closes at N2, awaiting N4.

## 1. What a profile is

1. A **library profile** is a coherent starting point for a kind of library:
   public, school, university, or specialized, such as a company's or a
   hospital's. Koha offers hundreds of preferences and no starting point. A
   profile answers the questions together, and the library changes any answer
   afterwards.
2. A profile holds only generic values. It names no institution, branch,
   collection, or local code, and the names people read come from Fluent.

## 2. The registry

3. The registry is `data/elzevir/library-profiles.json`. `cargo xtask codegen`
   validates it and writes
   `crates/elzevir-data/src/generated/library_profiles.rs`: the enumeration
   `LibraryProfile` and its table. `elzevir init --profile` takes the keys of
   the registry, and no other list of profiles has to follow it by hand: the
   setup screens match the enumeration, so a new profile does not compile until
   they name it.
4. `starting_rules` are the circulation rules of a new library whose kind was
   not given, for any branch, category, and policy. Each profile declares:

   | Field | Meaning |
   |---|---|
   | `key` | The stable key, in lower-case letters |
   | `checked` | Whether a librarian of that kind of library read the values |
   | `rules` | Circulation rules that replace a starting rule or add to them |

5. **The values are a proposal.** No librarian of any of the four kinds has read
   them, so every profile says `"checked": false`. It changes in the pull request
   that records who read them, and what they changed.
6. The generator refuses an unknown field, a repeated key, a rule kind that does
   not exist, and a value that is not a text. A test of the domain passes every
   value through the checks of the rules screen and requires that the first loan
   of every profile has a limit and a due date.

## 3. A new library

7. `elzevir init --profile` and the setup screens offer the four profiles, and
   the setup screens also "Empty". A profile creates one branch and one
   circulation policy and writes its rules. [Circulation
   rules](../circulation/rules.md), items 20 to 24, say what the values are,
   where they come from, and how the switch from Koha takes them out.
8. **Specialized** is new. It lends like any other library: 5 loans of 14 days,
   3 renewals, and 5 holds. The public, school, and university profiles write
   what they wrote before the registry.

## 4. Proof

| Items | Where |
|---|---|
| 3, 4, 6 | `xtask/src/library_profiles.rs`; `crates/elzevir-domain/src/starting_rules.rs` |
| 7, 8 | `crates/elzevir/tests/init.rs`; `crates/elzevir-panel/src/setup.rs` |

Koha has no equivalent: its web installer asks for one rule and leaves the
preferences at their defaults. There is no parity to prove, and the values
written go through the rules engine, which has its own proof against the oracle.
