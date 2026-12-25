# What an update changed (v0)

> Status: v0, item `W4-07` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), in three parts: what each version had and the comparison (items 1 to 9), the page and the notice, and the portal's maintenance page. Based on: [policy choices](policy-choices.md), the registry of staff screens ([interface](../../UI_BIBFRAME_INTERACTION_SPEC.md), §22, item 5), and the [update of a personal installation](distribution.md#personal-installation-update), which does not change.

An update brings screens and choices that nobody at the library was told about. Release notes are written for every library at once, and the person at the desk does not read them. The installation itself can say what is different, because every screen and every choice is declared in a registry.

## 1. Behavior

### What each version had

1. **A photograph per version.** When the server starts, it records the staff screens and the policy choices of the version that runs, unless the newest photograph already says the same. An ordinary start writes nothing. The photograph is made by the installation, not shipped with the release, so it says what this library really had, whatever versions it skipped.
2. **What it holds.** Of a screen, its address and its name. Of a choice that decides something, its key, its question and its factory value. The names are kept in both languages, because a later version no longer has the text of what it took out. A choice kept without effect is not there: when it starts to decide, it enters as new.
3. **Only the server records it.** No staff request can. The audit log says that a version started for the first time, or started different, without the list.
4. **When it fails**, the server opens all the same, the log says so, and the next start tries again. A version older than a recorded one means that the library went back: the photographs of the newer versions go, so that there is nothing to show, and updating again counts as new. An update that did not work returns the database of the moment before, and with it the photographs.
5. **How many.** The 24 newest versions. The same version started with other contents, as a test build may be, takes the place of what it had.

### The comparison

6. **New, gone, and with another factory value.** Two photographs are compared by address and by key. A version skipped between the two needs nothing: the difference already adds up what each brought. A change of text alone is no difference.
7. **A screen that only changed its address** is the same screen: when one is gone and a new one has the same name, neither is listed.
8. **No photograph before, nothing to compare.** That is a new library, and also the first start of a library that comes from a version older than this item.
9. **A factory value never changes.** A library that never answered a choice follows its factory value, so changing one would change that library in silence. `data/elzevir/factory-values.json` keeps the value each choice was born with. `cargo xtask codegen` adds the new choices to it, and refuses any other value than the one written there. To change one, a migration first stores the value in force for the libraries that never answered. If it still happens, the comparison lists it.

### The page

10. **What changed** (`/equipe/admin/o-que-mudou`, in Administration, Operation). For whoever answers for something an update may change: one of the permissions system, automatic tasks, circulation policy, money policy, privacy policy, and catalog policy. It only reads.
11. **What it lists**, between the version that runs and the one before it, or an earlier one the operator picks: the new choices with their group and the value they came with, the choices with another factory value, the new screens with their module, and the choices and screens that are gone, by the name they had. A name links to its screen when this operator can open it. A screen that needs something chosen first, such as a record, is listed without a link. Equal versions and an installation with no earlier version say so.

### The notice

12. **Once per account.** After an update that changed something, the board of the staff home shows, to the accounts of item 10, how many screens and choices are new or gone. "See what changed" opens the page from the version that account saw last, and "Close this notice" only closes it. Either way it does not come back to that account until another update changes something. Opening the page from the menu closes nothing.
13. **What each account saw last.** An account created later starts at the version of that day, so nothing older is new to it. An account from before the first photograph starts at the oldest version kept. When the library goes back to an earlier version, whoever saw the newer one is at the version in use.
14. **A failure** to read it leaves the home without the notice.

## 2. Koha origins

`about.pl` shows the text of the release and its list of people. Koha has no comparison between two versions of an installation: new preferences come by `installer/data/mysql/db_revs/` with their factory value, and whoever runs the update sees them in the installer's output.

## 3. Parity

Not a parity area.

## 4. Edge cases

- Version skipped, version gone back from, screen taken out, choice taken out, and a choice that starts to decide: items 2, 4, 6 and 7.
- A database restored from a backup of an older version has the photographs of that time, so the comparison starts from there.

## 5. Deviation

None. Koha has no counterpart.

## 6. Out of scope

- Changes that no registry declares, such as a new field on a screen that already existed.
- What changed in the portal and in the server's panel.
