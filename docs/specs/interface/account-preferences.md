# Each account's interface preferences

Status: evolution roadmap item `W4-08`. Basis: Pass 3, document 72, section 7 (S-OPE-04) and document 40, section 6. The pinned screens, their letters and the order of the modules came with `W2-10` ([personal navigation](personal-navigation.md)) and stay there.

Two people who share a desk do not read a screen in the same way: one wants tight tables, another wants room between the lines, and each starts the day on another screen. In Koha these choices belong to the installation, or to one browser. Here they belong to the account, so they follow the person to any computer and change nothing for anyone else. **No preference changes a permission, a rule, or what a screen does.**

## The page

1. **Where.** `GET /equipe/preferencias`, "My preferences", a screen of the home that every staff account may open. It is reached by the user menu, by "My navigation", by "Go to" and by the system map, and it returns to the home.
2. **Saving.** One form, one `POST`, with the session's token. "Back to the standard" clears every preference. Leaving the page with changes not saved asks first. A form drawn before another window or another computer saved is refused: it says so, keeps what was chosen, and saving again puts it in place of the other.
3. **Stored on the server, by account** (table `staff_preferences`, one typed row, written by the writer thread). A value that is not chosen is stored as absent and means "as everyone sees it", so a later standard reaches whoever never chose.
4. **When it takes effect.** At once, on every open session of the account, on any computer; other accounts are not touched. A session reads the preferences when it starts. If they cannot be read then, it works with the standard ones: no preference is needed to work.
5. **An account that several people share**, as at a kiosk, has one set of preferences, like it has one password and one History.
6. **History.** Each saving is an entry of the staff account's History ("Own preferences changed"). It names no patron.

## First screen

7. The account may choose the screen that opens after it signs in, among the screens "My navigation" lets it pin: those with an address of their own that it may open. The standard is the home. The home keeps its address, and the mark in the header still leads to it.
8. **The choice gives no access.** The screen passes its own access test at each sign-in. When the account may no longer open it, the home opens in its place and says which screen was chosen, which permission is missing, and what to do; when the library no longer uses that part of the system, or a later version no longer has the screen, it says that. The choice stays stored, so it works again when the permission comes back.
9. The page refuses a screen that the account may not open or that does not exist, names it, and keeps what was chosen.

## Density

10. **Lines of the tables**: standard, compact or roomy. It changes only the space above and below the lines of the tables of the staff screens, on screens from 48rem wide: narrower ones have their own arrangement. The calendar and the item grid, whose cells have their own size, and everything printed stay the same. Text size does not change: the browser's own zoom does that.
11. **Screens with a compact and a full view** (the patron record, the patron list and the catalog; interface §24): the account may open all of them compact, or all of them full. The standard is the one of each screen.
12. `Alt+Z` still changes the screen at hand, and the browser still remembers it (interface §24.1, item 7). What was chosen last wins: the preference counts from the sign-in, or from its saving, until `Alt+Z` is used on that screen. An account without this preference leaves what the browser remembers alone.

## Koha

13. Koha has no first screen by account and no density. The preferences that this item takes from the Koha of the library (`AudioAlerts`, `StaffLangSelectorMode`, `StaffInterfaceLanguages`, `CalendarFirstDayOfWeek`, `FilterSearchResultsByLoggedInBranch`) and the table settings come with the next parts of the item, and are the starting value of the accounts.

## Left out

14. The theme, light or dark, stays in the browser (interface §22, item 9): it depends on the light of the room and on the screen, not on the person.
15. A starting set for each kind of library waits for the segment profiles (`W4-19`).

Tests: `crates/elzevir-app/src/staff_preferences.rs`, `crates/elzevir-store/tests/staff_preferences.rs` (stored, replaced, refused when stale, in the History), `crates/elzevir/tests/entries/preferences.rs` (through the server: the first screen, a lost permission, two sessions of one account, another account untouched, the density and the zoom, the refusals), `e2e/staff-entries.mjs` (by keyboard, in two browsers).
