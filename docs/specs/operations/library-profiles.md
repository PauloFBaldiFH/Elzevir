# Library profiles

> Status: evolution roadmap card `W4-19`. Pull request 1 (items 1 to 8) keeps the
> profiles as data, which `elzevir init` and the setup screens read. Pull request
> 2 (items 9 to 21) applies and undoes a profile on a screen. Pull request 3
> (items 22 to 28) creates the staff profiles and patron categories of each kind
> of library. Pull request 4 (items 29 to 38) brings the library without fines, and the
> export and import of a library's choices. The card closes at N2, awaiting N4.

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
   | `choices` | Answers to policy choices, each as the settings row stores it |

   Every profile answers the same choices, so going from one profile to another
   leaves no answer of the first behind.

5. **The values are a proposal.** No librarian of any of the four kinds has read
   them, so every profile says `"checked": false`. It changes in the pull request
   that records who read them, and what they changed. The page that lists the
   profiles says so before any is opened, and so does the page of each kind
   (audit of rules, question 20).
6. The generator refuses an unknown field, a repeated key, a rule kind or a
   choice that does not exist, a profile that does not answer the choices of the
   others, and a value that is not a text. A test of the domain passes every
   rule through the checks of the rules screen and requires that the first loan
   of every profile has a limit and a due date. Another passes every answer
   through the checks of its choice.

## 3. A new library

7. `elzevir init --profile` and the setup screens offer the four profiles, and
   the setup screens also "Empty". A profile creates one branch and one
   circulation policy, writes its rules, and answers its choices (item 20). [Circulation
   rules](../circulation/rules.md), items 20 to 24, say what the values are,
   where they come from, and how the switch from Koha takes them out.
8. **Specialized** is new. It lends like any other library: 5 loans of 14 days,
   3 renewals, and 5 holds.

## 4. What each profile answers

9. The values follow the proposal of the third pass of the v7.5 audit
   (document 20, section 7):

   | Question | Public | School | University | Specialized |
   |---|---|---|---|---|
   | A due date stops at the end of the enrolment | No | Yes | Yes | No |
   | An overdue Item stops renewals | Yes | Yes | Yes | No |
   | Staff may authorize a loan over the limit | Yes | No | Yes | Yes |
   | Days of suspension for each day late (`finedays`) | 1 | 1 | 1 | none |
   | Online registration, with the e-mail verified | Yes | No | No | No |

   What the proposal says and a profile leaves out, with the reason:

   - **Fines in money.** An amount depends on the currency and on the
     regulation of each library, so no profile brings one. The library writes it
     in the circulation rules.
   - **Reading history.** It is kept only for a patron who consents, in every
     library ([privacy](../circulation/lgpd.md)). A profile does not decide it.
   - **A limit that only warns**, for the specialized library. The desk either
     asks for an exception or refuses, as in Koha. The profile asks.
   - **Guarantors and loans by the hour.** They belong to a patron category and
     to a circulation policy, which each library names.

## 5. Applying a profile

10. **Where.** Administration > Library profile
    (`/equipe/admin/perfil-da-biblioteca`), with the circulation policy
    permission. The page lists the four profiles. Looking at one compares each
    answer with what the library has:

    | The answer | On the page |
    |---|---|
    | Already in force, whatever its source | In the list "Already as the profile says" |
    | Differs, and the library never answered | Marked to change |
    | Differs, and the library or `elzevir.toml` answered | Not marked, with the note that says who answered |

11. **What changes is what is marked.** Each row shows the value now and the
    value with the profile. Nothing the library decided changes unless the
    person marks it.
12. **Rules.** A profile writes rules for any branch, category, and policy. More
    specific rules go on deciding their cases, and the row says how many there
    are.
13. **Permissions.** Each answer needs the permission of its own page: the
    circulation policy, or money and patron blocks. A row the account may not
    change shows the name of the permission instead of the box, and a form made
    by hand is refused. The writer checks again.
14. **Refusals.** Nothing is written when nothing is marked, when the reason is
    missing or over 500 characters, and when an answer changed since the page
    was read. All the changes are one command, in one transaction.
15. **What is kept.** `library_profile_applications` (migration 464) keeps each
    application: the profile, when, and each answer before and after. The page
    says which profile was applied last and how many of its answers changed
    since.

## 6. Undoing a profile

16. Only the last application that is not undone may be undone, so that no
    value comes back over a later profile. The one the installation made has
    nothing before it and is not undone.
17. Undoing gives back what was saved before each answer, which may be nothing:
    then the file or the default answers again. An answer changed since the
    profile was applied stays as it is, and the page lists it before the person
    confirms.
18. Undoing needs the same permissions and a reason. After it, the application
    before it is the last one.

## 7. History, installation, and Koha

19. The History of the choices shows each application and each undoing, with
    the profile, the reason, and every value before and after. When rules
    changed, the History of the circulation rules shows it too. The last change
    of a choice, on the page of the choices, counts these.
20. `elzevir init --profile` and the setup screens answer the choices of the
    profile with the same command, marked as the installation's. "Empty" and
    the command without a profile answer none.
21. **The switch from Koha takes them out.** A library that comes from Koha did
    not decide what the installation answered. Before it writes Koha's rules or
    choices, the switch empties each answer of the installation that still has
    the profile's value, and the application stops counting. An answer with
    another value is the library's own and stays.

## 8. Staff profiles and patron categories to start with

22. **Where.** Administration > Staff profiles and patron categories to start
    with (`/equipe/admin/perfil-da-biblioteca/cadastros`), also linked from each
    profile on the page of item 10. It opens for who manages staff accounts or
    edits patrons. A row the account may not create names the permission it
    needs, and a form made by hand is refused.
23. **The data.** `staff_profiles` and `categories` in the registry, which each
    profile names in `staff` and `categories`. A staff profile is a list of
    permissions, or `all`. A category has the months of an enrolment, whether
    its patrons have guarantors, and whether they may be guarantors. The
    generator refuses an entry that is not there, a repeated one, and an empty
    list of permissions; a test of the application refuses a permission that
    does not exist, and a profile that could not sign in.
24. **What each kind offers**, from the audit's proposal (document 60, S-SEG-04):

    | Kind | Staff profiles | Patron categories |
    |---|---|---|
    | Public | Librarian, Desk, Technical processing, Volunteer | Adult, Child |
    | School | Librarian, Assistant | Student, Teacher, Staff member, Parent or guardian |
    | University | Librarian, Reference librarian, Circulation, Circulation with exceptions, Technical processing, Acquisitions, Serials, Data protection officer, Direction | Undergraduate, Graduate, Teacher, Staff member, Visitor |
    | Specialized | Librarian, Assistant | Staff member, Visitor |
    | Any, with several branches | Network coordination, besides | |

    Only "Circulation with exceptions" goes past a limit, only the data
    protection officer anonymizes, and apart from the librarian no profile
    writes off a debt, merges patrons, or empties the bin. Like the values of
    item 5, nobody of these libraries has read the lists.
25. **The person marks each one.** Nothing comes marked. A row shows the
    permissions by name and points out the ones to give knowingly
    ([staff profiles](staff-profiles.md), item 44). A name the library already
    uses, without regard to case, says so and has no box. A staff profile whose
    modules are all off is not offered.
26. **What is created is the library's.** Each one is made by the command of its
    own page, with that command's checks and History, under the name in the
    language of the installation. Nothing ties it to the profile of the
    library: undoing the profile (item 16) does not touch it, and it is changed
    or deleted on its own page. The page creates in its order and stops at the
    first refusal, which it names; what was created before stays.
27. **The volunteer only looks up.** The proposal gives a volunteer the return
    of Items too. That needs the permission to operate the desk, which also
    opens patron records, with the full ID number. The profile leaves it out,
    and its row says how to add it.
28. **The installation creates none.** A new library has one account, which may do
    everything, and its first category belongs to whoever registers the first
    patron. The page is there when the library needs it.

## 9. A library without fines

29. **What it is.** "Library without fines" is offered beside the kinds of
    library and adds to any of them. It proposes zero for every circulation rule
    that charges an overdue fine, wherever the rule holds, and no limit for what
    a patron may owe before a loan, a renewal, and a hold. It is previewed,
    applied, undone, and kept in the History like a profile (items 10 to 19). A
    rule for one branch, category, or policy shows which.
30. **Marked.** Each rule that charges comes marked, even though the library wrote
    it: who asks for a library without fines asks for the end of each. A limit
    the library decided comes unmarked, as in item 10, because it also stops who
    owes for a lost Item.
31. **It forgives nothing.** The preview counts the overdue fines still owed and
    the patrons who owe them, says that writing off belongs to the account of
    each patron, and leads to the reports. It names no patron.
32. **What says nothing without fines.** While no rule charges one, the choices
    about the cap of a fine, fines on closed days, and renewing an Item whose
    fine is paid say on their page that they have no effect. They stay in sight,
    so that a library that starts to charge finds them. Fees, lost Items, and
    suspension by days have their own rules, and none of this touches them.

## 10. The choices of another library

33. **The file.** "Download my library's choices" gives a JSON file with what the
    library answered, on the screen or in `elzevir.toml`, and its circulation
    rules for any branch, category, and policy:

    ```json
    {
      "elzevir_profile": 1,
      "choices": { "circulation.due_date.return_before_expiry": "1" },
      "rules": { "issuelength": "14" }
    }
    ```

    An answer the library never gave is not in the file. The choices of the
    catalog and of the modules are not in it either: they depend on the
    collection.
34. **Nothing that is of one library.** A choice whose answer is a text, such as an
    e-mail address, a network, or an organization code, stays out, and so does
    every rule for a branch, a category, or a policy. The page counts both. No
    secret is a policy choice, so none can be there.
35. **Bringing one.** The page takes a file of up to 256 KB and shows the same
    preview as a profile. Nothing changes before the person applies it. What
    the library already answered comes unmarked, and applying needs the same
    permissions and the reason. The application is kept as "Choices of another
    library", and undone like any other.
36. **From a newer version.** An answer or a rule this version does not know, a
    value its choice does not take, and a text are named and stay out; the rest
    is offered. A file in a newer form is refused, and the message says to
    update.
37. **Refused.** What is not a file of choices, what is over the limit, and a file
    with nothing this version knows, each with its message. A rule value goes
    through the checks of the rules screen when it is applied, and one that does
    not pass refuses the whole application.
38. The preview sends the file back with the form, so the server keeps no
    file. The form is read again when it is applied, and an answer that changed
    since the preview is refused as in item 14.

## 11. Proof

| Items | Where |
|---|---|
| 3, 4, 6 | `xtask/src/library_profiles.rs`; `crates/elzevir-domain/src/starting_rules.rs`; `crates/elzevir-app/src/library_profiles/mod.rs` |
| 7, 8, 20 | `crates/elzevir/tests/init.rs`; `crates/elzevir-panel/src/setup.rs` |
| 10 to 19 | `crates/elzevir/tests/library_profile/mod.rs`; `crates/elzevir-store/tests/checkout_policy_choices/library_profiles.rs` |
| 21 | `crates/elzevir-store/tests/checkout_policy_choices/library_profiles.rs` |
| 29 to 32, 34 to 38 | `crates/elzevir-app/src/library_profiles/`; `crates/elzevir/tests/library_profile/without_fines.rs`; `crates/elzevir/tests/library_profile/file.rs`; `crates/elzevir-store/tests/checkout_policy_choices/library_profiles.rs` |
| 22 to 27 | `xtask/src/library_people.rs`; `crates/elzevir-app/src/library_people.rs`; `crates/elzevir/tests/library_profile/people.rs` |

Koha has no equivalent: its web installer asks for one rule and leaves the
preferences at their defaults. There is no parity to prove. The values written
go through the rules and the choices, which have their own proof against the
oracle.
