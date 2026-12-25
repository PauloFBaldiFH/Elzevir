# Elzevir interface texts, English (primary language).
# Keys: <area>-<page>-<element>. Every key used in a template must exist here
# (checked by the `every_template_key_exists` test).

## Shared
app-name = Elzevir
nav-catalog = Catalog
nav-staff = Staff

## Staff header (interface §22)
bar-scopes = Search in
bar-query = Search term
bar-search = Search
bar-scope-patrons = Patrons
bar-scope-catalog = Catalog
bar-scope-authorities = Authorities
bar-scope-repositories = Repositories
bar-scope-checkin = Return
bar-scope-renewal = Renewal
bar-scope-go-to = Go to
bar-scope-subscriptions = Subscriptions
bar-scope-orders = Orders
bar-scope-contents = News and pages
bar-hint-patrons = Name, ID number or card number…
bar-hint-catalog = Title, author, ISBN or subject…
bar-hint-authorities = Person, organization or controlled subject…
bar-hint-repositories = Title, author or subject of a digital deposit…
bar-hint-checkin = Scan or type the item barcode…
bar-hint-renewal = Scan or type the barcode to renew…
bar-hint-go-to = Type what you want to do, such as holiday or fine…
bar-hint-subscriptions = Title, ISSN or call number…
bar-hint-orders = Title of the ordered work…
bar-hint-contents = Words of a news item or a page…
bar-advanced = Advanced search
bar-suggestions = Suggestions
bar-suggestions-count = { $count ->
    [one] 1 suggestion. The down arrow chooses it.
   *[other] { $count } suggestions. The down arrow chooses one.
}
bar-strip = What the readings did
bar-strip-count = In this sequence: { $done } done, { $refused } refused.
bar-strip-failed = { $code }: the server did not answer; read it again.
bar-strip-over = The list has { $count } codes and the limit is { $limit } at a time, so nothing was sent. Paste it in parts.
bar-strip-clear = Esc with the field empty clears these lines.
keys-title = Keyboard shortcuts
keys-focus-bar = Go to the search bar
keys-screen = On this screen
keys-block-rows = Previous or next family; in a block, the block above or below in its column
keys-block-enter = From the family row, go into its first block
keys-block-columns = The block in the column to the left or right, Items included
keys-block-focus = Focus the block
keys-block-go = Go to the family's Authorities, Hub, Work, Instance or Items
keys-block-cords = See the relationships of the block, and go to the block at the other end
keys-block-edit = Edit the block; on an Item, open the item grid on its row
keys-block-move = Merge an authority, a Hub, a Work or an Instance, or move an Instance or an Item: choose where with the arrows, then Enter
keys-block-new = New family
keys-block-save = Save the block, or the grid's batch
keys-grid-copy = In the item grid, copy the cell above
keys-block-reorder = Move the chip or the row up or down
keys-queue-move = Move the hold chosen up or down in the queue
keys-form-groups = In a form, go to the previous or next group of fields
keys-form-find = In a form, go to a field by its name
keys-zoom = Compact or full view
keys-block-escape = Close what is open, then return to the list; an edit is never dropped in silence
keys-record-section = Previous or next section of the record, from an empty field
keys-record-loan = Choose the next or previous loan, from any field
keys-record-mark = Mark or unmark the chosen loan
keys-record-renew = Renew the marked loans; without marks, the chosen one, or all
keys-record-due = Choose the due date of the next checkout
keys-record-pay = Go to the payment in the Account section
keys-record-slip = Open the checkout slip
keys-choose-merge = Merge: choose the authority to keep with the arrows, then Enter. Esc cancels.
keys-choose-merge-record = Merge: choose the block that stays with the arrows, then Enter. Esc cancels.
keys-choose-move = Move: choose where with the arrows, then Enter. Esc cancels.
keys-choose-none = No block on this screen can receive it. Open the family it goes to, then press M again.
keys-drop-merge = Drop to merge the two. The next step compares them.
keys-drop-move = Drop to move it here. The next step asks to confirm.
bar-field = in { $field }
bar-new = New
bar-new-record = New record
bar-new-patron = New patron
bar-new-repository = Digital deposit
bar-new-subscription = New subscription
bar-new-suggestion = New purchase suggestion
bar-new-news = New news item
bar-theme = Switch between light and dark
bar-product = Staff area
bar-menu = Open main menu
bar-close = Close
bar-navigation = Navigation
bar-ai = AI
help-title = AI · Local help
help-loading = Looking up instructions…
help-failed = Help is unavailable. Check that you are still signed in and have access to this task.
help-tab = Opens in a new tab
help-search = In the catalog, search by title, author or ISBN. To combine terms or limit the publication year, open advanced search with Alt+K.
help-advanced = Choose a field for each row. Use AND to require both terms or OR to accept either. Each new row combines with all the rows above it. Press Enter to search.
help-photos = Select one to three JPEG photos. Large ones, such as those of a phone, are made smaller in the browser before they are sent. Exclude personal details from the image. Check the transcription and ISBN against the book before approving any fields.
help-daily = A daily limit of AI requests was reached. You can still check the catalog, review existing results or enter the record manually. New requests resume at midnight.
help-settings = In the AI Center you choose the provider and type its key, test the models and turn each function on or off. Changes take effect at once, unless the server’s file already decided.
guided-label = Describe a new public catalog search
guided-example = Find works by “Silva” about “botany” between 1990 and 2005
guided-title-example = Find works titled exactly “The garden” published by “North Press” since 1998
guided-privacy = To exclude a field, try about “River” except by “Mira”. Leave out personal details. Opening results puts the filters in browser history.
guided-preview = Review filters
guided-preparing = Preparing filters…
guided-searching = Looking for possible works in the public catalog…
guided-stop = Stop waiting
guided-stopped = Stopped waiting. You can edit the request or try again.
guided-unsupported = Check the fields, double quotes and years. Use up to 512 characters or try advanced search.
guided-open = Search the public catalog in a new tab
guided-clues = I remember a few words
guided-hint = Try “a story about winter wind” without the quotes. Each word after the introduction must appear in the title, a contributor’s name, a subject or the summary. Leave out personal details.
guided-find = Find possible works
guided-invalid = The request exceeds the 256-character limit for remembered words. Shorten it and try again.
guided-missing-word = This search needs at least one remembered word. Type a word from the work.
guided-conjunction = This search needs a word on each side of “and” or “e”. Add the missing word or remove the conjunction.
guided-alternative = This search requires every remembered word. Search for each alternative separately.
guided-operator = This search treats a word as a filter or exclusion. Uncheck the remembered words option to describe filters.
guided-letters = Remembered words must contain only letters. Remove numbers, punctuation and line breaks, or switch to filters for dates.
guided-word-length = A remembered word exceeds 32 letters. Shorten it or try a different word.
guided-word-count = This search accepts up to 6 remembered words. Remove a word and try again.
guided-empty = No match confirmed in the first 12 public results. Try fewer words.
guided-results = Possible works · Open a title in a new tab to check the record.
guided-question = Which title looks familiar? Review your words before searching again.
guided-add-word = Add “{ $word }”
guided-unavailable = Catalog search is unavailable. Try again later.
help-report-request = Try “Compare returns by branch last month with at least 10 returns”. Choose one period and at most one condition on a selected count. Review the dates before running. For more filters, open the block editor.
help-report-editor = Check the columns and dates. A filter compares each branch total to the integer parameter. Run the preview to see your changes. Saving keeps the columns and filter, so check the dates and parameter again when reopening.
help-report-preview = Open “Explain this preview” to check the period and any limits. Subtotals cover only the displayed rows. An empty sample does not establish zero activity. Run the preview again after editing.
help-deposit = Start a draft for the selected Instance. Before publishing, make sure the Instance is visible in the public catalog and the public primary file has an intact current version. Check the access of each attachment.
help-deposit-file = Enter a label, choose the role and access, then add the logical file. Upload its first version on the file card. A deposit can have one primary file. Keep administrative documents staff only.
help-deposit-version = Upload a new version on this card to replace the current one. Withdrawing a version never restores an older one. Withdrawing the current public primary version of a published deposit also requires withdrawing the deposit.
help-deposit-collection = Find the collection by name or create it first. Select it and choose “Associate collection”. Creating a collection does not associate it. Membership helps people find the deposit and keeps file access unchanged.
help-call-profiles = A profile says how a call number is made. Under “Start from a ready profile”, choose the one closest to your library, read a book’s barcode under “Try with a book of the library” and look at the number before you save. Then say which collection or home branch uses the profile, or make it the library default. A new profile changes no saved item.
help-call-tables = To install a table, open “Check an author table file”, preview it, correct the lines it points out, then review and publish it. Publishing changes the next numbers and no saved item, and an earlier version can be selected again. Then open “Inspect author tables”, which shows the line a name takes, and compare a few names with your printed table.
help-call-generate = Choose the profile and press Alt+G for the active row. Read why the number came out so, its neighbors on the shelf and whether another book has it. “Adjust entry and title mark” corrects this one book. “Apply to draft” fills the row, and nothing is saved until you save the grid.
help-call-check = Nothing changes here. Compare the numbers, open a result and look at the book before you decide: a different number may be right. Pick the items the library numbered on purpose and choose “Keep these numbers”. For the others, “Use the numbers of the profile…” shows each change before you confirm.
help-call-batch = To change many numbers, start from “Check call numbers” in a list of items and review each change. Each change of many items gets a number and stays in this list. Open it to see what became of each item or to undo it whole. An item that someone edited since then stays as it is. Afterwards, replace the labels.
help-call-labels = The number of these items changed and the book still has the old label. Pick the items, print the labels and stick each one on its book. Only then choose “The new label is on the book”. If the print fails, print again: nothing was marked. The list follows the old numbers, which is where the books are.
help-other = There is no documented procedure for this screen yet.
bar-lists = Lists
bar-user-menu = Open operator menu
privacy-policy = Privacy policy
active-branch = Active branch
active-branch-change = Active branch: change where this session works
active-branch-choose = Work at:
active-branch-refused-title = The branch was not changed
active-branch-unknown = Branch number { $number } does not exist; it may have just been deleted.
active-branch-beyond-reach = This account does not work at { $branch }.
active-branch-stays = This session stays at { $branch }.
active-branch-choose-again = Choose another branch in the header, or go back to the screen you were on.
active-branch-back = Back to the screen you were on
service-back = Back to the service
service-lend = Lend to the patron being served
service-lend-ask = Lend to { $name }, card { $card }?
service-lend-cancel = Cancel
service-end = End service
service-end-again = Press Esc again to end the service.
service-end-typed = Something typed here is not saved. Save it or clear it before ending the service.
service-ended = Service ended. Read the next card.
service-same-card = This is the card of the patron being served.
service-changed = Previous service ended.
service-none = No service in progress: it ended, or 15 minutes went by without activity. Read the patron's card again.
opac-product = Online catalog · OPAC
module-patrons = Patrons
module-cataloguing = Catalog
module-reports = Reports
module-administration = Administration
hub-circulation = Circulation
hub-patrons = Patrons
hub-catalog = Catalog
hub-authorities = Authorities
hub-repository = Repository
hub-serials = Serials
hub-acquisitions = Acquisitions
hub-reports = Reports
hub-portal = Portal
hub-administration = Administration
hub-do-now = Do now
hub-lists = Lists
hub-records = Records
hub-print = Print
hub-records-and-policy = Records and policy
hub-to-administration = More records and policy under Administration
hub-others = Other hubs
nav-title = My navigation
nav-intro = What your account shows first, on any computer. It changes nothing for anyone else and gives no permission.
nav-pins = Pinned screens
nav-pins-hint = They come first on the home, in the menu and on the system map. A letter opens the screen with Alt from any staff screen.
nav-pin-screen = Pinned screen { $number }
nav-pin-letter = Letter of pinned screen { $number }
nav-pin-none = No screen
nav-letter-none = No letter
nav-hubs = Order of the modules
nav-hubs-hint = The modules follow these numbers, from the lowest to the highest. Two with the same number keep their usual order.
nav-save = Save my navigation
nav-reset = Back to the standard
nav-back = Back to the home
nav-saved = Your navigation was saved.
nav-changed = Your navigation was saved in another window after this page opened. What you chose is still here: save again to put it in place of the other.
nav-left-out = { $count ->
    [one] One pinned screen is not listed, because your account may not open it now. Saving here removes it.
   *[other] { $count } pinned screens are not listed, because your account may not open them now. Saving here removes them.
}
nav-too-many = { $count } screens were chosen, and an account pins up to { $limit }. Leave some out and save again.
nav-screen-twice = “{ $screen }” was chosen twice. Keep it on one line and save again.
nav-screen-unknown = “{ $screen }” cannot be pinned: it does not exist or your account may not open it. Choose another screen and save again.
nav-letter-twice = Alt+{ $letter } was given to two screens. Give one of them another letter and save again.
nav-letter-unknown = Alt+{ $letter } is not free for pinned screens. Choose one of the letters offered and save again.
nav-letter-alone = Alt+{ $letter } is on a line without a screen. Choose the screen it opens, or leave the letter out, and save again.
prefs-title = My preferences
prefs-intro = How the interface looks to your account, on any computer. It changes nothing for anyone else and gives no permission.
prefs-to-nav = Pinned screens and the order of the modules are in My navigation.
prefs-from-nav = The first screen and the space between lines are in My preferences.
prefs-first = First screen
prefs-first-hint = It opens after you sign in. The home stays one click away, on the mark at the top.
prefs-first-home = The home
prefs-first-kept = { $screen } (your account may not open it now)
prefs-density = Lines of the tables
prefs-density-hint = The space above and below each line. On a narrow screen and on paper nothing changes.
prefs-density-standard = Standard
prefs-density-compact = Compact: more lines on the screen
prefs-density-roomy = Roomy: more room between the lines
prefs-view = Screens with a compact and a full view
prefs-view-hint = The patron record, the patron list and the catalog. Alt+Z still changes the screen you are on.
prefs-view-standard = Each screen as usual
prefs-view-compact = Open compact
prefs-view-full = Open full
prefs-language = Language of the staff interface
prefs-language-library = The library's ({ $language })
prefs-language-hint = It changes only what your account reads. What goes to patrons and vendors, on paper or by e-mail, stays in the library's language.
prefs-week = First day of the week
prefs-week-library = As the library chose ({ $day })
prefs-week-hint = Where the weeks of the library's calendar start. It changes no closed day and no due date.
prefs-sound = Sounds of the desk
prefs-sound-library-none = As the library chose (no sound)
prefs-sound-library-every = As the library chose (with sounds)
prefs-sound-none = No sound
prefs-sound-attention = Only for what needs attention
prefs-sound-every = For what needs attention, and another for what went well
prefs-sound-hint = For who reads barcodes without looking at the screen. What a sound says is always written too.
prefs-sound-try = Try the sounds
prefs-sound-played = First the one for what went well, then the one for attention. If you heard nothing, check the volume of this computer.
prefs-sound-blocked = This browser did not let the page make a sound. Allow sound for this address in the browser's settings.
prefs-save = Save my preferences
prefs-saved = Your preferences were saved.
prefs-changed = Your preferences were saved in another window or on another computer after this page opened. What you chose is still here: save again to put it in place of the other.
prefs-first-unknown = “{ $screen }” cannot be the first screen: it does not exist or your account may not open it. Choose another screen and save again.
prefs-first-refused = Your first screen is “{ $screen }”, and your account no longer has the permission it needs: { $permission }. The home opened in its place. Ask who keeps the staff accounts for the permission, or choose another first screen.
prefs-first-closed = Your first screen is “{ $screen }”, which your account cannot open now. The home opened in its place. Ask who keeps the staff accounts, or choose another first screen.
prefs-first-gone = The first screen you had chosen no longer exists in this version. The home opened in its place. Choose another first screen.
prefs-or = or
# The columns and the order of one list (account-preferences.md, items 16 to 24).
list-columns = Columns
list-columns-hidden = { $count ->
    [one] Columns ({ $count } left out)
   *[other] Columns ({ $count } left out)
}
list-columns-show = Show these columns
list-order-choice = Order of the list
list-order-keep = Always open this list in the order it has now
list-choices-hint = It is kept for your account alone, on any computer. A CSV file still brings every column.
list-choices-save = Keep my choice
map-title = System map
map-filter = Find a screen by its name or what it is for
map-filter-button = Find
map-all = Show every screen
map-count = { $count ->
    [one] 1 screen you may open
   *[other] { $count } screens you may open
}
map-none = No screen you may open matches “{ $query }”.
hub-pending = Pending
hub-recent = Recent
hub-recent-line = { $name } · { $when }
hub-recent-desk = Desk service
hub-recent-item = Item { $barcode } · { $title }
hub-pending-holds-to-pull = { $count ->
    [one] 1 title with holds to pull
   *[other] { $count } titles with holds to pull
}
hub-pending-waiting-holds = { $count ->
    [one] 1 hold waiting for pickup
   *[other] { $count } holds waiting for pickup
}
hub-pending-notices-to-print = { $count ->
    [one] 1 notice to print
   *[other] { $count } notices to print
}
hub-pending-expiring-subscriptions = { $count ->
    [one] 1 subscription ending within 30 days or ended
   *[other] { $count } subscriptions ending within 30 days or ended
}
hub-pending-suggestions = { $count ->
    [one] 1 purchase suggestion to evaluate
   *[other] { $count } purchase suggestions to evaluate
}
hub-pending-late-order-lines = { $count ->
    [one] 1 late order line
   *[other] { $count } late order lines
}
hub-pending-shared-identifiers = { $count ->
    [one] 1 group of authorities with the same identifier
   *[other] { $count } groups of authorities with the same identifier
}
hub-pending-unrecorded-headings = { $count ->
    [one] 1 heading without an authority record
   *[other] { $count } headings without an authority record
}
hub-pending-headings-to-link = { $count ->
    [one] 1 heading to link to its authority record
   *[other] { $count } headings to link to their authority records
}
hub-pending-unused-authorities = { $count ->
    [one] 1 authority no Work names
   *[other] { $count } authorities no Work names
}
hub-pending-incomplete-records = { $count ->
        [one] 1 incomplete record
       *[other] { $count } incomplete records
    }
hub-pending-titles-to-catalog = { $count ->
        [one] 1 title received to catalog
       *[other] { $count } titles received to catalog
    }
hub-pending-desk-records = { $count ->
        [one] 1 minimal record to review
       *[other] { $count } minimal records to review
    }
hub-pending-duplicate-records = { $count ->
    [one] 1 group of records that may be one
   *[other] { $count } groups of records that may be one
}
hub-pending-past-bin = { $count ->
    [one] Bin: 1 deletion past its period
   *[other] Bin: { $count } deletions past their period
}
hub-pending-staged-batches = { $count ->
    [one] 1 import batch staged
   *[other] { $count } import batches staged
}
hub-pending-authority-imports = { $count ->
    [one] 1 authority batch to review
   *[other] { $count } authority batches to review
}
hub-pending-patron-imports = { $count ->
    [one] 1 patron registration batch to review
   *[other] { $count } patron registration batches to review
}
hub-pending-self-registrations = { $count ->
    [one] 1 registration from the public catalog
   *[other] { $count } registrations from the public catalog
}
hub-pending-detail-requests = { $count ->
    [one] 1 request to change details
   *[other] { $count } requests to change details
}
hub-pending-enrolments-ending = { $count ->
    [one] 1 enrolment about to end
   *[other] { $count } enrolments about to end
}
hub-pending-grown-patrons = { $count ->
    [one] 1 patron over the ages of their category
   *[other] { $count } patrons over the ages of their category
}
hub-pending-erasure-requests = { $count ->
    [one] 1 request to erase data
   *[other] { $count } requests to erase data
}
hub-pending-discharge-requests = { $count ->
    [one] 1 request for a discharge
   *[other] { $count } requests for a discharge
}
tool-import = Import records
tool-holds-to-pull = Holds to pull
tool-holds-waiting = Holds waiting for pickup
tool-hold-queues = Hold queues by title
tool-printed-notices = Printed notices
tool-notice-center = Notice center
tool-registries = Branches and policies
tool-rules = Circulation rules
tool-koha-switch = Switch from Koha
tool-notices = Notices
tool-calendar = Library calendar
home-mural = Notice board
home-new-note = + New note
home-modules = Main modules
home-customize = Customize
home-show-all = Show all
home-welcome-kind = Institutional
home-welcome-text = Welcome to Elzevir! Use the top bar to search the catalog, find patrons, check items in or renew them. Customize your screen to fit the library's routine.
home-welcome-author = Elzevir team
home-welcome-when = Introduction

## OPAC
opac-home-title = Library catalog
opac-home-search-label = Search the catalog
opac-home-search-placeholder = Title, author, subject or ISBN…
opac-home-search-button = Search
opac-scope = Catalog
opac-scope-repository = Repository
opac-hint-repository = Title, author, subject or digital collection…
opac-repository-none = No published digital deposits.
opac-recent = Last cataloged
opac-recent-none = Nothing cataloged yet.
opac-recent-previous = Previous titles
opac-recent-next = Next titles
opac-carousel-new-titles = New on the shelves
opac-carousel-role = carousel
opac-carousel-previous = Previous cover
opac-carousel-next = Next cover
opac-carousel-pause = Pause
opac-carousel-play = Play
opac-carousel-position = Title { $place } of { $total }
opac-welcome-kind = Welcome
opac-welcome-text = Welcome to the online catalog! Search for books, authors and subjects, and see the titles cataloged last.
opac-welcome-author = Library
opac-account = Patron account
opac-login-title = Sign in to the catalog
opac-login-hint = See your loans, holds and renewals.
opac-login-card = Card number
opac-login-password = Password
opac-login-submit = Sign in
opac-login-soon = Patron sign-in is coming soon.
nav-to-staff = Staff area
nav-to-opac = Online catalog

## Staff login
staff-login-title = Staff sign in
staff-login-user = Username
staff-login-password = Password
staff-login-submit = Sign in
staff-login-welcome = Welcome to the staff area
staff-login-welcome-lead = Sign in to catalog, lend and look after the collection.
staff-login-invalid = Invalid username or password.
staff-login-waiting = Too many refused attempts for this username from this computer or network, so the password was not checked.
staff-login-wait-seconds = { $seconds ->
    [one] Wait 1 second before trying again.
   *[other] Wait { $seconds } seconds before trying again.
}
staff-login-wait-minutes = { $minutes ->
    [one] Wait 1 minute before trying again.
   *[other] Wait { $minutes } minutes before trying again.
}
staff-login-not-staff = This account cannot use the staff interface.
staff-login-unavailable = Sign in is temporarily unavailable. Try again shortly.

## Staff home
staff-home-title = Staff interface
staff-home-signed-in-as = Signed in as
staff-home-administration = Administration
staff-home-logout = Sign out

## OPAC results
opac-library-pages = Library pages
opac-results-title = Search results
opac-results-count = { $count ->
    [one] 1 result
   *[other] { $count } results
}
opac-results-none = Nothing found for “{ $query }”.
opac-results-none-asked = Nothing matches this search.
opac-results-pages = Result pages
opac-results-previous = Previous
opac-results-next = Next
opac-availability-available = { $available } of { $items } available
opac-availability-none = No copies available
opac-availability-no-items = No copies
opac-availability-online = Available online
opac-online-open = Open online

## OPAC record
opac-record-contributors = Authors
opac-record-material = Type
opac-record-publication = Publication
opac-record-classification = Classification
opac-record-subjects = Subjects
opac-record-identifiers = Identifiers
opac-record-languages = Languages
opac-record-summary = Summary
opac-record-audience = Audience
opac-record-genres = Genre and form
opac-record-other-titles = Other titles
opac-record-contents = Contents
opac-record-notes = Notes
opac-record-series = Series
opac-canvas-here = You are here
opac-canvas-more-works = { $count ->
    [one] One more work in this family
   *[other] { $count } more works in this family
}
opac-record-items = Copies
opac-record-no-items = This record has no copies.
opac-record-online-only = Available online: see “Online access” in the record.
opac-record-online = Online access
opac-record-related = Related resources
opac-record-files = Digital files
opac-record-files-link = Permanent link
opac-subscriptions = Subscriptions
opac-subscriptions-count = { $count ->
    [one] There is one subscription for this title.
   *[other] There are { $count } subscriptions for this title.
}
opac-subscription-closed = This subscription is closed
opac-subscription-period = Subscription
opac-subscription-latest = { $count ->
    [one] The latest issue
   *[other] The { $count } latest issues
}
opac-subscriptions-more = More details: every issue by year
opac-serial-issues-title = Issues
opac-serial-issues-back = Back to the record
opac-serial-issues-summary = Subscriptions in short
opac-serial-issues-by-year = Every issue by year
opac-serial-issues-none = No issue has a date yet.
opac-serial-issues-count = { $count ->
    [one] one issue
   *[other] { $count } issues
}
opac-serial-issues-note = Note
opac-serial-issues-started = The first subscription was started on
opac-serial-issues-ended = The subscription ended on
opac-serial-issues-available = Available issues
opac-serial-issues-unavailable = Unavailable issues
opac-serial-issues-history-note = Issues summary
opac-serial-issues-date = Date
opac-serial-issues-received = Date received
opac-serial-issues-subscription = Subscription
opac-record-no-files = No files are currently available for download.
opac-record-file-label = File
opac-record-file-role = Role
opac-record-file-format = Format
opac-record-file-size = Size
opac-record-file-actions = Actions
opac-record-file-download = Download
opac-record-file-view = View
opac-digital = Digital
file-format-pdf = PDF
file-format-image = Image
file-format-audio = Audio
file-format-video = Video
file-format-spreadsheet = Spreadsheet
file-format-text = Text document
file-format-other = Other file
file-size-bytes = { $bytes } B
file-size-kilobytes = { $whole }.{ $tenth } KB
file-size-megabytes = { $whole }.{ $tenth } MB
file-size-gigabytes = { $whole }.{ $tenth } GB
opac-record-item-branch = Library
opac-record-item-location = Shelf
opac-record-item-call-number = Call number
opac-record-item-status = Status
opac-not-found-title = Record not found
opac-not-found-back = Back to the catalog
opac-withdrawn-title = Record withdrawn from the catalog
opac-withdrawn-text = This record was in the catalog and is no longer. If you still need the material, ask at the library.

## Item status
item-status-available = Available
item-status-not-for-loan = Not for loan
item-status-on-order = On order
item-status-damaged = Damaged
item-status-lost = Lost
item-status-withdrawn = Withdrawn
item-status-restricted = Restricted
item-status-on-loan = On loan, due { $date }
item-status-in-transit = In transit
item-status-on-hold = On hold for a patron

## Content and carrier, as their icons say them (bibframe-completo.md, item 15)
content-text = Text
content-notated-music = Notated music
content-audio = Audio
content-moving-image = Moving image
content-still-image = Still image
content-serial = Serial
content-tactile = Tactile
content-cartography = Cartography
content-object = Object
content-multimedia = Multimedia
content-mixed = Mixed material
content-dataset = Dataset
carrier-print = Print
carrier-online = Online
carrier-disc = Disc

# Staff catalog listing
staff-home-catalog = Catalog
staff-catalog-title = Catalog
staff-catalog-next = More records
staff-catalog-empty = Nothing to show.
facet-strip-label = Narrow the listing
facet-families = { $count ->
    [0] No families
    [one] One family
   *[other] { $count } families
}
facet-remove = Remove this filter
facet-clear = Clear filters
list-label = Work lists
list-all = Whole catalog
list-newest = Cataloged last
list-published = Newest published
list-relevant = Most relevant
list-empty = Nothing in this list.
saved-list-menu = Saved
saved-list-none = No saved list yet.
saved-list-choose = Saved list
saved-list-new = New list…
saved-list-name = Name of the new list
saved-list-add = Add to list
saved-list-remove = Remove from this list
saved-list-delete = Delete list
saved-list-delete-confirm = Click again to delete
saved-list-error-name = Give the list a name of up to 100 characters.
saved-list-error-taken = Another list has this name.
saved-list-error-full = A list holds at most 5,000 families.
saved-list-error-unknown = This list no longer exists.
list-error-name-missing = The list needs a name.
list-error-name-too-long = A list's name takes at most 100 characters.
list-error-name-taken = Another list already has this name.
list-error-too-many-entries = A list holds at most 5,000 titles.
list-error-too-many-lists = A patron keeps at most 100 lists.
list-error-unknown = This list no longer exists.
list-error-owner-only = Only the owner of this list may do this.
list-error-too-many-links = A list has at most 20 links waiting. Cancel the links first.
list-error-too-many-sharees = A list is shared with at most 50 people.
list-error-link-gone = This link no longer works; ask for a new one.
list-error-own-list = This list is already yours.
list-error-already-shared = This list is already shared with you.
list-error-not-sharee = This person no longer shares the list.
list-error-owner-stays = The owner cannot leave the list; delete it or pass it on.
list-error-unknown-instance = One of these records is no longer in the catalog.
tool-library-lists = Library lists
library-lists-title = Library lists
library-lists-hint = Lists of titles the library publishes in the OPAC, such as new arrivals or reading suggestions. A new list stays out of the OPAC until you publish it.
library-lists-new = New list
library-lists-create = Create list
library-lists-empty = The library has no lists yet.
library-lists-back = All library lists
library-list-name = Name
library-list-sort = Order
library-list-state = In the OPAC
library-list-titles = Titles
library-list-published = Published
library-list-unpublished = Not published
library-list-is-published = Patrons see this list at
library-list-is-unpublished = Only staff see this list. Publish it when it is ready.
library-list-publish = Publish in the OPAC
library-list-withdraw = Withdraw from the OPAC
library-list-details = Name and order
library-list-add = Add by barcode
library-list-barcodes = Barcodes
library-list-barcodes-hint = One or more barcodes, one per line or separated by spaces, up to 500. The record of each copy is added once.
library-list-add-button = Add to the list
library-list-select = Select
library-list-record = Record
library-list-added = Added on
library-list-hidden = Hidden from the OPAC
library-list-remove = Remove the selected titles
library-list-pages = Pages of the list
library-list-previous = Previous page
library-list-next = Next page
library-list-delete = Delete this list
library-list-delete-warning = The list goes away for good. The records stay in the catalog.
library-list-delete-confirm = Delete the list
library-list-deleted = The list "{ $name }" was deleted.
library-list-saved = The list was saved.
library-list-too-many-barcodes = Send at most 500 barcodes at a time.
library-list-unknown-barcodes = No copy has these barcodes: { $barcodes }. The others were added.
library-list-title-count = { $count ->
    [0] No titles
    [one] { $count } title
   *[other] { $count } titles
}
library-list-join-selection = Add to library list
library-list-join-instance = Library list
library-list-join-instance-label = Add this record to one of the library's lists
library-list-join-title = Add to a library list
library-list-join-what-selection = Every record of the selected families, in the order you selected them.
library-list-join-what-instance = This record only.
library-list-join-list = List
library-list-join-new = New list…
library-list-join-close = Close
library-list-join-apply = Add
library-list-join-failed = The list could not be saved. Try again.
library-list-join-open = Open the list
library-list-adding-existing = Add to a list you have
library-list-adding-hint = A title already in the list stays where it is. Up to 5,000 titles fit in one list. A new list stays out of the OPAC until you publish it.
library-list-join-done = { $count ->
    [one] The list "{ $name }" now has one title.
   *[other] The list "{ $name }" now has { $count } titles.
}
opac-lists-title = Lists
opac-lists-none = The library has not published any list yet.
opac-lists-all = All lists
opac-list-sort = Order
opac-list-sort-apply = Sort
opac-list-empty = This list has no titles to show yet.
opac-list-save = Save list
opac-list-pages = Pages of the list
opac-own-lists-title = My lists
opac-own-lists-none = You have no lists yet.
opac-own-lists-shared = Shared with me
opac-own-lists-back = My lists
opac-own-lists-shared-by = Shared by { $name }
opac-own-list-new = New list
opac-own-list-name = Name
opac-own-list-create = Create list
opac-own-list-created = The list is ready. Add titles with “Save to a list” on the search results or a record’s page.
opac-own-list-saved = Your changes are saved.
opac-own-list-removed = The titles were taken out of the list.
opac-own-list-deleted = The list “{ $name }” was deleted.
opac-own-list-details = Change the list
opac-own-list-own-sort = Usual order
opac-own-list-who = Who may add and remove titles
opac-own-list-who-owner = Only me
opac-own-list-who-sharees = Me and the people I share it with
opac-own-list-save = Save
opac-own-list-remove-title = Take titles out
opac-own-list-remove = Take the selected titles out
opac-own-list-delete = Delete this list
opac-own-list-delete-warning = The list goes for you and for the people you share it with. The titles stay in the catalog.
opac-own-list-delete-confirm = Delete the list
opac-account-lists = My lists
opac-account-serial-alerts = Alerts of new issues
opac-account-routing-lists = Routing lists
opac-own-list-added = The titles were saved to this list.
opac-own-list-share-title = Share
opac-own-list-share-hint = Make a link and send it to one person as you like. It works once, for 14 days; whoever opens it sees the list's name and your given name.
opac-own-list-share = Make a link
opac-own-list-link-made = Here is the link. Copy it and send it to the person you want to share the list with.
opac-own-list-link-label = Invitation link
opac-own-list-links-waiting = { $count ->
    [one] One link is waiting.
   *[other] { $count } links are waiting.
}
opac-own-list-links-cancel = Cancel the links
opac-own-list-links-cancelled = The links that were waiting no longer work.
opac-own-list-accepted = The list is now shared with you.
opac-own-list-sharees = People who share it
opac-own-list-sharee-since = since { $date }
opac-own-list-sharee-unnamed = A patron
opac-own-list-sharee-remove = Stop sharing with this person
opac-own-list-sharee-removed = The list is no longer shared with this person.
opac-own-list-pass = Pass the list on
opac-own-list-pass-warning = The list becomes { $name }’s and you keep sharing it. The links waiting stop working.
opac-own-list-pass-confirm = Pass it on
opac-own-list-passed = The list was passed on; you still share it.
opac-own-list-pass-name-taken = This person already has a list with this name. Rename it first.
opac-own-list-pass-too-many = This person already keeps 100 lists.
opac-own-list-leave = Leave this list
opac-own-list-leave-warning = The list leaves your account. To see it again, ask the person who shared it for a new link.
opac-own-list-leave-confirm = Leave the list
opac-own-list-left = You no longer share the list “{ $name }”.
opac-list-invitation-title = Invitation to a list
opac-list-invitation-from = { $name } shares the list “{ $list }” with you.
opac-list-invitation-list = You are invited to share the list “{ $list }”.
opac-list-invitation-accept = Accept
opac-list-invitation-open = Open the list
opac-list-save-to = Save to a list
opac-list-save-selected = Save selected to a list
opac-list-pick = Select “{ $title }”
opac-list-adding-title = Save to a list
opac-list-adding-records = Titles to save
opac-list-adding-choose = Save them to
opac-list-adding-new = New list…
opac-list-adding-save = Save
opac-list-adding-nothing = Check at least one title first.
list-sort-title = Title
list-sort-author = Author
list-sort-date = Publication date
list-sort-call-number = Call number
list-sort-added = Date added, newest first
saved-list-part = Lists
saved-search-part = Searches
saved-search-none = No saved search yet.
saved-search-menu = Save search
saved-search-name = Name
saved-search-save = Save
saved-search-create = Save as new
saved-search-replace = Update “{ $name }”
saved-search-rename = Rename
saved-search-delete = Delete
saved-search-delete-confirm = Delete this saved search?
saved-search-error-name = Give the search a name of up to 100 characters.
saved-search-error-taken = Another saved search has this name.
saved-search-error-address = This search is too long to save.
saved-search-error-unknown = This saved search no longer exists.
selection-select = Select this family
selection-label = Selected families
selection-count = Selected:
selection-full = The limit is 500 families.
selection-export-marc21 = Export MARC21
selection-export-marcxml = Export MARCXML
selection-export-unimarc = Export UNIMARC
selection-spine-labels = Spine labels (PDF)
selection-clear = Clear selection
identifier-correct = Verify on publication
identifier-transcribe = Enter the full number from the publication
identifier-compare = Compare selected numbers
identifier-remove = Remove from selection
identifier-comparison = Numbers transcribed from publications by you: { $count }. Check each change before saving them together.
identifier-stored = Stored number
identifier-proposed = Verified number to save
identifier-approve = Approve and save selection
identifier-reject = Discard
identifier-invalid = Check the full number on the publication and try again.
identifier-conflict = Review again. The record or approval changed, expired, or this number already has a match.
identifier-uncertain = Could not confirm the result. Check the record history before trying again.
identifier-saved = Selection saved. Refresh the catalog before further edits.
identifier-review-open = Check ISBNs and ISSNs
identifier-review-hint = Check each full number on the publication. A check digit cannot confirm assignment. Select up to five corrections, one per edition.
identifier-review-loading = Checking the selected families…
identifier-review-stale = The selection changed. Refresh the catalog and select the families again.
identifier-review-limit = Select fewer families. One review covers up to 30 families, 60 instances, 1,000 identifiers and 100 findings.
identifier-review-failed = Could not check the identifiers. Check your access and try again.
identifier-review-summary = Instances reviewed { $instances } · ISBNs and ISSNs checked { $checked } · Findings { $findings }
identifier-review-row = Instance { $instance } · Revision { $version } · Identifier { $position }
identifier-review-link = Open family in a new tab
batch-items-open = Change items
batch-items-open-list = Open as a batch
record-batch-title = Change a property in many records
record-batch-all = Change a property in all
record-batch-selected = Change a property
record-batch-choose = No record was chosen. In the catalog, select the titles, or search for them or open a saved list, and use “Change a property”.
record-batch-to-catalog = Go to the catalog
record-batch-records = What was chosen has
record-batch-works = { $count ->
    [one] { $count } Work
   *[other] { $count } Works
}
record-batch-instances = { $count ->
    [one] { $count } Instance
   *[other] { $count } Instances
}
record-batch-too-many = There are { $count } records, and one batch changes at most { $max }. Choose fewer, for example with one more filter in the search.
record-batch-what = Property to change
record-batch-pick = Choose…
record-batch-of-instance = Of the Instance
record-batch-of-work = Of the Work
record-batch-type = Kind of material
record-batch-shown = Shown to the public
record-batch-how = What to do
record-batch-how-add = Add a value
record-batch-how-remove = Remove a value
record-batch-how-swap = Swap one value for another
record-batch-how-set = Leave only these values
record-batch-how-replace = Correct a text
record-batch-how-show = Show to the public
record-batch-how-hide = Hide from the public
record-batch-continue = Continue
record-batch-set-hint = Whatever the property says today goes away. With nothing filled in, the property becomes empty.
record-batch-from = The value to take out
record-batch-to = The value to put in its place
record-batch-find = Text to look for
record-batch-with = Text to put in its place
record-batch-with-hint = Leave it empty to take the text out.
record-batch-whole = Only when it is the whole text
record-batch-see = See what changes
record-batch-working = Working…
record-batch-failed = There was no answer. Nothing may have changed: see what changes again before you repeat it.
record-batch-preview = What will change
record-batch-changing = { $count ->
    [one] { $count } record will change
   *[other] { $count } records will change
}
record-batch-no-change = No record will change
record-batch-right = { $count ->
    [one] { $count } is already right
   *[other] { $count } are already right
}
record-batch-left-changed-meanwhile = { $count ->
    [one] { $count } is left out: someone changed it in the meantime
   *[other] { $count } are left out: someone changed them in the meantime
}
record-batch-left-gone = { $count ->
    [one] { $count } is left out: it is no longer in the catalog
   *[other] { $count } are left out: they are no longer in the catalog
}
record-batch-left-has-another = { $count ->
    [one] { $count } is left out: it already has another value, and this property takes only one
   *[other] { $count } are left out: they already have another value, and this property takes only one
}
record-batch-left-no-title = { $count ->
    [one] { $count } is left out: it would have no title
   *[other] { $count } are left out: they would have no title
}
record-batch-left-does-not-fit = { $count ->
    [one] { $count } is left out: the value does not fit the rest of its description
   *[other] { $count } are left out: the value does not fit the rest of their description
}
record-batch-left-itself = { $count ->
    [one] { $count } is left out: the Work would be related to itself
   *[other] { $count } are left out: the Work would be related to itself
}
record-batch-do = { $count ->
    [one] Change { $count } record
   *[other] Change { $count } records
}
record-batch-first = The first { $shown } of the { $count } that will change:
record-batch-record = Record
record-batch-before = Now
record-batch-after = After
record-batch-nothing = (nothing)
record-batch-linked = (linked record)
record-batch-number = Record { $number }
record-batch-public = Shown to the public
record-batch-hidden = Hidden from the public
record-batch-said-add = Add to “{ $property }”: { $value }
record-batch-said-remove = Remove from “{ $property }”: { $value }
record-batch-said-swap = In “{ $property }”, swap “{ $from }” for “{ $to }”
record-batch-said-set = Leave in “{ $property }” only: { $value }
record-batch-said-clear = Empty “{ $property }”
record-batch-said-replace = In “{ $property }”, change the text “{ $from }” to “{ $to }”
record-batch-said-replace-whole = In “{ $property }”, change the text “{ $from }” to “{ $to }” where it is the whole text
record-batch-moved = Nothing was changed: some of these records changed after you saw what would happen. This is the new count. Check it before you confirm.
record-batch-stopped = The change stopped midway. The records already changed stay changed. See what changes again: they count as already right, and the button changes the ones that are missing.
record-batch-none = No record was chosen, or the ones chosen have none of this kind.
record-batch-error-what = Choose the property and what to do with it.
record-batch-error-value = This property does not take the value as it was filled in. Check the field.
record-batch-error-empty = Fill in the value first.
record-batch-error-one = Fill in one value only.
record-batch-error-same = The two values are the same, so nothing would change.
record-batch-error-title = Of the title, only the text can be corrected.
record-batch-error-no-text = The text of this property is not corrected here. Swap one value for another instead.
record-batch-error-long = The text is longer than 1,000 characters.
record-batch-result = Batch { $number }
record-batch-who = By { $who }, on { $when }
record-batch-asked = { $count ->
    [one] The batch was for { $count } record
   *[other] The batch was for { $count } records
}
record-batch-changed = { $count ->
    [0] No record changed
    [one] { $count } record changed
   *[other] { $count } records changed
}
record-batch-was-right = { $count ->
    [one] { $count } was already right
   *[other] { $count } were already right
}
record-batch-midway = { $count ->
    [one] This batch stopped midway or is still going on. { $count } record was already right or was not reached.
   *[other] This batch stopped midway or is still going on. { $count } records were already right or were not reached.
}
record-batch-left-title = Records left out
record-batch-why = Why
record-batch-why-changed-meanwhile = Someone changed it in the meantime
record-batch-why-gone = It was no longer in the catalog
record-batch-why-has-another = It already had another value, and this property takes only one
record-batch-why-no-title = It would have no title
record-batch-why-does-not-fit = The value did not fit the rest of its description
record-batch-why-itself = The Work would be related to itself
record-batch-why-partly = Something it named was merged or is no longer in the catalog
record-batch-undo = Undo this batch…
record-batch-undo-title = Undo batch { $number }
record-batch-goes-back = { $count ->
    [one] { $count } record goes back to what it was
   *[other] { $count } records go back to what they were
}
record-batch-goes-back-none = No record of this batch can go back.
record-batch-undo-do = { $count ->
    [one] Undo in { $count } record
   *[other] Undo in { $count } records
}
record-batch-undo-cancel = Back to the batch
record-batch-undo-stopped = The undoing stopped midway. The records that went back stay so. The button goes on with the ones that are missing.
record-batch-undone-who = Undone by { $who }, on { $when }
record-batch-back = { $count ->
    [0] No record went back
    [one] { $count } record went back to what it was
   *[other] { $count } records went back to what they were
}
record-batch-stay-title = Records that stay as they are
record-batch-stayed-title = Records that stayed as they were
record-batch-partly-title = Records that went back, but are worth a look
record-batch-emptied = What was kept to undo it was deleted for good on { $when }, past the period of the bin.
record-batch-kept = What is kept to undo it lasts as long as the bin: { $value }.
record-batch-named-gone = The change names record { $number }, which is no longer in the catalog.
record-batch-template = Use a template
record-batch-template-none = None
record-template-save = Save as a template…
record-template-save-do = Save
record-template-done = Template saved.
record-template-replace = Replace it with this change
record-template-taken = There is a template “{ $name }” already. { $change } { $who }
record-template-taken-other = Another template has this name.
record-template-bad-name = A name has between 1 and 100 characters.
record-template-gone = This template is no longer there. Someone deleted it.
record-template-moved = Someone changed this template after you opened the page. Nothing was saved, and the page shows what is there now.
record-templates-title = Templates of changes
record-templates-hint = A template keeps a change to use again with other records. The records are chosen each time, and the preview comes first.
record-templates-found = { $count ->
    [0] No template yet. Save one under the preview of a change.
    [one] { $count } template
   *[other] { $count } templates
}
record-templates-name = Name
record-templates-saved = Saved
record-templates-who = By { $who }, on { $when }
record-templates-manage = Rename or delete
record-templates-rename = Rename
record-templates-delete = Delete…
record-templates-delete-about = The changes already made with it stay as they are.
record-templates-delete-confirm = Delete the template
record-batches-title = Changes in many records
record-batches-hint = Each batch has a number, which also shows in the History of the records. Open one to see what it did, or to undo it.
record-batches-found = { $count ->
    [0] No batch yet
    [one] { $count } batch
   *[other] { $count } batches
}
record-batches-number = Batch
record-batches-change = Change
record-batches-made = Made
record-batches-state = Result
record-batch-state-done = { $changed } of { $asked } records changed
record-batch-state-stopped = Stopped midway: { $changed } of { $asked } records changed
record-batch-state-undone = Undone; { $changed } of { $asked } records had changed
batch-items-title = Change the items of the selected families
batch-items-hint = Every item of every record of the selected families changes at once, or none does.
batch-items-keep = Do not change
batch-items-none = None
batch-items-cancel = Cancel
batch-items-apply = Apply
batch-items-failed = The items were not changed:
facet-branch = Branch
facet-content = Content
facet-carrier = Carrier
facet-genre = Form and genre
facet-audience = Audience
facet-supplement = Supplementary content
audience-code-pre = Preschool
audience-code-pri = Primary
audience-code-pad = Pre-adolescent
audience-code-ado = Adolescent
audience-code-adu = Adult
audience-code-spe = Specialized
audience-code-gen = General
audience-code-juv = Juvenile
supplement-bibliography = Bibliography
supplement-creatorbio = Biography of the creator
supplement-discography = Discography
supplement-ethnologicinfo = Ethnologic information
supplement-film = Filmography
supplement-historicalinfo = Historical information
supplement-index = Index
supplement-instructmaterial = Instructional materials
supplement-libretto = Libretto or text
supplement-music = Music
supplement-noindex = No index
supplement-performerhistory = History of the performer or ensemble
supplement-techinstruments = Technical or historical information on instruments
supplement-techmusic = Technical information on music
supplement-thematicindex = Thematic index
facet-language = Language
facet-original-language = Language of the original
facet-location = Shelving location
facet-collection = Collection
facet-availability = Availability
facet-available-now = Available now
facet-subject = Subject
facet-author = Author
facet-series = Series
facet-year = Year
facet-deposit = Digital deposit
facet-deposit-any = Any state
facet-digital-collection = Digital collection
facet-file-format = File format
facet-years = Years
facet-years-from = from { $year }
facet-years-until = until { $year }
facet-item-status = Item status
facet-item-status-on-loan = On loan
facet-item-status-in-transit = In transit
facet-item-status-on-hold-shelf = On the hold shelf
facet-item-status-lost = Lost
facet-item-status-withdrawn = Withdrawn
facet-item-status-damaged = Damaged
facet-item-status-restricted = Restricted
facet-item-status-not-for-loan = Not for loan
facet-item-source = How the Item came
facet-item-source-purchase = Purchase
facet-item-source-gift = Gift
facet-item-source-exchange = Exchange
facet-acquired = Acquired
advanced-acquired-from = Acquired from
advanced-acquired-to = Acquired until
search-field-any = Any field
search-field-title = Title
search-field-author = Author
search-field-person = Person or family
search-field-organization = Organization
search-field-meeting = Event
search-field-subject = Subject
search-field-series = Series
search-field-host-item = Host item
search-field-publisher = Publisher
search-field-place = Place of publication
search-field-note = Notes
search-field-identifier = ISBN, ISSN and identifiers
search-field-classification = Classification
search-field-call-number = Call number
search-field-barcode = Barcode
search-field-inventory = Inventory number
search-field-record = Record number
search-field-host = Host record number
search-row-or = or { $text }
search-row-not = not { $text }
search-row-phrase = “{ $text }”
search-row-any = any of { $text }
search-row-start = starts with { $text }
search-row-approximate = ≈ { $text }
search-row-exact = exactly “{ $text }”
search-row-browse = headings from “{ $text }”
advanced-title = Advanced search
advanced-rows = Search for
advanced-operator = Operator
advanced-field = Field
advanced-mode = Match
advanced-text = Text to search
advanced-year-from = From
advanced-year-to = To
advanced-sort = Sort
advanced-clear = Clear
advanced-close = Close
advanced-search = Search
advanced-show = { $count ->
    [one] Show one family
   *[other] Show { $count } families
}
advanced-more = { $count } more…
advanced-filter = Filter
advanced-deposit-state = Deposit state
advanced-keys = Alt+K opens and closes · Esc closes and keeps it · Enter searches
advanced-filters = Filters
advanced-add-row = Add row
advanced-remove-row = Remove row
advanced-stale = The list shows the previous search.
search-mode-all = All words
search-mode-phrase = Exact phrase
search-mode-any = Any word
search-mode-start = Starts with
search-mode-approximate = Approximate
search-mode-exact = Exact field
search-mode-browse = Browse headings
browse-title = Headings: { $field }
browse-records = { $count ->
    [one] 1 record
   *[other] { $count } records
}
browse-none = No heading from here on.
browse-pages = Pages of headings
browse-previous = Previous
browse-next = Next
did-you-mean = Did you mean:
lone-works-found = { $count ->
    [one] One Work with no Instance yet
   *[other] { $count } Works with no Instance yet
}
lone-works-more = Type more words to see the others.
see-reference = You searched for “{ $typed }”; see
see-reference-adopted = “{ $typed }” is also a heading of its own:
see-reference-agent = ({ $count ->
    [one] author, 1 title
   *[other] author, { $count } titles
})
see-reference-subject = ({ $count ->
    [one] subject, 1 title
   *[other] subject, { $count } titles
})
search-op-and = and
search-op-or = or
search-op-not = not
sort-auto = Default order
sort-relevance = Relevance
sort-title = Title (A–Z)
sort-title-desc = Title (Z–A)
sort-author = Author (A–Z)
sort-author-desc = Author (Z–A)
sort-date = Newest published
sort-date-asc = Oldest published
sort-newest = Cataloged last
sort-call-number = Call number (shelf order)
sort-call-number-desc = Call number (reverse)
sort-acquired = Oldest acquisition
sort-acquired-desc = Newest acquisition
staff-catalog-count = { $count ->
    [0] No records found
    [one] One record found
   *[other] { $count } records found
}
staff-catalog-more-items = { $count ->
    [one] +1 item — see all
   *[other] +{ $count } items — see all
}
shelf-signal-available = Available
shelf-signal-on-loan = On loan
shelf-signal-not-for-loan = Not for loan
shelf-signal-out-of-circulation = Lost or damaged
shelf-signal-on-hold = On hold
shelf-signal-in-transit = In transit
shelf-signal-withdrawn = Withdrawn
staff-items-total = { $count ->
    [one] 1 item
   *[other] { $count } items
}
staff-items-summary = Items by status
record-toolbar = Record actions
record-collapse = Close the record
record-import = Import
record-export = Export
record-card = Catalog card / References
record-new-subscription = Subscription
card-dialog-title = Catalog card and reference
card-close = Close
card-card = Catalog card
card-print = Print
card-copy-text = Copy text
card-reference = Reference (ABNT NBR 6023)
card-copy = Copy
card-formats = Other formats
card-copied = Copied.
card-prepared-by = Catalog card prepared by { $name } – { $registration }
card-prepared-by-name = Catalog card prepared by { $name }
card-cataloguer-missing = Set the name and CRB registration of the librarian who makes the cards in elzevir.toml ([printing] cataloguer and cataloguer_registration): CFB Resolution 184/2017 asks for the registration under each card.
card-menu = Catalog card / Reference
record-list = List
record-item = Item
record-edit = Edit
record-edit-label = Edit this block
staff-compact-other-title = Other title
staff-compact-form = Form
staff-compact-audience = Audience
staff-compact-coverage = Coverage
staff-compact-series = Series
staff-compact-imprint = Imprint
staff-compact-extent = Physical
staff-compact-carrier = Carrier
staff-compact-more-items = { $count ->
    [one] 1 more item
   *[other] { $count } more items
}
staff-compact-more-instances = { $count ->
    [one] 1 more instance
   *[other] { $count } more instances
}
shelf-count-available = { $count } available
shelf-count-on-loan = { $count } on loan
shelf-count-on-hold = { $count } on hold
shelf-count-in-transit = { $count } in transit
shelf-count-not-for-loan = { $count } not for loan
shelf-count-out-of-circulation = { $count } lost or damaged
shelf-count-withdrawn = { $count } withdrawn
staff-cord-work = work
staff-cord-edition = edition
staff-cord-items = items
staff-cord-digital = digital copy
# The list of cords (docs/specs/catalog/cord-list.md): the relations of a block, as text.
cords = Relationships
cords-label = See what this block is related to, and go there
cords-total = { $total ->
    [one] 1 relationship
   *[other] { $total } relationships
}
cords-page = page { $page } of { $pages }
cords-pages = Pages of the relationships
cords-none = This block is not related to anything yet.
cords-back = Back to the family
cords-failed = The relationships could not be read. Try again.
cords-no-role = role not given
cords-no-role-short = no role
cords-role-give = Give the role
cords-role-change = Change the role
cords-role-give-label = Give the role of { $name }
cords-role-change-label = Change the role of { $name }
cords-role-field = Role, as a relator code or term
cords-role-save = Save the role
cords-role-saved = The role was saved.
cords-role-empty = Nothing was saved, because the role is empty. Type one or choose it from the list.
cords-role-too-long = Nothing was saved: the role has { $length } characters and at most { $max } fit. Shorten it and save again.
cords-role-gone = Nothing was saved, because this name is no longer a contributor of the Work. The list below is the current one.
cords-role-several = Nothing was saved: this name is a contributor of the Work { $count } times, and each has its own role. Give them in the Work's form.
cords-role-stale = Nothing was saved, because someone else changed this Work after you opened the list. The list below is the current one; give the role again.
cords-role-failed = The role could not be saved. Try again.
cords-kind-item = Item
cords-expression-of = expression of
cords-main-entry-of = main entry of
cords-contributes-to = contributes to
cords-subject-of = subject of
cords-edition-of = edition of
cords-item = item
cords-item-of = item of
cords-in = in
cords-part = part
cords-series = series
cords-translated-as = translated as
cords-adapted-as = adapted as
cords-has-part = has the part
cords-has-supplement = has the supplement
cords-continued-by = continued by
cords-link-continuationof = continuation of
cords-link-continuedinpart = continues in part
cords-link-replacementof = supersedes
cords-link-replacementinpartof = supersedes in part
cords-link-mergerof = formed by the merger of
cords-link-absorptionof = absorbed
cords-link-absorptioninpartof = absorbed in part
cords-link-separatedfrom = separated from
cords-link-precededby = preceded by
cords-link-continuedby = continued by
cords-link-continuedinpartby = continued in part by
cords-link-replacedby = superseded by
cords-link-replacedinpartby = superseded in part by
cords-link-mergedtoform = merged to form
cords-link-absorbedby = absorbed by
cords-link-absorbedinpartby = absorbed in part by
cords-link-splitinto = split into
cords-link-succeededby = succeeded by
cords-link-translationof = translation of
cords-link-translatedas = translated as
cords-link-supplement = has the supplement
cords-link-supplementto = supplement to
cords-link-otherphysicalformat = in another format
cords-link-issuedwith = issued with
cords-link-otheredition = other edition
cords-link-datasource = data source
cords-link-relatedwork = related work
title-history = Title history
title-history-here = this title
staff-column-hub = Hub
staff-catalog-columns = Columns shown
staff-row-shape = { $works ->
    [one] One work
   *[other] { $works } works
}, { $instances ->
    [one] one instance
   *[other] { $instances } instances
}
staff-catalog-focus-label = Family in focus
staff-export = Export
staff-column-authorities = Authorities
staff-column-work = Work
staff-column-instance = Instance
staff-column-items = Items
staff-badge-hub = Hub
staff-badge-agent = Agent
staff-badge-subject = Subject
staff-field-authorized-name = Authorized name
staff-field-search-terms = Also find it by (search only)
staff-field-own-identifiers = Identifiers in other databases
authority-reach = Saving changes { $works ->
    [one] one Work
   *[other] { $works } Works
} and { $instances ->
    [one] one record
   *[other] { $instances } records
}.
authority-reach-changed = This name was in { $read ->
    [one] one Work
   *[other] { $read } Works
} when the block was opened and is now in { $current ->
    [one] one Work
   *[other] { $current } Works
}. Nothing was saved. Open the block again to see what changed, then correct it.
authority-correct = { $works ->
    [0] Done
    [one] Correct in 1 Work
   *[other] Correct in { $works } Works
}
authority-drop-old = Forget the old form. Otherwise it becomes a variant form, and a search for it still finds the records.
impact-role = { $works } as { $role }
impact-no-role = { $works } with no role
impact-subject = { $works } as subject
impact-elsewhere = Also shown by
impact-subscriptions = { $count ->
    [one] 1 open subscription
   *[other] { $count } open subscriptions
}
impact-orders = { $count ->
    [one] 1 open order
   *[other] { $count } open orders
}
impact-lists = { $count ->
    [one] 1 library list
   *[other] { $count } library lists
}
impact-sample = Some of the Works
impact-more = See all { $works } in the catalog
authority-identifiers = Also identified in
link-authority = Authority
link-authority-label = Link an authority, stored or new, to the Work in focus
link-heading = Link an authority
link-authority-field = Authority and its role
link-column-class = Class
link-column-role = Role in the Work
link-column-relator = Relator code
link-column-identifier = Identifier
link-submit = Link
link-role-contribution = contributor
link-role-subject = subject
link-role-place = place of publication
link-instance = Instance of a place of publication
link-error-not-an-agent = Only a person, family, organization or meeting can be a contributor.
link-error-not-a-place = Only a place can be a place of publication.
link-error-identifier = The identifier is longer than 256 characters.
link-error-identifier-place = A place of publication keeps no identifier.
authority-class-unknown = Choose a class.
authority-see-from = See from:
authority-review = Check before approving
authority-review-class = The class differs from the one requested.
authority-review-missing = No control number supplied.
authority-review-variant = The search matches a variant.
authority-review-dates = Same name with different dates on this page.
authority-review-numbers = Same name with different control numbers on this page.
authority-review-reused = Another heading or class has this control number on this page.
authority-from = From
link-error-no-instance = The Work has no Instance to give a place of publication.
link-error-already-linked = The Work already names this authority in this role.
staff-cord-written-by = written by
staff-cord-contributor = contribution
staff-cord-about = about
staff-badge-work = Work
staff-badge-instance = Instance
staff-field-uniform-title = Uniform title
staff-field-work-title = Work title
staff-field-agents = Agents
staff-field-classification = Classification
staff-field-subjects = Subjects
staff-field-title = Title
staff-field-imprint = Imprint
staff-field-isbn = ISBN
staff-field-material = Material

## Every field of a focused block
staff-fields-work = Work
staff-fields-instance = Instance
staff-fields-items = Items
staff-fields-preferred-title = Preferred title
staff-fields-title-order = In lists, order the title by
staff-title-order-automatic = Automatic: “{ $title }”
staff-title-order-from = From “{ $title }”
staff-summary-other-titles = Other titles
staff-summary-origin-date = Origin date
staff-summary-content = Content
staff-summary-genre = Genre or form
staff-summary-geographic = Geographic coverage
staff-summary-temporal = Temporal coverage
staff-summary-responsibility = Responsibility statement
staff-summary-provision = Publication
staff-summary-copyright = Copyright date
staff-summary-media = Media
staff-summary-illustrative = Illustrative content
staff-summary-color = Color content
staff-summary-acquisition = Acquisition terms
staff-summary-series = Series statement
staff-summary-notes = Notes
staff-summary-contents = Table of contents
staff-fields-material = Content
staff-fields-carrier = Carrier
staff-fields-work-classes = Classes of the Work
staff-fields-instance-classes = Classes of the Instance
staff-fields-classification = Classification
staff-fields-languages = Languages
staff-fields-contributions = Contributions
staff-fields-primary = main entry
staff-fields-uncontrolled = uncontrolled
staff-fields-subjects = Subjects
staff-fields-summary = Summary
staff-fields-audience = Intended audience
staff-fields-relations = Related works
staff-fields-title = Title
staff-fields-edition = Edition
staff-fields-place = Place of publication
staff-fields-publisher = Publisher
staff-fields-date = Date of publication
staff-fields-extent = Extent
staff-fields-series = Series statement
staff-fields-opac-hidden = Hidden from the OPAC
staff-fields-opac-hidden-yes = Yes
staff-fields-identifiers = Identifiers
staff-fields-note-general = General note
staff-fields-note-contents = Contents
staff-fields-note-local = Local note
staff-fields-item-status = Status
staff-fields-barcode = Barcode
staff-fields-inventory-number = Inventory number
staff-fields-call-number = Call number
staff-fields-branch = Branch
staff-fields-location = Location
staff-fields-collection = Collection
staff-fields-policy = Circulation policy
staff-fields-copy = Copy
staff-fields-acquired = Acquired
staff-agent-person = person
staff-agent-organization = organization
staff-agent-meeting = meeting
staff-agent-family = family
staff-subject-topic = topic
staff-subject-place = place
staff-subject-person = person
staff-subject-organization = organization
staff-subject-meeting = meeting
staff-subject-family = family
staff-subject-title = title
staff-subject-genre-form = genre/form
staff-subject-temporal = period
staff-identifier-isbn = ISBN
staff-identifier-issn = ISSN
staff-identifier-lccn = LCCN
staff-identifier-ean = EAN
staff-identifier-system-control-number = control number
staff-identifier-doi = DOI
staff-identifier-ismn = ISMN
staff-identifier-oclc = OCLC number
staff-relation-translation-of = translation of
staff-relation-adaptation-of = adaptation of
staff-relation-part-of = part of
staff-relation-supplement-to = supplement to
staff-relation-continuation-of = continuation of
staff-relation-work = Work { $id }

## Editing refusals
edit-error-title-empty = The title cannot be empty.
edit-error-title-order = The title changed, and it has no word there. Choose the word again after saving the title.
edit-error-heading-empty = The authorized name cannot be empty.
edit-error-search-terms = Write at most 50 terms of up to 200 characters each. Remove or shorten some of them.
edit-error-search-term-name = “{ $term }” is already a name of this authority ({ $name }), and the search finds it by that name. Remove it from the list.
edit-error-identifiers = Write at most 50 identifiers. Remove some of them.
edit-error-identifier = “{ $value }” is not an identifier this field can read. Copy the web address of the authority in the other database (VIAF, Wikidata, ISNI, ORCID, GND, LC), or write a control number with its agency, as in (DLC)n79021164.
edit-error-heading-taken = Another agent already has this name; joining the two is a merge.
edit-error-subject-taken = Another subject of this kind and thesaurus already has this heading; joining the two is a merge.
edit-error-subdivisions = Keep as many subdivisions (parts after --) as the subject has; change them in the Work's form.
edit-error-language-code = Use three-letter language codes, such as por or eng.
edit-error-isbn = This ISBN is not valid: check the digits.
edit-isbn-review = Invalid ISBN { $entered }. If the preceding digits are correct, the check digit is { $expected }. Compare { $candidate } with the full number on the publication.
edit-isbn-converted = Converted from the ISBN-10 { $isbn10 }.
edit-isbn-ten = ISBN-10: { $isbn10 }
edit-error-issn = This ISSN is not valid: check the digits.
edit-issn-review = Invalid ISSN { $entered }. If the first seven digits are correct, the check character is { $expected }. Compare { $candidate } with the full number on the serial.
edit-issn-placeholder = 0000-0000 is a placeholder. Check the ISSN on the serial.
edit-error-class = Choose classes of this entity from the list.

## Editing in the focused block
edit-done = Done
history-heading = History
history-empty = No change recorded yet.
import-origin-heading = Import origin
import-origin-empty = No import kept a source row for this Instance.
import-origin-key = Key
history-unknown-time = before the history
history-system = import or command line
history-created = Created
history-copied = Copied from { $source }
history-imported = Imported from a file
history-edited = Changed: { $parts }
history-edited-whole = Description replaced
history-items = { $count ->
    [one] One Item saved
   *[other] { $count } Items saved
}
history-batch-items = Items changed in a batch
history-list-items = Items changed in a batch (list)
history-items-deleted = Items deleted: { $items }
history-restored = Restored from the bin
history-item-restored = Item restored from the bin
history-deletion-restored = Everything deleted together restored from the bin
history-undone = Undid a change
history-merged = Merged: { $absorbed } into { $kept }
history-merge-undone = Undid a merge of records
history-in-batch = Changed in batch { $batch }
history-batch-undone = Undid batch { $batch }
history-number-kept = Marked the call number as chosen by the library
history-number-not-kept = Took away the mark of a call number chosen by the library
history-label-replaced = Said that the new spine label is on the book
history-label-set-aside = Left the spine label for later
history-label-waits = Put the spine label back among the ones to replace
history-import-undone = Undid import { $batch }
history-told-apart = Marked as not the same record
history-listed-again = Listed again as a possible duplicate
history-items-purged = Items deleted for good from the bin: { $items }
history-item-moved = Item moved to another record
history-mistake-reported = The public reported a mistake
history-report-solved = A mistake reported by the public was marked as solved
history-report-reopened = A mistake reported by the public was reopened
history-cataloging-finished = Cataloging said to be done
history-created-at-desk = Created at the desk, as a minimal record
history-desk-record-shown = Minimal record reviewed: shown to the public
history-desk-record-kept = Minimal record reviewed: kept hidden
history-other = Other change
edit-done-hint = Ctrl+Enter
edit-saved = Saved
edit-add-row = Add
form-index = Groups of the form
form-find = Go to field
form-find-none = No field with this name
form-index-filled = has a value
form-index-keys = go to the next or the previous group
edit-remove-row = Remove
edit-discard-question = Discard your changes?
edit-discard = Discard
edit-keep = Keep editing
edit-stale = Someone else changed this record. Reload to see their changes before editing.
edit-failed = The edit could not be saved. Try again.
edit-field-notes = Notes
edit-column-name = Name
edit-column-kind = Type
edit-column-role = Role
edit-column-number = Number
edit-column-scheme = Scheme
edit-column-heading = Heading
edit-column-thesaurus = Thesaurus
edit-column-uncontrolled = Uncontrolled
edit-column-value = Value
edit-column-qualifier = Qualifier
edit-column-text = Text
edit-column-language = Language
edit-column-concept = Term
edit-column-class = Class
edit-column-label = Name
edit-column-iri = IRI
edit-column-details = Details
edit-column-work = Work number
edit-column-kept = Stored value
edit-section-title = Title
edit-section-content = Content
edit-section-contributions = Contributions
edit-section-subjects = Subjects
edit-section-classification = Classification
edit-section-responsibility = Responsibility
edit-section-edition = Edition
edit-section-provision = Publication, production and distribution
edit-section-physical-description = Physical description
edit-section-media-and-carrier = Media and carrier
edit-section-identifiers = Identifiers
edit-section-series = Series
edit-section-electronic-locator = Electronic location
edit-section-location = Location
edit-section-relations = Relations
edit-section-notes = Notes
edit-section-admin-metadata = Administrative metadata
edit-error-relation-itself = A Work cannot relate to itself.
edit-error-statement = These values cannot be stored: check each row.
edit-new-entity = new
edit-inherited = from the previous record
items-error-required = This column cannot be empty.
items-grid-title = Items
items-edit = Edit items
items-add-count = Rows
items-add-inventory = First inventory number
items-add-step = Step
items-add-barcode = First barcode
items-add-barcode-hint = The first new row gets it when it is free; the next rows count on from its final number, passing over barcodes other Items have.
items-add-rows = Add rows
items-copies-skipped = { $count ->
    [one] One barcode was taken by another Item and was passed over.
   *[other] { $count } barcodes were taken by other Items and were passed over.
}
items-copies-error-bad-start = Type the barcode of the first new copy, up to 64 characters.
items-copies-error-bad-count = Add between 1 and 500 rows at once.
items-copies-error-no-prefix = The new rows' home branch has no barcode prefix, which the barcode format puts on each copy after the first. Give the branch a prefix in Branches and policies, or add one row at a time.
items-copies-error-no-number = This barcode has no number at its end that the barcode format can continue.
items-copies-error-too-many-taken = 10,000 barcodes from this one on were tried and too many are taken. Start from another barcode.
items-save = Save
items-describe = Full description of the item
items-close = Close
items-delete = Delete Item
items-delete-question = Delete the Item in this row?
items-delete-hint = It is checked as in a batch: an Item on loan, set aside or asked for by a hold, linked from another description, the last one of a record with holds, or in transit is kept. A deleted Item goes to the bin and can be brought back from it.
items-delete-confirm = Delete
items-delete-cancel = Cancel
items-delete-not-saved = This row is not saved yet, so there is no Item to delete.
items-delete-pending = Save or discard the changes in the grid before deleting an Item.
items-delete-done = Item deleted.
items-delete-gone = This Item no longer exists in this record.
items-delete-refused = Not deleted: { $reason }.
items-batch-title = For the whole batch
items-batch-above = as the row above
items-row = Row
items-refused = Nothing was saved. Each refused cell, with its reason:
items-pasted = Rows filled: {"{rows}"}, {"{added}"} of them new. Nothing is saved yet: check them and press Ctrl+Enter.
items-pasted-refused = The cells were pasted and nothing is saved yet. Put these right before saving:
items-paste-wide = Nothing was pasted: the block has {"{columns}"} columns, and the grid has {"{room}"} from this cell on. Start from a cell further to the left, or copy fewer columns.
items-paste-long = Nothing was pasted: {"{rows}"} rows would wait to be saved, and one save takes at most {"{most}"}. Save the ones that are ready, or paste in parts.
items-paste-unknown = “{"{name}"}” is not a name this column has for this row. Press F2 to choose one from the list.
items-paste-twice = More than one option is called “{"{name}"}”. Press F2 to choose which one.
items-paste-text = The text is longer than the {"{most}"} characters a cell takes. Press F2 to shorten it.
items-column-status = Status
items-column-barcode = Barcode
items-column-inventory = Inventory number
items-column-call-number = Call number
call-short = Generate
call-example = Preview two fictional examples
call-duplicate = A profile with this name exists. Edit it or choose another name.
call-profiles = Call number profiles
call-profiles-intro = Profiles are shared by the library. Select one in the item grid to preview numbers from the saved record. Existing items keep their numbers. Deleting all profiles restores the original behavior.
call-profile-new = Create a profile
call-name = Profile name
shelf-area = Compare call numbers
shelf-branch = Home branch
shelf-collection = Same collection in the branch
shelf-library = Whole library
shelf-off = Comparison off
shelf-help = Copies of the same Instance may share a number. Warnings allow you to apply and edit the suggestion.
shelf-location = Comparison pending. Check home branch and collection.
shelf-failed = Comparison unavailable. Check the catalog before saving.
shelf-agent = Another Work shares a primary agent. Review the title mark.
shelf-work = Another Work. Review the classification and authorized entry.
shelf-instance = Another Instance of this Work. Review edition, year and volume.
shelf-count = Matching Instances
alternatives-heading = Another book has this number. Choose another one, or keep it:
alternatives-none = Another book has this number, and Elzevir found no other one to suggest. Check the edition, year and volume, or keep the number and edit it in the grid.
alternatives-author = This author already has another number on this shelf. Choose it, or keep the generated one:
alternatives-order = The generated number would leave this author out of alphabetical order among the books of this class. Choose the one that fits, or keep the generated one:
alternatives-recorded = The record came with another book number, which does not start with the letter of this entry. Choose it, or keep the generated one:
alternative-keep = Keep the shared number
alternative-keep-generated = Keep the generated number
alternative-established = The number this author already has on the shelf
alternative-ordered = Between the authors that come before and after this one
alternative-recorded = The book number that came with the record
alternative-whole-number = The whole number of the author table, which this profile shortens
alternative-extra-digit = One more digit in the author number
alternative-translator = The translator's initial after the language
alternative-longer-mark = More letters of the title
alternative-longer-writer = More letters of the writer's name
alternative-year = With the year of publication
neighbors-heading = Place on the shelf · { $area }
neighbors-here = This number
neighbors-first = Nothing before: it would be the first one
neighbors-last = Nothing after: it would be the last one
neighbors-unknown = Elzevir cannot tell the place of this number: it does not follow the classification, or the classification has no known shelf order. Check the shelf.
neighbors-failed = The shelf could not be read. Check it before saving.
neighbors-unclear = The authors of this class nearest to this one are not in alphabetical order on the shelf, so Elzevir suggests no other number. Check the shelf and type the number that fits.
neighbors-unread = { $count ->
    [one] 1 saved Item is not in this comparison, because its call number does not follow this classification.
   *[other] { $count } saved Items are not in this comparison, because their call numbers do not follow this classification.
}
call-scheme = Classification (primary, ddc, udc, lcc or source code)
call-table-source = Author table for lookup
call-table-default = Default table
call-table-missing = The selected table is unavailable. Restore it or select another in Catalog settings.
call-method = Author notation
call-table = Main entry · installed table
call-title = Title entry · installed table
call-letters = First three letters of the entry
call-lc = Main entry · Library of Congress Cutter
call-none = None
call-method-help = The Library of Congress table comes with Elzevir and is meant for its classification, as in QA76.73 .C66 2020. For that form, choose no title mark and use class, notation and year as the layout.
call-digits = Author table number
call-digits-original = As printed in the table
call-digits-three = Full PHA (up to 3 digits)
call-digits-two = Short PHA (up to 2 digits)
call-digits-help = Use these options with a local table. Short PHA changes A848d to A84d and keeps A72d. Check for shared shelf marks.
call-digits-check = check the author table number
call-digits-misfit = This number option is for PHA, but the library declared the selected table as { $system }. Choose “As printed in the table” to keep its numbers whole. The profile stays as saved until you change it.
call-pha-invalid = The entry has more than three digits. Check the table and PHA profile.
filing-personal = People and families
filing-corporate = Organizations and meetings
filing-corporate-help = The first name element is the usual choice: a unit files by the name of its institution, a government body by the country or city, and an event by its name, without number and year.
filing-biography = Biographies
filing-biography-writer = Under the main entry, as any other book
filing-biography-subject = Under the person they are about
filing-biography-help = Keeps the biographies of one person together, with the initial of the writer as the mark. An autobiography stands first, without a mark. The record must say that the book is a biography, in the form and genre or in the subject.
filing-criticism = Criticism of an author's work
filing-criticism-author = Under the author it is about, with a Z
filing-criticism-help = Keeps the studies of an author right after the author's own books: A481Z comes after every A481. The record must say that the book is criticism, in the form and genre or in the subject.
filing-compiled = Collections and anthologies with an organizer
filing-compiled-title = Under the title
filing-compiled-help = For a book whose main entry only organized, edited or compiled it. Under the title there is no title mark. Someone who also wrote the book keeps it under the name.
filing-event = Congresses and other events
filing-event-usual = Nothing of its own, as any other book
filing-event-year = The year of the event, in place of the title mark
filing-event-help = Tells apart the papers of each edition of an event: C749 2013. The year comes from the name of the event in the record, such as “Congresso (25. : 2013 : Recife)”, and not from the year of publication.
filing-people = People the book is about
filing-recorded = Heading as recorded
filing-base = First name element, excluding structured additions
filing-surname = Up to the first comma, keeping compound surnames
filing-first = First word for table lookup
filing-full = Full heading including subordinate units
filing-adjust = Adjust entry and title mark
filing-hint = Applies to all preview rows. Only the call number goes into the draft. For identical names, check the authority before supplying a local entry.
filing-source = Notation entry
filing-default = Use profile rule
filing-title = Title
filing-which-title = Title that files
filing-title-instance = Instance title
filing-title-preferred = Preferred title of the Work
filing-title-typed = Type how the title is read
filing-title-text = Title as it is read
filing-title-help = Used for a title entry and for the title mark. The preferred title is the uniform title of the Work's Hub or, without one, the Work's own title. It keeps the translations of a Work together.
call-translation = Language letter of a translation
call-translation-none = No letter
call-translation-joined = After the title mark (S544sP)
call-translation-point = After a point (S544s.P)
call-translation-colon = After a colon (S544s:P)
call-translation-help = Keeps a translation next to its original, with a letter for the language it is in. It is added when the record has the language of the original or a “translation of” relation. Use it with the preferred title, so that both get the same title mark.
call-translator = Translator's initial
call-translator-never = Only when offered for a shared number
call-translator-always = In every translation (S544s.Pl)
call-translator-help = Tells apart translations of one work into the same language. It follows the language letter and needs a contributor with the role of translator.
call-why-translator = The letters { $letters } stand for the translator, { $name }.
call-why-translator-missing = The record has no translator with a name in letters from A to Z, so there is no translator's initial.
call-language-letters = Letters of the languages
call-language-letters-help = The code of each language, a space and its letters, separated by semicolons. Change them to the ones your library uses.
call-language-letters-start = por P; eng E; spa S; fre F; ger G; ita I; lat L; jpn J; rus R; chi C; gre Gr
call-language-letters-invalid = Check the letters of the languages. Write a three-letter language code, a space and one to four letters without accents, such as “por P; eng E”, each language once.
call-language-leave-out = Leave out
call-language-type = Type the letters
call-language-text = Letters
call-why-language = The letters { $letters } stand for the language of the translation, { $language }.
call-why-language-typed = The language letters { $letters } were typed for this preview.
call-why-language-left-out = The language letters were left out for this preview.
call-why-language-unsaid = The book has a uniform title, but the record does not say whether it is a translation, so it got no language letter. If it is one, record the language of the original in the Work, or type the letters.
call-language-missing = The record says the book is a translation, but the Work has no language. Record the language, or type its letters under “Adjust entry and title mark”.
call-language-several = The translation is in more than one language: { $languages }. Type the letters to use under “Adjust entry and title mark”, or leave them out.
call-language-no-letters = The profile has no letters for this language: { $language }. Ask an administrator to add them to the profile, or type them under “Adjust entry and title mark”.
call-language-typed = Type one to four letters without accents for the language.
filing-local = Enter a local heading
filing-used = Filing entry
call-mark = Title mark
call-one = Initial
call-two = Two letters
call-three = Three letters
call-edition = Edition
call-copy = Copy number
call-all = Always
call-later = From the second
call-never = Never
call-separator = Separator between parts
call-trial = Try with a book of the library
call-trial-hint = Scan the barcode of a book to see the number this profile would give it. Nothing is saved, and the book keeps its number.
call-trial-barcode = Barcode of a book
call-trial-see = See its number
call-trial-empty = Scan or type the barcode of a book.
call-trial-unknown = No book has the barcode “{ $barcode }”. Check it and try again.
call-trial-number = With this profile: { $number }
call-trial-today = On the book today: { $number }
call-trial-none = The book has no call number today.
call-trial-classes = The record has more than one classification number ({ $numbers }). This example uses { $used }. When you generate the number of a book, Elzevir asks which one to use.
call-trial-no-data = Not shown, because the record or the book does not have it: { $parts }.
call-trial-rule = Left out by the rules of this profile: { $parts }.
call-trial-label = The label with this number, in the library's usual design
call-trial-label-lines = Lines of the label: { $lines }
call-trial-label-cut = Some text does not fit the label and is cut. Use fewer parts in the number, or a label design with smaller letters.
call-label-cut = This number does not fit the spine label.
call-trial-label-failed = The label could not be drawn now. The number above is right. Try again later.
call-starters = Start from a ready profile
call-starters-hint = Choose the one closest to your library. It fills the fields below, and nothing is saved until you save. The number beside each one is a fictional example.
call-starter-school = School or small library, with the first three letters of the author
call-starter-public = Public library, with an author table
call-starter-academic = University library, with an author table and the year
call-starter-special = Specialized library, with the UDC, an author table and the year
call-starter-congress = Library of Congress Classification, with its own Cutter
call-starter-personal = Personal collection, with the first three letters of the author
call-builder = Parts of the call number
call-builder-hint = Mark the parts to use and put them in shelf order. The text before and after a part shows only when the part has a value, such as “v. ” before the volume.
call-builder-unread = The layout written below could not be read as parts. Correct it there, or mark the parts again here.
call-builder-text = This text cannot have braces or a semicolon.
call-part-class = Classification
call-part-notation = Author notation
call-part-edition = Edition
call-part-year = Year of publication
call-part-volume = Volume
call-part-chronology = Date of the issue
call-part-copy = Copy number
call-part-inventory = Inventory number
call-part-before = Text before
call-part-after = Text after
call-part-before-row = Text before: { $part }
call-part-after-row = Text after: { $part }
call-part-up = Move up: { $part }
call-part-down = Move down: { $part }
call-layout = Layout in shelf order
call-layout-hint = Separate parts with a semicolon. Use one field per part. Text around a missing field is omitted. Available fields in order below are class, notation, edition, year, volume, date of the issue, copy and inventory number.
call-remove = Delete profile
call-remove-confirm = Confirm and delete
call-scope = Apply automatically to
call-manual = Manual selection only
call-fallback = Library default
call-scope-help = Collection takes priority over home branch, then library default. Assign each destination to one profile.
call-auto = Automatic by item
call-unmatched = No matching profile for this item. Select a profile manually.
call-explicit = Several classifications match. Select this profile and generate again to choose the classification.
call-profile-invalid = Check the name and layout. Use distinct fields and include a classification, notation or inventory number. Limit of 32 profiles. Check that the destination exists and is not already assigned.
call-profile-stale = Catalog settings have changed. Reload and review the profile before trying again.
call-no-table = No author table installed. Set call_number.author_table in elzevir.toml for PHA or Cutter-Sanborn, or choose letters or no notation.
call-no-class = The saved Work lacks the selected classification. Complete it or choose another profile.
call-entry-gone = The contributor chosen for this preview is no longer in the saved record. Reopen the grid and choose the entry again.
call-entry-several = More than one contributor fits as the entry, and the preview does not choose between them. Keep one main entry in the Work, or enter a local heading.
call-entry-typed-title = The typed title is empty or longer than 256 characters. Type the title as it is read.
call-entry-local = The local heading is empty or longer than 256 characters. Type the name or word to file under.
call-entry-heading = The recorded name elements leave nothing to file. Correct the contributor's heading in the Work, or enter a local heading.
call-entry-uniform = The uniform title of the Work could not be read. Preview again, or choose the Instance title for this preview.
call-entry-no-letter = “{ $text }” does not start with a letter from A to Z, which author notation needs. Enter a local heading, such as the number written out or the name in Latin letters (libraries usually follow the ALA-LC romanization tables).
call-entry-no-row = The author table has no entry for the initial of “{ $text }”. Check the table in Catalog settings, or type the number in the cell.
call-entry-no-mark = The title “{ $text }” does not start with a letter from A to Z, so it gives no title mark. Under “Title that files”, type how the title is read, with the number in words, or choose “None” as the title mark for this preview.
call-no-value = A proposed number is empty, too long or invalid. Review the fields and layout.
call-profile = Call number profile
call-volume = Volume
call-volume-each = One volume per row, counting from this one
call-volume-each-hint = Type the first volume, such as 1 or I, and the next rows take 2, 3 or II, III.
call-volume-count = To give each row its own volume, type the first one as a number, such as 1 or I. For a range or another text, clear “One volume per row” or generate one row at a time.
call-lc-whole = The classification in the record already has two Cutters, so it looks like a whole call number. Leave only the class number in the record, or use a profile without author notation.
call-generate = Generate for active row
call-fill = Generate for empty cells
call-choose = Choose a classification, then generate again
call-empty = Select a row or add an item. Only empty cells are included in a batch.
call-changed = The grid changed. Generate a fresh preview.
call-preview-stale = The author table or the call number profile changed after this preview. Nothing was applied. Generate a fresh preview.
call-preview-taken = Another book got the number { $number } after this preview. Nothing was applied. Generate it again.
call-table-unverified = The author table section this profile uses failed verification, so no call number was generated. Ask an administrator to check the author table history.
call-apply = Apply to draft
call-cancel = Cancel
items-suggested-call-number = Suggested call number:
items-suggested-entry = table entry
call-why-main = Entry: the Work's main entry.
call-why-subject = Entry: the person the book is about.
call-why-writer = The mark is the initial of the writer, { $name }.
call-why-autobiography = It is an autobiography, so it has no title mark and stands before the biographies.
call-why-several-people = The record says the book is a biography and has more than one person as subject: { $names }. If it is about one of them, choose the person under “Adjust entry and title mark”.
call-why-no-person = The record says the book is a biography but has no person as subject, so the main entry was used. Record the person as a subject.
call-why-criticism = It is criticism of this author's work, so a Z takes the place of the mark and the book stands after the author's own.
call-why-critic = It is criticism of this author's work, so the mark is a Z and the letters of the critic, { $name }.
call-why-criticism-several = The record says the book is criticism and has more than one person as subject: { $names }. If it is about one of them, choose the person under “Adjust entry and title mark”.
call-why-criticism-no-person = The record says the book is criticism but has no person as subject, so the main entry was used. Record the author it studies as a subject.
call-why-event = It is an event, so the year { $year } in its name takes the place of the title mark.
call-why-event-no-year = It is an event, but its name in the record does not have one year, so nothing was added. Record the date in the name of the event.
call-why-lc = The Cutter comes from the Library of Congress table. It is a starting point: compare it with the books on each side.
call-why-lc-between = The Library of Congress table leaves out one of the first letters, so the Cutter was placed between the nearest ones. Check the books on each side before using it.
call-why-lc-numeral = It starts with a numeral, which goes before the letter A. The Cutter is the middle of the span .A12 to .A19. Check the other numerals of this class before using it.
call-why-lc-book = The Cutter is the one that came with the record, “{ $book }”. A date in it is left out, because the layout decides the date. Compare it with the books on each side.
call-why-lc-book-other = The record came with the book number “{ $book }”, which does not start with the letter of this entry, so it was not used.
call-why-lc-book-unread = The record also has “{ $book }” after the class. It is not a single Cutter, so it was not used. Check the record.
call-why-volume = The volume is the one saved with the item. Under “Volume” you can type another for this preview.
call-why-volume-left-out = The typed volume was left out, because the layout of this profile has no place for it.
call-why-chronology = The date of the issue is the one saved with the item.
call-why-no-main = Entry: the title, because the Work has no main entry.
call-why-compiled = Entry: the title, because the main entry in the record only organized the collection.
call-why-profile-title = Entry: the title, by the profile's rule.
call-why-chosen-title = Entry: the title, chosen for this preview.
call-why-chosen-agent = Entry: a saved contributor, chosen for this preview.
call-why-local = Entry: the local heading typed for this preview.
call-why-whole = The whole heading was used.
call-why-element = Only the first name element was used, by the profile's rule.
call-why-unstructured = The whole heading was used, because its name elements are not recorded separately.
call-why-surname = Only the part before the first comma was used, by the profile's rule.
call-why-first-word = Only the first word was used, by the profile's rule.
call-why-article = The initial article “{ $word }” of the title was left out, by the Work's language.
call-why-article-uniform = The first word of the uniform title, “{ $word }”, was counted, but it may be an initial article. Check the uniform title.
call-why-uniform = The title used is the uniform title, “{ $title }”.
call-why-typed-title = The title used is the one typed for this preview, “{ $title }”.
call-why-work-title = The title used is the Work's title, “{ $title }”, because the Work has no uniform title.
call-why-article-unsure = The title's first word “{ $word }” was counted, but it may be an initial article. Check the Work's language.
items-column-home-branch = Home branch
items-barcode-automatic = automatic
items-column-holding-branch = Current branch
items-column-location = Location
items-column-collection = Collection
items-column-policy = Circulation policy
items-column-copy = Copy
items-column-price = Price

## The Items of a search as a list (docs/specs/catalog/items-as-a-list.md)
items-found = Items as a list
items-found-hint = One line for each item, with the same words and filters as the catalog. The numbers in the menus count titles.
items-found-as-items = See as items
items-found-as-titles = See as titles
items-found-words = Words
items-found-acquired-from = Acquired from
items-found-acquired-to = to
items-found-show = Show
items-found-title = Title
items-found-place = Branch and place
items-found-acquired = Acquired on
items-found-total = { $count ->
    [one] { $count } item
   *[other] { $count } items
}
items-found-none = No item fits this search. Take a filter away or change the words.
items-found-shelf-limit = The order of the shelf works for up to { $limit } items, so these came by barcode. Choose a branch, a place or a class to have it.
items-found-replacement-price = Replacement price
items-found-actions = What to do with the items picked
items-found-picked = {"{"}count{"}"} picked
items-found-picked-full = A batch takes up to 1,000 items; take some away to pick others.
items-found-pick = Pick { $item }
items-found-pick-page = Pick the items of this page
items-found-whole = The whole list:
items-keys-hint = Arrows move, Enter edits and goes down, F2 edits, Ctrl+D copies the cell above, Esc cancels. A scanned barcode on the last row adds a row. Ctrl+V pastes a block of cells copied from a spreadsheet.
items-error-price = Write the price as 12,50 or 12.50.
items-error-branch = No branch has this id.
items-error-not-in-branch = The home branch has no such shelving place or collection.
items-error-policy = No circulation policy has this id.
items-error-barcode-taken = Another item already has this barcode.
items-error-unknown-item = This item is not one of this edition's items.
items-error-no-barcode-prefix = This row's home branch has no barcode prefix, which automatic barcodes need. Type a barcode, or give the branch a prefix in Branches and policies.
items-error-no-automatic-barcode = No automatic barcode is left for this row. Type a barcode.
new-family = New family
new-family-hint = N
pile = Process a pile
pile-finish = Finish
pile-count = Books: {"{books}"} · Items: {"{items}"}
pile-labels = Labels of this pile: {"{items}"}
pile-step-scan = Scan the ISBN of the next book.
pile-step-draft = The sources are being searched. ↓ goes to the drafts and Enter approves one. Esc leads to the form, to catalog by hand.
pile-step-check = Fill in or check the record and press Ctrl+Enter.
pile-step-items = Scan the barcode of each copy and press Ctrl+Enter.
pile-step-saved = “{"{title}"}”: new Items saved, {"{items}"}. Scan the ISBN of the next book.
pile-step-unknown = “{"{code}"}” is neither an ISBN nor the barcode of an Item of the catalog, so it was searched as text. Scan again, or use “New family” to catalog by hand.
new-instance = Instance
new-instance-label = New Instance of this Work
new-family-heading = New family
new-instance-heading = New Instance
new-work = Work
new-work-label = New Work beside the Work in focus
new-work-heading = New Work
new-work-relation = How the new Work stands to
new-work-expression = Another expression of the same work
new-work-expression-hint = A revised text or another version. Both Works go in one Hub, created now if there is none.
new-work-translation = Translation
new-work-translation-hint = Another expression in the same Hub, which also names this Work as its original.
new-work-derivative = Adaptation
new-work-derivative-hint = A different work based on this one. No Hub: the new Work is its own family.
new-work-part-of = Part of this Work
new-work-part-of-hint = A different work contained in this one. No Hub.
new-work-supplement = Supplement
new-work-supplement-hint = A different work that supplements this one. No Hub.
new-work-continues = Continuation
new-work-continues-hint = A different work that continues this one. No Hub.
new-work-relation-unknown = Choose how the new Work stands to this one.
new-work-inherited = from the stored Work
new-instance-copy = Like this
new-instance-copy-label = New Instance like this one, without its identifiers and Items
new-instance-copy-heading = New Instance like this one
new-part = New part
new-part-label = New record contained in this one
new-part-heading = New part
new-work-part = Work
new-instance-part = Instance
new-create = Create
new-cancel = Cancel

## Capture station (docs/specs/catalog/capture-station.md)
draft-open = Search the sources
draft-heading = Draft sources
draft-isbn = ISBN
draft-title = Title
draft-author = Author
draft-any = Any field
draft-more-fields = More search fields
draft-by-address = Read the record at an address
draft-address = Address of the record
draft-address-read = Read
draft-address-hint = Paste the address of one record in the catalog of another library that publishes linked data, such as “http://id.loc.gov/resources/instances/…”. The page of a book in a common catalog has no record to read.
draft-address-wrong = That is not the address of a page. Paste it whole, from “http” on.
draft-address-login = The address has a login in it, before the “@”. Paste it without the login.
draft-address-failed = The address was not read. Try again.
draft-address-not-public = Not asked: the address is inside a private network, and only public ones are read here.
draft-address-gone = The site has no record at this address.
draft-address-refused = The site did not give the record (HTTP { $status }).
draft-address-no-record = What is at this address is not a record of a book that Elzevir can read. Search by the ISBN or the title above.
draft-last = Look for a basic record
draft-last-hint = No server had this ISBN. Open Library and Crossref may know its title, author, publisher and date. No library cataloged those records, so each field has to be checked with the book in hand. Only the ISBN is sent.
draft-last-isbn = That is not a valid ISBN. Check the number in the ISBN field above.
draft-last-nothing = does not have this ISBN.
draft-last-failed = The services were not asked. Try again.
draft-basic-source = { $name }, basic record
draft-basic = This is a basic record, which no library cataloged: check each field with the book in hand, and add the subjects and the classification.
draft-search = Search
draft-back = ← Back
draft-waiting = Searching…
draft-queued = Waiting for its turn…
draft-stop = Stop the search
draft-stopped = Not answered: the search was stopped.
draft-search-waiting = Searching the servers…
draft-search-stopped = Search stopped. The answers that came stay below.
draft-search-ended = Search finished: { $answered } of { $asked } { $asked ->
    [one] server
   *[other] servers
} answered.
draft-search-left = { $servers ->
    [one] 1 server was left out: its line says why.
   *[other] { $servers } servers were left out: each line says why.
}
draft-search-network = The library’s network may be the reason, because most of the servers could not even be reached. Next step: check the Internet connection and search again.
draft-search-silent = Next step: use the answers that came, or search again later. If a server stays silent, tell whoever looks after the list of servers.
draft-failed = The search did not reach the server.
draft-found = { $total ->
    [one] 1 found
   *[other] { $total } found
}
draft-nothing = Nothing found.
draft-no-address = No response: no computer on the network answers to the server’s name.
draft-not-listening = No response: nothing answers on the server’s port.
draft-insecure = No response: the server’s certificate is not valid.
draft-not-public = Not asked: the server’s address is inside a private network. If it is a server of this library, whoever looks after the list of servers has to say so on its page.
draft-broken = No response: the server closed the connection.
draft-slow-name = No response: the server’s name was not found in { $limit } s.
draft-slow-connection = No response: the connection did not open in { $limit } s.
draft-slow-answer = No response: the answer did not come in { $limit } s.
draft-paused-failures = Not asked: it did not answer several times.
draft-paused-blocked = Not asked: the server blocks this program.
draft-paused-less = Not asked: the server asked for fewer requests.
draft-again-minutes = A search asks it again in { $minutes } min.
draft-again-hours = A search asks it again in { $hours } h.
draft-wrong-address = Not asked: no computer on the network has the server’s name. Whoever looks after the list of servers has to correct the address.
draft-wrong-port = Not asked: nothing answers on the server’s port. Whoever looks after the list of servers has to correct it.
draft-wrong-certificate = Not asked: the server’s certificate is not valid. Whoever looks after the list of servers has to check the address.
draft-refused = Refused:
draft-unreadable = Unreadable records:
draft-missing = Records the server did not send:
draft-lines = Records found
draft-line-sources = { $records } records from { $sources ->
    [one] 1 source
   *[other] { $sources } sources
}
draft-completeness = Completeness { $points } of { $most }
draft-has-contributors = { $count ->
    [one] 1 contributor
   *[other] { $count } contributors
}
draft-has-subjects = { $count ->
    [one] 1 subject
   *[other] { $count } subjects
}
draft-has-edition = edition
draft-has-language = language
draft-has-extent = extent
draft-has-classification = classification
draft-has-rules = description rules
draft-next = Next page
draft-kept = Kept answer: the server sent it on { $when }.
draft-again = Ask again
draft-loosened = This server does not search by: { $fields }. The words were looked for in any field.
draft-approve = ✓ Approve
draft-library = In this catalog
draft-tie-instance = Already in this catalog:
draft-tie-work = Same title, author and language:
draft-tie-language-unsaid = Same title and author, language not stated:
draft-tie-language = Same title and author in another language:
draft-tie-title = Same title only:
draft-bring-instance = Only the Instance, in this Work
draft-bring-expression = As another Work of this family
draft-bring-work = Only the Work
new-lone-work-heading = New Work, with no Instance yet
new-lone-work-hint = Only the Work is created. Add its Instance when the book arrives.
draft-under-work = New Instance of the Work “{ $work }”, which does not change.
draft-left-out = Not brought, because this catalog has no place for it: { $properties }. The record as received is kept.
draft-keys = Arrows walk the records. 1 brings the Work and the Instance, 2 only the Instance into the Work this catalog has, 3 only the Work.
draft-compare = Compare and complete
draft-beside = The two records side by side
draft-beside-work = Work
draft-beside-instance = Instance
draft-beside-stored = This catalog
draft-beside-found = Record found
draft-beside-standing = Comparison
draft-beside-equal = Equal
draft-beside-here = Only in this catalog
draft-beside-there = Only in the record found
draft-beside-different = Different
draft-beside-adds = can be added
draft-beside-nothing = The record found has nothing to add here.
draft-mark-all = Mark everything that can be added
draft-complete-work = Add the marked parts to the Work
draft-complete-instance = Add the marked parts to the Instance
draft-complete-done = Added. What was stored before is still there.
draft-complete-none = No part is marked. Next step: mark at least one box in this table.
draft-complete-nothing = The marked parts have nothing to add. Next step: compare again.
draft-complete-stale = Someone changed this record in the meantime, and nothing was added. The table now shows it as it is. Next step: mark the parts again.
draft-complete-failed = The system did not answer, and nothing was added. Next step: try again.
draft-complete-unsaved = Some marked parts were not added yet. Press Esc again to close without adding them.
draft-items = Open its Items next, ready to read a barcode
draft-from = Draft from
draft-duplicate = This catalog already has ISBN
draft-duplicate-open = Open its items
draft-expired = The draft expired; search the sources again.
draft-query-empty = Fill in at least one field.
draft-query-long = Each field takes at most 256 characters.

## Code tables (docs/specs/catalog/code-tables.md)
registries-title = Branches and policies
registries-intro = Branches, their shelving places and collections, and circulation policies are the library's own lists. Items point at them; a name can change at any time.
registries-branches = Branches
registries-sublocations = Shelving places
registries-collections = Collections
registries-policies = Circulation policies
registries-policies-hint = Loan periods, renewals and fines come with circulation.
registries-name = Name
registries-new = New name
registries-new-branch = New branch
registries-add = Add
registries-save = Save
registries-delete = Delete
registries-address = Address
registries-phone = Phone
registries-email = E-mail
registries-url = Web page
registries-barcode-prefix = Barcode prefix
registries-barcode-prefix-hint = 1 to 10 letters or digits, without accents or spaces, that start this branch's barcodes when automatic barcodes use the branch, year and month format. Leave it empty for none.
registries-new-item-place = Location of new items
registries-new-item-place-none = None: each new item gets its own
registries-new-item-place-hint = A new item saved without a location goes to this one, such as "Processing". A location given to the item wins, and items already saved do not change.
registries-saved = Saved.
registries-error-name = Give a name of at most 256 characters; contact fields take at most 512.
registries-error-taken = Another row of this list already has this name.
registries-error-in-use = It is in use, so it stays. Move what uses it first.
registries-error-unknown = That row no longer exists.
registries-error-prefix = Type a barcode prefix of 1 to 10 letters or digits, without accents, spaces or dashes.
registries-error-prefix-taken = Another branch already has this barcode prefix (case is ignored).

# Prepared import
import-title = Import catalog records
import-file = Source file
import-limit = ISO 2709, MARCXML or MarcEdit (.mrk), up to 512 MiB and 100,000 records.
import-upload = Prepare batch
import-progress = Upload progress
import-drafts = Your prepared batches
import-drafts-back = Back to your batches
import-revision = Revision
import-removal = Deleted on { $date } if nobody works on it before then
import-library-link = Every operator's batches
import-library-title = Batches staged by every operator
import-library-empty = No operator has a staged batch.
import-library-owner = Operator
import-library-batch = Batch
import-library-size = Size
import-library-activity = Last activity
import-library-removal = Daily cleanup
import-library-interrupted = Interrupted confirmation: only its operator can close it
import-library-gone = Account deleted
import-recipe = Edit recipe
import-recipe-help = Use record numbers from the source. Omit record to apply an edit throughout the batch. The recipe also accepts exclusions, matching choices and explicit acceptance of missing barcodes.
import-recipe-example = Example recipe for editing a title
import-save = Save choices
import-preview = Review preview
import-details = Details
import-work = Work
import-instance = Instance
import-items = Items
import-record = Record
import-source = Original MARC
import-edited = Edited MARC
import-candidate = Possible match with instance
import-record-pages = Record pages
import-diagnostic-pages = Diagnostic pages
import-next = Next page
import-previous = Previous page
import-diagnostics = Problems to review
import-confirm = Confirm import
import-cancel = Cancel batch
import-cancel-copy = Canceling deletes the original file and saved edits.
import-confirm-cancel = Delete this batch
import-acknowledge = I checked the catalog after the interrupted confirmation.
import-result = Import result
import-numbered = This is import { $number }. What it did to the catalog is kept under this number.
past-imports-title = Imports of records
past-imports-hint = Each import has a number, which also appears in the history of the records. Open one to see what it did, or to undo it.
past-imports-koha = The switch from Koha is not here: it is undone by going back to the backup made before it. Neither are the imports made before imports had numbers.
past-imports-found = { $count ->
    [0] No import yet
    [one] { $count } import
   *[other] { $count } imports
}
past-imports-number = Import
past-imports-from = Where from
past-imports-made = Made
past-imports-state = Result
past-imports-open = See the imports already made, or undo one
past-import-title = Import { $number }
past-import-way-file = File
past-import-way-prepared = File checked before importing
past-import-way-recipe = Import recipe
past-import-way-mixed = Set of files
past-import-origin = { $what } (from { $origin })
past-import-by-command = On { $when }, by a command on the server
past-import-state-done = { $count ->
    [one] { $count } record entered or changed
   *[other] { $count } records entered or changed
}
past-import-state-open = { $count ->
    [one] Not ended; { $count } record entered or changed
   *[other] Not ended; { $count } records entered or changed
}
past-import-state-undoing = { $count ->
    [one] Being undone; { $count } record had entered or changed
   *[other] Being undone; { $count } records had entered or changed
}
past-import-state-undone = { $count ->
    [one] Undone; { $count } record had entered or changed
   *[other] Undone; { $count } records had entered or changed
}
past-import-created = { $count ->
    [one] { $count } record created
   *[other] { $count } records created
}
past-import-written-over = { $count ->
    [one] { $count } record that was already in the catalog changed
   *[other] { $count } records that were already in the catalog changed
}
past-import-read = { $count ->
    [one] { $count } record in the file
   *[other] { $count } records in the file
}
past-import-open = This import did not end: it stopped midway, or is still going on. Undoing it ends it.
past-import-midway = { $count ->
    [one] The undoing stopped midway: { $count } record is still to be looked at. Undo again to go on from there.
   *[other] The undoing stopped midway: { $count } records are still to be looked at. Undo again to go on from there.
}
past-import-undoing = Undoing…
past-import-refresh = See how far it is
past-import-undo = Undo this import…
past-import-undo-title = Undo import { $number }
past-import-undone-who = Undone by { $who }, on { $when }
past-import-back = { $count ->
    [0] No record went back
    [one] { $count } record was undone
   *[other] { $count } records were undone
}
past-import-left-title = Records that stayed
past-import-stay-title = Records that will stay as they are
past-import-shown = The first { $shown } of { $count }:
past-import-goes = { $count ->
    [one] { $count } record goes to the bin, with its items
   *[other] { $count } records go to the bin, with their items
}
past-import-restores = { $count ->
    [one] { $count } record is again as it was before the import
   *[other] { $count } records are again as they were before the import
}
past-import-undo-hint = What the import created and no other record uses goes too: authorities, terms, locations and collections.
past-import-undo-do = { $count ->
    [one] Undo { $count } record
   *[other] Undo { $count } records
}
past-import-undo-none = No record of this import can be undone now.
past-import-undo-cancel = Back to the import
past-import-undo-stopped = The undoing stopped midway. The records already undone stay so. The button goes on with the others.
past-import-why-gone = It is no longer in the catalog
past-import-why-merged = It was merged into another record
past-import-why-changed = Someone changed it after the import
past-import-why-other-items = It has items the import did not bring
past-import-why-on-hold = Patrons wait for it
past-import-why-barcode-taken = Another item now has the barcode it had
past-import-why-place-missing = The branch or the policy it had no longer exists
past-import-why-partly = Undone, but something it named no longer exists
past-import-why-item-on-loan = An item is on loan
past-import-why-item-fills-hold = An item is set aside for a hold
past-import-why-item-has-holds = An item has holds
past-import-why-item-linked = Another description names an item of it
past-import-why-item-last-item-for-hold = Patrons wait for its last item
past-import-why-item-in-transit = An item is on its way to another branch
past-import-why-kept-subscription = It has a subscription
past-import-why-kept-host-or-part = Another record is part of it, or it is part of another record
past-import-why-kept-deposit = It has a deposit of digital files
past-import-why-kept-linked = Another description names it
past-import-why-kept-order = It is on an order
import-removed = The original file and saved edits were deleted.
import-download = Download report (JSON)
import-more-refusals = Additional refusal locations are in the downloaded report.
import-preparing = Preparing
import-review = Awaiting review
import-ready = Ready for confirmation
import-interrupted = Confirmation interrupted
import-closed = Cleanup pending
import-iso = ISO 2709
import-xml = MARCXML
import-mrk = MarcEdit
import-unknown = Format pending
import-evidence-iso = The file has an ISO 2709 leader.
import-evidence-xml = The XML root uses the MARC21 namespace.
import-evidence-mrk = The file starts with a MarcEdit leader line.
import-evidence-empty = The source contains no records.
import-evidence-unknown = The file format could not be determined.
import-summary = { $read } source records · { $excluded } excluded · { $changed } edited · { $items } items to submit · { $matches } possible matches · { $replacements } possible replacements
import-diagnostic-record = Record { $record }, byte { $byte }
import-diagnostic-item = Record { $record }, byte { $byte }, item { $item }
import-stale = This revision cannot be used. Open your batch to review its current state.
import-invalid = The source or choices require review.
import-refused-incompatible = These choices do not apply to this kind of file. Check the selected format, file or sheet.
import-refused-member = Choose the file to import, and the sheet for a workbook, before the preview.
import-refused-mapping = A column mapping only applies to a spreadsheet. Choose a spreadsheet or remove the mapping in the advanced recipe.
import-refused-edits = MARC edit rules do not apply to a spreadsheet. Remove them in the advanced recipe.
import-refused-size = The recipe is too large to save.
import-refused-format = Choose a format from the list.
import-refused-columns = Choose a destination for each spreadsheet column in Spreadsheet columns, then preview again.
import-refused-cell = A row of the spreadsheet was refused. Fix it and preview again.
import-refused-operator = Your staff account cannot write what this batch confirms: it is disabled or lacks the Cataloging permission. Ask whoever manages staff accounts to check it in Staff profiles, then confirm again. Nothing was stored.
import-cell-place = Row { $row }, column { $column }:
import-cell-out-of-order = the rows are not in the order of the file.
import-cell-no-header = the sheet has data but no column headers.
import-cell-column-count = this row has a different number of columns from the header.
import-cell-model-marker = the model control columns must be empty on data rows.
import-cell-repeated = there is more than one value for { $field }.
import-cell-json = the value is not valid JSON ({ $detail }).
import-cell-expression = an expression of another Work needs exactly one existing Hub.
import-cell-hub = a Hub description needs an existing Hub.
import-cell-description = the description was refused ({ $detail }).
import-cell-title = a title needs one main title and nothing else.
import-cell-identifier = an identifier needs a type (ISBN, ISSN or DOI) and one value.
import-cell-missing-barcode = the item has no barcode. Fill it in or allow items without a barcode.
import-cell-name-required = the { $field } name is required.
import-cell-unknown-name = there is no { $field } named "{ $name }".
import-cell-ambiguous-name = more than one { $field } is named "{ $name }".
import-cell-isbn-grouping = grouping by ISBN needs exactly one valid ISBN on each row.
import-cell-group-conflict = this row describes the book differently from row { $row } of the same group.
import-cell-record-limit = the spreadsheet has more records than one import accepts.
import-cell-repeated-barcode = Row { $row }: the barcode "{ $barcode }" already appears on row { $first }.
import-registry-home-branch = home branch
import-registry-holding-branch = holding branch
import-registry-policy = circulation policy
import-registry-location = shelving location
import-registry-collection = collection
import-upload-invalid = The upload must contain one source file after the form token.
import-forbidden = This form token is invalid. Open the import page again.
import-permission = Cataloging permission is required.
import-missing = This batch or report is unavailable.
import-unavailable = The import service is unavailable. Try again.
import-incomplete = Confirmation or cleanup was interrupted. Check the catalog before canceling the batch.
import-read = Source records
import-prepared = Prepared
import-excluded = Excluded
import-stored = Stored
import-matched = Matched
import-replaced = Replaced
import-skipped = Skipped
import-failed = Records refused
import-items-stored = Items added
import-items-replaced = Items replaced
import-items-refused = Items refused
import-format = Source format
import-format-auto = Detect from the file
import-recent-results = Your recent results
import-problem-record = The source record could not be prepared.
import-problem-description = The bibliographic description did not pass validation.
import-problem-branch = Unknown branch.
import-problem-item-type = Unknown item type.
import-problem-registry = An item registry check failed.
import-problem-missing-barcode = Missing barcode.
import-problem-repeated-barcode = This barcode appears more than once in the batch.
import-problem-used-barcode = This barcode is already in the catalog.
import-problem-match = Possible match with record { $record } in this batch.
import-replace-items-note = The selected matching action can replace catalog items with the same barcode.
import-table = Import CSV or TSV
import-table-limit = CSV or TSV in UTF-8 or Latin-1, up to 512 MiB.
import-evidence-table = The spreadsheet was read with its selected separator.
import-model-csv = Download the BIBFRAME CSV model
import-model-tsv = Download the BIBFRAME TSV model
import-table-recipe = Save a versioned TOML mapping or keep the generated model header. Save a new revision to change the separator, encoding, grouping or matching.
import-sql-link = Import a Koha catalog dump
import-sql = Partial Koha SQL
import-sql-limit = Partial UTF-8 Koha dump with catalog records and items, up to 512 MiB.
import-evidence-sql = The dump contains Koha catalog table declarations.
import-archive-link = Import a workbook or compressed file
import-archive = XLSX, ODS, ZIP or gzip
import-archive-limit = XLSX, ODS, ZIP or gzip, up to 512 MiB. Choose a file and, for a workbook, a sheet in the recipe.
import-archive-choice = File or sheet to import
import-archive-choose = Choose a file or sheet
import-archive-use = Use this file
import-columns = Spreadsheet columns
import-columns-help = Choose where each column goes: a property of the Work, Instance or Item, an item registry field (Item.catalog), or ignore. Start typing to filter the list.
import-columns-header = Column
import-columns-target = Destination
import-columns-trim = Trim spaces
import-columns-group-label = Group rows into one record by
import-columns-group-none = Do not group: one row per record
import-columns-group-title = Title
import-columns-save = Save columns
import-columns-invalid = Choose a destination from the list for every column.
import-columns-group-invalid = Choose a grouping from the list.
import-sheet-missing = The spreadsheet could not be read. Reload the page and try again.
import-sheet-choice = Choose a file, and a sheet for a workbook, from the list.
import-evidence-workbook = The selected worksheet was read from saved cell values.
import-rules = Edit rules
import-rules-none = No edit rules yet. The records are imported as they are in the file.
import-rule-scope = Applies to
import-rule-batch = Every record
import-rule-tag-label = MARC field
import-rule-op-label = Change
import-rule-detail = Details
import-rule-remove = Remove rule
import-rule-new = New rule
import-rule-record-label = Record number
import-rule-record-help = Leave empty to apply the rule to every record in the batch.
import-rule-code-label = Subfield
import-rule-value-label = Value
import-rule-from-label = Replace text
import-rule-to-label = With
import-rule-indicators-label = Indicators
import-rule-subfields-label = Subfields
import-rule-subfields-help = For a new or replaced field, write each subfield as $ plus its code and text, as in $aDonation$bMain building. Use # for a blank indicator. Write {"{"}dollar{"}"} for a dollar sign inside a value.
import-rule-add = Add rule
import-op-add-field = Add field
import-op-replace-field = Replace field
import-op-remove-field = Delete field
import-op-add-subfield = Add subfield
import-op-replace-subfield = Replace subfield
import-op-remove-subfield = Delete subfield
import-op-replace-text = Replace text in field
import-rule-missing = The change could not be read. Reload the page and try again.
import-rule-record = Enter a record number from 1 up.
import-rule-tag = Enter a MARC field with three digits, from 001 to 999.
import-rule-op = Choose a change from the list.
import-rule-control = Control fields (001 to 009) have no subfields or indicators. Use a field change instead.
import-rule-code = Enter one subfield code: a letter or a digit.
import-rule-value = The value is too long or has control characters.
import-rule-indicators = Indicators are two characters: a letter, a digit or # for blank.
import-rule-subfields = Write the subfields as $a followed by the text, for example $aTitle$bSubtitle.
import-rule-from = Enter the text to replace.
import-rule-matching = Choose an option from each list.
import-include = Include again
import-exclude = Exclude from import
import-matching = Matching with the catalog
import-matching-rule = Find existing records by
import-matching-none = Do not look for matches
import-matching-koha = Koha biblionumber
import-matching-found = When a match is found
import-matching-keep = Keep the catalog record
import-matching-replace = Replace the catalog record
import-matching-create = Create a new record
import-matching-not-found = When no match is found
import-matching-skip = Skip the record
import-matching-items = Items from the file
import-items-always = Always add
import-items-matches = Add only to matched records
import-items-new = Add only to new records
import-items-replace = Replace the items of matched records
import-items-ignore = Do not import items
import-biblivre = Biblivre holdings (949)
import-biblivre-tombo = Applying this profile treats each 949$a as an inventory number in the source installation. The item will have no barcode. Other subfields stay in the original record.
import-biblivre-date = Meaning of 949$y
import-biblivre-source = Keep only in source
import-biblivre-acquired = Acquisition date (YYYY-MM-DD)
import-biblivre-home = Home library
import-biblivre-holding = Holding library
import-biblivre-policy = Circulation policy
import-biblivre-apply = Apply profile and review items
import-biblivre-remove = Remove Biblivre profile
import-biblivre-required = Select the installation, date interpretation, both libraries and circulation policy.
import-matching-save = Save matching
import-advanced = Advanced: edit the recipe as JSON

## Patrons (docs/specs/circulation/patrons.md)
patrons-title = Patrons
patrons-search-label = Card number, ID number or name
patrons-search = Search
patrons-search-hint = A card number or an ID number finds the patron exactly; two letters or more search inside names.
patrons-found = { $count ->
    [one] 1 patron found
   *[other] { $count } patrons found
}
patrons-found-page = Patrons { $first } to { $last } of { $total }. Refine the search or go to the next page.
patrons-pages = Pages of patrons found
patrons-previous = Previous page
patrons-next = Next page
patrons-none = No patron found.
patrons-back = Back to patrons
patron-cardnumber = Card number
patron-name = Name
patron-category = Category
patron-branch = Home branch
patron-expires = Enrolled until
patron-enrolled = Enrolled on
patron-expired = expired
patron-enrolment-title = Enrolment and card
patron-enrolment-renew = Renew enrolment
patron-enrolment-renew-fee = Renew enrolment (fee of { $amount })
enrolment-fee-of = Enrolment fee: { $amount }
enrolment-fee-beside = { $category }, enrolment fee { $amount }
opac-enrolment-fee = The library charges { $amount } for the enrolment. The amount goes to your account, and you pay it at the library.
patron-enrolment-ending = The enrolment ends on { $date }.
enrolment-ending-loans = No loan is due after that day.
ending-title = Enrolments about to end
ending-intro = Patrons whose enrolment ends from today until { $date }. Those that already ended are not here.
ending-intro-branch = Patrons of { $branch } whose enrolment ends from today until { $date }. Those that already ended are not here. To see another branch, change it in the header.
ending-never = The library chose not to be told of enrolments about to end, so this list is empty. The number of days is in Administration, under Policy choices.
ending-empty = No enrolment is about to end.
ending-range = Patrons { $first } to { $last } of { $total }.
ending-by-day = First to end first
ending-by-name = By name
ending-last-day = Ends on
ending-change-all = Change the end of all of them
patron-enrolment-renewed = Enrolment renewed until { $date }.
patron-enrolment-renewed-fee = Enrolment renewed until { $date }. The fee of { $amount } was added to the account.
patron-card-new = New card number
patron-card-next = Empty: the next number
patron-card-replace = Replace card
patron-card-replaced = New card number: { $cardnumber }. The former number no longer works; print the new card with the card button.
patron-merge-title = Merge a duplicate record
patron-merge-cardnumber = Card number of the duplicate
patron-merge-confirm = Both records are the same person; the other one is deleted for good
patron-merge = Merge into this record
patron-merged = The record with card { $cardnumber } was merged into this one and deleted. Moved: { $loans } loans, { $holds } holds, { $lines } account entries.
patron-merge-unconfirmed = Tick the box that says both records are the same person to merge them.
opac-details-title = Your details
opac-details-hint = Change what is out of date and send it to the library. The card number, ID number and branch change at the library.
opac-details-submit = Send changes
opac-details-waiting = These changes wait for the library:
opac-details-cleared = (cleared)
opac-details-sent = Your changes went to the library, which checks them before they show.
opac-details-saved = Your details were saved.
opac-details-unchanged = You changed nothing.
patron-entries-title = Entries waiting for staff
registrations-title = Registrations from the public catalog
registrations-hint = Check who the person is, choose the category and confirm. The enrolment then follows that category, from the day of the registration.
registrations-none = No registration waits.
registrations-found = { $count ->
    [one] 1 registration waits.
   *[other] { $count } registrations wait.
}
registrations-found-page = Registrations { $first } to { $last } of { $total }, the oldest first.
registrations-pages = Pages of registrations
registrations-registered = Registered on { $date }
registrations-choose = Choose a category
registrations-category-of = Category of { $name }
registrations-accept = Confirm registration
registrations-accept-name = Confirm registration of { $name }
registrations-no-category = There is no other patron category yet. Create one to confirm registrations.
registrations-link = { $count ->
    [one] One registration from the public catalog waits.
   *[other] { $count } registrations from the public catalog wait.
}
detail-requests-title = Requests to change details
detail-requests-none = No patron asked to change their details.
erasure-requests-title = Requests to erase data
erasure-requests-none = No patron asked to have their data erased.
erasure-requests-obstacles = It cannot be done yet: the patron still has { $loans ->
    [0] { $holds ->
        [one] 1 hold
       *[other] { $holds } holds
    }
    [one] { $holds ->
        [0] 1 item on loan
        [one] 1 item on loan and 1 hold
       *[other] 1 item on loan and { $holds } holds
    }
   *[other] { $holds ->
        [0] { $loans } items on loan
        [one] { $loans } items on loan and 1 hold
       *[other] { $loans } items on loan and { $holds } holds
    }
}. Settle that first.
erasure-requests-owed = The patron owes { $amount }. The debt stays on the account, without the patron.
erasure-requests-reason = Why it is declined (the patron reads it)
erasure-requests-decline = Decline
erasure-requests-declined = The request was declined. The patron reads the reason on their Privacy page.
detail-requests-field = Field
detail-requests-now = Now
detail-requests-asked = Asked
detail-requests-approve = Approve
detail-requests-deny = Deny
detail-requests-approved = The changes are on the patron's record.
detail-requests-denied = The request was denied and deleted.
detail-requests-link = { $count ->
    [one] One patron asked to change their details.
   *[other] { $count } patrons asked to change their details.
}
erasure-requests-link = { $count ->
    [one] One patron asked to have their data erased.
   *[other] { $count } patrons asked to have their data erased.
}
patron-cpf = ID number
patron-cpf-show = Show ID number
patron-external-id = External identifier
patron-external-id-hint = A number another institution gave this person, such as a school enrolment or a staff number. The patron search finds it; it does not replace the card.
patron-date-of-birth = Date of birth
patron-email = E-mail
patron-second-email = Second e-mail
patron-phone = Phone
patron-mobile-number = Mobile number
patron-mobile-number-hint = For messages to the phone. Typed without the area code, it gets the library's.
patron-address = Address
patron-staff-note = Staff note
patron-reading-history = Reading history
patron-history-kept = Kept, with the patron's consent
patron-history-not-kept = Not kept
patron-status-overdue = { $count ->
    [one] 1 overdue
   *[other] { $count } overdue
}
patron-status-owes = Owes { $amount }
patron-status-expired = Enrolment over
patron-status-clear = In good standing
patron-sections = Sections of the patron record
patron-section-notices = Notices
patron-section-registration = Registration
patron-history-all = Everything recorded about this patron
patron-history-all-hint = Who opened and changed the record, loans, payments and exceptions. Opening it is recorded.
patron-section-holds-kept = Kept, because the patron agreed to keep a reading history.
patron-section-holds-not-kept = Not kept: this patron did not agree to keep a reading history.
patron-group-contact = Contact
patron-group-usage = Library use
patron-group-identity = Identification
patron-group-empty = Nothing recorded.
patron-list-loans = { $count ->
    [0] No loans
    [one] 1 loan
   *[other] { $count } loans
}
patron-list-holds = { $count ->
    [0] No holds
    [one] 1 hold
   *[other] { $count } holds
}
patron-list-waiting = { $count ->
    [one] 1 waiting for pickup
   *[other] { $count } waiting for pickup
}
patron-list-loans-label = Loans
patron-list-holds-label = Holds
patron-list-next-due = Next due
patron-list-owed = Owes
patron-list-open = Open record
patron-record-name = Patron record
loan-due-late = Overdue · { $date }
loan-due-soon = Due soon · { $date }
loan-due-today = Due today · { $date }
loan-due-tomorrow = Due tomorrow · { $date }
loan-late-days = { $count ->
    [one] One day overdue
   *[other] { $count } days overdue
}
loan-held = Held for another patron: not renewed
loans-more = { $count ->
    [one] One more loan
   *[other] { $count } more loans
}
loan-due-ok = Due { $date }
checkout-placeholder = Scan or type the item barcode to lend…
checkout-due-preview = { $policy }: due { $date }
checkout-due-awaiting = Due { $date }
checkout-choose-due = Return by another date
checkout-due-day = Return by
checkout-keep-due = Keep for this service
checkout-due-in-force = This date is in force, not the loan period.
checkout-placeholder-words = Scan the item barcode to lend, or type words of the title…
desk-search-title = Items found in the catalog for “{ $text }”
desk-search-none = Nothing in the catalog has “{ $text }” either.
desk-search-no-items = The catalog has “{ $text }”, but the records found have no item with a barcode.
desk-search-failed = The catalog could not be searched now. Try again in a moment.
desk-search-cut = Showing { $shown } of { $items } items, from { $read } of { $records } records found.
desk-search-all = See every record found in the catalog
desk-search-inventory = Inventory { $number }
desk-search-lend = Lend { $barcode }, { $title }
zoom-label = Zoom
zoom-show-full = Show full view (Alt+Z)
zoom-show-compact = Show compact view (Alt+Z)
zoom-mode-full = Full view
zoom-mode-compact = Compact view
patron-categories-title = Patron categories
patron-categories-intro = Each category says how long its patrons stay enrolled: a number of months, or until a fixed date. Fill in one of the two.
patron-category-months = Months
patron-category-until = or until
patron-category-patrons = { $count ->
    [one] 1 patron
   *[other] { $count } patrons
}
patron-fields-title = Additional patron fields
patron-fields-intro = Fields the library adds to the patron record. A list field chooses from its options; give the new options one per line. An option a patron holds can be renamed but not removed.
patron-field-kind = Kind
patron-field-kind-text = Text
patron-field-kind-date = Date
patron-field-kind-list = List
patron-field-category = Applies to
patron-field-every-category = Every category
patron-field-repeatable = Repeatable
patron-field-unique = Unique
patron-field-required = Required
patron-field-opac-shown = Shown on the OPAC
patron-field-searchable = Searchable
patron-field-printed-on-cards = Printed on cards
patron-field-options = Options
patron-field-option = Option
patron-field-new-options = New options, one per line
patron-field-error-name = Give the field a name of at most 256 characters.
patron-field-error-name-taken = Another field already has this name.
patron-field-error-options = A list needs 1 to 200 options, each with a different label of at most 256 characters.
patron-field-error-kind-in-use = Patrons hold values of this field, so its kind stays.
patron-field-error-repeats = A patron holds more than one value of this field, so it stays repeatable.
patron-field-error-shared = Two patrons share a value of this field, so it cannot be unique.
patron-field-error-option-in-use = A patron holds an option you removed, so it stays.
patron-field-error-in-use = Patrons hold values of this field, so it stays.
patron-field-error-printed-on-cards = Card designs print this field: { $designs }. Remove it from them first.
patron-field-error-unknown = That field or option no longer exists.
patron-group-extra = Additional fields
patron-extra-only-for = only for
patron-extra-error-missing = A required field (marked below) has no value.
patron-extra-error-invalid = A field (marked below) has a value that is not valid: a date that is not one, a text longer than 255 characters, or an option that no longer exists.
patron-extra-error-repeated = A field (marked below) takes one value, or at most 20.
patron-extra-error-taken = Another patron already has this value in a field (marked below) that is unique.
patron-error-cardnumber = Give a card number of at most 32 characters.
patron-error-surname = Give a surname of at most 256 characters.
patron-error-first-name = The first name takes at most 256 characters.
patron-error-preferred-name = The preferred name takes at most 256 characters.
patron-error-date-of-birth = The date of birth cannot come after the enrolment.
patron-error-email = Give an e-mail address like name@example.org, of at most 254 characters.
patron-error-second-email = Give a second e-mail address like name@example.org, of at most 254 characters, or leave it blank.
patron-error-phone = The phone takes at most 50 characters.
patron-error-mobile-number = The mobile number is not one: type it with the area code, such as (44) 99876-5432.
patron-error-address = The address takes at most 512 characters.
patron-error-expires = The expiry cannot come before the enrolment.
patron-error-staff-note = The staff note takes at most 1,000 characters.
patron-required-first-name = The library's patron form requires a first name. Fill it in and send the form again.
patron-required-cpf = The library's patron form requires the ID number. Fill it in and send the form again.
patron-required-external-id = The library's patron form requires the external identifier. Fill it in and send again.
patron-required-date-of-birth = The library's patron form requires the date of birth. Fill it in and send the form again.
patron-required-email = The library's patron form requires an e-mail address. Fill it in and send the form again.
patron-required-second-email = The library's patron form requires a second e-mail address. Fill it in and send the form again.
patron-required-phone = The library's patron form requires a phone number. Fill it in and send the form again.
patron-required-address = The library's patron form requires an address. Fill it in and send the form again.
patron-required-staff-note = The library's patron form requires the staff note. Fill it in and send the form again.
patron-required-other = The library's patron form requires this field. Fill it in and send the form again.
patron-error-category = Give the category a name of at most 256 characters and either 1 to 999 months or a fixed date.
patron-error-category-taken = Another category already has this name.
patron-error-category-in-use = Patrons, rules or fields use this category, so it stays. Move them first.
patron-error-cardnumber-length = This card number has not the length of the library's card numbers, written beside the field. Check that the scan is whole. The length is chosen under Administration > Policy choices.
patron-error-age-limit = This person is older than the library registers; the greatest age is written beside the date of birth. Check the date. The age is chosen under Administration > Policy choices.
patron-age-limit = { $years ->
    [one] The library registers people up to 1 year old.
   *[other] The library registers people up to { $years } years old.
}
patron-card-length-exact = { $shortest ->
    [one] The library's card numbers have 1 character.
   *[other] The library's card numbers have { $shortest } characters.
}
patron-card-length-range = The library's card numbers have from { $shortest } to { $longest } characters.
patron-card-length-least = The library's card numbers have at least { $shortest } characters.
patron-card-length-most = The library's card numbers have at most { $longest } characters.
patron-error-cardnumber-taken = Another patron already has this card number.
patron-error-same-cardnumber = The patron already has this card number.
patron-error-no-cardholder = No patron has or had this card number.
patron-error-merge-itself = This is the card number of this record.
patron-error-no-detail-request = This patron has no request waiting.
patron-error-message-text = Write a message of 1 to 2,000 characters.
patron-error-unknown-message = This patron has no such message.
patron-error-message-ended = This message already ended; the record shows when, under the earlier messages.
patron-error-registration-not-waiting = This registration no longer waits: someone has already confirmed it.
patron-error-erasure-answer = Write why the request is declined, in up to 500 characters.
patron-error-batch-size = A slice of a batch has from 1 to 500 patrons.
patron-error-unknown-batch = There is no batch with this number.
patron-error-batch-ended = This batch has ended and takes no more patrons.
patron-error-batch-undone = This batch had already been undone. Nothing changed now.
patron-error-cpf-taken = Another patron already has this ID number.
patron-error-external-id-taken = Another patron already has this external identifier. Search for it to see whose it is, or correct the number.
patron-error-unknown-category = That category no longer exists.
patron-error-unknown-branch = That branch no longer exists.
patron-error-unknown = That patron no longer exists.
patron-error-other-branch = This account does not see the patrons of that branch. Choose one of its own branches, or ask for the permission "See patrons of other branches".
patron-sight-only = This account sees only the patrons of: { $branches }. Patrons of other branches do not show in the search.
patron-sight-nobody = This account works at no branch, so it sees no patrons. Ask who manages staff accounts to choose where it works.
patron-sight-refused-title = A patron of another branch
patron-sight-refused = This patron is enrolled at { $branch }, and this account does not see the patrons of that branch. Nothing was opened or changed.
patron-sight-next = Ask someone at that branch to serve the patron, or ask who manages staff accounts for the permission "See patrons of other branches".
patron-error-stale = Someone changed this patron while you were editing. Open it again.
patron-error-has-loans = The patron still has items on loan. Check them in first.
patron-error-has-holds = The patron still has holds. Cancel them first.
patron-error-has-movement = The record was not deleted, because it has movement. See below what it has.
patron-export-title = Patron's data
patron-export-hint = Downloads, as a JSON file, everything kept about this patron: the record, loans, holds, account, notices and when the record was opened. The download is logged.
patron-export = Download data
patron-anonymize-title = Anonymize
patron-anonymize-hint = Removes the name, card number, ID number, contacts, note and OPAC access for good, here and in the audit log. Loans returned, holds ended and the account stay, without the patron. It cannot be undone.
patron-anonymize-confirm = I understand this cannot be undone
patron-anonymize = Anonymize patron
patron-anonymize-unconfirmed = Tick the box to confirm.
patron-anonymized = The patron was anonymized.
patron-delete-title = Delete a record made by mistake
patron-delete-hint = Use this only for a record that should never have existed, such as a person registered twice or a test. Nothing ever happened with this record, so it can go completely: the patron's details, guarantors and message choices, here and in the audit log. The card number and the ID number can be used again. It cannot be undone.
patron-delete = Delete record
patron-delete-movement = This record cannot be deleted. Deleting is only for a record made by mistake, with which nothing ever happened, and no setting changes this data protection rule. This record has:
patron-delete-movement-next = To take the person's details off the record, use Anonymize. The loans and the account stay, without a name.
patron-deleted = The record was deleted.
patron-movement-loans = loans, open or returned
patron-movement-holds = holds, active or ended
patron-movement-account = lines on the account
patron-movement-restrictions = suspensions or blocks
patron-movement-notices = notices sent or waiting to go
patron-movement-messages = messages on the record
patron-movement-requests = requests by the patron: a purchase suggestion, a change of details, erasing their data or a new-issue alert
patron-movement-cards = a replaced card or a card in a print batch
patron-movement-lists = lists: on the OPAC or for routing serial issues
patron-movement-donor = the record of the patron as a donor of the library
patron-movement-guarantor = other patrons who have this one as guarantor
patron-movement-desk = desk operations in the audit log
patron-new = New patron
patron-edit = Edit patron
patron-surname = Surname
patron-first-name = First name
patron-more-fields = More fields
patron-more-fields-filled = { $count ->
    [one] 1 field filled in
   *[other] { $count } fields filled in
 }
patron-preferred-name = Preferred name
patron-preferred-name-hint = The name the person uses, such as a chosen name, when it is not the first name. The library calls the person by it everywhere.
patron-registered-name = first name: { $name }
patron-expires-hint = Leave the expiry empty on a new patron to take it from the category.
patron-history-consent = The patron agreed to keep the reading history
patron-error-cpf = This is not a valid ID number: 11 digits whose last two check the others.
patron-error-external-id = The external identifier takes up to 64 characters of plain text.
patron-error-no-category = A patron needs a category, and there is none yet. Create the first one below: what you typed stays.
patron-first-category = First patron category
patron-first-category-hint = Name the category and how many months an enrolment lasts. You can change it later under Patron categories.
patron-first-category-name = Category name
patron-first-category-months = Enrolment in months
patron-first-category-create = Create category
patron-category-created = Category created and chosen. Check the rest and save the patron.
patron-duplicates-title = This person may already be registered
patron-duplicates-summary = { $total ->
    [one] One patron on file has
   *[other] { $total } patrons on file have
} the same surname and given name, and the same date of birth or none recorded.
patron-duplicates-shown = The first { $shown } are listed.
patron-duplicates-hint = Nothing was saved. Open the existing record to use it, or save anyway if this is another person.
patron-duplicates-save-anyway = Save anyway: it is another person
patron-registered = Patron registered. The checkout field is ready.

## Circulation rules (docs/specs/circulation/rules.md)
rules-title = Circulation rules
rules-intro = A rule holds for a branch, a patron category and a circulation policy, each one given or left as "any". The most specific rule wins: a branch first, then a category, then a policy.
rules-any = any
rules-branch = Branch
rules-category = Patron category
rules-policy = Circulation policy
rules-open = Open
rules-overview = Scopes with rules
rules-overview-empty = No rules yet. Choose a scope and fill in its rules.
rules-count = { $count ->
    [one] 1 rule
   *[other] { $count } rules
}
rules-scope = Rules for this scope
rules-rule = Rule
rules-here = Set here
rules-effective = Applies here
rules-blank = empty
rules-blank-hint = Keep an empty value on purpose, which hides a less specific rule.
rules-origin-here = this scope
rules-origin-none = no rule
rules-origin-none-on-shelf = no rule: 0 applies, “If any unavailable”, so only items already out can be held
rules-origin-none-opac-item = no rule: the patron may choose the item, as with “Y”
rules-origin-from = from { $branch } · { $category } · { $policy }
rules-why = Why this rule?
rules-priority-branch = A rule for one branch takes priority over a rule for all branches.
rules-priority-category = When branch scopes match, a rule for one patron category takes priority over a rule for all categories.
rules-priority-policy = When branch and category scopes match, a rule for one circulation policy takes priority over a rule for all policies.
rules-priority-explanation = { $reason } Next matching rule — { $value } · { $origin }
rules-not-scoped-branch = Not set per branch.
rules-not-scoped-category = Not set per patron category.
rules-not-scoped-policy = Not set per circulation policy.
rules-save = Save the rules
policy-locked = Only an account with the “{ $permission }” permission changes this.
rules-saved = Saved.
loss-charge-title = Lost Items of { $policy }
loss-charge-hint = What the patron is charged when an Item of this policy is lost and has no replacement price of its own. The note goes with the processing fee, and the staff read it in the account of the patron.
loss-charge-price = Default replacement price
loss-charge-note = Note of the processing fee
loss-charge-none = None
loss-charge-error-price = The default replacement price must be an amount above zero, such as 45.00. To charge nothing, leave the field empty.
loss-charge-error-note = The note of the processing fee has more than 255 characters. Shorten it.
rules-group-loans = Loans
rules-group-renewals = Renewals
rules-group-fines = Fines and suspensions
rules-group-fees = Fees
rules-group-holds = Holds
rules-group-returns = Returns
rules-group-recalls = Recalls
rules-group-bookings = Bookings
rules-group-articles = Article requests
rules-error-unknown-rule = There is no rule named { $rule }.
rules-error-out-of-scope = { $rule }: this rule is not set for this scope.
rules-error-not-decimal = { $rule }: write an amount with digits and a dot, such as 1.50.
rules-error-too-long = { $rule }: a value takes at most 32 characters.
rules-error-repeated = Each rule may appear once.
rules-error-hidden = { $rule } belongs to a module this version of Elzevir does not have. Its stored value stays as it is and becomes editable when the module arrives.
rules-stored-mark = Stored, no effect yet
rules-stored-hint = Elzevir keeps this value but does not apply it in this version.
koha-switch-title = Switch from Koha
koha-switch-intro = What the switch from Koha did with each preference that differed from Koha's default and with each circulation rule: applied, stored without effect, or not brought, with the reason. Preference values stay in elzevir.toml; passwords and keys were never copied.
koha-switch-none = No switch from Koha was recorded in this library.
koha-switch-recorded = Recorded on { $when } by { $who }.
koha-switch-command-line = the command line
koha-switch-lists = Lists of the switch report
koha-switch-applied = Applied ({ $count })
koha-switch-stored = Stored without effect ({ $count })
koha-switch-not-brought = Not brought ({ $count })
koha-switch-page = Lines { $first } to { $last } of { $total }.
koha-switch-empty-list = Nothing is in this list.
koha-switch-pages = Pages of the list
koha-switch-previous = Previous page
koha-switch-next = Next page
koha-switch-kind = Kind
koha-switch-name = Name
koha-switch-value = Value
koha-switch-reason = What happened
koha-switch-preference = Preference
koha-switch-rule = Circulation rule
koha-switch-rule-id = Rule { $id }, not read
koha-switch-rule-name = { $kind } (rule { $id }; branch { $branch }, category { $category }, item type { $itemtype })
koha-switch-to-rules = Open the circulation rules
koha-switch-field = Written to { $field } in elzevir.toml.
koha-switch-field-refuses = { $field } does not take this value; it is kept in [koha_legacy] for review.
koha-switch-choice = Saved as the policy choice "{ $choice }"; see Administration > Policy choices.
koha-switch-step-transfer-limits = Read by the switch for the branch transfer limits.
koha-switch-step-guarantors = Read by the switch for the guarantors.
koha-switch-step-covers = Read by the switch for the covers.
koha-switch-step-label-templates = Read by the switch for the label templates.
koha-switch-step-authority-records = Read by the switch for the authority records.
koha-switch-step-appearance = Read by the switch for the library's name.
koha-switch-step-languages = Read by the switch for the languages of the OPAC and the way dates, times and amounts are written.
koha-switch-step-notice-languages = Read by the switch for the language of the notices of each patron.
koha-switch-step-new-items = Read by the switch for the location where the new items of each branch start.
koha-switch-step-fine-values = Read by the switch: fine values come only when Koha charges fines (production).
koha-switch-step-general-rule = Read by the switch: it became the circulation rule for any branch, category and circulation policy, where no rule had a value.
koha-switch-step-public-visibility = Read by the switch: it became the rules in Administration > What the public does not see.
koha-switch-columns-left = Not brought whole: no rule in Elzevir hides items by { $columns }. The rest became rules in Administration > What the public does not see.
koha-switch-unreadable = Not brought: the text is not in the form Koha can use. If something should be hidden, mark it in Administration > What the public does not see.
koha-switch-no-field = Kept in [koha_legacy]: Elzevir does not have the setting for it yet.
koha-switch-becomes-rule = Kept in [koha_legacy]: it becomes the default of a circulation rule.
koha-switch-later-module = Kept in [koha_legacy]: it belongs to a module this version does not have.
koha-switch-to-decide = Kept in [koha_legacy]: where it goes is still to be decided.
koha-switch-secret = A password or a key: never copied.
koha-switch-not-in-version = Not a Koha 26.05 preference; kept in [koha_legacy] as text.
koha-switch-fixed = Elzevir behaves one fixed way.
koha-switch-interface = Elzevir's interface does this its own way.
koha-switch-platform = The platform takes care of this.
koha-switch-decides = Applied: it decides at the desk, in the OPAC and in the protocols.
koha-switch-note = Applied: the note of the rule line.
koha-switch-pending-hold-rules = Kept, no effect yet: these hold rules are applied in a later version.
koha-switch-pending-waiting-cancellation = Kept, no effect yet: cancelling a hold waiting for pickup is applied in a later version.
koha-switch-pending-fees = Kept, no effect yet: hold and rental fees are applied in a later version.
koha-switch-hidden-recalls = Kept and hidden: recalls are a module this version does not have.
koha-switch-hidden-bookings = Kept and hidden: bookings are a module this version does not have.
koha-switch-hidden-article-requests = Kept and hidden: article requests are a module this version does not have.
koha-switch-hidden-unseen-renewals = Kept and hidden: this version does not count unseen renewals.
koha-switch-left-incomplete = Not brought: the row has no id or no rule name.
koha-switch-left-unknown-kind = Not brought: Koha 26.05 has no rule of this name.
koha-switch-left-out-of-scope = Not brought: this rule is not set by that scope.
koha-switch-left-bad-value = Not brought: the value is too long or not a decimal.
koha-switch-left-empty = Not brought: empty, which Koha deletes for this rule.
koha-switch-left-unknown-branch = Not brought: Elzevir has no branch with this code.
koha-switch-left-unknown-category = Not brought: Elzevir has no patron category with this code.
koha-switch-left-unknown-item-type = Not brought: Elzevir has no circulation policy with this item type.
koha-switch-left-fines-off = Not brought: Koha was not charging fines (finesMode is not production). To charge them, write the value in the circulation rules.
koha-before-title = What does not come from Koha, and what comes differently
koha-before-intro = Read this with whoever answers for the library before the switch. It has only counts and the names of settings, no patron's data.
koha-before-made = Made on { $when }, about the copy { $copy } of the Koha database.
koha-before-copy = About the copy { $copy } of the Koha database.
koha-before-group = { $group } ({ $count })
koha-before-more = and { $count } more
koha-before-see-all = See all { $count }
koha-before-empty = Nothing in: { $groups }.
koha-before-line = { $name }: { $reason }
koha-before-valued = { $name } = { $value }: { $reason }
koha-before-overdue-rule = Rule { $id }
koha-before-annex = Every line of each group
koha-before-back = Back to the report
koha-before-link = Report read before the switch
koha-before-gaps = Points raised by the rehearsal of the switch
koha-before-gap-point = Point
koha-before-gap-state = Where it stands
koha-before-gap-resolved = Resolved
koha-before-gap-accepted = Accepted
koha-before-gap-pending = Pending
koha-before-gap-6-note = The news, the pages and the library's name come. The library's own CSS, scripts and logo do not: set them again under Administration > Appearance.
koha-before-gap-11-note = It was measured with made-up volume. The measure with the library's own data is still to be made.
koha-before-how = To see, before the switch, what will not come from Koha, stop the server and run: elzevir report-koha-switch --data-dir DIR DUMP
koha-before-accept-title = Acceptance
koha-before-waiting = Not accepted yet. The switch only starts after the acceptance of this report, with this same copy.
koha-before-accept-text = I read this report with whoever answers for the library, and the library goes on with the switch knowing what does not come.
koha-before-accept = Accept the report
koha-before-accepted = Accepted on { $when } by { $who }.
koha-before-never-accepted = This report was not accepted: the switch was made as a rehearsal.
koha-before-after = What the switch did
koha-before-recorded = Next: start the server, read this report in Administration > Switch from Koha and accept it there. Then stop the server and run elzevir switch-from-koha with this same dump.
koha-before-next = Next: stop the server and run elzevir switch-from-koha with this same copy.
koha-before-account-gone = an account that is no longer there
koha-before-refused-other = The acceptance was not recorded. It was about the copy { $read }, and a newer report, about the copy { $latest }, was made meanwhile. The newer one is below: read it, then accept it.
koha-before-refused-none = The acceptance was not recorded: no report was made in this library.
koha-before-refused-switched = The acceptance was not recorded: the switch was already made in this library.
koha-before-busy = The acceptance was not recorded, because the system is busy. Try again.
koha-switch-started-accepted = It started with the report about the copy { $copy }, accepted on { $when } by { $who }.
koha-switch-started-rehearsal = It was a rehearsal, made without the acceptance of the report: do not use this library for real work.
koha-before-gap-1 = Patron attributes
koha-before-gap-2 = Lost and damaged items at the desk
koha-before-gap-3 = List of holds to pull from the shelf
koha-before-gap-4 = Notice before the due date
koha-before-gap-5 = Staff profiles
koha-before-gap-6 = News and appearance of the OPAC
koha-before-gap-7 = Book covers
koha-before-gap-8 = Local subjects and index terms
koha-before-gap-9 = Currency at the self-check terminals
koha-before-gap-10 = Import speed
koha-before-gap-11 = Desk speed at the library's real volume
koha-left-group-finish-first = To finish in Koha before the switch
koha-left-group-finish-first-do = What is still waiting is not brought: finish it in Koha, then make this report again.
koha-left-group-set-up-again = To set up again in Elzevir
koha-left-group-set-up-again-do = Elzevir has them, but the switch does not bring them: write them down and make them again.
koha-left-group-not-in-version = Not in this version of Elzevir
koha-left-group-not-in-version-do = Consult them in the Koha copy the library keeps.
koha-left-group-sql-reports = Saved SQL reports
koha-left-group-sql-reports-do = None is brought; the last to run come first. Each one says where to go on with it in Elzevir. Before leaving Koha, compare the answers of the ones in use and keep the results you need.
koha-left-group-sql-reports-open = Ready reports of Elzevir
koha-left-group-sql-reports-texts = The SQL text of the reports is not kept here. Whoever has the copy of the database sees it with elzevir report-koha-switch --saved-sql.
koha-left-group-notices = Notice texts of Koha
koha-left-group-notices-do = None of these is brought: write again the ones the library changed.
koha-left-group-value-lists = Lists of authorized values no step reads
koha-left-group-value-lists-do = They stay only in Koha: write down the ones still in use.
koha-left-group-additional-fields = Additional fields of orders, subscriptions and other records
koha-left-group-additional-fields-do = Neither the fields nor their values are brought: consult them in the Koha copy the library keeps.
koha-left-group-attachments = Files kept inside the Koha database
koha-left-group-attachments-do = None is brought: save the ones the library needs.
koha-left-group-cataloguing = Cataloging frameworks and rules over MARC fields
koha-left-group-cataloguing-do = Nothing to do: Elzevir has one form with every field. What the frameworks required is offered as a suggestion under Administration, in “What the library expects of a record”.
koha-left-group-plugins = Plugins
koha-left-group-plugins-do = Koha plugins do not run in Elzevir: look for the same function before the switch.
koha-left-group-other-tables = Tables Koha 26.05 does not create
koha-left-group-other-tables-do = Made by a plugin or by hand: ask who made them whether something in them is needed.
koha-left-group-history = History that stays in Koha
koha-left-group-history-do = Consult it in the Koha copy the library keeps.
koha-before-group-rules-not-brought = Circulation rules that do not come
koha-before-group-rules-not-brought-do = Check each one against the circulation rules after the switch, and make again the ones still wanted.
koha-before-group-rules-without-effect = Circulation rules kept without effect
koha-before-group-rules-without-effect-do = They come with their value, but Elzevir does not follow them yet: agree with the desk on what to do meanwhile.
koha-before-group-overdue-rules = Overdue notice rules that do not come
koha-before-group-overdue-rules-do = Check who gets overdue notices under Administration > Notices after the switch.
koha-before-group-preferences-unknown = Preferences Koha 26.05 does not have
koha-before-group-preferences-unknown-do = Elzevir does not know them: they come from a plugin, from another version of Koha or were made by hand. Ask who made them what they do.
koha-before-group-preferences-without-effect = Preferences kept without effect
koha-before-group-preferences-without-effect-do = They stay written in the configuration file, and Elzevir does not follow them yet.
koha-before-group-preferences-not-brought = Preferences that do not come
koha-before-group-preferences-not-brought-do = Elzevir works another way in these points: read the reasons, and tell the staff what changes.
koha-before-overdue-incomplete = Not brought: the row has no number.
koha-before-overdue-no-category = Not brought: it names no patron category, so Koha does not send it either.
koha-before-overdue-unknown-branch = Not brought: Koha has no branch with its code.
koha-before-overdue-unknown-category = Not brought: Koha has no patron category with its code.
koha-before-overdue-category-without-notices = Not brought: its patron category has overdue notices turned off in Koha.
koha-before-overdue-no-first-delay = Not brought: it has no days for the first notice, so Koha skips it too.
koha-before-overdue-no-level = Not brought: no notice of it has days and a text, so Koha sends none.
koha-before-overdue-days = Not brought: its days are zero or do not rise from one notice to the next.
koha-before-overdue-already-there = Not brought: its branch and category already have a rule.
koha-left-count-texts =
    { $count ->
        [one] { $count } text
       *[other] { $count } texts
    }
koha-left-count-values =
    { $count ->
        [one] { $count } value
       *[other] { $count } values
    }
koha-left-count-records =
    { $count ->
        [one] { $count } record
       *[other] { $count } records
    }
koha-left-count-rows =
    { $count ->
        [one] { $count } row
       *[other] { $count } rows
    }
koha-left-counted = { $subject }: { $count }
koha-left-report-name = "{ $name }"
koha-left-report-numbered = "{ $name }" (report { $number } in Koha)
koha-left-report-run = { $report }: last run on { $day }
koha-left-report-never = { $report }: never run
koha-left-goes = { $line }. { $destination }
koha-left-goes-ready = Ready report in Elzevir: "{ $title }"
koha-left-goes-assemble = To assemble in Elzevir, with: { $entities }
koha-left-goes-assemble-without = To assemble in Elzevir, with: { $entities }. Elzevir's reports have nothing for these Koha tables: { $tables }
koha-left-goes-marc = No source: it reads the MARC record, and Elzevir does not keep records in MARC
koha-left-goes-sign-ins = No source: Elzevir's reports count the sign-ins to the OPAC and do not say who signed in
koha-left-goes-tables = No source: Elzevir's reports have nothing for these Koha tables: { $tables }
koha-left-goes-unread = No source found: no table could be read in its text. See the text in Koha
koha-left-texts = The saved SQL reports, with their text
koha-left-texts-none = No saved SQL report.
koha-left-notice-editable = { $module } { $code }: { koha-left-count-texts }; write it in Administration > Notices
koha-left-notice-written = { $module } { $code }: { koha-left-count-texts }; Elzevir writes this text itself
koha-left-notice-none = { $module } { $code }: { koha-left-count-texts }; Elzevir has no such notice
koha-left-value-list = { $category }: { koha-left-count-values }
koha-left-field = { $table } "{ $name }": filled in { koha-left-count-records }
koha-left-framework-default = the default framework
koha-left-framework = { $framework }: requires { $fields }
koha-left-framework-free = { $framework }: requires no field
koha-left-table = { $table }: { koha-left-count-rows }
koha-left-topic-offline-operations = offline operations not processed
koha-left-topic-patron-changes = patron changes and registrations waiting for approval
koha-left-topic-unsent-notices = notices written and not sent
koha-left-topic-mail-servers = mail servers
koha-left-topic-sip-accounts = SIP2 terminal accounts
koha-left-topic-interlibrary-loans = interlibrary loan requests
koha-left-topic-course-reserves = courses with reserves
koha-left-topic-recalls = recalls
koha-left-topic-bookings = item bookings
koha-left-topic-article-requests = article requests
koha-left-topic-clubs = patron clubs
koha-left-topic-curbside-pickups = curbside pickups
koha-left-topic-housebound = housebound patrons
koha-left-topic-electronic-resources = agreements, licenses, packages and usage of e-resources
koha-left-topic-preservation = preservation trains and processings
koha-left-topic-stock-rotation = stock rotation plans
koha-left-topic-rotating-collections = rotating collections
koha-left-topic-cash-registers = cash registers
koha-left-topic-charge-types = kinds of charge and credit the library made
koha-left-topic-patron-lists = lists of patrons
koha-left-topic-patron-messages = messages left on patron records
koha-left-topic-tags = tags given by patrons
koha-left-topic-comments = comments on titles
koha-left-topic-ratings = star ratings
koha-left-topic-catalog-concerns = catalog concerns
koha-left-topic-problem-reports = problems reported in the OPAC
koha-left-topic-item-groups = item groups
koha-left-topic-item-bundles = item bundles
koha-left-topic-hold-groups = hold groups
koha-left-topic-vendor-exchange = EDIFACT and file exchange accounts of vendors
koha-left-topic-vendor-sites = sites and accounts of vendors
koha-left-topic-vendor-issues = issues noted about vendors
koha-left-topic-order-watchers = people told when an order line arrives
koha-left-topic-desks = desks
koha-left-topic-branch-groups = branch groups
koha-left-topic-branch-limits = values, circulation policies and categories limited to branches
koha-left-topic-transfer-costs = float limits and transfer costs
koha-left-topic-silenced-messages = checkouts and returns that send no message
koha-left-topic-cities = cities offered for addresses
koha-left-topic-quotes = quotes of the day
koha-left-topic-translations = translations of the library's own descriptions
koha-left-topic-table-settings = columns and order set for Koha's tables
koha-left-topic-item-search-fields = fields added to the item search
koha-left-topic-oai-harvest = OAI-PMH repositories harvested
koha-left-topic-service-accounts = keys and accounts of other services
koha-left-topic-report-definitions = definitions of the guided reports
koha-left-topic-patron-files = files attached to patrons
koha-left-topic-patron-photos = patron photographs
koha-left-topic-marc-templates = MARC modification templates
koha-left-topic-editor-macros = advanced editor macros
koha-left-topic-item-templates = item form templates
koha-left-topic-matching-rules = record matching rules
koha-left-topic-overlay-rules = record overlay rules
koha-left-topic-import-profiles = import profiles
koha-left-topic-export-profiles = CSV export profiles
koha-left-topic-record-sources = record sources the library made
koha-left-topic-deleted-records = deleted bibliographic records
koha-left-topic-deleted-items = deleted items
koha-left-topic-deleted-authorities = deleted authorities
koha-left-topic-deleted-patrons = deleted patrons
koha-left-topic-resolved-return-claims = resolved claims that an item was returned
koha-left-topic-action-log = log entries of what the staff did
koha-left-topic-sent-notices = notices sent, failed or deleted
koha-left-topic-statistics = statistics events other than local use
koha-left-topic-renewals = renewals, one by one
koha-left-topic-ended-transfers = transfers received or canceled
koha-left-topic-import-batches = import batches
koha-left-topic-report-results = stored results of reports
koha-left-topic-search-history = searches made
koha-left-topic-last-borrowers = last borrowers of items
koha-left-topic-pseudonymized-circulation = pseudonymized circulation events
koha-left-topic-patron-consents = patron consents of a kind a plugin added
koha-left-topic-vendor-messages = EDIFACT messages
koha-left-topic-link-clicks = clicks on OPAC links
rules-error-unknown-branch = That branch no longer exists.
rules-error-unknown-category = That patron category no longer exists.
rules-error-unknown-policy = That circulation policy no longer exists.
# Policy choices (ADR 0021): the registry data/elzevir/policy-choices.json names these.
choice-group-loans-and-due-dates = Loans and due dates
choice-return-before-expiry = Should a due date stop at the end of the patron's enrolment?
choice-return-before-expiry-search = due date, enrolment, expiry, end of enrolment, membership, ReturnBeforeExpiry
choice-loan-count-fields = By what should the loan counts of a patron's day be split? None: only the totals.
choice-loan-count-fields-search = counts, statistics, loans today, patron record, location, circulation policy, collection, StatisticsFields
choice-loan-count-fields-location = Location
choice-loan-count-fields-itype = Circulation policy
choice-loan-count-fields-ccode = Collection
choice-loan-count-fields-homebranch = Home branch
choice-loan-count-fields-holdingbranch = Current branch
choice-renewal-base = From when does a renewal count its new period?
choice-renewal-base-search = renewal, renew, period, due date, from today, ManualRenewalPeriodBase
choice-renewal-base-date_due = From the due date the loan has
choice-renewal-base-now = From the moment of the renewal
choice-automatic-renewal-base = From when does an automatic renewal count its new period?
choice-automatic-renewal-base-search = automatic renewal, renew, period, due date, AutomaticRenewalPeriodBase
choice-automatic-renewal-base-date_due = From the due date the loan has
choice-automatic-renewal-base-now = From the moment of the renewal
choice-automatic-renewal-notices = Does the patron get a notice with the result of the automatic renewals?
choice-automatic-renewal-notices-search = automatic renewal, notice, message, result, AutoRenewalNotices
choice-automatic-renewal-notices-preferences = Yes, as each patron chose
choice-automatic-renewal-notices-never = No, nobody gets it
choice-patrons-control-automatic-renewal = May patrons turn the automatic renewal of their own loans on and off in the catalog's account page?
choice-patrons-control-automatic-renewal-search = automatic renewal, patron account, opt out, AllowPatronToControlAutorenewal
choice-staff-set-automatic-renewal = May the desk mark one loan to renew itself, when the rule does not?
choice-staff-set-automatic-renewal-search = automatic, renewal, renew, mark, loan, desk, checkout, AllowSetAutomaticRenewal
choice-renew-when-fine-is-paid = When the whole fine of a late loan is paid, is the loan renewed?
choice-renew-when-fine-is-paid-search = renew, renewal, fine, pay, payment, late, overdue, write off, RenewAccruingItemWhenPaid
choice-on-site-checkouts = Does the desk lend items to be used inside the library, due the same day?
choice-on-site-checkouts-search = on-site, reading room, local use, inside the library, OnSiteCheckouts
choice-record-local-use = When an item that is not on loan is returned, is it counted as used inside the library?
choice-record-local-use-search = local use, in-house use, return, statistics, RecordLocalUseOnReturn
choice-later-day = Can a hold be placed for a later day, to enter the queue then?
choice-later-day-search = hold, future, later, date, start, first day, AllowHoldDateInFuture
choice-patrons-choose-later-day = Can patrons choose that later day too, in the OPAC and the API? It needs the answer above to be yes
choice-patrons-choose-later-day-search = hold, future, later, date, start, patron, OPAC, OPACAllowHoldDateInFuture
choice-required-days = Which days must a patron give when placing a hold?
choice-required-days-OFF = Neither
choice-required-days-start = The first day, where patrons can choose it
choice-required-days-end = The last day
choice-required-days-both = Both
choice-required-days-search = hold, mandatory, required, date, first day, last day, OPAC, OPACMandatoryHoldDates
choice-count-days-ahead = How many days before its first day does a hold already count when an Item is returned and on the list of holds to pull?
choice-count-days-ahead-search = hold, future, ahead, days, return, pull, ConfirmFutureHolds
choice-later-day-blocks-renewal = Does a hold on that very Item also stop its renewal as many days ahead?
choice-later-day-blocks-renewal-search = hold, future, renewal, renew, block, FutureHoldsBlockRenewals
choice-default-end = Does a hold still in the queue end by itself after a time?
choice-default-end-search = hold, queue, end, expire, expiration, date, DefaultHoldExpirationdate
choice-default-end-after = After how many days, weeks, months or years? Zero means it never ends
choice-default-end-after-search = hold, queue, end, expire, time, period, DefaultHoldExpirationdatePeriod
choice-default-end-unit = What is that time counted in?
choice-default-end-unit-days = Days
choice-default-end-unit-weeks = Weeks
choice-default-end-unit-months = Months
choice-default-end-unit-years = Years
choice-default-end-unit-search = hold, queue, end, expire, unit, days, weeks, months, years, DefaultHoldExpirationdateUnitOfTime
choice-default-pickup = Which pickup branch does a hold placed by the staff start with?
choice-default-pickup-loggedinlibrary = The branch where the staff member works
choice-default-pickup-homebranch = The home branch of the Item
choice-default-pickup-holdingbranch = The branch where the Item is
choice-default-pickup-search = hold, pickup, branch, home, default, DefaultHoldPickupLocation
choice-barcode-filter = What is done to a scanned barcode before the Item is looked for?
choice-barcode-filter-OFF = Nothing, only the spaces around it go
choice-barcode-filter-whitespace = Every space goes, inside it too
choice-barcode-filter-cuecat = It is decoded, for a CueCat scanner
choice-barcode-filter-T-prefix = T and a number become T and seven digits, without the first digit after the T unless it is a zero
choice-barcode-filter-EAN13 = A valid shorter code gets zeros up to the 13 digits of an EAN-13
choice-barcode-filter-search = barcode, scanner, filter, spaces, prefix, ean, cuecat, itemBarcodeInputFilter
choice-group-debt-and-fines = Debt and fines
choice-checkout-debt-limit = Above what debt can a patron not borrow?
choice-checkout-debt-limit-search = debt, checkout, borrow, limit, ceiling, owes, charges, desk, self-check, noissuescharge
choice-renewal-debt-limit = Above what balance can a patron not renew?
choice-renewal-debt-limit-search = debt, renewal, renew, limit, ceiling, owes, balance, fines, FineNoRenewals
choice-debt-blocks-automatic-renewal = Does the automatic renewal refuse, before anything else, the loans of whoever owes more than the renewal limit? With "Yes" and no renewal limit, any debt refuses them. With "No", the limit still applies, after the date and the number of renewals.
choice-debt-blocks-automatic-renewal-search = debt, fine, owes, limit, automatic, renewal, renew, block, FineNoRenewalsBlockAutoRenew
choice-credits-lower-renewal-debt = Do unused credits lower the debt that stops a renewal? With "No", what the patron owes counts whole until the credit is used.
choice-credits-lower-renewal-debt-search = debt, fine, credit, balance, owes, limit, renewal, renew, FineNoRenewalsIncludeCredits
choice-hold-debt-limit = Above what debt can a patron not place holds in the OPAC and the API?
choice-hold-debt-limit-search = debt, hold, limit, ceiling, owes, balance, OPAC, maxoutstanding
choice-overdue-fine-cap = What is the most a patron may owe in overdue fines at one time?
choice-overdue-fine-cap-search = fine, overdue, cap, ceiling, maximum, most, MaxFine
choice-group-patron-account = Patron's account in the OPAC
choice-patron-details = May patrons ask to change their details in the OPAC?
choice-patron-details-search = patron, account, details, address, phone, email, change, opac, OPACPatronDetails
choice-approve-details = Do the changes patrons make to their details apply at once, without the staff?
choice-approve-details-search = patron, account, details, approve, automatic, staff, opac, AutoApprovePatronProfileSettings
choice-password-change = May signed-in patrons change their own password in the OPAC?
choice-password-change-search = patron, account, password, change, opac, OpacPasswordChange

choice-group-portal = OPAC
choice-opac-maintenance = Is the OPAC closed for maintenance?
choice-opac-maintenance-search = opac, closed, maintenance, update, offline, OpacMaintenance
choice-group-staff-access = Staff and access
choice-protect-system-accounts = May only who has the system permission change the accounts and profiles that have it?
choice-protect-system-accounts-search = staff, account, profile, permission, password, administrator, system, superlibrarian, ProtectSuperlibrarianPrivileges
choice-record-sign-ins = Is each staff sign-in recorded in the history of the account?
choice-record-sign-ins-search = staff, account, sign-in, login, record, history, AuthSuccessLog
choice-wrong-passwords-before-wait = After how many wrong passwords in a row must staff and patrons wait before trying again? Zero is five.
choice-wrong-passwords-before-wait-search = password, wrong, attempts, sign-in, login, wait, lock, staff, patron, FailedLoginAttempts
choice-session-minutes = After how many minutes without use does a staff session end? Zero is ten.
choice-session-minutes-search = session, minutes, time, idle, sign-in, staff, desk, timeout
choice-group-staff-interface = Staff interface
choice-desk-sounds = Does the desk answer each reading with a sound, for the accounts that chose nothing about it?
choice-desk-sounds-search = sound, audio, alert, beep, silence, barcode, desk, AudioAlerts
choice-first-weekday = On which day do the weeks of the calendar start, for the accounts that chose nothing about it?
choice-first-weekday-search = calendar, week, first day, weekday, Sunday, Monday, CalendarFirstDayOfWeek
choice-first-weekday-0 = Sunday
choice-first-weekday-1 = Monday
choice-first-weekday-2 = Tuesday
choice-first-weekday-3 = Wednesday
choice-first-weekday-4 = Thursday
choice-first-weekday-5 = Friday
choice-first-weekday-6 = Saturday
choice-limited-item-fields = Which fields of an Item may an account change that has only the permission to change some fields of Items? With nothing marked, every field.
choice-limited-item-fields-search = items, fields, limited, restricted, batch, permission, location, status, SubfieldsToAllowForRestrictedBatchmod, SubfieldsToAllowForRestrictedEditing
choice-limited-item-fields-home_branch = Home branch
choice-limited-item-fields-holding_branch = Current branch
choice-limited-item-fields-policy = Circulation policy
choice-limited-item-fields-location = Shelving location
choice-limited-item-fields-collection = Collection
choice-limited-item-fields-call_number = Call number
choice-limited-item-fields-copy_number = Copy number
choice-limited-item-fields-inventory_number = Accession number
choice-limited-item-fields-price = Price
choice-limited-item-fields-replacement_price = Replacement price
choice-limited-item-fields-acquired_on = Acquisition date
choice-limited-item-fields-lost = Lost
choice-limited-item-fields-damaged = Damaged
choice-limited-item-fields-withdrawn = Withdrawn
choice-limited-item-fields-not_for_loan = Not for loan
choice-limited-item-fields-restricted = Restricted
choice-limited-item-fields-public_note = Public note
choice-limited-item-fields-staff_note = Staff note

choice-group-desk-blocks = Desk blocks and exceptions
choice-allow-fine-override = Above the checkout debt limit, may someone with the desk exception permission lend anyway, giving a reason?
choice-allow-fine-override-search = debt, limit, exception, override, block, desk, confirm, matrix, AllowFineOverride
choice-require-payment-method = Must the desk state the method when it receives a payment? With "Yes" and no method in the register, no payment is received.
choice-require-payment-method-search = payment, method, type, cash, card, Pix, receive, require, RequirePaymentType
choice-charge-lost-items = Is the patron charged when they lose an item? With "Yes", the replacement price and the processing fee go to their account.
choice-charge-lost-items-search = lost, item, charge, replacement, price, processing, fee, WhenLostChargeReplacementFee
choice-forgive-lost-item-fine = When an item is declared lost, is the overdue fine still owed for it forgiven?
choice-forgive-lost-item-fine-search = lost, item, fine, overdue, forgive, WhenLostForgiveFine
choice-lost-refund-days = From how many days after the loss does a returned item give no money back? Zero is no limit.
choice-lost-refund-days-search = lost, found, returned, refund, days, limit, NoRefundOnLostReturnedItemsAge
choice-paid-lost-refund-days = After how many days is a paid replacement charge no longer given back when the item returns? Zero is no limit.
choice-paid-lost-refund-days-search = lost, found, returned, refund, paid, payment, days, limit, NoRefundOnLostFinesPaidAge
choice-auto-use-credits = When a credit is posted, a charge is added or a lost item is refunded, do the patron's credits pay what they owe by themselves? With "No", the desk uses them from the account.
choice-auto-use-credits-search = credit, balance, refund, pay, automatic, debt, AccountAutoReconcile
choice-all-fines-need-override = Below the checkout debt limit, must the desk confirm before lending to a patron who owes anything? With "No", the desk is only warned.
choice-all-fines-need-override-search = debt, confirm, warn, owes, desk, block, matrix, AllFinesNeedOverride
choice-allow-too-many-override = When the patron already has as many loans as the rules allow, may an account with the Desk exceptions permission lend anyway, giving a reason?
choice-allow-too-many-override-search = loan, limit, maximum, exception, override, block, desk, matrix, AllowTooManyOverride
choice-allow-not-for-loan-override = May an account with the Desk exceptions permission lend an item that is not for loan, giving a reason?
choice-allow-not-for-loan-override-search = not for loan, reference, item, exception, override, block, desk, matrix, AllowNotForLoanOverride
choice-allow-hold-policy-override = May an account with the Desk exceptions permission place a hold that the rules refuse, giving a reason?
choice-allow-hold-policy-override-search = hold, rule, limit, exception, override, block, desk, matrix, AllowHoldPolicyOverride
choice-lost-item-checkout = What does the desk do when it lends an item marked as lost?
choice-lost-item-checkout-search = lost, item, found, confirm, warn, desk, matrix, IssueLostItem
choice-lost-item-checkout-confirm = Asks to confirm before lending
choice-lost-item-checkout-alert = Lends and warns
choice-lost-item-checkout-nothing = Lends and says nothing
choice-auto-return-checked-out = When an item still on loan to someone else is lent, does the desk return it and lend it without asking? With "No", the desk asks to confirm first.
choice-auto-return-checked-out-search = on loan, another, return, lend, checkout, item, confirm, desk, matrix, AutoReturnCheckedOutItems
choice-allow-several-copies = May a patron take a second copy of a title they already have on loan? With "No", the desk asks to confirm. Issues of a subscription never count.
choice-allow-several-copies-search = copy, title, several, multiple, two, loan, textbook, confirm, desk, matrix, AllowMultipleIssuesOnABiblio
choice-allow-held-item-checkout = May the desk lend an item that is held for another patron, after confirming? With "No", the loan is refused while the hold waits.
choice-allow-held-item-checkout-search = hold, held, reserved, waiting, another patron, loan, confirm, block, desk, matrix, AllowHoldCheckoutOverride
choice-overdues-block-checkout = What does the desk do when the patron has an overdue loan and borrows again? A suspended patron is refused before this question.
choice-overdues-block-checkout-search = overdue, late, borrow, loan, checkout, patron, block, confirm, desk, matrix, OverduesBlockCirc
choice-overdues-block-checkout-noblock = Lends
choice-overdues-block-checkout-confirmation = Asks to confirm before lending
choice-overdues-block-checkout-block = Refuses the loan
choice-restriction-blocks-renewing = Is a suspended patron refused the renewal of what they already have? This also holds for the automatic renewal and self-service. In their own account, a suspended patron is always sent to the desk.
choice-restriction-blocks-renewing-search = suspended, restriction, restricted, renew, renewal, patron, block, desk, matrix, RestrictionBlockRenewing
choice-block-withdrawn-returns = Does the desk refuse the return of an item withdrawn from the collection? Refusing leaves the loan open on the patron, with its fine running. With "No", the item is returned and the desk is told.
choice-block-withdrawn-returns-search = withdrawn, return, item, block, desk, matrix, BlockReturnOfWithdrawnItems
choice-block-lost-returns = Does the desk refuse the return of an item marked as lost, leaving it lost and on loan? With "No", it is returned and found, and the refund rule applies.
choice-block-lost-returns-search = lost, found, return, refund, item, block, desk, matrix, BlockReturnOfLostItems
choice-block-withdrawing-when = When may an item not be withdrawn from the collection? With nothing marked, an item is withdrawn even on loan or on its way to another branch.
choice-block-withdrawing-when-search = withdraw, withdrawn, item, loan, transit, transfer, block, status, matrix, PreventWithdrawingItemsStatus
choice-block-withdrawing-when-checkedout = While it is on loan
choice-block-withdrawing-when-intransit = While it is in transit to another branch
choice-overdues-block-renewing = When a patron has overdue loans, which renewals are refused? An account with the Desk exceptions permission can still renew, giving a reason.
choice-overdues-block-renewing-search = overdue, late, renewal, renew, block, matrix, OverduesBlockRenewing
choice-overdues-block-renewing-allow = None: overdue loans do not stop a renewal
choice-overdues-block-renewing-block = Every renewal, while any loan of the patron is overdue
choice-overdues-block-renewing-blockitem = Only the renewal of the overdue loan itself
choice-restrict-failed-notices = Is a patron blocked from borrowing when a notice fails because their e-mail address or mobile number is missing or wrong? The block lasts until the staff lift it.
choice-restrict-failed-notices-search = notice, failed, e-mail, mobile, phone, address, wrong, missing, block, restriction, RestrictPatronsWithFailedNotices
choice-preview-patrons-without-address = { $patrons ->
    [0] Every patron who asked for notices has an address on their record now.
    [one] 1 patron asked for notices and has no address for one of them: their next notice blocks them. Nobody is blocked for notices that failed before.
   *[other] { $patrons } patrons asked for notices and have no address for one of them: their next notice blocks them. Nobody is blocked for notices that failed before.
}
choice-overdue-restriction-end = When does the suspension an overdue notice made end by itself?
choice-overdue-restriction-end-search = suspended, suspension, overdue, late, notice, restriction, return, lift, end, AutoRemoveOverduesRestrictions
choice-overdue-restriction-end-no = It does not: the staff end it
choice-overdue-restriction-end-when_no_overdue = When an item comes back and the patron has nothing else overdue
choice-overdue-restriction-end-when_no_overdue_causing_debarment = When an item comes back and nothing left is late enough for a notice that suspends
choice-group-closed-days = Closed days
choice-fines-calendar = Do the days the library is closed count toward an overdue fine?
choice-fines-calendar-search = closed, holiday, calendar, fine, overdue, days, finesCalendar
choice-fines-calendar-noFinesWhenClosed = No: a fine counts only the days the library is open
choice-fines-calendar-ignoreCalendar = Yes: a fine counts every day, open or closed
choice-fines-include-grace-period = Once a loan is past the grace period, does the fine count the grace days too?
choice-fines-include-grace-period-search = grace, fine, overdue, days, FinesIncludeGracePeriod
choice-charge-fines-on-closed-days = Does the daily fines run charge on the days the library is closed? A late return always charges its fine.
choice-charge-fines-on-closed-days-search = closed, holiday, fine, daily, run, charge, ChargeFinesOnClosedDays
choice-pickup-skips-closed-days = Do the days the branch is closed stay out of the days a hold waits to be picked up?
choice-pickup-skips-closed-days-search = closed, holiday, hold, pickup, waiting, shelf, days, period, ExcludeHolidaysFromMaxPickUpDelay
choice-expire-holds-on-closed-days = Is a hold past its last day cancelled on a day its branch is closed? With "No", it waits for the next open day.
choice-expire-holds-on-closed-days-search = closed, holiday, hold, expire, cancel, pickup, waiting, last day, ExpireReservesOnHolidays
choice-suspensions-calendar = Do the days the library is closed count toward the days of a suspension for lateness?
choice-suspensions-calendar-search = closed, holiday, calendar, suspension, late, days, SuspensionsCalendar
choice-suspensions-calendar-noSuspensionsWhenClosed = No: a suspension ends after its number of open days
choice-suspensions-calendar-ignoreCalendar = Yes: a suspension ends after its number of days, open or closed
choice-cumulative-restriction-periods = When a patron already suspended returns another loan late, does the new suspension start when the current one ends?
choice-cumulative-restriction-periods-search = suspension, late, cumulative, add, period, CumulativeRestrictionPeriods
choice-overdue-notice-calendar = Do overdue notices skip the days the library is closed, both to go out and to count the days late?
choice-overdue-notice-calendar-search = closed, holiday, calendar, notice, overdue, late, days, OverdueNoticeCalendar
choice-group-holds-and-loan-period = Holds and loan period
choice-decrease-loan-high-holds = When many patrons wait for a title, should a new loan of it be shorter?
choice-decrease-loan-high-holds-search = holds, waiting, demand, shorter, loan period, due date, decreaseLoanHighHolds
choice-decrease-loan-high-holds-control = How are the waiting holds compared with the number below?
choice-decrease-loan-high-holds-control-search = holds, waiting, count, items, threshold, decreaseLoanHighHoldsControl
choice-decrease-loan-high-holds-control-static = Shorter once the holds on the title exceed the number
choice-decrease-loan-high-holds-control-dynamic = Shorter once the holds exceed the title's holdable items plus the number
choice-decrease-loan-high-holds-value = How many waiting holds are allowed before a loan is shorter?
choice-decrease-loan-high-holds-value-search = holds, waiting, number, threshold, decreaseLoanHighHoldsValue
choice-decrease-loan-high-holds-duration = How many days does the shorter loan last, where no circulation rule sets it?
choice-decrease-loan-high-holds-duration-search = days, shorter, loan period, due date, decreaseLoanHighHoldsDuration, decreaseloanholds
choice-decrease-loan-high-holds-ignore-statuses = Which items stay out of the count of holdable items?
choice-decrease-loan-high-holds-ignore-statuses-search = damaged, lost, withdrawn, not for loan, items, count, decreaseLoanHighHoldsIgnoreStatuses
choice-decrease-loan-high-holds-ignore-statuses-damaged = Damaged
choice-decrease-loan-high-holds-ignore-statuses-itemlost = Lost
choice-decrease-loan-high-holds-ignore-statuses-withdrawn = Withdrawn
choice-decrease-loan-high-holds-ignore-statuses-notforloan = Not for loan
choice-patron-loan-notes = May patrons write a note about a book they have, such as a torn page, on their account in the OPAC?
choice-patron-loan-notes-search = note, loan, torn page, damage, OPAC, patron, account, checkout note, AllowCheckoutNotes
choice-patron-changes-pickup = In which states may a patron move their own hold to another pickup branch, in the OPAC? None: only the desk moves it.
choice-patron-changes-pickup-search = hold, pickup, branch, library, change, move, OPAC, patron, account, OPACAllowUserToChangeBranch
choice-patron-changes-pickup-pending = In the queue
choice-patron-changes-pickup-intransit = On the way to the pickup branch
choice-patron-changes-pickup-suspended = Suspended
choice-preview-holds-that-may-move = { $holds ->
    [0] There is no hold now.
    [one] Of the 1 hold there is now, patrons may move { $now } now and { $after } with this value. An item already waiting for its patron never moves.
   *[other] Of the { $holds } holds there are now, patrons may move { $now } now and { $after } with this value. An item already waiting for its patron never moves.
}
choice-hold-reminder-days = How many days before the last day for pickup does a patron get a reminder of a hold still waiting? Zero sends no reminder.
choice-hold-reminder-days-search = hold, holds, reminder, pickup, waiting, last day, notice, days, HOLD_REMINDER
choice-hold-for-suggester = Does the patron who suggested a purchase get a hold on the title when it is ordered, or when it arrives if there was no item to hold yet?
choice-hold-for-suggester-search = hold, holds, purchase suggestion, suggested, order, acquisition, automatic, PlaceHoldsOnOrdersFromSuggestions
choice-group-event-notices = Notices of renewals and new holds
choice-renewal-notice = Does a renewal send a notice to a patron who asked for the checkout message?
choice-renewal-notice-search = renewal, renew, loan, checkout, notice, message, e-mail, RenewalSendNotice
choice-hold-placed-patron-email = Does a patron get an e-mail that confirms a new hold?
choice-hold-placed-patron-email-search = hold, new hold, placed, confirmation, patron, e-mail, message, EmailPatronWhenHoldIsPlaced
choice-hold-placed-library-email = Does the patron's branch get an e-mail for each new hold?
choice-hold-placed-library-email-search = hold, new hold, placed, branch, library, staff, e-mail, message, emailLibrarianWhenHoldIsPlaced
choice-preview-branches-without-email = { $without ->
    [0] Every branch has an e-mail address to receive it.
   *[other] { $without } of { $branches } branches have no e-mail address, so they would receive nothing. The address is in the registry of branches.
}
choice-group-printed-notices = Printed notices
choice-print-notices-max-lines = How many items does a printed overdue notice list at most? Zero lists them all.
choice-print-notices-max-lines-search = printed notice, overdue, paper, form, lines, items, limit, PrintNoticesMaxLines
choice-email-overdues-no-email = Is the library told by e-mail of the day's overdue notices that wait on paper because the patron has no e-mail address?
choice-email-overdues-no-email-search = overdue, notice, paper, print, no e-mail, staff, library, report, EmailOverduesNoEmail, AddressForFailedOverdueNotices
choice-pull-not-found = May the list of holds to pull mark as lost an item that is not on the shelf?
choice-pull-not-found-search = hold, pull, shelf, missing, lost, not found, notify, CanMarkHoldsToPullAsLost
choice-pull-not-found-do_not_allow = No
choice-pull-not-found-allow = Yes
choice-pull-not-found-allow_and_notify = Yes, and tell the patron whose hold is cancelled
choice-pull-not-found-status = Which lost status number does an item get when it is not on the shelf to pull? Zero uses number 1.
choice-pull-not-found-status-search = hold, pull, shelf, missing, lost, status, number, UpdateItemWhenLostFromHoldList
choice-group-lost-items = Lost items
choice-lost-status-when-paid = Which lost status number does an item get once its loss is paid in full? Zero leaves the one it has.
choice-lost-status-when-paid-search = lost, paid, payment, replacement, status, number, UpdateItemLostStatusWhenPaid
choice-lost-status-when-writeoff = Which lost status number does an item get once its loss is written off? Zero leaves the one it has.
choice-lost-status-when-writeoff-search = lost, written off, write-off, status, number, UpdateItemLostStatusWhenWriteoff
choice-group-discharges = Discharge
choice-use-discharge = Does the library issue the statement that a patron owes nothing?
choice-use-discharge-search = discharge, clearance, statement, owes nothing, certificate, leaving, useDischarge
choice-discharge-on-date-at-once = Is a statement "on the date" that the patron asks for issued at once, without waiting for a person?
choice-discharge-on-date-at-once-search = discharge, clearance, request, automatic, at once, account
choice-discharge-on-date-at-once-no-origin = Koha has no preference for this: every request there waits for a person.
choice-group-return-claims = Returns the patron claims
choice-claim-returned-charge-fee = When a patron says a book on loan was already returned, is the loss of the book charged at once?
choice-claim-returned-charge-fee-search = claim, returned, already returned, lost, charge, fee, replacement, ClaimReturnedChargeFee
choice-claim-returned-charge-fee-ask = The desk decides each time
choice-claim-returned-charge-fee-charge = Always
choice-claim-returned-charge-fee-no_charge = Never while the book is looked for
choice-claim-returned-lost-value = Which lost status number does an item get when a patron says it was already returned? Zero uses number 1.
choice-claim-returned-lost-value-search = claim, returned, already returned, lost, status, number, ClaimReturnedLostValue
choice-claim-returned-term-days = After how many days is a book still being looked for given up as lost, when a patron says it was returned? Zero waits for the staff.
choice-claim-returned-term-days-search = claim, returned, already returned, lost, days, term, deadline, give up
choice-claim-returned-term-days-no-origin = Koha has no preference for this: a claim stays open there until somebody resolves it.
choice-claim-returned-warning-threshold = Above how many claims of returned books does the patron record warn? Zero warns at the first.
choice-claim-returned-warning-threshold-search = claim, returned, already returned, warning, many, threshold, ClaimReturnedWarningThreshold
choice-clean-up-return-claims-days = For how many days is a settled claim of a returned book kept? Zero keeps it always.
choice-clean-up-return-claims-days-search = claim, returned, already returned, erase, days, keep, cleanup, CleanUpDatabaseReturnClaims
choice-preview-claims-to-give-up = { $claims ->
        [0] No open claim is given up at the next run.
        [one] 1 open claim is given up at the next run: its loan ends and the patron is charged for the loss.
       *[other] { $claims } open claims are given up at the next run: their loans end and the patrons are charged for the loss.
    }
choice-preview-claims-to-forget = { $claims ->
        [0] No settled claim is erased at the next run.
        [one] 1 settled claim is erased at the next run, for good.
       *[other] { $claims } settled claims are erased at the next run, for good.
    }
choice-preview-prints-shortened = { $waiting ->
    [0] No overdue notice waits to be printed now.
   *[other] Of { $waiting } overdue notices waiting to be printed now, { $shortened } would list part of their items.
}
choice-group-account-messages = Messages about the account
choice-welcome-email = Does a new patron get a welcome e-mail?
choice-welcome-email-search = welcome, new patron, registration, e-mail, message, AutoEmailNewUser
choice-password-change-email = Is a patron told by e-mail that the password of their account changed?
choice-password-change-email-search = password, change, account, security, e-mail, message, NotifyPasswordChange
choice-payment-receipt-email = Does a payment or a write-off send its receipt by e-mail?
choice-payment-receipt-email-search = payment, write-off, receipt, fees, fines, e-mail, message, AutomaticEmailReceipts
choice-group-holds = Holds
choice-patrons-suspend-holds = May patrons suspend and resume their own holds in the catalog's account page?
choice-patrons-suspend-holds-search = hold, suspend, resume, pause, patron account, SuspendHoldsOpac
choice-expire-waiting-holds = Is a hold cancelled when its last day to pick up has passed?
choice-expire-waiting-holds-search = hold, waiting, pickup, expired, cancel, last day, ExpireReservesMaxPickUpDelay
choice-total-holds-limit = How many holds may a patron have at one time? Zero is no limit.
choice-total-holds-limit-search = hold, limit, maximum, total, how many, maxreserves
choice-fill-holds-at-checkin = Does the desk set an item aside for its hold as soon as it is returned? With "No", the desk shows a button to press.
choice-fill-holds-at-checkin-search = hold, return, aside, automatic, fill, shelf, pickup, HoldsAutoFill
choice-holds-on-damaged-items = May a damaged item be held and fill a hold? With "No", it is passed over until its status changes.
choice-holds-on-damaged-items-search = hold, damaged, broken, repair, status, item, AllowHoldsOnDamagedItems
choice-holds-on-own-loans = May a patron hold a title they already have on loan? With "No", they return it first.
choice-holds-on-own-loans-search = hold, loan, same, title, again, queue, AllowHoldsOnPatronsPossessions
choice-pickup-where-on-shelf = May patrons choose to pick a hold up at a library that has the title on the shelf? With "No", they go there and borrow it.
choice-pickup-where-on-shelf-search = hold, pickup, shelf, available, branch, OPAC, OPACHoldsIfAvailableAtPickup
choice-patron-notes = May patrons write a note on a hold, in the OPAC and the API, and read the one it has? Staff may always write one.
choice-patron-notes-search = hold, note, comment, message, patron, OPAC, OpacHoldNotes
choice-several-items = Can holds be placed on several items of a title in one step?
choice-several-items-search = hold, several items, volumes, which item, one step, DisplayMultiItemHolds
choice-several-titles = Can holds be placed on several titles in one step, from a page of results or a list?
choice-several-titles-search = hold, several titles, results, list, catalog, one step, class, DisplayMultiPlaceHold
choice-print-slip-when-set-aside = When the return itself sets an Item aside for a hold, is the slip of the hold sent to the printer at once?
choice-print-slip-when-set-aside-search = hold, slip, print, printer, return desk, set aside, automatic, HoldsAutoFillPrintSlip
choice-pass-expired-hold-on = When a hold waiting for pickup is cancelled for being past its last day, does its Item go at once to the next hold in the queue?
choice-pass-expired-hold-on-search = hold, expire, next, queue, pickup, pass on, waiting, last day, ExpireReservesAutoFill, ExpireReservesAutoFillEmail
choice-terminal-holds-wait = When an Item with a hold comes back at a self-service terminal, does it wait for the staff to read it in before it is set aside and the patron is told?
choice-terminal-holds-wait-search = hold, terminal, self-service, return, set aside, notice, SIP2, HoldsNeedProcessingSIP
choice-renew-when-copies-fill-holds = Can a loan be renewed when other copies on the shelf are enough for everyone waiting for the title? With "No", any hold the item could fill stops the renewal.
choice-renew-when-copies-fill-holds-search = hold, renewal, renew, copies, copy, shelf, queue, waiting, automatic, AllowRenewalIfOtherItemsAvailable
choice-group-enrolment = Enrolment
choice-membership-expiry-days-notice = How many days before an enrolment ends does its notice go to the patron? Zero sends no notice.
choice-membership-expiry-days-notice-search = enrolment, membership, expiry, end, notice, days, renew, MembershipExpiryDaysNotice
choice-notify-borrower-departure = How many days before an enrolment ends do the patron's record, their account and the self-check terminal warn about it? Zero never warns.
choice-notify-borrower-departure-search = enrolment, membership, expiry, end, warning, days, renew, desk, portal, self-check, NotifyBorrowerDeparture
choice-cardnumber-shortest = What is the fewest characters a card number may have? Zero sets no limit.
choice-cardnumber-shortest-search = card, number, length, size, digits, barcode, short, scan, CardnumberLength
choice-cardnumber-longest = What is the most characters a card number may have? Zero sets no limit but the 32 of the record.
choice-cardnumber-longest-search = card, number, length, size, digits, barcode, long, scan, CardnumberLength
choice-patron-required-fields = Which fields must every patron have? The card number, the surname, the branch and the category are always required.
choice-patron-required-fields-search = patron form, registration, fields, required, mandatory, spreadsheet, BorrowerMandatoryField
choice-patron-required-fields-first_name = First name
choice-patron-required-fields-cpf = ID number
choice-patron-required-fields-external_id = External identifier
choice-patron-required-fields-date_of_birth = Date of birth
choice-patron-required-fields-email = E-mail
choice-patron-required-fields-second_email = Second e-mail
choice-patron-required-fields-phone = Phone
choice-patron-required-fields-address = Address
choice-patron-required-fields-staff_note = Staff note
choice-change-staff-password = When the staff set a patron's password, does the patron have to choose another one the first time they sign in?
choice-change-staff-password-search = password, first sign-in, change, reset, force, staff, OPAC, patron, ForcePasswordResetWhenSetByStaff
choice-preview-staff-passwords = { $patrons ->
    [one] One patron uses a password the staff set, and would be asked for another the next time they use the account.
   *[other] { $patrons } patrons use a password the staff set, and would be asked for another the next time they use the account.
}
choice-patron-hidden-fields = Which fields does the library leave out of the patron form? What is already on file stays, and a field left out is never required.
choice-patron-hidden-fields-search = patron form, registration, fields, hidden, leave out, unwanted, BorrowerUnwantedField
choice-patron-hidden-fields-first_name = First name
choice-patron-hidden-fields-preferred_name = Preferred name
choice-patron-hidden-fields-cpf = ID number
choice-patron-hidden-fields-external_id = External identifier
choice-patron-hidden-fields-date_of_birth = Date of birth
choice-patron-hidden-fields-email = E-mail
choice-patron-hidden-fields-second_email = Second e-mail
choice-patron-hidden-fields-phone = Phone
choice-patron-hidden-fields-address = Address
choice-patron-hidden-fields-staff_note = Staff note
choice-patron-folded-fields = Which fields does the desk form keep folded under "More fields"? A required field is never folded.
choice-patron-folded-fields-search = patron form, registration, fields, fold, collapse, short, quick add, CollapseFieldsPatronAddForm, PatronQuickAddFields
choice-patron-folded-fields-first_name = First name
choice-patron-folded-fields-preferred_name = Preferred name
choice-patron-folded-fields-cpf = ID number
choice-patron-folded-fields-external_id = External identifier
choice-patron-folded-fields-date_of_birth = Date of birth
choice-patron-folded-fields-email = E-mail
choice-patron-folded-fields-second_email = Second e-mail
choice-patron-folded-fields-phone = Phone
choice-patron-folded-fields-address = Address
choice-patron-folded-fields-staff_note = Staff note
choice-dependent-prefill-fields = When a dependent is registered, which fields come filled in from the guarantor's record? The staff may change them before saving.
choice-dependent-prefill-fields-search = dependent, guarantor, guarantee, family, child, minor, fill in, copy, PrefillGuaranteeField
choice-dependent-prefill-fields-surname = Surname
choice-dependent-prefill-fields-email = E-mail
choice-dependent-prefill-fields-phone = Phone
choice-dependent-prefill-fields-address = Address
choice-patron-age-restriction = What is the greatest age at which the library registers someone? Zero sets no limit.
choice-patron-age-restriction-search = age, years, children, minors, birth, registration, limit, PatronAgeRestriction
choice-patron-self-registration-age-restriction = What is the greatest age at which someone registers on the portal? Zero follows the limit of the desk.
choice-patron-self-registration-age-restriction-search = age, years, children, minors, birth, portal, self-registration, limit, PatronSelfRegistrationAgeRestriction
choice-fee-on-category-change = Does a patron who changes category pay the enrolment fee of the new one? How much comes from the circulation rules; without a rule there is no fee.
choice-fee-on-category-change-search = fee, charge, enrolment, category, change, account, FeeOnChangePatronCategory
choice-category-change-by-age = Does Elzevir change the category of who grew past its ages by itself?
choice-category-change-by-age-search = age, category, birthday, grown, automatic, children, too old, update_patrons_category
choice-show-patron-first-name = Does a patron search also show the first name of who uses a preferred name?
choice-show-patron-first-name-search = name, first name, preferred name, chosen name, search, ShowPatronFirstnameIfDifferentThanPreferredname
choice-notice-email = Which of a patron's two e-mail addresses do the notices go to?
choice-notice-email-search = e-mail, address, second, work, notices, messages, EmailFieldPrimary, EmailFieldPrecedence, EmailFieldSelection
choice-notice-email-first_then_second = The first, or the second when there is no first
choice-notice-email-second_then_first = The second, or the first when there is no second
choice-notice-email-first = Only the first
choice-notice-email-second = Only the second
choice-notice-email-both = Both, in one message
choice-update-expiry-date-on-category-change = When a patron changes category, does the enrolment end when the new category says, counted from the day of the change?
choice-update-expiry-date-on-category-change-search = category, change, move, expiry, end of enrolment, UpdateExpiryDateOnCategoryChange
choice-update-expiry-date-on-category-change-yes = Yes, without asking
choice-update-expiry-date-on-category-change-softyes = Ask, with yes proposed
choice-update-expiry-date-on-category-change-softno = Ask, with no proposed
choice-update-expiry-date-on-category-change-no = No: the patron's date stays
choice-update-messaging-prefs-on-category-change = When a patron changes category, do the notices the patron gets become those of the new category?
choice-update-messaging-prefs-on-category-change-search = category, change, move, notices, messages, preferences, UpdateMessagingPrefsOnCategoryChange
choice-update-messaging-prefs-on-category-change-yes = Yes, without asking
choice-update-messaging-prefs-on-category-change-softyes = Ask, with yes proposed
choice-update-messaging-prefs-on-category-change-softno = Ask, with no proposed
choice-update-messaging-prefs-on-category-change-no = No: the patron's notices stay
choice-group-privacy = Privacy
choice-policy-consent = Does the library ask patrons to accept its privacy policy? The address of the policy is policy_url, under [privacy] in elzevir.toml. Without it nobody is asked.
choice-policy-consent-search = privacy, policy, consent, accept, terms, data protection, LGPD, GDPR, account, OPAC
choice-policy-consent-not_asked = No
choice-policy-consent-Permissive = Ask, and let them go on without accepting
choice-policy-consent-Enforced = Ask, and close the account until they accept
choice-preview-patrons-to-accept = { $patrons ->
    [one] One patron with a password has not accepted the policy yet.
   *[other] { $patrons } patrons with a password have not accepted the policy yet.
}
choice-unsubscribe-reflection-days = How many days does a patron have to change their mind after not accepting the privacy policy, or after asking to have their data erased? Then their account is closed: the enrolment ends and the holds are cancelled. Zero never closes one.
choice-unsubscribe-reflection-days-search = privacy, policy, refuse, not accept, erase, days, reflection, close, account, enrolment, LGPD, GDPR, UnsubscribeReflectionDelay
choice-preview-accounts-to-close = { $accounts ->
    [0] No account would be closed on the next run.
    [one] One account would be closed on the next run, within the hour.
   *[other] { $accounts } accounts would be closed on the next run, within the hour.
}
choice-kept-patron-reports = For how long is the result of a report that shows patrons kept? Then it is deleted. It is also emptied when a patron in it is anonymized.
choice-kept-patron-reports-search = privacy, report, result, kept, keep, days, validity, patron, delete, LGPD, GDPR
choice-kept-patron-reports-no-origin = Koha has no preference for this: it does not know which results show patrons.
choice-kept-patron-reports-days_7 = 7 days
choice-kept-patron-reports-days_15 = 15 days
choice-kept-patron-reports-days_30 = 30 days
choice-kept-patron-reports-days_60 = 60 days
choice-kept-patron-reports-days_90 = 90 days
choice-kept-patron-reports-days_180 = 180 days
choice-kept-patron-reports-days_365 = 1 year
choice-kept-reports = For how long is any other result of a report kept?
choice-kept-reports-search = report, result, kept, keep, statistics, days, years, validity, delete
choice-kept-reports-no_limit = Until somebody deletes it
choice-kept-reports-days_30 = 30 days
choice-kept-reports-days_90 = 90 days
choice-kept-reports-days_365 = 1 year
choice-kept-reports-years_2 = 2 years
choice-kept-reports-years_5 = 5 years
choice-preview-kept-reports = { $over ->
    [0] Of the results kept today ({ $now }), none would be over.
    [one] Of the results kept today ({ $now }), one would be over: it would no longer open, and would be deleted on the next day.
   *[other] Of the results kept today ({ $now }), { $over } would be over: they would no longer open, and would be deleted on the next day.
}
choice-service-idle = How long does a service in progress at the desk last without activity? After that, the way back to the patron is gone and the card is read again.
choice-service-idle-search = privacy, service, desk, time, idle, inactivity, minutes, patron, screen, session
choice-service-idle-no-origin = Koha has no preference for this: it keeps no service in progress.
choice-service-idle-minutes_5 = 5 minutes
choice-service-idle-minutes_10 = 10 minutes
choice-service-idle-minutes_15 = 15 minutes
choice-service-idle-minutes_30 = 30 minutes
choice-service-idle-minutes_60 = 1 hour
choice-preview-next-services = With { $value }: applies from the next record opened at the desk. The services already in progress keep the time they began with.
choice-group-desk-search = Search at the desk
choice-item-barcode-fallback-search = When no item has the code typed to lend, look for it in the catalog and offer the items found?
choice-item-barcode-fallback-search-search = barcode, scan, search, catalog, title, words, keyword, desk, lend, itemBarcodeFallbackSearch
choice-expired-patron-may-not = What may a patron whose enrolment has ended no longer do on their own? The desk goes on helping them.
choice-expired-patron-may-not-search = enrolment, expired, ended, OPAC, hold, renew, renewal, block, BlockExpiredPatronOpacActions
choice-expired-patron-may-not-hold = Place holds
choice-expired-patron-may-not-renew = Renew loans, including the automatic renewal
choice-enrolment-renewal-base = From when does a renewed enrolment count its new period?
choice-enrolment-renewal-base-search = enrolment, membership, renew, period, expiry, BorrowerRenewalPeriodBase
choice-enrolment-renewal-base-now = From the day of the renewal
choice-enrolment-renewal-base-dateexpiry = From the end of the current enrolment
choice-enrolment-renewal-base-combination = From whichever is later
choice-no-limit = No limit
choice-limit-of = Limit of
choice-number = Number
choice-none = None
choice-reason = Reason for the change
choice-reason-hint = Required: this choice moves money or blocks patrons. The reason stays in the History.
choice-reason-said = Reason: { $reason }
choices-preview = Preview
choice-preview-debt-limit =
    Patrons who owe more than the limit: { $now } now, { $after } with { $value }. Only the next operations change.
choice-preview-fine-cap =
    Patrons whose overdue fines already reach the cap: { $now } now, { $after } with { $value }; their fines stop growing. Fines already charged do not change.
choice-preview-not-renewing =
    Open loans whose renewal the overdues refuse: { $now } now, { $after } with "{ $value }". Counted at this moment; only the next renewals change.
choice-preview-patrons-to-move = { $patrons ->
    [0] No patron is over the ages of a category that says what comes next, so today nobody would change.
    [one] 1 patron goes to the next category in the next hour, in a batch that can be undone.
   *[other] { $patrons } patrons go to the next category in the next hour, in batches that can be undone.
}
choice-preview-ending-soon =
    Patrons with the warning that their enrolment is about to end: { $now } now, { $after } with "{ $value }". Counted at this moment.
choice-preview-expiry-notice =
    Enrolments that end on { $date }, the day the run would look at today: { $ending }. Patrons it would tell: { $told }. The others did not ask for this notice, and their category does not require it.
choice-preview-hold-reminder =
    Holds whose last day for pickup is { $date }, the day the run would look at today: { $holds }, of { $patrons } patrons. Patrons it would remind: { $told }. The others did not ask for this reminder.
choice-yes = Yes
choice-no = No
choice-unsaved = nothing saved (the file or Koha's default)
choice-said = { $choice } { $value }
choice-source-koha = In force: { $value }, Koha's default. The library saved no value.
choice-source-elzevir = In force: { $value }, Elzevir's default. The library saved no value.
choice-source-file = In force: { $value }, from elzevir.toml ({ $key }). The library saved no value.
choice-source-institution = In force: { $value }, saved by the library (version { $version } of the choices).
choice-origin = Comes from the Koha preference { $names }.
choice-origin-script = In Koha, an option of the script { $script }, not a preference.
choice-channel-desk = at the desk
choice-channel-opac = in the OPAC
choice-channel-api = in the API
choice-channel-sip2 = at SIP2 terminals
choice-channel-periodic-run = in the periodic run
choice-moment-next-operations = Decides { $channels }, from the next operation on. What was already recorded does not change.
choice-preview-past-enrolment =
    If you save yes now: { $loans ->
        [one] one open loan
       *[other] { $loans } open loans
    } of { $patrons ->
        [one] one patron
       *[other] { $patrons } patrons
    } { $loans ->
        [one] is
       *[other] are
    } due after the patron's enrolment ends; at the next renewal the due date stops at that end. Recorded due dates do not change.
choice-preview-at-enrolment-end =
    If you save no now: { $loans ->
        [one] one open loan
       *[other] { $loans } open loans
    } of { $patrons ->
        [one] one patron
       *[other] { $patrons } patrons
    } { $loans ->
        [one] is
       *[other] are
    } due on the patron's enrolment end; at the next renewal the due date runs the whole loan period. Recorded due dates do not change.
choice-last-change = Last change: { $when }, { $who }, from { $was } to { $became }.
choices-title = Policy choices
choices-intro = The choices the library makes about how circulation works. Each one decides at the desk, in the OPAC, in the API, at SIP2 terminals and in the periodic run alike. A value saved here wins over elzevir.toml and over Koha's default.
choices-save = Save
choices-reset = Use the default
choices-undo = Undo
choices-saved = Choice saved. It decides from the next operation on.
choices-reset-done = Choice back to the default: elzevir.toml or Koha's default decides again.
choice-file-hidden = The server's file (elzevir.toml, { $key }) says "{ $value }", which is not in use: the choice saved here comes first.
choices-take-file = Bring from the server's file
choices-take-file-hint = Saves here what elzevir.toml says for this group, so that the file is no longer needed for it: { $choices }
choices-file-taken = The values of the server's file were saved here.
choices-error-nothing-in-file = The server's file has nothing left to bring for this group.
choices-error-stale = Someone saved the choices after you opened this page. The page now shows what is saved; choose again if needed.
choices-error-value = That value does not fit the choice "{ $choice }". Choose yes or no and save again.
choices-error-amount = "{ $choice }": type an amount of zero or more, with at most two decimals, such as 5.00. A limit of 0.00 stops at any debt; for none, choose "No limit".
choices-error-number = "{ $choice }": type a whole number of zero or more, such as 3.
choices-error-reason = "{ $choice }" moves money or blocks patrons: say why in "Reason for the change" (at most 500 characters) and save again.
choices-exception-reasons-link = Reasons for a desk exception
exception-reasons-title = Reasons for a desk exception
exception-reasons-back = Back to the policy choices
exception-reasons-hint = The desk gives one of these reasons when it goes past a rule that needs an exception. A retired reason is no longer offered, and the exceptions that gave it keep its name. Rename a reason only to fix its name: the exceptions that gave it show the new one.
exception-reasons-empty = The library keeps no reasons yet. Until it adds one, the desk writes the reason of each exception.
exception-reasons-total = { $count ->
    [one] 1 reason offered at the desk
   *[other] { $count } reasons offered at the desk
}
exception-reasons-name = Name
exception-reasons-new = New reason
exception-reasons-add = Add
exception-reasons-retire = Retire
exception-reasons-saved = Reason "{ $name }" saved.
exception-reasons-retired = Reason "{ $name }" retired: the desk no longer offers it.
exception-reasons-error-name = A reason needs a name of 1 to { $max } characters. Type the name and save again.
exception-reasons-error-taken = "{ $name }" is already a reason the desk offers (the names do not count capitals). Choose another name, or keep that reason.
exception-reasons-error-unknown = The reason "{ $name }" is no longer offered: someone retired or renamed it after this page opened. The list now shows the reasons in force.
block-matrix-link = Block matrix
block-matrix-title = Block matrix of the desk
block-matrix-back = Back to the policy choices
block-matrix-intro = For each situation the desk meets, the library chooses one answer. Blocks: refused, with no way past it at the desk. Needs an exception: only an account with the Desk exceptions permission goes past it, giving a reason. Asks to confirm: anyone at the desk goes past it with one more click. Only warns: the operation goes on with an alert. The OPAC, the API and self-service never open an exception.
block-matrix-who = Who may open an exception: the accounts whose profile has the Desk exceptions permission, under Staff profiles.
block-matrix-caption = { $count ->
    [one] 1 situation in this matrix
   *[other] { $count } situations in this matrix
}
block-matrix-situation = Situation
block-matrix-answer = Answer in force
block-matrix-offered = Answers the library may choose
block-matrix-source = Where it comes from
block-matrix-change = Change
block-matrix-change-label = Change the answer to: { $situation }
block-matrix-debt-over = A patron owes more than the checkout debt limit
block-matrix-debt-under = A patron owes something, within the checkout debt limit
block-matrix-loan-limit = The patron has as many loans as the rules allow
block-matrix-not-for-loan = The item is not for loan
block-matrix-lost-item = Lending an item marked as lost
block-matrix-overdue-renewal = Renewing while the patron has overdue loans
block-matrix-on-loan-to-another = Lending an item still on loan to someone else
block-matrix-title-on-loan = Lending a second copy of a title the patron already has
block-matrix-held-for-another = Lending an item held for another patron
block-matrix-overdue-checkout = Lending to a patron with overdue loans
block-matrix-restricted-renewal = Renewing for a suspended patron
block-matrix-withdrawn-return = Returning an item withdrawn from the collection
block-matrix-lost-return = Returning an item marked as lost
block-matrix-withdraw-on-loan = Withdrawing an item that is on loan
block-matrix-withdraw-in-transit = Withdrawing an item in transit to another branch
block-matrix-hold-refused = Placing a hold that the rules refuse
block-matrix-answer-blocks = Blocks
block-matrix-answer-needs-exception = Needs an exception
block-matrix-answer-asks-to-confirm = Asks to confirm
block-matrix-answer-only-warns = Only warns
block-matrix-answer-allows = Allows
block-matrix-reach-block = for every renewal of the patron
block-matrix-reach-blockitem = for the overdue loan only
notices-error-levels = Each notice level appears once, after at least one day and after the level before it.
notices-title = Notices
notices-intro = Overdue notices go out once a day, on the day a loan is exactly as many days late as a level says. A branch with no rule of its own uses the rules of any branch.
notices-overdue = Overdue notices
notices-overdue-empty = No overdue notice rule yet: no patron gets overdue notices.
notices-levels = Levels
notices-level = Level
notices-level-days = Level { $level }: { $days ->
    [one] { $days } day
   *[other] { $days } days
}
notices-days = Days overdue
notices-days-hint = Leave the days empty for no level. With no level at all, the rule is removed.
notices-email = E-mail
notices-print = Print
notices-restrict = Restricts the patron
notices-rule = Rule for this branch and category
notices-no-categories = Create a patron category first.
notices-error-days = Days overdue are a whole number above zero.
notices-due-hint = What a new patron of each category starts with. A patron, or the staff on the patron's record, can change it afterwards; a change here does not reach patrons already enrolled.
notices-texts = Notice texts
notices-texts-hint = Each notice starts from the built-in text in the server's language. Change it here to use the library's own; placeholders between braces are filled in when the notice goes out, and {"{items}"} becomes one line per item.
notices-languages = Language of the texts
notices-language-hint = The texts for the patrons who chose to get the library's messages in { $language }. While a notice has no text here, they get the one the library wrote in its own language or, without it, the built-in text in { $language }.
notices-text-main = the text in the library's language
notices-text-remove = Remove this text
notices-text-overdue1 = First overdue notice
notices-text-overdue2 = Second overdue notice
notices-text-overdue3 = Third overdue notice
notices-text-advance = Notice before the due date
notices-text-due = Notice on the due date
notices-text-renewal = Automatic renewal notice
notices-text-hold = Hold waiting notice
notices-text-holdplaced-patron = Confirmation of a new hold
notices-text-holdplaced = New hold, to the library
notices-text-hold-cancellation = Hold cancelled by the library
notices-text-hold-reminder = Reminder of a hold still waiting
notices-text-welcome = Welcome to a new patron
notices-text-password-change = Warning that the password changed
notices-text-account-payment = Receipt of a payment
notices-text-account-writeoff = Receipt of a write-off
notices-text-membership-expiry = Notice that an enrolment is about to end
notices-text-membership-renewed = Confirmation to who renewed their own enrolment
notices-text-checkout = Checkout notice
notices-text-renewed = Renewal notice
notices-text-checkin = Return notice
notices-text-checkout-note = Note about a loan, to the library
notices-text-suggestion-accepted = Purchase suggestion accepted
notices-text-suggestion-rejected = Purchase suggestion declined
notices-text-suggestion-ordered = Purchase suggestion ordered
notices-text-suggestion-available = Purchase suggestion available
notices-text-claim = Claim of serial issues to a vendor
notices-text-order = Order sent to a vendor
notices-text-order-claim = Claim of late orders to a vendor
notices-text-serial-alert = New serial issue
notices-text-own = library text
notices-text-built-in = built-in text
notices-text-waits = not sent yet
notices-text-waits-hint = This notice goes by e-mail when staff cancel a hold and choose a reason. It starts to go once you save its text, even without changing it.
notices-text-stop = Stop sending this notice
notices-text-subject = Subject
notices-text-body = Text
notices-text-placeholders = Placeholders: { $list }
notices-text-default = Go back to the built-in text
notices-short-text = Text for the phone, one line
notices-preview = Preview
notices-preview-title = Preview for a fictional patron
notices-preview-hint = This is the text of the form as it would go out. Nothing was saved or sent.
notices-preview-missing = When something has no value:
notices-preview-missing-said = { $placeholder }: the notice says “{ $text }”.
notices-preview-missing-empty = { $placeholder }: its place stays empty.
notices-preview-email = E-mail
notices-preview-email-print = E-mail and paper
notices-preview-whatsapp = WhatsApp
notices-preview-sms = SMS
notices-preview-telegram = Telegram
notices-preview-length = { $count } characters
notices-preview-cut = Cut: the text has { $count } characters and this channel takes { $most }.
notices-sample-title-1 = The Lighthouse Letters
notices-sample-title-2 = Rivers of the Interior
notices-sample-note = Page 32 is torn.
notices-sample-author = Clara Imaginária
notices-sample-reason = Out of print
notices-sample-hold-reason = Item lost
notices-sample-periodical = Fictional Journal of Reading
notices-sample-issue = v. 3, no. 2
notices-sample-vendor = Example Bookshop
notices-sample-contact = Caio Exemplo
notices-sample-basket = Autumn order
notices-test = Test message to the phone
notices-test-hint = Sends one message by the library's channels, in their order. Nothing is recorded.
notices-test-send = Send test
notices-test-text = Test message from the library system.
notices-test-sent-whatsapp = WhatsApp took the test message.
notices-test-sent-sms = The SMS provider took the test message.
notices-test-sent-telegram = Telegram took the test message.
telegram-start = Hello! To receive the library's notices here, share your contact with the button below. Send /stop at any time to stop them.
telegram-button = Share my contact
telegram-linked = Done: the library's notices to this number now come to this chat. Send /stop to stop them.
telegram-no-patron = The library has no patron with this mobile number. Ask the library to record it, then share your contact again.
telegram-not-own = Please share your own contact, with the button below the message box.
telegram-stopped = Done: the library's notices no longer come to this chat.
notices-test-not-taken = No channel took the test message. Check the gateway and the number.
notices-test-unreachable = A channel could not be reached or is busy. Try again later.
notices-test-bad-number = The mobile number is not one: type it with the area code.
notices-error-text-short-lines = The text for the phone is one line.
notices-error-text-empty = A notice needs a subject and a text.
notices-error-text-long = The subject takes at most 200 characters and the text at most 8,000.
notices-error-text-subject = The subject is a single line.
notices-error-text-placeholder = { $placeholder } is not a placeholder of this notice.
pull-title = Holds to pull
pull-first = Placed from
pull-last = to
pull-branch = Shelves of
pull-every-branch = Every branch
pull-show = Show
pull-hint = Items on the shelves that fill a hold in the queue. Bring each one to the return desk, which sets it aside for the hold. Print this page with the browser.
pull-range = Titles { $first } to { $last } of { $total }.
pull-by-shelf = In shelf order
pull-whole = Show the whole list, to print
pull-in-pages = Show it in pages
pull-swapped = The first day comes after the last day. Swap the dates to see the list.
pull-empty = No Item on the shelves fills a hold placed in these days.
pull-to-pull = to pull
pull-pulled = Pulled
pull-call-number = Call number
pull-barcode = Barcode
pull-place = Where
pull-copy = Copy
pull-lost = Not on the shelf
pull-lost-any = The item is marked as lost and leaves this list. The hold stays in the queue, for another item of the title.
pull-lost-only = The item is marked as lost, and the hold is cancelled, because it asks for this item only. The patron is not told.
pull-lost-only-told = The item is marked as lost, and the hold is cancelled, because it asks for this item only. The patron is told by e-mail.
pull-lost-button = Mark as lost
pull-lost-reason = The item was not found on the shelf.
pull-lost-done = Item marked as lost. The hold stays in the queue, for another item of the title.
pull-lost-done-ended = Item marked as lost, and the hold that asked for it alone was cancelled. The patron was not told: speak to them.
pull-lost-done-told = Item marked as lost, and the hold that asked for it alone was cancelled. The patron is told by e-mail.
pull-lost-error-choice = Nothing changed: the library does not mark items as lost from this list. Source: the policy choice “{ choice-pull-not-found }”. Next: use the page of the item, or ask for the choice to be changed.
pull-lost-error-stale = Nothing changed: the item or its hold is no longer as the list showed it. Source: the item and the hold now. Next: look at the list again, below.
trail-circ-not-on-shelf = Not on the shelf when a hold was pulled: the item was marked as lost
pull-no-barcode = no barcode
pull-summary-every = Holds placed from { $first } to { $last }, on the shelves of every branch.
pull-summary-branch = Holds placed from { $first } to { $last }, on the shelves of { $branch }.
pull-totals = { $titles ->
    [one] { $titles } title
   *[other] { $titles } titles
}, { $items ->
    [one] { $items } Item to pull
   *[other] { $items } Items to pull
}
pull-counts = { $patrons ->
    [one] { $patrons } patron waiting
   *[other] { $patrons } patrons waiting
}, { $available ->
    [one] { $available } on the shelf
   *[other] { $available } on the shelf
}
pull-hold-line = first hold placed { $date }, pickup at { $pickup }
pull-only-item = for Item { $barcode } only
waiting-title = Holds waiting for pickup
waiting-intro = Holds set aside on the shelf of their pickup branch. Tick holds to notify their patrons again, change their last day or cancel them, with or without a reason.
waiting-branch = Pickup at
waiting-every-branch = Every branch
waiting-show = Show
waiting-counts = Last day today: { $today }. Waiting: { $waiting }. Past the pickup day: { $past }. Patron asked to cancel: { $asked }. In all: { $total }.
waiting-range = Holds { $first } to { $last } of { $total }.
waiting-empty = No hold is waiting for pickup.
waiting-due-today = Last day today ({ $count })
waiting-due-today-hint = The hold ends after today: tell these patrons first.
waiting-waiting = Waiting ({ $count })
waiting-waiting-hint = Still within the pickup period.
waiting-past = Past the pickup day, to collect ({ $count })
waiting-past-hint = The last day has passed. Take the Item off the hold shelf and read its barcode above, which cancels the hold; when waiting holds expire, the hourly run cancels it.
waiting-asked = Patron asked to cancel, to collect ({ $count })
waiting-asked-hint = Take the Item off the hold shelf and read its barcode above, or check it in: either cancels the hold and says where the Item goes.
waiting-passed-on = Passed to the next hold ({ $count })
waiting-passed-on-hint = The hold before ended for being past its last day, and the Item went by itself to the next in the queue. Read its barcode at the return page, change the slip, and it leaves this part of the list.
waiting-passed-on-to = Now for
waiting-passed-on-at = On the hold shelf of
waiting-passed-on-next = What to do
waiting-passed-on-shelf = Keep it on the hold shelf with a new slip.
waiting-passed-on-send = Send it to { $branch }.
waiting-passed-on-since = Passed on
waiting-last-day = Last day
waiting-patron = Patron
waiting-hold-title = Title
waiting-barcode = Barcode
waiting-pickup = Pickup at
waiting-since = Waiting since
waiting-unknown-day = not recorded
waiting-pages = Pages of the list
waiting-previous = Previous page
waiting-next = Next page
waiting-to-pull = Holds to pull
hold-slip-title = Hold slip
hold-slip-back = Back to the holds waiting for pickup
hold-slip-waiting = Hold for pickup at { $branch }
hold-slip-transit = Send to { $branch }
hold-slip-call-number = Call number
hold-slip-printed = Printed on { $moment }
hold-slip-none = This hold has no Item set aside: it was picked up, cancelled or went back to the queue. Look for it on the list of holds waiting for pickup.
hold-slip-link = Slip
hold-slip-link-row = Hold slip of { $title }
holds-queue-link = See the queue
holds-queue-link-row = See the hold queue of { $title }
hold-slip-print = Print the hold slip
# The loans overdue at the active branch (docs/specs/circulation/overdue-list.md).
overdue-title = Loans overdue
overdue-intro = Loans past their due time. Lost Items are not here, and no patron is named.
overdue-intro-branch = Loans made at { $branch } and past their due time. Lost Items are not here, and no patron is named. To see another branch, change it in the header.
overdue-empty = No loan is overdue.
overdue-sorted = Order:
overdue-by-due = First due first
overdue-by-title = By title
overdue-due = Due
overdue-late = Late
overdue-days = { $count ->
    [0] due today
    [one] 1 day
   *[other] { $count } days
}
loans-range = Loans { $first } to { $last } of { $total }.
loans-no-barcode = No barcode
# Actions on the holds ticked on the list (docs/specs/circulation/holds.md, items 32 to 35).
waiting-collect = Collect past holds by barcode
waiting-collect-button = Collect
waiting-collect-hint = Read each Item past its pickup day, or whose patron asked to cancel, as you take it off the hold shelf: its hold is cancelled and the line says where the Item goes.
waiting-collect-next-here = { $barcode }: hold cancelled. Another hold waits for this Item at { $branch }. Next: keep it and check it in to set it aside.
waiting-collect-next-away = { $barcode }: hold cancelled. Another hold asks for this Item at { $branch }. Next: keep it and check it in to send it there.
waiting-collect-transfer = { $barcode }: hold cancelled. Next: send the Item to { $branch }, its home branch; the transfer is recorded.
waiting-collect-shelf = { $barcode }: hold cancelled. Next: put the Item back on the shelf.
waiting-collect-lost = { $barcode }: hold cancelled. The Item is marked lost. Next: check it in to record that it was found.
waiting-collect-again = { $barcode }: already collected a moment ago.
waiting-collect-error-empty = Read or type a barcode first.
waiting-collect-error-unknown = No Item has the barcode { $barcode }. Source: the catalog. Next: read it again, or look for the Item by its title.
waiting-collect-error-not-waiting = { $barcode } has no hold waiting for pickup, so nothing changed. Source: the holds of this Item. Next: check it in to learn where it goes.
waiting-collect-error-not-past = { $barcode } waits for its patron until { $date }, so the hold was kept. Source: the hold's last day. Next: leave it on the hold shelf, or tick the hold on the list to cancel it earlier.
waiting-collect-error-no-last-day = { $barcode } waits with no last day recorded, so the hold was kept. Source: the hold. Next: tick it on the list to give it a last day or cancel it.
waiting-ticked = With the holds ticked
waiting-tick = Tick
waiting-tick-row = Tick the hold of “{ $title }”
waiting-notify = Notify again
waiting-new-last-day = New last day
waiting-change-last-day = Change the last day
waiting-reason = Reason
waiting-no-reason = No reason
waiting-cancel = Cancel the holds
waiting-notified = { $count ->
    [one] Notified again: 1 hold. The notice goes by the patron's own preference.
   *[other] Notified again: { $count } holds. Each notice goes by the patron's own preference.
  }
waiting-last-day-changed = { $count ->
    [one] Last day changed to { $date } for 1 hold.
   *[other] Last day changed to { $date } for { $count } holds.
  }
waiting-cancelled = { $count ->
    [one] Cancelled: 1 hold. Take its Item off the hold shelf.
   *[other] Cancelled: { $count } holds. Take their Items off the hold shelf.
  }
waiting-refused-not-waiting = { $count ->
    [one] 1 ticked hold no longer waits: it was picked up, cancelled or sent back to the queue after the list was read. Source: the hold. Next: nothing to do; the list below is read again.
   *[other] { $count } ticked holds no longer wait: they were picked up, cancelled or sent back to the queue after the list was read. Source: the holds. Next: nothing to do; the list below is read again.
  }
waiting-refused-no-notice = { $count ->
    [one] 1 patron takes no “hold waiting” notice, so none was sent. Source: the patron's notice preferences. Next: call the patron, or change the preference on the record.
   *[other] { $count } patrons take no “hold waiting” notice, so none was sent. Source: each patron's notice preferences. Next: call them, or change the preference on their records.
  }
waiting-refused-day-passed = The last day { $date } is before today, so no hold changed. Next: choose today or a later day.
waiting-error-no-day = Choose the new last day before changing it.
waiting-error-no-action = Choose what to do with the ticked holds.
waiting-error-none-ticked = Tick at least one hold first.
waiting-error-too-many = At most { $most } holds at once. Next: act on one page at a time.
queues-title = Hold queues by title
queues-intro = Titles with holds that still wait for an Item. Open one to see who is in which position.
queues-summary = { $count ->
    [0] No title has holds in its queue.
    [one] One title has holds in its queue.
   *[other] { $count } titles have holds in their queue.
}
queues-range = Titles { $first } to { $last } of { $total }.
queues-order = Order by
queues-order-longest = longest queue
queues-order-per-copy = most holds for each Item
queues-order-oldest = oldest hold
queues-holds = Holds in the queue
queues-copies = Items in circulation
queues-oldest = Oldest hold
queue-title = Hold queue of “{ $title }”
queue-back = Hold queues by title
queue-summary = { $holds ->
    [0] No hold in the queue
    [one] One hold in the queue
   *[other] { $holds } holds in the queue
} for { $copies ->
    [0] no Item in circulation.
    [one] one Item in circulation.
   *[other] { $copies } Items in circulation.
}
queue-copies = Items of the title
queue-branch = Branch
queue-on-shelf = On the shelf
queue-out = On loan, set aside or on order
queue-out-of-circulation = Lost, withdrawn or not for loan
queue-long = { $copies ->
    [0] No Item of the title is in circulation.
   *[other] The queue has more than { $limit } holds for each Item in circulation.
} { $more ->
    [one] One more Item would
   *[other] { $more } more Items would
} bring it down to { $limit } for each.
queue-suggest = Suggest a purchase for this title
queue-suggested = Purchase already suggested on { $date }: { $status }
queue-set-aside = Already set aside ({ $count })
queue-set-aside-hint = These holds have their Item and left the queue, so they have no position to change.
queue-line = Queue
queue-empty = No hold in the queue here.
queue-range = Holds { $first } to { $last } of { $total }.
queue-read-only = You can read this queue. Moving a hold needs the permission “{ $permission }”, given on the staff profiles page.
queue-choose = Choose
queue-choose-row = Position { $position }, { $patron }: choose this hold to move
queue-position = Position
queue-since = Placed on
queue-wants = Asks for
queue-any-item = Any Item
queue-one-item = Only { $barcode }
queue-one-item-unmarked = One Item, without a barcode
queue-state = Status
queue-queued = In the queue
queue-suspended = Suspended
queue-suspended-until = Suspended until { $date }
queue-waiting = Waiting for pickup
queue-in-transit = On its way to the pickup branch
queue-history = History
queue-history-row = History of the hold of { $patron }
queue-move = Move the hold chosen
queue-new-position = New position
queue-reason = Reason
queue-move-button = Move the hold
queue-move-hint = Alt+↑ and Alt+↓ move the hold chosen in the list; write the reason and confirm. The reason stays in the History of the holds: do not write private details of the patron.
queue-move-pending = Position { "{position}" }, not saved yet. Write the reason and confirm.
queue-moved = The hold went from position { $from } to position { $to }. The holds between them shifted by one.
queue-error-none-chosen = Choose the hold to move first.
queue-error-bad-position = Type the new position as a whole number, such as 1.
queue-error-not-in-queue = This hold is no longer in the queue, so nothing changed: it was set aside, picked up or cancelled in the meantime. Next: check the queue below.
queue-error-elsewhere = The queue changed since this page was opened, and the hold is now in position { $value }, so nothing changed. Next: check the queue below and confirm again.
queue-error-same-position = The hold already is in position { $value }, so nothing changed. Next: type another position.
queue-error-no-position = The queue ends at position { $value }, so nothing changed. Next: type a position from 1 to { $value }.
queue-error-no-reason = Moving a hold needs a reason, so nothing changed. Next: write why.
queue-error-long-reason = The reason has more than { $value } characters, so nothing changed. Next: shorten it.
notice-center-title = Notice center
notice-center-intro = What went out to patrons, by which channel, and what still waits. Notices on paper are printed at:
notice-center-of-patron = Notices to { $patron } only.
notice-center-one-patron = Notices to one patron only.
notice-center-record = Patron record
notice-center-everyone = Notices to every patron
notice-center-runs = { $late ->
    [0] Daily runs: none missed today.
    [one] Daily runs: 1 has not gone through today.
   *[other] Daily runs: { $late } have not gone through today.
}
notice-center-run-never = Has never run.
notice-center-run-waiting-stay = It ends the holds past their last day in the queue. A hold waiting to be picked up stays until the staff cancel it; the library turns that on in the policy choices.
notice-center-run-off-choice = Off in this library: the number of days is zero. Whoever administers the library turns it on under Administration, Policy choices.
notice-center-run-on = Last ran on { $date }.
notice-center-run-queued = Last ran on { $date }: { $count ->
    [0] no notice queued.
    [one] 1 notice queued.
   *[other] { $count } notices queued.
}
notice-center-run-late = Has not run today. The server tries every hour while it is on: if the next hour passes and this stays, see the server's log.
notice-center-no-mail = { $count ->
    [one] 1 e-mail notice waits
   *[other] { $count } e-mail notices wait
} because this server has no mail server configured. None is lost. Next: whoever looks after the server fills in the [notices.email] section of elzevir.toml.
notice-center-states = States
notice-center-every-state = All
notice-center-to-send = To send
notice-center-to-print = To print
notice-center-sent = Sent
notice-center-failed = Failed
notice-center-channel = Channel
notice-center-every-channel = Every channel
notice-center-by-email = E-mail
notice-center-by-phone = Phone
notice-center-on-paper = Paper
notice-center-show = Show
notice-center-range = Notices { $first } to { $last } of { $total }, the newest first.
notice-center-empty = No notice matches these filters.
notice-center-day = Queued on
notice-center-patron = Patron
notice-center-what = Notice
notice-center-branch = Branch
notice-center-state = State
notice-center-is-to-send = To send
notice-center-is-to-print = To print
notice-center-is-sent = Sent
notice-center-is-sent-on = Sent on { $date }
notice-center-is-failed = Failed
notice-center-is-failed-on = Failed on { $date }
notice-center-again = Send again
notice-center-print-again = Print again
notice-center-resent = The notice waits to go out again, to the address on the patron record.
notice-center-because-no-email = The patron record had no e-mail address. Next: add one to the record and send again.
notice-center-because-no-number = The patron record had no mobile number. Next: add one to the record and send again.
notice-center-because-bad-address = The address “{ $to }” cannot be read. Next: correct it on the patron record and send again.
notice-center-because-not-written = The message could not be written. Next: check this notice's text under Administration, Notices, and send again.
notice-center-because-refused = The mail server refused the address “{ $to }”. Next: check it with the patron, correct the record and send again.
notice-center-because-refused-code = The mail server refused the address “{ $to }” (code { $code }). Next: check it with the patron, correct the record and send again.
notice-center-because-no-channel = The library had no WhatsApp, SMS or Telegram channel configured. Next: whoever looks after the server configures one, then send again.
notice-center-because-not-taken = No phone channel took the number “{ $to }”. Next: check it with the patron, correct the record and send again.
notice-center-because-unknown = The reason was not recorded (address “{ $to }”). Next: check the address on the patron record and send again.
notice-center-refused-gone = This notice does not exist any more, or its patron was anonymized. Nothing was sent.
notice-center-refused-pending = This notice already waits to go out. Nothing changed.
notice-center-refused-forgotten = This notice about a hold already went out, and the system does not keep the title it named after that. Nothing was sent again. Next: contact the patron if needed.
notice-center-refused-no-email = The patron record has no e-mail address, so the notice was not sent again. Next: add one to the record and send again.
notice-center-refused-no-number = The patron record has no mobile number, so the notice was not sent again. Next: add one to the record and send again.
notice-center-refused-no-branch-email = The branch has no e-mail address, so the message to the library was not sent again. Next: add one in the registry of branches and send again.
notice-center-refused-not-waiting = No hold of this reminder still waits until the day it tells: it was picked up, cancelled or given another last day. Nothing was sent. Next: see the holds waiting for pickup.
notice-center-pages = Pages of the list
notice-center-previous = Previous page
notice-center-next = Next page
# What the server does by itself (docs/specs/operations/tasks.md).
tasks-title = Automatic tasks
tasks-intro = What the server does by itself while it is on: when it last did it, with what result, and when it does it again.
tasks-total = { $count ->
    [one] 1 task.
   *[other] { $count } tasks.
}
tasks-behind = { $count ->
    [one] 1 needs attention.
   *[other] { $count } need attention.
}
tasks-task = Task
tasks-last = Last time
tasks-next = Next time
tasks-run-now = Run now
tasks-reports = Reports on a schedule
tasks-reports-about = Each report runs with what its account may see. Whoever made a schedule changes it on the page of the report. The name of a report shows here only when your account may open it.
tasks-reports-none = No report has a schedule. A schedule is made on the page of a report, under “Schedules”.
tasks-report = Report
tasks-report-closed = A report your account does not open
task-hourly = Every hour
task-daily = Once a day
task-monthly = Once every 30 days
task-scheduled = On the days the library chose
task-each-minute = Looked at every minute; only the rounds that ran a report are in the history
task-next-soon = In a few minutes
task-next-remote-copy = After the next backup, or at the time chosen for it
task-never = Has not run yet since the history began.
task-last-day = Done on { $date }.
task-last = { $when }: { $outcome }.
task-done = done
task-failed = failed
task-interrupted = interrupted, because the server stopped in the middle
task-running = running
task-handled = { $count ->
    [0] There was nothing to do.
    [one] Handled 1 record.
   *[other] Handled { $count } records.
}
task-left-out = { $count ->
    [one] Had to leave 1.
   *[other] Had to leave { $count }.
}
task-asked-by = Asked by { $login }.
task-by-server = The server
task-by-unsaid = Not kept here
task-done-today = Done today
task-behind-failed = The last try failed. The server tries again every hour. Next step: use “Run now”; if it fails again, show this to whoever looks after the server.
task-behind-failed-backup = The last backup failed. The server tries again by itself up to three times in the day. Next step: use “Run now”; if it fails again, show this to whoever looks after the server.
task-behind-failed-remote-copy = The last copy did not leave this computer. The server tries again by itself when it can. Next step: if this is still here tomorrow, show it to whoever looks after the server.
task-behind-failed-restore-rehearsal = The last backup did not open in the rehearsal, so it may not serve if it is needed. The server tries again tomorrow. Next step: make a new backup and use “Run now” here; if it fails again, show this to whoever looks after the server.
task-behind-since = Not done since { $date }. Next step: use “Run now”; if it does not work, show this to whoever looks after the server.
task-off = Off in this library.
task-off-age-moves = Off in this library: who grew past the ages of their category waits for the staff to change it. The choice is in Administration, Policy choices.
task-off-return-claims = Off in this library: an open claim waits until the staff settles it, and settled claims are kept. The choices are in Administration, Policy choices.
task-off-long-overdue = Off in this library: a very late loan stays open. Whoever looks after the server turns it on with days in the section [circulation.long_overdue] of elzevir.toml.
task-off-bin-purge = Off: nothing in the bin is deleted for good by itself. Turned on, or with the period changed, it waits a day before it starts. The choice is in Administration, Bin period.
task-off-covers = Off in this library: no outside source of covers is asked. Whoever looks after the server chooses the sources in the section [covers] of elzevir.toml.
task-off-backup = No days chosen: a backup is made only when somebody asks. Whoever looks after the server chooses the days in the server’s panel, Backup.
task-off-remote-copy = Off: no copy leaves this computer by itself. If the computer breaks, the backups on it are lost too. Whoever looks after the server chooses the place in the server’s panel, Backup.
task-off-restore-rehearsal = Waits for the first backup made on this server.
task-ran = { $task }: done now. { $did }
task-ran-copy = { $task }: done now.
task-goes-on = { $task }: it started and is still running. Open this page again in a few minutes to see how it ended.
task-ran-and-failed = { $task }: it started and failed. The reason is in the server log. Next step: wait a few minutes and try again; if it fails again, show this to whoever looks after the server.
task-refused-today = { $task }: already done today, so it did not run again. This task runs once a day, and that keeps anybody from getting the same notice twice. Next time: { $next }.
task-refused-off = { $task }: nothing ran. { $why }
task-refused-running = { $task }: it is running at this moment, so it did not start again. Next step: open this page again in a few minutes.
task-refused-busy = { $task }: nothing ran, because the server could not record the start. Next step: wait a minute and try again.
task-runs-back = Back to the automatic tasks
task-runs-which = Which runs
task-runs-every = All
task-runs-eventful = Only those that did something or failed
task-runs-range = Runs { $first } to { $last } of { $total }, the newest first. The history keeps 90 days.
task-runs-range-copies = Copies { $first } to { $last } of { $total }, the newest first. The server keeps the latest ones only. Who asked for a copy on this page is in the History below.
task-runs-empty = No runs here yet.
task-runs-started = Started
task-runs-ended = Ended
task-runs-outcome = Result
task-runs-did = What it did
task-runs-asked-by = Asked by
task-runs-history = History: who asked for this task to run
trail-task-about = { $name }: who asked for it to run
trail-task-back = Back to the task
trail-tasks-run-now = Asked for the task to run
hub-pending-late-tasks = { $count ->
    [one] 1 automatic task needs attention
   *[other] { $count } automatic tasks need attention
}
hub-pending-health-troubles = { $count ->
    [one] 1 part of the system needs attention
   *[other] { $count } parts of the system need attention
}

## The OPAC closed for maintenance (docs/specs/opac/maintenance.md)

opac-maintenance-title = Closed for maintenance
opac-maintenance-text = The library's catalog is closed for maintenance and comes back soon. Your loans and holds are not affected. If you need something now, talk to the library.
home-opac-closed = The OPAC is closed

## What an update changed (docs/specs/operations/what-changed.md)

changes-title = What changed
changes-intro = The staff screens and the library's choices that differ between two versions of Elzevir. A new choice does what its value says until someone changes it.
changes-first = There is no earlier version to compare with. After the next update, this page shows what changed.
changes-since = Compare with version
changes-compare = Compare
changes-between = From version { $since } to version { $version }, which is running now.
changes-none = The two versions have the same screens and the same choices.
changes-name = Name
changes-place = Where
changes-factory = Value it came with
changes-new-choices = New choices
changes-other-factory = Choices that come with another value now
changes-new-screens = New screens
changes-gone-choices = Choices that are gone
changes-gone-screens = Screens that are gone
changes-notice-title = Elzevir was updated to version { $version }
changes-notice-screens = { $count ->
    [one] 1 new screen.
   *[other] { $count } new screens.
}
changes-notice-choices = { $count ->
    [one] 1 new choice.
   *[other] { $count } new choices.
}
changes-notice-gone = { $count ->
    [one] 1 screen or choice is gone.
   *[other] { $count } screens or choices are gone.
}
changes-notice-see = See what changed
changes-notice-close = Close this notice

## The health of the system (docs/specs/operations/system-health.md)

health-title = System health
health-intro = Each part of the system, how it is at this moment, and what to do when something is wrong.
health-troubled = { $count ->
    [one] 1 part needs attention.
   *[other] { $count } parts need attention.
}
health-all-well = Nothing needs attention.
health-part = Part
health-now = Now
health-unread = It could not be read. Ask whoever looks after the server to see the log.
health-tasks = Automatic tasks
health-tasks-about = Fines, notices, renewals and the other work the server does by itself.
health-tasks-now = { $count } tasks.
health-tasks-behind = { $count ->
    [one] 1 needs attention.
   *[other] { $count } need attention.
}
health-tasks-see = See the automatic tasks
health-backup = Backup
health-backup-about = The copy of all the data, and the one that leaves this computer.
health-backup-now = On the server: { $last }
health-backup-remote = Outside the computer: { $last }
health-backup-rehearsal = Restore rehearsal: { $last }
health-backup-never = No backup was ever made. Whoever looks after the server chooses its days in the panel; one can be made now in Automatic tasks.
health-backup-stays = No copy leaves this computer: if it breaks, the backup is lost with it. Whoever looks after the server chooses a place in the panel, under Cloud.
health-backup-unrehearsed = Nobody knows yet whether the backup can be restored: it was never rehearsed. The server does it by itself; it can also be done now in Automatic tasks.
health-search = Changes on their way to the search
health-search-about = What was changed and the search does not have yet. The desk goes on working by barcode.
health-search-now = { $count ->
    [0] None: the search has every change.
    [one] 1 change on its way.
   *[other] { $count } changes on their way.
}
health-search-oldest = The oldest was made on { $since }.
health-search-failed = The last try to bring the search up to date failed. It tries again by itself; if this does not go away, ask whoever looks after the server to see the log.
health-search-late = The search is behind, and may not find what was changed lately. If this does not go away, ask whoever looks after the server to start it again.
health-index = What the search holds
health-index-about = What each search has, against what the database has.
health-index-records = Records
health-index-lone-works = Works with no Instance
health-index-authorities = Authorities
health-index-subscriptions = Subscriptions
health-index-acquisitions = Acquisitions
health-index-pages = Pages of the portal
health-index-complete = { $documents }, all of them.
health-index-updating = { $documents } of { $rows }, being brought up to date.
health-index-differs = { $documents } in the search and { $rows } in the database.
health-index-unread = it could not be read.
health-index-trouble = A search does not match the database, and nothing is on its way. Whoever looks after the server makes the search index again.
health-notices = Notices to patrons
health-notices-about = What went out, failed, and waits, by channel.
health-notices-email = E-mail
health-notices-mobile = Phone
health-notices-print = Paper
health-notices-now = in the last { $days } days, { $sent } sent and { $failed } failed. Waiting now: { $waiting }.
health-notices-off = this library did not set it up. Waiting now: { $waiting }.
health-notices-stuck = { $channel }: a notice has been waiting for more than two hours. Ask whoever looks after the server to check this channel.
health-notices-failing = { $channel }: the last notices failed, and not because of the patrons' addresses. Ask whoever looks after the server to check this channel.
health-notices-see = See the notices
health-writes = Recording what is done
health-writes-about = Every loan, return and edit waits its turn to be recorded. With too many at once, the system refuses the next ones instead of losing them in silence.
health-writes-refused = { $count ->
    [0] Nothing was refused in the last { $days } days.
    [one] One change refused in the last { $days } days.
   *[other] { $count } changes refused in the last { $days } days.
}
health-writes-last = The last time was on { $last }.
health-writes-peak = The most that waited at once since the server was started: { $peak }, of { $capacity } places.
health-writes-trouble = What was refused was not recorded, and the screen told whoever did it to try again. If it repeats, ask whoever looks after the server to see what keeps it busy.
health-disk = Disk
health-disk-about = The space where the data is.
health-disk-free = Free: { $size }.
health-disk-database = Size of the database: { $size }.
health-disk-low = Little space left: a backup may need { $least }. With no space nothing can be recorded. Ask whoever looks after the server to free some.
health-clock = The computer's clock
health-clock-about = Due dates, fines and notices follow it.
health-clock-now = It says { $now }, and the last change was recorded on { $last }.
health-clock-behind = The clock went back, or was ahead before. Ask whoever looks after the server to set the date and the time.
health-version = Version
health-version-about = The Elzevir that runs on this server. The server's panel says whether there is a newer one.
health-version-now = Elzevir { $version }.
health-version-since = On since { $since }.
task-name-fines = Fines
task-about-fines = Calculates the fines of overdue loans, as they stand today.
task-name-expired-holds = Holds not picked up
task-about-expired-holds = Cancels the holds that waited past their last day to pick up.
task-name-suspended-holds = Suspended holds
task-about-suspended-holds = Puts back in the queue the holds whose suspension ended.
task-name-auto-renewals = Automatic renewals
task-about-auto-renewals = Renews the loans marked for automatic renewal.
task-name-overdue-notices = Overdue notices
task-about-overdue-notices = Prepares the notices of late loans.
task-name-due-notices = Notices before and on the due date
task-about-due-notices = Prepares the reminders of loans about to be due.
task-name-expiry-notices = Notices of enrolments about to end
task-about-expiry-notices = Tells patrons that their enrolment is about to end.
task-name-hold-reminders = Reminders of holds still waiting
task-about-hold-reminders = Reminds patrons of a hold that waits to be picked up.
task-name-long-overdue = Long overdue loans
task-about-long-overdue = Marks as lost the items that are very late.
task-name-return-claims = Claims of returned items
task-about-return-claims = Gives up as lost the items whose return claim passed the term, and erases the settled claims past the days they are kept.
task-name-account-closing = Accounts to close
task-about-account-closing = Closes the accounts of patrons who refused the privacy policy, once their days to change their mind are over.
task-name-age-moves = Category by age
task-about-age-moves = Moves to the next category the patrons who grew past the ages of theirs.
task-name-patrons-retention = Retention of patron data
task-about-patrons-retention = Removes the patron data that is past the period the library keeps.
task-name-serials-late = Late serial issues
task-about-serials-late = Marks as late the serial issues that did not arrive.
task-name-serials-batches = Subscription batches left for a day
task-about-serials-batches = Changes or renews, on the day chosen, the subscriptions of the batches left for it.
task-name-unused-images = Unused images
task-about-unused-images = Removes the images that no news or page of the portal uses.
task-name-bin-purge = Bin
task-about-bin-purge = Deletes for good what is past the period of the bin.
task-name-import-batches = Import batches
task-about-import-batches = Removes the import batches that nobody finished and are past their period.
task-name-covers = Covers
task-about-covers = Looks for the covers of titles without one, in the sources the library chose.
task-name-backup = Backup
task-about-backup = Saves a copy of all the library’s data on the server.
task-name-remote-copy = Copy outside the computer
task-about-remote-copy = Sends the backup to the place the library chose, so that it is not lost with the computer.
task-name-restore-rehearsal = Restore rehearsal
task-about-restore-rehearsal = Opens the last backup in a separate place, to prove that it can be restored, and then deletes what it opened. The library’s data is not touched.
task-index-name = Search index
task-index-about = Puts in the search what was cataloged or changed.
task-index-next = Follows each change, within seconds
task-index-waiting = { $count ->
    [0] Up to date: every change is in the search.
    [one] 1 change is on its way to the search.
   *[other] { $count } changes are on their way to the search.
}
task-index-unread = The state of the index could not be read.
task-index-behind = The last try failed, so what changed lately may not be found in the search; the desk goes on working by barcode. The server tries again every second. Next step: if this is still here in a few minutes, show it to whoever looks after the server.
task-name-scheduled-reports = Reports on a schedule
task-about-scheduled-reports = Runs the reports whose day and time came, each with what its account may see.
patron-notices-title = Notices sent
patron-notices-all = Every notice to this patron, to see and send again
print-notices-title = Printed notices
print-notices-empty = No printed notice is waiting.
print-notices-hint = Print this page with the browser (one notice per page), then mark the notices as sent. Only the notices shown here are marked.
print-notices-mark = Mark these notices as sent
print-notices-marked = { $count ->
    [one] { $count } notice marked as sent.
   *[other] { $count } notices marked as sent.
}
rule-kind-article_request_fee = Article request fee
rule-kind-article_requests = Article requests
rule-kind-auto_renew = Automatic renewal
rule-kind-bookings_lead_period = Booking lead period (days)
rule-kind-bookings_trail_period = Booking trail period (days)
rule-kind-cap_fine_to_replacement_price = Cap the fine at the replacement price
rule-kind-chargeperiod = Fine charging interval
rule-kind-chargeperiod_charge_at = When to charge
rule-kind-daysmode = Due date calculation (calendar)
rule-kind-decreaseloanholds = Shorter loan with many holds (days)
rule-kind-enrolment_fee = Enrolment fee
rule-kind-expire_reserves_charge = Expired hold charge
rule-kind-fill_other_biblio_holds_policy = Fill holds from other records
rule-kind-fine = Fine amount
rule-kind-finedays = Suspension in days
rule-kind-firstremind = Fine grace period
rule-kind-hardduedate = Hard due date
rule-kind-hardduedatecompare = Hard due date comparison
rule-kind-hold_fee = Hold fee
rule-kind-hold_fulfillment_policy = Hold pickup branch match
rule-kind-holdallowed = Hold policy
rule-kind-holds_per_day = Holds per day
rule-kind-holds_per_record = Holds per record
rule-kind-holds_pickup_period = Hold pickup period (days)
rule-kind-issuelength = Loan period
rule-kind-lengthunit = Loan period unit
rule-kind-lost_item_processing_fee = Lost item processing fee
rule-kind-lostreturn = Refund the lost item fee on return
rule-kind-max_holds = Total holds allowed
rule-kind-maxissueqty = Current checkouts allowed
rule-kind-maxonsiteissueqty = Current on-site checkouts allowed
rule-kind-maxsuspensiondays = Longest suspension (days)
rule-kind-no_auto_renewal_after = No automatic renewal after
rule-kind-no_auto_renewal_after_hard_limit = No automatic renewal after (hard limit)
rule-kind-noautorenewalbefore = No automatic renewal before
rule-kind-norenewalbefore = No renewal before
rule-kind-note = Note
rule-kind-on_shelf_recalls = Recalls of items on the shelf
rule-kind-onshelfholds = Holds on items on the shelf
rule-kind-opacitemholds = Item-level holds in the OPAC
rule-kind-open_article_requests_limit = Open article requests
rule-kind-overduefinescap = Overdue fines cap (amount)
rule-kind-patron_maxissueqty = Total current checkouts allowed
rule-kind-patron_maxonsiteissueqty = Total current on-site checkouts allowed
rule-kind-processingreturn = Refund the processing fee on return
rule-kind-recall_due_date_interval = Due date after a recall (days)
rule-kind-recall_overdue_fine = Recall overdue fine amount
rule-kind-recall_shelf_time = Recall pickup period (days)
rule-kind-recalls_allowed = Recalls allowed (total)
rule-kind-recalls_per_record = Recalls per record
rule-kind-renewalperiod = Renewal period
rule-kind-renewalsallowed = Renewals allowed
rule-kind-rentaldiscount = Rental discount (%)
rule-kind-reservesallowed = Holds allowed (total)
rule-kind-returnbranch = Return policy
rule-kind-suspension_chargeperiod = Suspension charging interval
rule-kind-unseen_renewals_allowed = Unseen renewals allowed
rule-kind-waiting_hold_cancellation = Cancel waiting holds
calendar-error-title = Give the closing a title of at most 50 characters.
calendar-error-hours = The hours of { $weekday } were not saved: write the times as hours and minutes, with the closing after the opening, or leave them empty.
calendar-error-dates = These dates do not make a range: the last day comes before the first, the day does not exist, or the range is longer than a year.

checkout-error-unknown-barcode = No item has this barcode.
hold-error-first-day-past = The first day chosen for the hold has already gone by. Choose today or a later day, or leave it empty.
hold-error-later-day-not-allowed = The library takes no hold for a later day. Source: Policy choices, group "Holds". Leave the first day empty, or change that choice.
hold-error-note-not-allowed = The library takes no note from patrons on a hold. Source: Policy choices, group "Holds". Leave the note empty, or change that choice.
hold-error-note-too-long = The note has more than 1,000 characters, the most a hold keeps. Shorten it and place the hold again.
hold-error-last-before-first = The last day chosen for the hold comes before the first one. Change one of the two.
hold-error-first-day-missing = The library asks for the first day of the hold. Choose it and place the hold again.
hold-error-last-day-missing = The library asks for the last day of the hold. Choose it and place the hold again.
checkout-error-hold-last-day = The last day chosen for the hold has already gone by. Choose today or a later day, or leave it empty.
checkout-error-unknown-patron = This patron does not exist.
checkout-error-impossible = This item cannot be lent to this patron.
checkout-error-needs-confirmation = This checkout needs your confirmation.
checkout-error-needs-exception = This checkout needs a desk exception with its reason; a confirmation alone does not let it through.
checkout-error-exception-not-permitted = This account does not have the Desk exceptions permission, so the exception was not opened and nothing was lent.
checkout-error-on-loan = This item is on loan. Return it first.
lent-now-title = Lent in this service ({ $count })
lent-now-due = due { $date }
lent-now-return = It can no longer be undone; return it instead.
undo-checkout = Undo checkout
undo-checkout-of = Undo the checkout of { $barcode }
undo-checkout-why = Why undo this checkout?
undo-checkout-done = Checkout of { $barcode } undone. The item is as it was before.
undo-checkout-hold-back = The patron's hold is back in its place.
undo-checkout-error-other-service = The checkout of { $barcode } is not of the service in progress, so it cannot be undone. Return the item instead.
undo-checkout-error-reason = Choose one of the library's reasons to undo the checkout.
undo-checkout-error-note = Write why the checkout is undone.
undo-checkout-error-not-on-loan = This loan is no longer open: it was returned or already undone.
undo-checkout-error-renewed = The loan was renewed after the checkout, so it cannot be undone. Return the item instead.
undo-checkout-error-charged = The account already has a charge for this loan, so it cannot be undone. Return the item instead.
undo-checkout-error-noticed = A notice about this loan already went to the patron, so it cannot be undone. Return the item instead.
undo-checkout-error-item-changed = Something else was done with this item after the checkout, so it cannot be undone. Return the item instead.
undo-checkout-error-loss-settled = This item was lost, and lending it settled the charges of the loss, so the checkout cannot be undone. Return the item instead.
undo-checkout-error-not-permitted = Only the account that lent the item, or one with the desk exception permission, undoes the checkout.
checkout-error-due-not-permitted = This account does not have the Choose the due date permission. Clear the date, or ask an account that has it.
# The same Item read again for the same patron moments after the checkout.
checkout-already-done = { $barcode } had already been lent to this patron at { $time }, due { $date }. Nothing was recorded again.
checkout-error-no-due-date = No due date can be found: the calendar has no open day.
checkin-error-withdrawn = This item is withdrawn, and the library chose to refuse its return. Next: set it aside, or take the withdrawn status off the item.
renew-error-not-on-loan = This item is not on loan.
renew-error-on-site = A loan inside the library is not renewed.
renew-error-left-out = The library does not renew Items like this one.
renew-error-too-many = This loan has no renewals left.
renew-error-suspended = The patron is suspended, and the library doesn't renew for a suspended patron.
renew-error-expired = The enrolment has ended, and the patron renews only at the desk.
checkout-why-overdue = { $count ->
    [1] The patron has 1 overdue loan.
   *[other] The patron has { $count } overdue loans.
}
loan-next-return-overdue = Next: return the overdue loans, then lend.
loan-next-return-overdue-or-confirm = Next: return the overdue loans, or confirm to lend anyway.
renew-error-overdue = An overdue loan blocks the renewal.
renew-error-exception-not-permitted = This account does not have the Desk exceptions permission, so the renewal was not overridden and nothing changed.
renew-error-too-soon = It is too soon to renew this loan.
renew-error-too-much-owing = The patron owes more than the limit for renewing.
renew-error-on-hold = Someone is waiting for this item; it cannot be renewed.
renew-error-changed = This loan changed since it was shown, so it was not renewed. Look at the patron’s loans again.
renewal-rehearsal-too-many = More than 50 loans enter, and at most 50 are prepared at once. Renew them on the patron’s record.
renew-error-automatic-expired = This loan renews itself, and the enrolment has ended.
renew-error-automatic-too-late = This loan renews itself, and its time to renew has ended.
renew-error-automatic-debt = This loan renews itself, and the patron owes more than the limit.
renew-why-automatic-debt = This loan renews itself, and the patron owes { $amount }, more than the limit of { $limit }.
renew-error-restricted = A restricted patron renews at the desk.
renew-why-too-many = This loan was renewed { $count } times; the rule allows { $max }.
renew-why-too-much-owing = The patron owes { $amount }; the limit for renewing is { $limit }.
renew-why-too-soon = It is too soon to renew this loan: renewals open on { $date }.

## Calendar (docs/specs/circulation/calendar.md)
calendar-title = Calendar
calendar-intro = Days a branch is closed: every week, every year or on given dates. A date open as an exception wins over the weekly and yearly closings. Due dates and fines skip closed days.
calendar-no-branch = Create a branch first.
calendar-month = Month
calendar-previous = Previous month
calendar-next = Next month
calendar-closed = closed
calendar-exception = open by exception
calendar-add = Add a closing
calendar-first = From
calendar-last = to
calendar-open-exception = Open by exception
calendar-entry-title = Title
calendar-entry-description = Description
calendar-add-dates = Add dates
calendar-weekday = Weekday
calendar-add-weekly = Close every week
calendar-day = Day
calendar-add-annual = Close every year
calendar-weekly = Closed every week
calendar-annual = Closed every year
calendar-dated = Dates from this month on
calendar-none = None.
calendar-remove = Remove
calendar-hours = Opening hours
calendar-hours-hint = When the branch opens and closes on each weekday. Leave empty what there is nothing to say about. A closed day stays closed whatever its hours. Due dates and fines do not use the hours yet.
calendar-hours-opens = Opens
calendar-hours-closes = Closes
calendar-hours-opens-on = { $weekday }: opens
calendar-hours-closes-on = { $weekday }: closes
calendar-hours-save = Save the hours
calendar-copy = Copy to another branch
calendar-copy-hint = The other branch receives the weekly and yearly closings, the opening hours and the dates after today that it does not have yet. What it has stays.
calendar-copy-to = Branch
calendar-weekday-0 = Sunday
calendar-weekday-1 = Monday
calendar-weekday-2 = Tuesday
calendar-weekday-3 = Wednesday
calendar-weekday-4 = Thursday
calendar-weekday-5 = Friday
calendar-weekday-6 = Saturday
calendar-month-1 = January
calendar-month-2 = February
calendar-month-3 = March
calendar-month-4 = April
calendar-month-5 = May
calendar-month-6 = June
calendar-month-7 = July
calendar-month-8 = August
calendar-month-9 = September
calendar-month-10 = October
calendar-month-11 = November
calendar-month-12 = December
calendar-month-title = { $month } { $year }
loans-title = { $count ->
    [0] Loans
    [one] One loan
   *[other] { $count } loans
}
loans-none = No loans.
loans-due = Due { $date }
loans-overdue = overdue
loans-renewals = { $count ->
    [one] renewed once
   *[other] renewed { $count } times
}
loans-renew = Renew
loans-return = Return
loans-column-mark = Mark
loans-column-title = Title and barcode
loans-column-due = Due
loans-column-renewals = Renewals
loans-column-actions = Actions
loans-mark = Mark { $title }, { $barcode }
loans-marked = marked
loans-unmarked = not marked
loans-renew-marked = Renew marked
loans-renew-all = Renew all
loans-keys-hint = Ctrl+↑ and Ctrl+↓ choose a loan and Ctrl+Space marks it, from the barcode field. F4 renews the marked loans; without marks, the chosen one; without either, all.
loans-batch-renewed = { $count ->
    [one] One loan renewed until { $date }.
   *[other] { $count } loans renewed until { $date }.
}
loans-batch-not-renewed = Not renewed: { $loans }. { $why }
loans-batch-gone = Not renewed: { $barcode } is no longer on loan to this patron.
loans-batch-left = { $count ->
    [one] The system is busy and one loan was not tried. Renew again.
   *[other] The system is busy and { $count } loans were not tried. Renew again.
}
loans-batch-none = Mark at least one loan to renew, or renew all.
slip-title = Checkout slip
slip-quick-title = Quick slip
patron-cards-print = Print these patrons' cards (PDF)
patron-card-print = Print card (PDF)
print-sheet-factory-a4_labels_65 = A4, 65 labels
print-sheet-factory-a4_cards_10 = A4, 10 ID-1 cards
print-settings-error-invalid = Some fields need fixing; each one says why.
print-settings-error-name-missing = Give it a name.
print-settings-error-name-too-long = The name takes at most 100 characters.
print-settings-error-description-too-long = The description takes at most 500 characters.
print-settings-error-tray-too-long = The tray note takes at most 40 characters.
print-settings-error-name-taken = Another one already has this name.
print-settings-error-stale = Someone changed this while you were editing it. Open it again to see the changes.
print-settings-error-default = This is the library's default for printing labels, so it cannot be retired or deleted. Choose another default on the Batches tab first.
print-settings-error-card-default = This is the library's default for printing cards, so it cannot be retired or deleted. Choose another default in the Card batches list first.
print-sheet-error-zero = This size must be more than zero.
print-sheet-error-too-long = This length takes at most one metre.
print-sheet-error-negative = This length cannot be negative.
print-sheet-error-count = Columns and rows go from 1 to 99.
print-sheet-error-off-page = { $axis ->
    [across] The last column would start off the page, { $overflow } past its right edge.
   *[down] The last row would start off the page, { $overflow } past its bottom edge.
}
print-sheet-error-padding = The padding must be smaller than the label.
print-sheet-error-unknown = This sheet is no longer on the list.
print-sheet-error-in-use = { $designs ->
    [one] A label design uses this sheet, so it cannot be deleted. Retire it instead.
   *[other] { $designs } label designs use this sheet, so it cannot be deleted. Retire it instead.
}
print-adjustment-error-range = An offset or creep goes up to 50 mm either way.
print-adjustment-error-unknown = This printer adjustment is no longer on the list.
print-adjustment-error-retired = This printer adjustment is retired, so it cannot be chosen again.
print-adjustment-error-in-use = { $sheets ->
    [one] A sheet uses this adjustment, so it cannot be deleted. Retire it instead.
   *[other] { $sheets } sheets use this adjustment, so it cannot be deleted. Retire it instead.
}
print-settings-title = Labels and cards
print-settings-tabs = Labels and cards pages
print-settings-name = Name
print-settings-state = State
print-settings-unit = Unit
print-settings-in-use = In use
print-settings-retired = Retired
print-settings-back = Back to the list
print-settings-saved = Saved.
print-settings-deleted = { $name } deleted.
print-settings-retire = Retire
print-settings-restore = Bring back
print-settings-delete = Delete
print-settings-delete-confirm = Delete for good? This cannot be undone.
print-settings-delete-yes = Yes, delete
print-settings-error-number = Write a number, with at most six decimals.
print-unit-mm = Millimetres (mm)
print-unit-cm = Centimetres (cm)
print-unit-in = Inches (in)
print-unit-pt = Points (pt, 1/72 inch)
print-sheets-title = Sheets
print-sheets-hint = A sheet describes the paper: its size and the grid of labels or cards on it. Label and card designs choose a sheet.
print-sheets-new = New sheet
print-sheets-empty = No sheets yet.
print-sheets-kind = Kind
print-sheet-kind-labels = Labels
print-sheet-kind-cards = Patron cards
print-sheets-geometry = Page, grid and label
print-sheets-uses = Used by
print-sheets-used-by = { $uses ->
    [0] Nothing uses it yet.
    [one] One record uses it.
   *[other] { $uses } records use it.
}
print-sheets-retired = Retired
print-sheets-deleted = { $name } deleted.
print-sheets-factory-hint = Leave it empty to keep the factory name.
print-sheets-description = Description (optional)
print-sheets-page-size = Page size
print-page-a4 = A4
print-page-a4-sideways = A4, sideways
print-page-a5 = A5
print-page-a5-sideways = A5, sideways
print-page-letter = US Letter
print-page-letter-sideways = US Letter, sideways
print-page-legal = US Legal
print-page-legal-sideways = US Legal, sideways
print-page-other = Other size
print-sheets-page = Page
print-sheets-labels = Labels
print-sheets-spacing = Spacing
print-sheets-page_width = Page width
print-sheets-page_height = Page height
print-sheets-label_width = Label width
print-sheets-label_height = Label height
print-sheets-columns = Columns
print-sheets-rows = Rows
print-sheets-top_padding = Top padding
print-sheets-top_padding-hint = From a label's top edge to where its content starts.
print-sheets-left_padding = Left padding
print-sheets-left_padding-hint = From a label's left edge to where its content starts.
print-sheets-top_margin = Top margin
print-sheets-top_margin-hint = From the page's top edge to the first row.
print-sheets-left_margin = Left margin
print-sheets-left_margin-hint = From the page's left edge to the first column.
print-sheets-column_gap = Column gap
print-sheets-column_gap-hint = The space between two labels side by side.
print-sheets-row_gap = Row gap
print-sheets-row_gap-hint = The space between two labels one above the other.
print-sheets-adjustment = Default printer adjustment
print-sheets-adjustment-none = None
print-sheets-preview = Preview
print-sheets-preview-adjustment = Preview with
print-sheets-preview-update = Update preview
print-sheets-preview-invalid = Fix the fields marked in the form to see the preview.
print-sheets-preview-label = { $positions ->
    [one] A page with one label
   *[other] A page with { $positions } labels, { $columns } across and { $rows } down
}
print-sheet-overflow = { $axis ->
    [across] The last column ends { $overflow } past the page's right edge. Labels print as long as their content lies on the page.
   *[down] The last row ends { $overflow } past the page's bottom edge. Labels print as long as their content lies on the page.
}
print-adjustments-title = Printer adjustments
print-adjustments-hint = A printer adjustment corrects a printer that prints a little off its place. A sheet can name one as its default, and one adjustment serves both labels and cards.
print-adjustments-new = New printer adjustment
print-adjustments-empty = No printer adjustments yet. Add one when a printer puts labels a little off their place.
print-adjustments-values = Offset and creep
print-adjustments-sheets = Sheets
print-adjustments-tray = Tray (optional)
print-adjustments-summary = Offset { $across } → { $down } ↓ · creep { $creep_across } → { $creep_down } ↓ ({ $unit })
print-adjustments-used-by = { $sheets ->
    [0] No sheet uses it.
    [one] One sheet uses it.
   *[other] { $sheets } sheets use it.
}
print-adjustments-offset_across = Horizontal offset
print-adjustments-offset_across-hint = A positive value moves every label to the right.
print-adjustments-offset_down = Vertical offset
print-adjustments-offset_down-hint = A positive value moves every label down.
print-adjustments-creep_across = Horizontal creep
print-adjustments-creep_across-hint = A positive value widens each label, so the labels drift further right with each column.
print-adjustments-creep_down = Vertical creep
print-adjustments-creep_down-hint = A positive value makes each label taller, so the labels drift further down with each row.
library-images-title = Images
library-images-hint = Pictures card designs can place, such as the library's logo or a signature. A PNG or JPEG file of at most 1 MiB and 4,000 pixels each way, kept as uploaded. Retiring an image keeps the designs that use it working.
library-images-new = New image
library-images-empty = No image yet. Add one to place it on patron cards.
library-images-count = { $count } of { $most } images
library-images-picture = Picture
library-images-kind = Type
library-images-kind-png = PNG
library-images-kind-jpeg = JPEG
library-images-pixels-title = Pixels
library-images-pixels = { $width } × { $height }
library-images-size = Size
library-images-kilobytes = { $kilobytes } KB
library-images-summary = { $kind }, { $width } × { $height } pixels, { $kilobytes } KB
library-images-current = The current file
library-images-file = File
library-images-file-hint = PNG or JPEG, at most 1 MiB and 4,000 pixels each way.
library-images-file-hint-edit = Leave it empty to keep the current file. Designs that use this image print a new file from then on.
library-image-error-missing = Choose a PNG or JPEG file.
library-image-error-too-big = The file is larger than 1 MiB.
library-image-error-not-an-image = The file is not a PNG or JPEG image, or it is damaged.
library-image-error-pixels = The image is { $width } × { $height } pixels; it may have at most 4,000 each way.
library-image-error-unknown = This image does not exist any more.
library-image-error-too-many = The library keeps 50 images already, retired ones included. Delete one before adding another.
library-images-designs = Card designs
library-images-used-by = { $designs ->
    [0] No card design places it.
    [one] One card design places it.
   *[other] { $designs } card designs place it.
}
library-image-error-in-use = { $designs ->
    [one] A card design places this image, so it cannot be deleted. Retire it instead, or remove it from the design first.
   *[other] { $designs } card designs place this image, so it cannot be deleted. Retire it instead, or remove it from the designs first.
}
card-design-factory-patron_card = Patron card
card-design-error-no-elements = A card design needs at least one element.
card-design-error-too-many-elements = A card design has at most 20 elements.
card-design-error-too-many-of-kind = A card design has at most 12 text elements, one barcode, 4 images and 2 QR codes.
card-design-error-range = A number is outside its range.
card-design-error-length = A length is negative or longer than 1 metre, or a width or height is zero.
card-design-error-no-parts = A text element or a QR code needs at least one part.
card-design-error-too-many-parts = A text element has at most 6 parts, and a QR code 3.
card-design-error-fixed-text = A fixed text needs 1 to 200 characters, and a QR code's fixed texts take at most 200 together.
card-design-error-qr-part = A QR code holds only the card number and fixed texts.
card-design-error-qr-size = A QR code is 10 to 100 mm on each side.
card-design-error-image-retired = That image is retired; bring it back to place it on a design.
card-design-error-unknown = This card design does not exist any more.
card-design-error-sheet-kind = A card design's preferred sheet must be a cards sheet.
card-print-defaults-error-design-retired = This card design is retired; choose one in use.
card-design-error-field = An additional field is not printed on cards or does not exist any more.
card-design-error-no-image = Choose an image.
card-designs-title = Card designs
card-designs-hint = A card design says what a patron card shows and where: texts read from the patron, the card number's barcode and the library's images, each placed from the card's top-left corner. It describes no paper, so it prints on any cards sheet.
card-designs-new = New card design
card-designs-empty = No card designs yet.
card-designs-elements = { $texts ->
    [0] no texts
    [one] 1 text
   *[other] { $texts } texts
}, { $barcodes ->
    [0] no barcode
   *[other] 1 barcode
}, { $images ->
    [0] no images
    [one] 1 image
   *[other] { $images } images
}{ $qr ->
    [0] {""}
    [one] , 1 QR code
   *[other] , { $qr } QR codes
}
card-design-group-card = Card
card-design-side = Side
card-design-side-front = Front
card-design-side-back = Back
card-design-unit-hint = Positions, widths and heights are written in this unit.
card-design-date-language = Dates written in
card-design-date-printer = The language of whoever prints
card-design-date-en = English (3/12/2027)
card-design-date-pt-BR = Portuguese (12/03/2027)
card-design-outlines = Draw each card's edge (for trial prints)
card-design-grid = Draw a guide grid over each card (for placing elements on a trial print)
card-design-elements-hint = Elements are printed in this order, so a later one prints over an earlier one. Each is placed from the card's top-left corner: a text by its first line's baseline, the barcode, an image and a QR code by their top-left corner. What falls outside the card is not printed.
card-design-element = Element { $number }: { $kind }
card-design-kind-text = text
card-design-kind-barcode = barcode
card-design-kind-image = image
card-design-kind-qr = QR code
card-design-add-text = Add a text
card-design-add-barcode = Add the barcode
card-design-add-image = Add an image
card-design-add-qr = Add a QR code
card-design-across = Across
card-design-down = Down
card-design-width = Width (empty: up to the right edge)
card-design-align = Alignment
card-design-barcode-width = Width (thousandths of the card)
card-design-bar-height = Bar height (thousandths of the card)
card-design-number = Print the number under the bars
card-design-image = Image
card-design-image-none = (choose an image)
card-design-height = Height
card-design-qr-size = Size (side of the square)
card-design-qr-hint = The parts are joined with nothing between them, for example a fixed text with your catalog's address followed by the card number. At most 3 parts, and 200 characters of fixed text.
card-part-full-name = Full name
card-part-given-name = Given name
card-part-surname = Surname
card-part-card-number = Card number
card-part-category = Category
card-part-home-branch = Home branch
card-part-enrolled-on = Enrolled on
card-part-expires-on = Expires on
card-design-preview-note = One page of { $sheet }, filled with fictional sample patrons. The guide grid is always drawn here.
card-design-drag-hint = Drag an element of the first card to place it, or select it and use the arrow keys (with Shift, ten steps at a time). The position fields follow; nothing is saved until you save.
card-design-drag-name = { $element }, { $part }
card-design-drag-at = Across { $across }, down { $down }
card-design-warning-barcode = A sample card number cannot be printed with this barcode type.
card-design-warning-cut = Some text does not fit in its most lines and is cut. Give it more lines, a wider width or a smaller size.
card-design-warning-outside = An element stands wholly outside the card, so it is not printed.
card-design-warning-no-image = An image element names an image that does not exist any more.
card-design-warning-qr = A sample card prints no QR code: its text is empty.
card-design-warning-qr-narrow = A QR code's modules are under 0.25 mm, too small for most phone cameras. Make it larger or its text shorter.
card-sample-field = Sample
card-sample-1-given-name = Beatriz
card-sample-1-surname = Fictícia Andrade
card-sample-1-card-number = 900001
card-sample-1-category = Adult
card-sample-1-home-branch = Central Library
card-sample-2-given-name = Caio
card-sample-2-surname = Exemplo
card-sample-2-card-number = 900002
card-sample-2-category = Student
card-sample-2-home-branch = Central Library
card-sample-3-given-name = Maria Eduarda
card-sample-3-surname = Lopes Imaginária dos Santos
card-sample-3-card-number = 900003
card-sample-3-category = Child
card-sample-3-home-branch = North Branch
label-batches-title = Batches
label-batches-hint = A batch keeps Items to print their labels later: the books cataloged this week, a donation, a shelf being relabelled. Building and printing batches needs the cataloging permission.
label-batches-new = New batch
label-batches-range = Barcode range
label-batches-filter = Find a batch by number or description
label-batches-filter-apply = Find
label-batches-none-found = No batch matches.
label-batches-empty = The library has no label batch yet.
label-batches-number = Number
label-batches-description = Description
label-batches-count = Entries
label-batches-changed = Last changed
label-batches-entries = { $entries ->
    [one] { $entries } entry
   *[other] { $entries } entries
}
label-batches-deleted = Batch { $number } was deleted.
label-batches-error-gone = This batch no longer exists.
label-batches-error-too-many = The batch has { $has } entries, and { $adding } more would pass the limit of 5000 entries.
label-batches-error-description = The description can have at most { $limit } characters.
label-batches-error-nothing = Choose at least one entry first.
label-batch-title = Batch { $number }
label-batch-created = Created on { $when } by { $who }.
label-batch-created-unknown = Created on { $when }.
label-batch-changed = Last changed on { $when } by { $who }.
label-batch-changed-unknown = Last changed on { $when }.
label-batch-saved = The batch was saved.
label-batch-new-hint = Optional. The batch gets the next number; Items are added on its page.
label-batch-create = Create batch
label-batch-describe = Save description
label-batch-delete = Delete batch
label-batch-delete-confirm = Delete this batch and all its entries? The Items are not changed.
label-batch-entries = Entries
label-batch-empty = This batch has no entries yet.
label-batch-position = Position
label-batch-entry-title = Title
label-batch-call-number = Call number
label-batch-barcode = Barcode
label-batch-item-type = Material type
label-batch-branch = Home branch
label-batch-pages = Pages of the batch
label-batch-add-to = Add to label batch
label-print-new-items = Print the labels of the new Items
label-batch-add-new-items = Add the new Items to a label batch
label-batch-choose-items = { $count ->
    [one] { $count } Item will be added at the end of the batch.
   *[other] { $count } Items will be added at the end of the batch.
}
label-batch-choose-none = No Item was chosen: choose families on the catalog or read a list of Items first.
label-batch-choose-batch = Batch
label-batch-choose-hint = For a new batch only.
label-batch-add-title = Add Items
label-batch-add = Add to the batch
label-batch-not-found = No Item answers these lines; they stay in the box to be corrected:
label-batch-added = { $count ->
    [one] { $count } entry was added at the end of the batch.
   *[other] { $count } entries were added at the end of the batch.
}
label-batch-gone = { $count ->
    [one] { $count } Item was deleted meanwhile and was not added.
   *[other] { $count } Items were deleted meanwhile and were not added.
}
label-batch-repeated = { $count ->
    [one] { $count } line repeated an earlier one and was added once.
   *[other] { $count } lines repeated earlier ones and were added once.
}
label-batch-choose = Choose
label-batch-move-up = Move up
label-batch-move-down = Move down
label-batch-remove = Remove selected
label-batch-remove-duplicates = Remove duplicates
label-batch-removed = { $count ->
    [one] { $count } entry was removed.
   *[other] { $count } entries were removed.
}
label-batch-duplicates-removed = { $count ->
    [one] { $count } repeated entry was removed; the first entry of each Item stays.
   *[other] { $count } repeated entries were removed; the first entry of each Item stays.
}
label-batch-no-duplicates = The batch has no repeated Items.
label-batch-already-gone = { $count ->
    [one] { $count } entry was already gone.
   *[other] { $count } entries were already gone.
}
label-print-defaults-title = Printing defaults
label-print-defaults-hint = The quick prints use them: the selection's spine labels and the label for one Item. The print form chooses them first.
label-print-defaults-save = Save defaults
label-print-defaults-saved = The printing defaults were saved.
label-print-defaults-none = None
label-print-defaults-error-design-retired = This label design is retired; choose one in use.
card-batches-title = Card batches
card-batches-hint = A card batch keeps patrons to print their cards later: the new enrolments of the week, a class, the cards to reprint. A batch shows patrons' names, so building and printing card batches needs the circulation or patrons permission.
card-batches-new = New card batch
card-batches-empty = The library has no card batch yet.
card-batches-deleted = Card batch { $number } was deleted.
card-batches-error-too-many = The batch has { $has } entries, and { $adding } more would pass the limit of { $limit } entries.
card-batch-title = Card batch { $number }
card-batch-new-hint = Optional. The batch gets the next card batch number; patrons are added on its page.
card-batch-delete-confirm = Delete this card batch and all its entries? The patrons are not changed.
card-batch-empty = This card batch has no patrons yet.
card-batch-name = Name
card-batch-card-number = Card number
card-batch-category = Category
card-batch-expires = Expires on
card-batch-add-title = Add patrons
card-batch-list = Card numbers
card-batch-list-hint = One per line or separated by spaces, typed or read by a scanner. The number of a replaced card finds its patron too. At most 1000 at a time.
card-batch-not-found = No patron answers these card numbers; they stay in the box to be corrected:
card-batch-gone = { $count ->
    [one] { $count } patron was deleted or anonymized meanwhile and was not added.
   *[other] { $count } patrons were deleted or anonymized meanwhile and were not added.
}
card-batch-duplicates-removed = { $count ->
    [one] { $count } repeated entry was removed; the first entry of each patron stays.
   *[other] { $count } repeated entries were removed; the first entry of each patron stays.
}
card-batch-no-duplicates = The batch has no repeated patrons.
card-batch-error-empty-list = Type or paste at least one card number.
card-batch-error-too-many-lines = The list has { $lines } lines; add at most { $limit } at a time.
card-batch-add-to = Add to card batch
card-batch-choose-patrons = { $count ->
    [one] { $count } patron will be added at the end of the batch.
   *[other] { $count } patrons will be added at the end of the batch.
}
card-batch-choose-none = No patron was chosen: search for patrons or open a patron record first.
card-print-defaults-title = Card printing defaults
card-print-defaults-hint = The quick card prints use them: the cards of the patron search and of a patron record. The print form chooses them first.
card-print-defaults-saved = The card printing defaults were saved.
card-print-design = Card design
card-print-sheet = Cards sheet
card-print-error-too-many = { $cards } cards are more than one print takes; print at most { $limit } at a time.
card-print-open = Print cards…
card-print-title = Print card batch { $number }
card-print-listed-title = Print cards
card-print-all-gone = The patrons listed were deleted or anonymized, so there is no card to print.
card-print-back-design = Back design
card-print-no-back = None: fronts only
card-print-order = Order
card-print-order-listed = As in the batch
card-print-order-cardnumber = By card number
card-print-order-firstname = By given name
card-print-order-surname = By surname
card-print-start-hint = The positions before the chosen one are taken as already used, so a sheet used in part can go back in the printer; with a back design, the back page leaves the same cards empty.
card-print-missing = No card design or no cards sheet is in use. Add or bring one back under Card designs or Sheets first.
card-print-preview-back = First page of backs
card-print-summary = Cards: { $cards }. Pages: { $pages }.
card-print-report-clean = Every card prints as its design asks.
card-print-side-front = front
card-print-side-back = back
card-print-bad-barcode = Page { $page }, position { $position } ({ $side }): card number { $number } cannot be printed as a barcode. { $reason }
card-print-cut = Page { $page }, position { $position } ({ $side }): a text does not fit and is cut.
card-print-outside = { $design }, element { $element }: it stands wholly outside the card.
card-print-no-image = { $design }, element { $element }: its library image is gone, so it prints nothing.
card-print-narrow = The narrow bars of a barcode are thinner than most printers make; a scanner may not read it.
card-print-qr-empty = Page { $page }, position { $position } ({ $side }): the QR code of card number { $number } has no text, so it prints nothing.
card-print-qr-long = Page { $page }, position { $position } ({ $side }): the QR code of card number { $number } holds more than any QR code can, so it prints nothing.
card-print-qr-narrow = The modules of a QR code are under 0.25 mm; most phone cameras will not read it.
card-print-gone = Entry { $place }: the patron was deleted or anonymized and gets no card.
label-one-title = Label for one Item
label-one-hint = For the book that comes back with a worn spine: its label alone, with the default design on the default sheet, from the position you choose.
label-one-print = Print label
label-one-not-found = No Item has the barcode { $barcode }.
label-one-no-defaults = The default label design or labels sheet cannot print. Check them under Label designs and Sheets.
label-print-open = Print labels…
label-print-selected = Print selected
label-print-title = Print batch { $number }
label-print-back = Back to the batch
label-print-listed-title = Print labels
label-print-back-batches = Back to the batches
label-range-title = Barcode range
label-range-hint = Barcode-only labels for books not cataloged yet: numbers you type, or the next free barcodes of the library's format. A number becomes taken only when an Item is saved with it.
label-range-numbers = From and to
label-range-typed = Numbers from and to
label-range-from = From
label-range-to = To
label-range-zeros = Every number is written with leading zeros up to the length of "From": 0001 to 0120 prints 0001, 0002 and so on. When a number starts with a zero, both must have the same length.
label-range-next = Next free barcodes
label-range-next-format = Next free barcodes of the format { $format }
label-range-count = How many
label-range-branch = Home branch (its prefix)
label-range-continue = Continue
label-range-print-title = Print a barcode range
label-range-back = Change the range
label-range-summary = { $count } numbers, from { $first } to { $last }.
label-range-held = { $count ->
    [one] One number already belongs to an Item: { $barcodes }.
   *[other] { $count } numbers already belong to Items: { $barcodes }.
}
label-range-not-reserved = Printing reserves nothing: these barcodes become taken only when Items are saved with them, so two ranges printed at the same time can hold the same numbers.
label-range-error-digits = Type "From" and "To" with digits only.
label-range-error-long = A number has more than 18 digits.
label-range-error-order = "From" comes after "To".
label-range-error-lengths = When a number starts with a zero, "From" and "To" must have the same length.
label-range-error-too-many = The range holds { $count } numbers; one print takes at most 5,000.
label-range-error-count = Ask for 1 to 5,000 barcodes.
label-range-error-off = The library numbers no barcode automatically, so there are no next free barcodes. Type the numbers instead.
label-range-error-prefix = The chosen home branch has no barcode prefix. Give it one in Libraries, or choose another branch.
label-range-error-run = The next barcodes cannot be counted: too many in a row are taken, or the format cannot count on.
label-print-too-many = { $count } Items are more than one print takes ({ $limit }). Print them in parts, or through batches.
label-print-missing = No label design or no labels sheet is in use. Add or bring one back under Label designs or Sheets first.
label-print-design = Label design
label-print-sheet = Labels sheet
label-print-adjustment = Printer adjustment
label-print-no-adjustment = None
label-print-start = Starting position
label-print-start-hint = The positions before the chosen one are taken as already used, so a sheet used in part can go back in the printer.
label-print-pdf = Download PDF
label-print-csv = Download CSV
label-print-csv-barcode = Barcode as encoded
label-print-preview = First page
label-print-summary = Items: { $items }. Labels: { $labels }. Pages: { $pages }.
label-print-report = Print report
label-print-report-clean = Every label prints as the design asks.
label-print-no-barcode = Page { $page }, position { $position }: the Item has no barcode, so the label prints without one.
label-print-bad-barcode = Page { $page }, position { $position }: the barcode { $barcode } cannot be printed. { $reason }
label-print-cut = Page { $page }, position { $position }: the text does not fit the label and is cut.
label-print-refusal-empty = The barcode is empty.
label-print-refusal-code39 = Code 39 cannot carry “{ $character }”: it carries digits, capital letters, space and - . $ / + % only.
label-print-refusal-mod10 = Code 39 modulo 10 carries digits only, not “{ $character }”.
label-print-refusal-code128 = Code 128 cannot carry “{ $character }”: it carries printable ASCII only.
label-print-refusal-ean13-length = EAN-13 takes 12 or 13 digits, not { $length }.
label-print-refusal-ean13-character = EAN-13 takes digits only, not “{ $character }”.
label-print-refusal-ean13-check = The EAN-13 check digit should be { $expected }, not { $found }.
label-print-refusal-two-of-five = 2 of 5 carries digits only, not “{ $character }”.
label-designs-title = Label designs
label-designs-hint = A label design says what a label shows and how: text, barcode, font and the lines read from the catalog. A design describes no paper, so it prints on any labels sheet.
label-designs-new = New label design
label-designs-empty = No label designs yet.
label-designs-retired = Retired
label-designs-factory-hint = Leave it empty to keep the factory name.
label-designs-font-size = { $font }, { $size } pt
label-design-factory-spine = Spine label
label-design-arrangement = Arrangement
label-design-symbology = Barcode
label-design-font = Font
label-design-sheet = Preferred sheet (optional)
label-design-sheet-none = None
label-design-group-barcode = Arrangement and barcode
label-design-group-text = Text
label-design-group-elements = Elements
label-design-elements-hint = Each element is a line, or a few, of the label's text, printed in this order. Its parts are joined with a space, and a part with no value is left out.
label-design-barcode_width = Barcode width (thousandths)
label-design-barcode_width-hint = Share of the label's width, from { $low } to { $high }; 800 is 80 percent.
label-design-bar_height = Bar height (thousandths)
label-design-bar_height-hint = Share of the label's height, from { $low } to { $high }.
label-design-size = Size (pt)
label-design-size-hint = Whole points, from { $low } to { $high }.
label-design-line_spacing = Line spacing (percent)
label-design-line_spacing-hint = Baseline to baseline, in percent of the size, from { $low } to { $high }.
label-design-outlines = Draw each label's edge (for trial prints)
label-design-across = Alignment across
label-design-down = Alignment down
label-design-element = Element { $number }
label-design-part-number = Part { $number }
label-design-fixed-text = Fixed text
label-design-style = Style
label-design-most-lines = Most lines
label-design-ellipsis = End a cut line with "…"
label-design-split = Split the call number for the spine
label-design-split-method = Split as
label-design-split-dewey = Dewey
label-design-split-dewey-together = Dewey, with “v. 3” and “2. ed.” on one line
label-design-split-lc = Library of Congress (also NLM)
label-design-split-lc-together = Library of Congress, with “v. 3” and “2. ed.” on one line
label-design-move-up = Move up
label-design-move-down = Move down
label-design-remove = Remove
label-design-add = Add an element
label-design-moved = { $element } moved to position { $position } of { $count }.
label-design-removed = { $element } removed. Nothing is saved until you press Save.
label-design-drag = Drag { $element } to another place
label-design-error-whole-number = Write a whole number.
label-design-error-range = Use a whole number from { $low } to { $high }.
label-design-error-no-elements = A design that prints text needs at least one element.
label-design-error-too-many-elements = A design has at most 20 elements.
label-design-error-no-parts = Choose at least one part.
label-design-error-too-many-parts = An element has at most 4 parts.
label-design-error-most-lines = The most lines goes from 1 to 4.
label-design-error-fixed-text = A fixed text takes 1 to 200 characters.
label-design-error-split = Only an element whose one part is the call number can be split for the spine.
label-design-error-unknown = This label design no longer exists.
label-design-error-sheet-kind = The preferred sheet must be a labels sheet.
label-design-error-sheet-retired = This sheet is retired; choose one in use.
label-design-preview-sheet = Preview on
label-design-preview-note = One page of { $sheet }, filled with fictional sample items.
label-design-warning-barcode = A sample barcode cannot be printed with this barcode type.
label-design-warning-cut = Some text does not fit its label and is cut. Give elements fewer lines, or use a smaller size.
label-design-warning-too-tall = The barcode is taller than the label's content area. Lower the bar height.
label-design-warning-narrow = The narrowest bar is under 0.19 mm, below what most scanners read. Widen the barcode or use a shorter symbology.
label-sample-1-title = The Garden of Slow Hours
label-sample-1-subtitle = stories
label-sample-1-main-contributor = Ventura, Clara Almeida
label-sample-1-contributor-dates = 1950-
label-sample-1-call-number = 813.54 V468g
label-sample-1-branch = Central Library
label-sample-1-series-title = Open Sea Series
label-sample-1-series-numbering = v. 3
label-sample-1-place-of-publication = Springfield
label-sample-1-publisher = Example Press
label-sample-1-date-of-publication = 2019
label-sample-1-extent = 214 p.
label-sample-1-other-physical-details = ill.
label-sample-1-dimensions = 21 cm
label-sample-1-isbn = 978-0-00-000001-9
label-sample-1-issn = 0000-0019
label-sample-1-subject = Short stories
label-sample-1-item-type = Book
label-sample-1-location = General collection
label-sample-1-collection = Fiction
label-sample-1-copy-number = c. 1
label-sample-1-accession-number = 10457
label-sample-1-barcode = 200000000017
label-sample-2-title = Maps of a River That Never Was
label-sample-2-subtitle = a journey
label-sample-2-main-contributor = Ramalho, Bento
label-sample-2-contributor-dates = 1938-2001
label-sample-2-call-number = 910.4 R165m
label-sample-2-date-of-publication = 2008
label-sample-2-extent = 380 p.
label-sample-2-subject = Imaginary voyages
label-sample-2-collection = Travel
label-sample-2-copy-number = c. 2
label-sample-2-accession-number = 10458
label-sample-2-barcode = 200000000024
label-sample-3-title = A Short History of Water Clocks
label-sample-3-subtitle = { "" }
label-sample-3-main-contributor = Lima, Iracema
label-sample-3-contributor-dates = 1961-
label-sample-3-call-number = 681.11 L732s
label-sample-3-date-of-publication = 1997
label-sample-3-extent = 96 p.
label-sample-3-subject = Clocks and watches
label-sample-3-collection = Science
label-sample-3-accession-number = 10459
label-sample-3-barcode = 200000000031
label-arrangement-bib = Text only
label-arrangement-bar = Barcode only
label-arrangement-barbib = Barcode, then text
label-arrangement-bibbar = Text, then barcode
label-arrangement-alt = Alternating (a text label, then a barcode label)
label-symbology-code39 = Code 39
label-symbology-code39mod = Code 39, modulo 43 check character
label-symbology-code39mod10 = Code 39, modulo 10 check digit
label-symbology-code128 = Code 128
label-symbology-ean13 = EAN-13
label-symbology-industrial2of5 = Industrial 2 of 5
label-symbology-coop2of5 = COOP 2 of 5
label-font-serif = Serif (Liberation Serif)
label-font-sans = Sans (Liberation Sans)
label-font-mono = Mono (Liberation Mono)
label-font-dejavu-sans-mono = DejaVu Sans Mono
label-style-regular = Regular
label-style-bold = Bold
label-style-italic = Italic
label-style-bold-italic = Bold italic
label-across-left = Left
label-across-centre = Centre
label-across-right = Right
label-down-top = Top
label-down-middle = Middle
label-down-bottom = Bottom
label-part-none = (none)
label-part-title = Title
label-part-subtitle = Subtitle
label-part-main-contributor = Main contributor
label-part-contributor-dates = Contributor dates
label-part-call-number = Call number
label-part-branch = Branch
label-part-series-title = Series title
label-part-series-numbering = Series numbering
label-part-place-of-publication = Place of publication
label-part-publisher = Publisher
label-part-date-of-publication = Date of publication
label-part-extent = Extent
label-part-other-physical-details = Other physical details
label-part-dimensions = Dimensions
label-part-isbn = ISBN
label-part-issn = ISSN
label-part-subject = Subject
label-part-item-type = Material type
label-part-location = Location
label-part-collection = Collection
label-part-copy-number = Copy number
label-part-accession-number = Accession number
label-part-barcode = Barcode
label-part-fixed = Fixed text
patron-cards-cardnumber = No.
patron-cards-expires = Valid until
slip-out = Checked out
slip-overdue = Overdue
slip-today = Checked out or renewed today
slip-none = None.
slip-back = Back to the record
slip-print-hint = Print this page with the browser.
checkout-title = Lend
checkout-barcode = Item barcode
checkout-lend = Lend
checkout-on-site = On site, due today
loan-renews-from = renews from { $date }
checkout-automatic-renewal = Renew automatically
checkout-automatic-renewal-off = Renew automatically (the patron turned it off)
loan-on-site = On site: due today, not renewed
checkout-confirm = Confirm and lend
code-list-title = Lend a list
code-list-label = Barcodes, one per line
code-list-lend = Lend the list
code-list-hint = Up to { $limit } codes at a time. A list of several lines pasted into the barcode field also comes here. What is not lent stays in the list.
code-list-lines = What happened to each code of the list
code-list-done = Lent from the list: { $lent } of { $total }.
code-list-exception = Open an exception
code-list-empty = The list has no code. Write or paste one barcode per line.
code-list-too-many = The list has { $count } codes and the limit is { $limit } at a time, so nothing was lent. Take out the codes past the limit, lend the list, and then send the others.
code-list-unread = Not read: the system stopped answering before this code. It stays in the list; send the list again.
checkout-keep-loan-period = Keep the loan period
desk-exception-title = Open a desk exception
desk-exception-reason = Reason
desk-exception-pick = Choose a reason
desk-exception-note = Note (optional)
desk-exception-note-required = Reason (the library has no list of reasons yet, so write one)
desk-exception-open = Open the exception and lend
desk-exception-renew = Open the exception and renew
desk-exception-hold = Open the exception and place the hold
hold-exception-next = The library lets a desk exception place it (Desk blocks and exceptions, in the policy choices). Next: give the reason in the hold section, below.
hold-exception-ask = The library lets a desk exception place it (Desk blocks and exceptions, in the policy choices). Next: ask someone with the Desk exceptions permission to open one.
desk-exception-error-reason = Choose one of the library's reasons for the exception.
desk-exception-error-unknown = That reason is no longer offered; choose one from the list again.
desk-exception-error-note = Write the reason for the exception.
desk-exception-error-note-long = The note of an exception has at most 500 characters.
circulation-desk = Desk at
checkout-done = Lent until { $date }: { $barcode }.
checkout-alert-lost = The item was lost; it is found now.
checkout-alert-debt = The patron owes { $amount }. The library chose to only warn below the checkout debt limit (Administration > Policy choices).
checkout-alert-returned = Another patron had this item; it was returned first.
checkout-alert-shortened = Loan shortened to { $days ->
    [one] 1 day
   *[other] { $days } days
  }, until { $date }: { $holds ->
    [one] 1 other patron waits
   *[other] { $holds } other patrons wait
  } for this title.
checkout-alert-not-shortened = Loan period kept, as asked: { $holds ->
    [one] 1 other patron waits
   *[other] { $holds } other patrons wait
  } for this title, which would have been lent for { $days ->
    [one] 1 day
   *[other] { $days } days
  }.
checkout-impossible-suspended = The patron is suspended until { $date }.
checkout-impossible-suspended-lifted = The patron is suspended until the staff lift it.
checkout-impossible-expired = The patron's enrolment ended on { $date }.
checkout-impossible-debt = The patron owes { $amount }, more than the limit.
checkout-impossible-debt-over = The patron owes { $amount }; the limit is { $limit }.
checkout-impossible-guarantees-debt = The patron's guarantees owe { $amount }, more than the limit.
checkout-impossible-guarantees-debt-over = The patron's guarantees owe { $amount }; the limit is { $limit }.
checkout-impossible-family-debt = The patron's family owes { $amount }, more than the limit.
checkout-impossible-family-debt-over = The patron's family owes { $amount }; the limit is { $limit }.
checkout-impossible-too-many = The loan limit is reached: { $count } of { $max }.
checkout-impossible-not-for-loan = The item is not for loan.
checkout-impossible-withdrawn = The item is withdrawn.
checkout-impossible-restricted = The item is restricted.
checkout-confirm-renew = The patron already has this item.
checkout-confirm-issued-to-another = Another patron has this item.
checkout-confirm-cannot-borrow = The rules let this patron borrow none of these: the limit is 0.
checkout-confirm-debt = The patron owes { $amount }.
checkout-confirm-debt-over = The patron owes { $amount }, over the limit of { $limit }.
checkout-confirm-guarantees-debt = The patron's guarantees owe { $amount }.
checkout-confirm-guarantees-debt-over = The patron's guarantees owe { $amount }, over the limit of { $limit }.
checkout-confirm-family-debt = The patron's family owes { $amount }.
checkout-confirm-family-debt-over = The patron's family owes { $amount }, over the limit of { $limit }.
checkout-confirm-too-many = The loan limit is reached: { $count } of { $max }.
checkout-confirm-not-for-loan = The item is not for loan.
checkout-confirm-lost = The item is lost.
checkout-confirm-title-on-loan = The patron already has another copy of this title on loan.
checkout-confirm-held-waiting = The item is waiting for another patron's hold.
checkout-confirm-held-in-transit = The item is in transit for another patron's hold.
checkout-confirm-held = The item can fill another patron's hold.
# Many patrons wait for the title: the loan is shorter (docs/specs/circulation/high-holds.md).
checkout-confirm-high-holds = { $holds ->
    [one] 1 other patron waits
   *[other] { $holds } other patrons wait
  } for this title: the loan is shortened to { $days ->
    [one] 1 day
   *[other] { $days } days
  }, until { $date }.
checkout-confirm-due-past = The date chosen, { $chosen }, is before today, so the loan starts overdue.
checkout-confirm-due-beyond = The date chosen, { $chosen }, is after the loan period, which ends { $period }.
# Where the value of a refused checkout or renewal comes from, and what resolves it
# (docs/specs/circulation/checkout.md, items 24 to 29).
loan-source-rule = Source: the circulation rule “{ $rule }”, { $value }, set for { $branch } · { $category } · { $policy }.
loan-source-no-rule = Source: no circulation rule “{ $rule }” covers this branch, patron category and policy, so the value is 0.
loan-setting-choice = the policy choice “{ $question }”
loan-source-koha-default = Source: { $setting }, at Koha's default; the library saved no other value.
loan-source-file = Source: { $setting }, with the value elzevir.toml gives in { $key }.
loan-source-institution = Source: { $setting }, with the value the library saved (version { $version } of the choices).
loan-source-category-guarantees = Source: the patron category's limit for what guarantees owe.
loan-source-category-family = Source: the patron category's limit for what the family owes.
loan-source-restriction = Source: a restriction on the patron's record.
loan-source-patron-record = Source: the enrolment date on the patron's record.
loan-source-item = Source: the item's status in the catalog.
loan-source-loan = Source: the item's current loan.
loan-source-chosen-date = It comes from the date in “Return by another date”.
loan-source-loan-period = It comes from the loan period and the calendar of this policy.
loan-source-hold = Source: the hold queue.
loan-source-see-limit = Source: the loan limit on the next line.
loan-source-on-site = Source: an on-site loan is due at the end of the day it was lent.
loan-source-left-out = Source: the list of what is not renewed, on the Item status page, has: { $items }.
loan-next-lift-or-wait = Next: lift it on the patron's record, or wait until it ends on { $date }.
loan-next-lift = Next: lift it on the patron's record.
loan-next-renew-enrolment = Next: renew the enrolment on the patron's record.
loan-next-pay = Next: receive a payment in the patron's account.
loan-next-return-loan = Next: return a loan first.
loan-next-open-exception-or-return = Next: open a desk exception with its reason to lend past the limit, or return a loan first.
loan-next-ask-exception-or-return = Next: return a loan first, or ask someone with the Desk exceptions permission to open an exception.
loan-next-change-rule = The rule is changed under Administration › Circulation rules.
loan-next-ask-rule = Only an account with the Circulation policy permission changes this rule.
loan-next-change-choice = The choice is changed under Administration › Policy choices.
loan-next-ask-choice = Only an account with the Money and patron blocks permission changes this choice.
loan-next-item-status = Next: change the item's status in the catalog.
loan-next-renew-instead = Next: renew the loan instead.
loan-next-check-in-first = Next: check it in first, then lend it here.
loan-next-confirm-or-pay = Next: confirm to lend anyway, or receive a payment first.
loan-next-open-exception-or-pay = Next: open a desk exception with its reason to lend anyway, or receive a payment first.
loan-next-open-exception-or-sooner = Open a desk exception, or choose an earlier date.
loan-next-ask-exception-or-pay = Next: receive a payment first, or ask someone with the Desk exceptions permission to open an exception.
loan-next-ask-exception-or-sooner = An account with the Desk exceptions permission can open it; or choose an earlier date.
loan-next-confirm = Next: confirm to lend anyway.
loan-next-open-exception-or-status = Next: open a desk exception with its reason to lend anyway, or change the item's status in the catalog.
loan-next-ask-exception-or-status = Next: change the item's status in the catalog, or ask someone with the Desk exceptions permission to open an exception.
loan-next-confirm-past-date = Next: confirm to lend until that date, such as for a loan written on paper before, or choose another date.
loan-next-confirm-found = Next: confirm to lend it; the loan marks it found.
loan-next-confirm-shortened = Next: confirm to lend for the shorter period, or tick “Keep the loan period” before confirming.
loan-next-confirm-or-leave = Next: confirm to lend it anyway, or leave it for the hold.
loan-next-leave-for-hold = Next: lend another copy, or cancel the hold if it no longer stands.
loan-next-confirm-another-copy = Next: confirm to lend it anyway, or lend another title.
loan-next-return-today = Next: return it by the end of the day.
loan-next-return-by-due = Next: return it by the due date.
loan-next-return-and-lend = Next: return the item and lend it again, if no hold waits for it.
loan-next-return-overdue-or-exception = Next: return the overdue loans first, or open a desk exception with its reason to renew anyway.
loan-next-return-overdue-or-ask = Next: return the overdue loans first, or ask someone with the Desk exceptions permission to renew it.
loan-next-return-for-hold = Next: return the item so it can fill the hold.
loan-next-renew-from = Next: renew from { $date }.
patron-situation-title = Situation
patron-ready-until = { $count ->
    [one] One hold ready for pickup at { $branch }, until { $date }.
   *[other] { $count } holds ready for pickup at { $branch }, the first until { $date }.
}
patron-ready-past = { $count ->
    [one] One hold still set aside at { $branch }: its last pickup day was { $date }.
   *[other] { $count } holds still set aside at { $branch }: the first pickup day to pass was { $date }.
}
patron-ready-open = { $count ->
    [one] One hold ready for pickup at { $branch }.
   *[other] { $count } holds ready for pickup at { $branch }.
}
patron-ready-see = See the holds
patron-situation-clear = In good standing: nothing stops lending, renewing or placing holds.
patron-situation-why = Why?
patron-situation-stops-checkout = Stops checkouts
patron-situation-exception-checkout = Checkouts only through a desk exception
patron-situation-confirm-checkout = Checkouts ask to confirm
patron-situation-warns-checkout = Checkouts go through with a warning
patron-situation-stops-renewal = Stops renewals
patron-situation-stops-hold = Stops holds
patron-situation-pay = Receive a payment
situation-debt-warning = The patron owes { $amount }, below the limit.
situation-hold-debt = The patron owes { $amount }; the limit for holds placed at the desk is { $limit }.
situation-hold-limit = The patron has as many holds as allowed: { $limit }.
situation-source-hold-settings = Source: the library's hold settings ({ $setting }).
situation-next-cancel-hold = Next: cancel a hold, or wait until one is filled.
patron-suspended = Suspended until { $date }.
patron-suspended-late = Suspended until { $date }: { $late ->
    [one] 1 day late
   *[other] { $late } days late
}, { $days ->
    [one] 1 day of suspension
   *[other] { $days } days of suspension
} for { $period ->
    [one] each
   *[other] every { $period }
}.
suspension-since = Since { $date }.
suspension-origin-unknown = Its origin was not recorded.
suspension-origin-koha = It came from Koha, which does not say which rule made it.
suspension-origin-failed = The library chose to restrict a patron whose address is missing or wrong.
suspension-origin-sheet = It came from a patron spreadsheet.
suspension-late = An item due on { $due } came back on { $returned }, { $late ->
    [one] 1 day late.
   *[other] { $late } days late.
}
suspension-claimed = The patron claimed on { $date } that they had returned it, and the days after that do not count.
suspension-grace = { $grace ->
    [one] 1 day of grace does not count.
   *[other] { $grace } days of grace do not count.
}
suspension-rule = The circulation rule “{ $rule }”, { $value }, set for { $branch } · { $category } · { $policy }, decided it.
suspension-rule-gone = (no longer registered)
suspension-limited = The longest suspension, { $max ->
    [one] 1 day
   *[other] { $max } days
}, limited it.
suspension-added = It was counted from { $date }, the end of the suspension before it.
suspension-open-days = The days the library is closed do not count.
suspension-notice = Overdue notice { $level } restricted the patron, by the overdue rule set for { $branch } · { $category }.
patron-suspended-lifted = Suspended until the staff lift it.
patron-restricted-overdues = Restricted for overdue items until the staff lift it.
patron-restricted-failed-notice = Restricted because a notice did not reach the patron, until the staff lift it. Next: correct the e-mail address or the mobile number on the record, then lift it.
patron-restricted-staff = Restricted by the staff until { $date }.
patron-restricted-staff-lifted = Restricted by the staff until they lift it.
patron-restricted-type = Type: { $type }.
patron-restricted-reason = Reason: { $reason }
patron-restricted-placed-by = Placed by { $login } on { $date }.
patron-restricted-placed = Placed on { $date }.
patron-restricted-closing = Record closed with a discharge: no loans or holds until the closing is reversed.
restriction-error-reason = Write the reason: a restriction is placed or lifted with one.
restriction-error-long = The text is too long: write at most 500 characters.
restriction-error-ended = That day has already come, so the restriction would stop nothing. Choose a later day, or leave it empty until the staff lift it.
restriction-error-gone = That restriction is no longer there; reload the page.
restriction-error-closing = This restriction came with the closing of the record. To lift it, reverse the closing, on the Discharge page of the patron.
patron-methods-title = Payment methods from patrons
patron-methods-hint = What the desk chooses from when it receives a payment, such as cash, card or Pix. A method renamed or removed leaves the payments already received with the name they had. The methods vendors are paid by are a separate list, in Acquisitions.
patron-methods-empty = There are no methods yet. Payments are received without stating one.
patron-methods-total = { $count ->
    [one] { $count } method
   *[other] { $count } methods
}
patron-methods-name = Method
patron-methods-new = New method
patron-methods-add = Add
patron-methods-remove = Remove
patron-methods-saved = Payment methods saved.
patron-method-error-name = A payment method needs a name of 1 to 100 characters.
patron-method-error-taken = Another payment method has this name.
patron-method-error-unknown = That payment method no longer exists; reload the page.
restriction-type-error-unknown = That restriction type no longer exists; reload the page.
restriction-type-error-name = A restriction type needs a name of 1 to 100 characters.
restriction-type-error-taken = Another restriction type has this name.
restriction-lift = Lift
restriction-lifted = Restriction lifted.
restriction-error-none = The patron has no such restriction.
patron-messages-title = { $count ->
    [0] Messages
    [one] 1 open message
   *[other] { $count } open messages
}
patron-messages-earlier = { $count ->
    [one] Earlier messages: 1
   *[other] Earlier messages: { $count }
}
patron-messages-pages = Pages of earlier messages
patron-messages-page = Page { $page } of { $pages }
patron-message-new = New message
patron-message-for = Who reads it
patron-message-for-desk = For the desk
patron-message-for-patron = For the patron
patron-message-for-desk-hint = For the desk: whoever serves the patron next
patron-message-for-patron-hint = For the patron: shows on their catalog account
patron-message-text = Message
patron-message-keep = Keep message
patron-message-kept = Message kept.
patron-message-resolve = Resolved
patron-message-take-back = Take back
patron-message-ended = The message was ended and is under the earlier messages.
patron-message-unread = Not read yet
patron-message-no-password = Not read yet: the patron has no catalog password
patron-message-read-on = Read by the patron on { $date }
patron-message-ended-by = Ended by { $login } on { $date }
patron-message-ended-on = Ended on { $date }
restrictions-title = Restrictions
restrictions-place-link = Restrict this patron, or lift a restriction
restrictions-none = No restriction holds today.
restrictions-lift-on-record = A rule made it: lift it in the Situation of the record.
restrictions-lift-by-reversal = It came with the closing of the record: reverse the closing.
restrictions-lift-reason = Why it is lifted
restrictions-place-title = Restrict this patron
restrictions-hint = A restricted patron cannot borrow or place holds, and renews only if the library lets restricted patrons renew.
restrictions-type = Type
restrictions-type-none = No type
restrictions-reason = Reason, for the staff
restrictions-until = The day the patron may borrow again
restrictions-until-hint = Leave it empty to hold until the staff lift it.
restrictions-patron-text = Text for the patron
restrictions-patron-text-hint = Optional. The patron reads it in their account; they never see the reason.
restrictions-place = Restrict
restrictions-placed = Patron restricted.
restrictions-lifted = Restriction lifted.
restriction-types-title = Restriction types
restriction-types-hint = What the staff choose from when they restrict a patron. A type renamed or removed leaves the restrictions already placed with the name they had.
restriction-types-empty = There are no types yet. A restriction can be placed without one.
restriction-types-total = { $count ->
    [one] 1 type
   *[other] { $count } types
}
restriction-types-name = Type
restriction-types-new = New type
restriction-types-add = Add
restriction-types-remove = Remove
restriction-types-saved = Restriction types saved.
patron-owes = Owes { $amount }.
renew-done = Renewed until { $date }.
checkin-title = Return
checkin-hint = Scan each item; the desk stays the same until you change it.
checkin-done = Returned: { $barcode }.
checkin-done-dated = Returned: { $barcode }, on { $date } (read on { $read }).
checkin-done-lent-after-box = Returned: { $barcode }. It was lent after the return box's date, so it counts as returned now.
return-when = Return date
return-when-now = Now
return-when-box = Return box: { $date }
return-when-box-closed = Return box: no open day before today
return-when-given = Date given
return-when-date = Return date given
return-when-time = Time, if it matters; without one the whole day counts
return-when-on = Returns count on this date, and so do their fines.
return-when-key = Change the date returns count on: now, return box, date given
return-when-ended = { $barcode } was not returned. The return date was chosen on another day and ended at midnight. Choose it again, or read the code again to return it now.
return-when-no-date = { $barcode } was not returned. Give the return date, or choose “Now”.
return-when-no-open-day = { $barcode } was not returned. This branch's calendar has no open day before today, so the return box has no date. Give the date, or choose “Now”.
return-when-in-future = Not returned. The return date given, { $date }, is later than now. Give the day the item came back, or choose “Now”.
return-when-before-checkout = Not returned. This loan began on { $date }, after the return date given. Give a day on or after the checkout.
checkin-not-on-loan = { $barcode } was not on loan.
# The same Item read again at the desk moments after its return.
checkin-already-done = { $barcode } had already been returned at { $time }. Nothing was recorded again.
renewal-desk-title = Renewal
renewal-desk-hint = Scan each item on loan; it is renewed under the same rules as on the patron's record.
renewal-desk-renew = Renew
renewal-desk-done = Renewed: { $barcode }, until { $date }.
renewal-desk-refused = Not renewed: { $barcode }.
renewal-desk-not-on-loan = { $barcode } is not on loan.
renewal-desk-look-up = Look up the item
checkin-local-use = Recorded as in-house use.
checkin-overdue = It was overdue.
checkin-suspended = The patron is suspended until { $date }.
checkin-fined = Overdue fine: { $amount }.
transfer-title = Transfers
transfer-show = Show
transfer-to = Send to
transfer-send = Send
transfer-send-anyway = Send anyway
transfer-sent = { $barcode } is on its way to { $branch }.
transfer-returned-first = The loan ended first.
transfer-hold-found = A hold picked up at { $branch } wants this item; it was not sent.
transfer-hold-waiting = A hold here wants this item; it was not sent.
transfer-cancelled = The transfer was cancelled; the item stays where it left from.
transfer-incoming = On their way here
transfer-incoming-none = Nothing on its way here.
transfer-sent-on = Sent
transfer-from = From
transfer-item = Item
transfer-reason = Why
transfer-late = late
transfer-cancel = Cancel
transfer-reason-manual = Sent by hand
transfer-reason-return-to-home = Back to its home branch
transfer-reason-return-to-holding = Back to where it was
transfer-reason-reserve = For a hold
transfer-reason-cancel-reserve = A hold past its pickup day was cancelled
transfer-error-barcode = No item has this barcode.
transfer-error-branch = That branch does not exist.
transfer-error-same-branch = The item is already at that branch.
transfer-error-withdrawn = The item is withdrawn, so its loan cannot end.
transfer-error-none = That transfer is no longer open.
transfer-error-not-allowed = A transfer limit keeps items of this policy from going between these branches.
transfer-limits-title = Transfer limits
transfer-limits-hint = For each circulation policy, untick the branches its items may not travel between. With no limits, items go anywhere.
transfer-limits-policy = Circulation policy
transfer-limits-from-to = From / to
transfer-limits-saved = Transfer limits saved.
transfer-limits-no-policy = There is no circulation policy yet, and limits are set for each policy.
transfer-limits-link = Transfer limits
checkin-error-transfer-limit = A transfer limit keeps this item from going back from this branch; return it where it belongs.
checkin-error-returned-in-future = The return date given is later than now. Give the day the item came back, or leave the date empty for now.
checkin-error-returned-before-checkout = The return date given is before this loan began. Give a day on or after the checkout.
account-title = Account
account-choose = Choose to pay first
account-day = Day
account-description = What
account-amount = Amount
account-outstanding = Left
account-overdue = Overdue fine
account-lost = Lost item
account-processing = Lost item processing fee
account-payment = Payment
account-writeoff = Write-off
account-account = Account fee
account-account-renew = Account renewal fee
account-article-request = Article request fee
account-manual = Manual charge
account-new-card = New card fee
account-payout = Payout to the patron
account-rent = Rental fee
account-rent-daily = Daily rental fee
account-rent-daily-renew = Daily rental fee on renewal
account-rent-renew = Rental fee on renewal
account-reserve = Hold fee
account-reserve-expired = Hold waiting too long
account-void = Voided credit
account-cancellation = Cancellation
account-credit = Credit
account-discount = Discount
account-forgiven = Forgiven
account-lost-found = Lost item found refund
account-overpayment = Overpayment refund
account-processing-found = Processing fee refund
account-purchase = Purchase
account-compensation = Settled by compensation
account-refund = Refund
account-replacement = Settled by replacement
account-amount-to-pay = Amount
account-method = Payment method
account-method-none = Not stated
account-error-unknown-method = That payment method is no longer in the register, and nothing was recorded. Choose another one.
account-error-method-required = Nothing was recorded: state the method this payment is received in. The library requires it. { $source }
account-error-method-required-none = Nothing was recorded: the library requires the method of a payment, and the register of payment methods is empty. { $source } Whoever may change money and patron blocks adds a method in Administration, Payment methods from patrons.
account-error-nothing-received = Only a payment has a payment method, and nothing was recorded. Clear the method and try again.
account-pay = Pay
account-write-off = Write off
account-replace = Settle by replacement
account-compensate = Settle by compensation
account-hint = The lines chosen are paid first; without any, the oldest are.
account-paid = Paid { $amount }. The patron owes { $owed }.
account-written-off = Wrote off { $amount }. The patron owes { $owed }.
account-replaced = Settled { $amount } by replacement. The patron owes { $owed }.
account-compensated = Settled { $amount } by compensation. The patron owes { $owed }.
account-error-amount = Type the amount with up to two decimals, as in 2,50.
account-error-not-positive = The amount must be more than zero.
account-error-over-due = The amount is more than what is owed in the lines chosen.
account-error-unknown-line = One of the lines chosen owes nothing now; reload the record.
account-voided = { $what } (void)
account-void-action = Void
account-void-note = Note for a void
account-void-done = Voided { $amount }. The patron owes { $owed }.
account-error-already-void = That credit is void already; reload the record.
account-error-note-too-long = The note may have up to 1,000 characters.
account-error-not-voidable = Only a credit of this patron can be voided; reload the record.
account-receipt-action = Receipt
account-receipt-open = Open the receipt
account-none = No entry yet.
account-manual-charge-title = New manual charge
account-manual-credit-title = New manual credit
account-manual-charge-hint = Puts a debt on the account, as for a damaged cover or a lost key. To receive it, use the Account section afterwards.
account-manual-credit-hint = Puts an amount in the patron's favour. It pays nothing by itself: use the credits in the Account section.
account-manual-desk = Posted at
account-manual-reason = Reason
account-manual-reason-hint = The patron reads it in their own account.
account-manual-barcode = Barcode of the item, if it is about one
account-manual-charge-post = Post the charge
account-manual-credit-post = Post the credit
account-manual-charged = Charged { $amount }. The patron owes { $owed }.
account-manual-credited = Credited { $amount }. The patron owes { $owed }; the credit waits until it is used.
account-manual-error-reason = Type the reason; the patron reads it beside the entry.
account-manual-error-reason-long = The reason may have up to 500 characters.
account-manual-error-item = No item has this barcode. Check it, or leave the field empty.
account-use-credits = Use credits
account-use-credits-hint = The credits left pay the debts, oldest first.
account-credits-used = Credits paid { $amount }. The patron owes { $owed }.
account-error-no-credit = There is no credit left, or nothing is owed; reload the record.
account-discount-title = Discount on a charge
account-discount-action = Discount
account-discount-most = This charge owes { $most }; the discount may be up to that.
account-discount-none = This line owes nothing, so there is nothing to discount.
account-discount-post = Take the discount off
account-discounted = Discounted { $amount }. The patron owes { $owed }.
account-refund-title = Refund of a charge
account-refund-action = Refund
account-refund-most = Up to { $most } may be given back: what was paid of this charge, less what was refunded already.
account-refund-none = Nothing paid of this line is left to give back.
account-refund-to = Where the amount goes
account-refund-to-patron = Handed to the patron
account-refund-to-credit = Left as credit on the account
account-refund-post = Refund
account-refund-handed = Refunded { $amount }, handed to the patron. The patron owes { $owed }.
account-refund-credited = Refunded { $amount }, left on the account. The patron owes { $owed }.
account-reduce-error-charge = That line is not a charge of this patron that takes a discount or a refund; reload the record.
account-reduce-error-owed = The discount is more than the charge owes: { $most }.
account-reduce-error-given = The refund is more than may be given back: { $most }.
# The same payment form sent twice (reloading the page, two clicks): nothing is recorded again.
account-already-recorded = Already recorded: { $amount }, on { $day } at { $time }. Nothing was recorded again.
# A payment form that was already used, sent with another amount or another action.
account-form-used = This form had already recorded { $amount }, on { $day } at { $time }, so what you asked for now was not recorded. Check the account below and, if it is still needed, fill it in again.
account-error-form-used = This form had already been recorded; reload the record.
receipt-title = { $what } receipt
receipt-received = Received with thanks from { $name }
receipt-for = { $what } for { $name }
receipt-number = Receipt no.
receipt-method = Payment method: { $method }
receipt-cardnumber = Card number:
receipt-paid = Charges paid
receipt-available = Left to use
receipt-total = Total
receipt-owed = Still owed
receipt-void = Void
checkin-found = It was lost; it is found now.
checkin-not-returned = Not returned: { $barcode }.
checkin-withdrawn = This item is withdrawn from the collection.
checkin-kept-lost = It stays lost, and on loan if it was: the library chose to refuse the return of lost items.
checkin-send = Send it to { $branch }.
checkin-needs = It belongs at { $branch }: send it there.
checkin-arrived = Its transfer from { $branch } has arrived.
checkin-wrong-branch = It is in transit to { $branch }: send it there.
# The step that ends the line of a check-in (check-in.md, items 28 to 32).
checkin-next = Next step:
checkin-next-shelve = Put it back on the shelf at { $branch }.
checkin-next-look = Look at it before it goes back on the shelf; its status is “{ $status }”.
checkin-next-stays-lost = Keep it at the desk, take the lost status off the item, then return it.
checkin-next-set-aside = Set it aside for the hold.
checkin-next-keep-for-hold = Keep it apart for the hold, for whoever sets holds aside.
checkin-next-hold-shelf = Put it on the hold shelf.
checkin-next-unknown-barcode = Read it again. If the code is right, the item is not in the catalog yet.
checkin-next-withdrawn = Keep it at the desk; if it goes back to the collection, change its status first.
checkin-next-return-at = Return it at { $branch }.
circulation-busy = The system is busy. Try again.
pill-cardnumber = Card number
pill-to-patron = Open the patron who has it
pill-unknown-patron = No patron has this card number.
holds-title = { $count ->
    [0] Holds
    [one] 1 hold
   *[other] { $count } holds
}
holds-position = Place { $position } in the queue
holds-pickup = pick up at { $branch }
holds-cancel = Cancel
holds-cancel-reason = Reason for a cancellation
holds-cancel-no-reason = No reason
holds-reasons-link = Cancellation reasons
hold-reasons-title = Reasons for cancelling a hold
hold-reasons-hint = The desk may give one of these when it cancels a hold; the hold's history keeps the name it had then.
hold-reasons-name = Name
hold-reasons-new = New reason
hold-reasons-add = Add
hold-reasons-remove = Remove
hold-reasons-saved = Saved.
hold-reason-error-name = A reason needs a name of 1 to 100 characters.
hold-reason-error-taken = Another reason has this name.
hold-reason-error-unknown = That reason no longer exists; reload the page.
hold-history-title = Ended holds
hold-history-link = Ended holds
hold-history-back = Back to the patron
hold-history-hint = Holds this patron filled or that were cancelled, kept while the patron keeps a reading history. A cancelled hold keeps its reason as it was named then.
hold-history-none = No ended holds kept for this patron.
hold-history-more = Showing the latest { $shown } of { $total } ended holds.
hold-history-record = Record
hold-history-placed = Placed
hold-history-ended = Ended
hold-history-ending = Outcome
hold-history-reason = Reason
hold-history-filled = Filled
hold-history-cancelled = Cancelled
loan-counts-title = Loans today, in numbers
loan-counts-link-hint = How many Items the patron had, took, brought back and has now.
loan-counts-hint = What the patron had before today, took today, brought back today and has now. Every loan counts, even when the same Item goes out twice.
loan-counts-no-history = This patron keeps no reading history, so what they already returned today is in none of the counts. The number on loan now is right.
loan-counts-none = This patron has no loan now, and none returned today is kept with them.
loan-counts-before = On loan before today
loan-counts-lent = Lent today
loan-counts-returned = Returned today
loan-counts-now = On loan now
loan-counts-total = Total
loan-counts-no-name = None
trail-patron-title = History
trail-patron-hint = Everything recorded about this patron, newest first. Opening this page is recorded as an opening of the record.
trail-summary = { $total ->
    [one] 1 entry
   *[other] { $total } entries
}, page { $page } of { $pages }, newest first.
trail-pages = Pages of the History
trail-no-account = no staff account (OPAC, API or automatic run)
trail-blank = (blank)
trail-change = { $part }: { $was } → { $became }
trail-change-unshown = { $part } changed
trail-category-notices = Notices, taken from the new category
trail-additional-fields = Additional fields
trail-patron-gone = This patron's History is not shown.
trail-patron-gone-value = Patron number { $patron } was anonymized or does not exist.
trail-patron-gone-source = An anonymized patron's History would be a reading history without consent, so no screen shows it (data protection).
trail-patron-gone-next = Search for the patron again under Patrons.
trail-patrons-add = Enrolled
trail-patrons-add-dependent = Enrolled with a guarantor
trail-patrons-update = Record changed:
trail-patrons-update-whole = Record changed (no earlier record in the History to compare with)
trail-patrons-view = Record opened
trail-patrons-consult = Asked about through the AI assistant
trail-patrons-end-service = Service ended
trail-patrons-view-notices = Seen in the notice center
trail-patrons-reveal-cpf = ID number shown
trail-patrons-anonymize = Anonymized
trail-patrons-delete = Record deleted
trail-patrons-export = Data exported
trail-patrons-set-password = Password changed
trail-patrons-change-own-password = Password changed by the patron
trail-patrons-forget-own-history = Reading history forgotten by the patron
trail-patrons-set-reading-history = Reading history { $state ->
    [on] kept
   *[off] not kept
}
trail-patrons-set-due-notices = Due-date notices changed
trail-patrons-set-notice-language = Language of the messages changed
trail-patrons-set-auto-renew = Automatic renewal { $state ->
    [on] turned on
   *[off] turned off
}
trail-patrons-set-guarantor-view = What guarantors see changed
trail-patrons-set-guarantors = Guarantors changed
trail-patrons-self-register = Registered on the OPAC
trail-patrons-confirm-registration = Registration on the OPAC confirmed
trail-patrons-accept-registration = Registration on the OPAC accepted by staff
trail-patrons-start-password-recovery = Password recovery started
trail-patrons-recover-password = Password chosen through recovery
trail-patrons-withdraw-password-recovery = Password recovery withdrawn
trail-patrons-renew-enrolment = Enrolment renewed
trail-patrons-renew-own-enrolment = Enrolment renewed by the patron
trail-patrons-replace-card = Card replaced
trail-patrons-merge = Merged with another record
trail-patrons-ask-details = Change of details requested
trail-patrons-approve-details = Change of details approved
trail-patrons-deny-details = Change of details denied
trail-patrons-write-message = Message written
trail-patrons-close-message = Message ended
trail-patrons-read-message = Message read by the patron
trail-patrons-answer-policy = Privacy policy { $state ->
    [on] accepted by the patron
   *[off] not accepted by the patron
}
trail-patrons-close-account = Account closed, since the days to change their mind were over: the enrolment ended and the holds were cancelled
trail-patrons-ask-erasure = Erasure of data requested by the patron
trail-patrons-withdraw-erasure = Request to erase data withdrawn by the patron
trail-patrons-approve-erasure = Anonymized at the patron's request
trail-patrons-decline-erasure = Request to erase data declined
trail-patrons-open-batch = Batch of patrons opened
trail-patrons-change-batch = Changed in batch { $batch }:
trail-patrons-undo-batch = Batch { $batch } undone:
trail-circ-checkout = Lent { $barcode }
trail-chosen-due = with the due date { $date } asked for at the desk
trail-desk-exception = through a desk exception: { $reason }.
trail-desk-exception-note = through a desk exception: { $reason } ({ $note }).
trail-circ-undo-checkout = Checkout of { $barcode } undone
trail-undo-reason = because: { $reason }.
trail-undo-reason-note = because: { $reason } ({ $note }).
trail-circ-returned-at-checkout = Returned { $barcode }, when it was lent to someone else
trail-circ-checkin = Returned { $barcode }
trail-return-date-box = with the return box's date, { $date }.
trail-return-date-given = with the return date given at the desk, { $date }.
trail-return-date-terminal = with the return date the self-check terminal sent, { $date }.
trail-circ-renew = Renewed { $barcode }
trail-circ-rehearse-renewals = Renewal of the loans prepared, with nothing renewed yet
trail-circ-pay = Payment taken
trail-offline-checkout = Lent { $barcode } without the server on { $date }, recorded from the desk's file
trail-offline-return = Returned { $barcode } without the server on { $date }, recorded from the desk's file
trail-offline-payment = Payment of { $amount } taken without the server on { $date }, recorded from the desk's file
trail-offline-returned-at-checkout = Returned { $barcode }, when it was lent to someone else without the server
trail-circ-void = Credit voided
trail-circ-manual-charge = Manual charge posted
trail-circ-manual-credit = Manual credit posted
trail-circ-use-credits = Credits used to pay debts
trail-circ-discount = Discount on a charge
trail-circ-refund = Refund of a charge
trail-circ-place-hold = Hold placed on { $barcode }
trail-circ-cancel-hold = Hold cancelled
trail-circ-suspend-hold = Hold suspended or resumed
trail-circ-change-hold-pickup = Hold moved by the patron: now picked up at { $branch }
trail-circ-move-hold = The hold went from position { $from } to position { $to } of the queue. Reason: { $reason }
trail-circ-move-hold-other = Another hold of the title went from position { $from } to position { $to } and passed this one. Reason: { $reason }
trail-circ-lift-restriction = Restriction lifted
trail-circ-restrict = Restricted by the staff
trail-circ-lift-manual-restriction = Restriction by the staff lifted
trail-restricted-until = until { $date }.
trail-circ-mark-notice = A notice failed to go out
trail-circ-resend-notice = A notice put to go out again
trail-serial-alerts-change = New-issue alerts changed
trail-a-patron = a patron
trail-item-link = History
trail-item-back = Back to the Item
trail-item-hint = Everything recorded about this Item, newest first. A line names the patron only for staff who may see patrons, and only a patron who keeps a reading history.
trail-item-gone = Item number { $item }, which no longer exists
trail-item-status = { $status }: { $was } → { $became }
trail-item-circ-checkout = Lent to { $patron }
trail-item-circ-undo-checkout = Checkout to { $patron } undone
trail-item-circ-checkin = Returned
trail-item-circ-renew = Renewed
trail-item-circ-place-hold = Hold placed by { $patron }
trail-item-inventory-read = Read at the shelf, in an inventory session
trail-circ-set-hold-aside = Set aside for a hold
trail-circ-expire-holds = Set aside by itself, when the hold before it ended
trail-circ-transfer = Sent to another branch
trail-catalog-add-item = Item added
trail-catalog-save-items = Changed in the Items grid
trail-catalog-change-item-list = Changed in a list of barcodes
trail-catalog-move-item = Moved to another record
trail-catalog-delete-items = Item deleted
trail-catalog-delete-block = Deleted with its record
trail-catalog-restore = Restored from the bin
trail-catalog-restore-deletion = Restored from the bin with everything deleted together
trail-catalog-purge-deletion = Deleted for good from the bin
trail-catalog-undo-save = Undid a change
trail-catalog-merge-instances = Merged with another record
trail-catalog-undo-merge = Undid a merge of records
trail-catalog-open-batch = Opened a batch of records
trail-catalog-change-batch = Changed in a batch
trail-catalog-apply-call-batch = Call number changed in batch { $batch }
trail-catalog-undo-call-batch = Batch { $batch } undone: the call number it had before is back
trail-catalog-keep-call-numbers = { $state ->
    [on] Marked the call number as chosen by the library
   *[off] Took away the mark of a call number chosen by the library
}
trail-catalog-spine-labels-replaced = Said that the new spine label is on the book
trail-catalog-spine-labels-set-aside = Left the spine label for later
trail-catalog-spine-labels-wait = Put the spine label back among the ones to replace
trail-catalog-undo-import = Left when an import was undone, or went back to what it was before it
trail-catalog-tell-records-apart = Marked as not the same record, or listed again
trail-acquisitions-receive-order-line = Received from an order
trail-hold-about = Hold number { $number } of { $patron }
trail-line-about = Account line number { $number } of { $patron }
trail-part-hint = Everything recorded about it, newest first. Opening this page is recorded as an opening of the patron's record. Charges a periodic run made, such as overdue fines, are not listed: the run does not record each line.
trail-paid-payment = Paid { $amount }
trail-paid-writeoff = Written off { $amount }
trail-paid-replacement = Settled by replacement, { $amount }
trail-paid-compensation = Settled by compensation, { $amount }
trail-entity-hint = Everything recorded about it, newest first.
trail-yes = yes
trail-no = no
trail-heading-set = Heading set to { $became }
trail-heading-changed = Heading changed: { $was } → { $became }
trail-search-terms = Search-only terms: { $values }
trail-search-terms-none = Search-only terms removed
trail-identifiers = Identifiers in other databases: { $values }
trail-identifiers-none = Identifiers in other databases removed
trail-agent-about = Name authority { $name }
trail-agent-gone = Name authority number { $number }, deleted or merged into another
trail-subject-about = Subject authority { $name }
trail-subject-gone = Subject authority number { $number }, deleted or merged into another
trail-catalog-back = Back to the catalog
trail-catalog-unlink-authority = Unlinked from records
trail-catalog-name-in-work = Name corrected in one Work only
trail-catalog-merge-authorities = Merged with another authority
trail-catalog-undo-authority-merge = Undid a merge of authorities
trail-catalog-mark-distinct-authorities = Marked as not a duplicate
trail-catalog-delete-authorities = Deleted
trail-catalog-link-to-authority-records = Linked to authority records
trail-vendor-about = Vendor { $name }
trail-vendor-gone = Vendor number { $number }, deleted
trail-vendor-back = Back to the vendor
trail-part-vendor-name = Name
trail-part-vendor-active = Active
trail-part-vendor-notes = Notes for staff
trail-part-vendor-contacts = Contacts
trail-part-vendor-purchasing = Address, ordering and invoicing details
trail-donor-about = Donor { $name }
trail-donor-gone = Donor number { $number }, deleted
trail-donor-back = Back to the donor
trail-gift-entry-about = Gift or exchange { $name }
trail-gift-entry-gone = Gift or exchange number { $number }, deleted
trail-gift-entry-back = Back to the gift or exchange
trail-gifts-add-donor = Donor registered
trail-gifts-edit-donor = Donor changed
trail-gifts-erase-donor = Data of the donor erased
trail-gifts-delete-donor = Donor deleted
trail-gifts-create = Gift or exchange registered
trail-gifts-edit = Gift or exchange changed
trail-gifts-delete = Gift or exchange deleted
trail-gifts-add-title = Title added
trail-gifts-edit-title = Title changed
trail-gifts-remove-title = Title taken out
trail-gifts-refuse = Title refused
trail-gifts-accept = Title accepted
trail-gifts-reopen = Title put back to wait
trail-acquisitions-add-vendor = Vendor added
trail-acquisitions-edit-vendor = Vendor changed:
trail-acquisitions-edit-vendor-whole = Vendor changed (no earlier record in the History to compare with)
trail-acquisitions-delete-vendor = Vendor deleted
trail-acquisitions-add-contract = Contract added
trail-acquisitions-add-basket = Basket opened
trail-acquisitions-add-basket-group = Basket group made
trail-acquisitions-add-invoice = Invoice added
trail-acquisitions-claim-order-lines = Late order lines claimed
trail-serial-issues-claim = Late serial issues claimed
trail-changes-link = History of changes
trail-subscription-about = Subscription to { $name }
trail-subscription-gone = Subscription number { $number }, deleted
trail-subscription-back = Back to the subscription
trail-basket-about = Basket { $name }
trail-basket-gone = Basket number { $number }, deleted
trail-basket-back = Back to the basket
trail-order-line-about = Order line { $number }: { $name }
trail-order-line-gone = Order line number { $number }, deleted
trail-order-line-back = Back to the order line
trail-invoice-about = Invoice { $name }
trail-invoice-gone = Invoice number { $number }, deleted
trail-invoice-back = Back to the invoice
trail-fund-about = Fund { $name }
trail-fund-gone = Fund number { $number }, deleted
trail-fund-back = Back to the budgets
trail-budget-about = Budget { $name }
trail-budget-gone = Budget number { $number }, deleted
trail-budget-back = Back to the budget
trail-profiles-back = Back to the staff profiles
trail-staff-account-about = Staff account { $name }
trail-staff-account-gone = Staff account number { $number }
trail-staff-account-back = Back to the staff account
trail-staff-profile-about = Staff profile { $name }
trail-staff-profile-gone = Staff profile number { $number }, deleted
trail-registries-back = Back to the branches and policies
trail-branch-about = Branch { $name }
trail-branch-gone = Branch number { $number }, deleted
trail-branch-number = branch number { $number }
trail-policy-about = Circulation policy { $name }
trail-policy-gone = Circulation policy number { $number }, deleted
trail-staff-create = Account created
trail-staff-sign-in-refused = Sign-in refused
trail-staff-signed-in = Signed in
trail-staff-save-profile = Profile saved
trail-staff-remove-profile = Profile deleted
trail-staff-give-profile = Profile given to an account
trail-staff-open-account = Account opened with a profile
trail-staff-set-password = Password set by a manager
trail-staff-set-active = { $state ->
    [on] Account reactivated
   *[off] Account deactivated
}
trail-staff-report-branch-granted = { $login } now sees the loan reports of { $branch }
trail-staff-report-branch-revoked = { $login } no longer sees the loan reports of { $branch }
trail-staff-navigation = Own navigation changed
trail-staff-preferences = Own preferences changed
trail-staff-list-view = Own columns and order of a list changed
trail-staff-active-branch = Active branch changed to { $branch }
trail-staff-set-reach = Permissions limited to these branches: { $branches }
trail-staff-set-reach-everywhere = Permissions hold at every branch
trail-reports-category = Report category updated
trail-reports-share = Report sharing updated
trail-reports-favorite = Report favorite updated
trail-reports-pin = Reports on the page of library numbers changed
trail-reports-run = Report response prepared
trail-reports-run-patrons = Opened { $report } with patron data: { $fields }
trail-reports-run-patrons-file = Downloaded { $report } with patron data: { $fields }
trail-reports-run-patrons-sent = Sent { $report } to “{ $tool }” with patron data: { $fields }
trail-reports-run-own = report { $number }
trail-reports-run-received = a report shared by a colleague
trail-reports-run-unsaved = a report not saved yet
trail-reports-save = Report saved
trail-reports-give = Given to the institution as "{ $name }"
trail-reports-shelve = Put in another group
trail-reports-remove = Deleted for everyone: "{ $name }"
trail-reports-group = Group of reports changed
trail-reports-keep = Kept a result of report { $name }
trail-reports-keep-patrons = Kept a result of { $report } with patron data: { $fields }
trail-reports-delete-result = Deleted a kept result of report { $name }
trail-reports-address = Report answers by address
trail-reports-address-off = Report no longer answers by address
trail-reports-public = Report made public by address
trail-reports-public-off = Report no longer public by address
trail-reports-new-key = Created the report key "{ $name }"
trail-reports-delete-key = Deleted the report key "{ $name }"
trail-reports-schedule = Created the schedule "{ $name }"
trail-reports-change-schedule = Changed the schedule "{ $name }"
trail-reports-pause-schedule = Paused a schedule
trail-reports-resume-schedule = Resumed a schedule
trail-reports-delete-schedule = Deleted a schedule
trail-reports-scheduled-run = The server ran a report on its schedule
trail-report-about = History of the report "{ $name }"
trail-report-gone = History of report { $number }, which was deleted
trail-report-back = Back to the report
trail-catalog-create-branch = Branch added: { $name }
trail-catalog-create-policy = Circulation policy added: { $name }
trail-catalog-change-registry-create = Added: { $name }
trail-catalog-change-registry-rename = Renamed to { $name }
trail-catalog-change-registry-delete = Deleted
trail-catalog-change-registry-contact = Contact details changed
trail-catalog-change-registry-prefix = Barcode prefix set
trail-catalog-change-registry-no-prefix = Barcode prefix removed
trail-catalog-change-registry-new-item-place = Location of new items set
trail-catalog-change-registry-no-new-item-place = Location of new items removed
trail-circ-set-rules = Circulation rules changed
trail-circ-set-starting-rules = Starting rule of the new library written by the installation
trail-circ-change-calendar = Calendar changed
trail-circ-set-transfer-limits = Transfer limits changed
trail-circ-set-loss-charge = Charge for lost Items changed
trail-circ-change-desk-status = Status at the desk changed
trail-circ-change-shelf-rule = Location at the desk changed
trail-circ-change-no-renewal = List of what is not renewed changed
trail-circ-set-overdue-notice-rules = Overdue notice rules changed
trail-categories-back = Back to the patron categories
trail-category-about = Patron category { $name }
trail-category-gone = Patron category number { $number }, deleted
trail-rules-about = Circulation rules
trail-rules-back = Back to the circulation rules
trail-catalog-settings-about = Catalog settings
trail-catalog-settings-back = Back to the catalog settings
trail-harvest-sets-about = Harvest by other catalogs
trail-harvest-sets-added = Set “{ $name }” ({ $spec }) added, with the search { $search }
trail-harvest-sets-changed = Set “{ $name }” ({ $spec }) saved, with the search { $search }
trail-harvest-sets-deleted = Set “{ $name }” deleted
trail-opac-rules-about = What the public does not see
trail-opac-rules-back = Back to the rules
trail-opac-rules-save = { $count ->
        [0] Rules saved: nothing is hidden by rule.
        [one] Rules saved: { $count } rule.
       *[other] Rules saved: { $count } rules.
    }
trail-opac-rules-emptied-leave = A record left without items leaves the OPAC.
trail-opac-rules-emptied-stay = A record left without items stays in the OPAC.
trail-opac-rules-exempt = { $count ->
        [one] Patrons of one category see what they hide.
       *[other] Patrons of { $count } categories see what they hide.
    }
trail-quality-rules-about = What the library expects of a record
trail-quality-rules-save = { $count ->
        [0] Rules saved: nothing is expected of a record.
        [one] Rules saved: every record is expected to have { $count } property.
       *[other] Rules saved: every record is expected to have { $count } properties.
    }
trail-choices-about = Policy choices
trail-choices-back = Back to the policy choices
trail-appearance-about = Appearance of the portal
trail-appearance-back = Back to the appearance
trail-patrons-create-category = Category added: { $name }
trail-patrons-update-category = Category saved: { $name }
trail-patrons-delete-category = Category deleted
trail-patrons-set-category-guarantee = Guarantor rules changed
trail-patrons-set-category-long-overdue = Whether overdue Items are declared lost by themselves changed
trail-patrons-set-category-shelf-pickup = Whether these patrons pick holds up where the title is on the shelf changed
trail-patrons-set-category-expiry-notice = Whether everyone is told that the enrolment is about to end changed
trail-patrons-set-category-ages = Ages of the category changed
trail-patrons-set-category-self-renewal = Renewal by the patron changed
trail-circ-set-due-notices = Due date notices changed
trail-catalog-settings-profile = Call number profile changed
trail-catalog-settings-save = Catalog settings saved
trail-catalog-settings-choose = Choice saved: { $choices }
trail-author-table-publish = Author table section published
trail-author-table-rollback = Author table section rolled back to an earlier version
trail-circulation-settings-save = Choice saved: { $choices }
trail-circulation-settings-reset = Choice back to the default: { $choices }
trail-circulation-settings-migrate-koha = Choices brought from Koha: { $choices }
trail-circulation-settings-take-file = Choices brought from the server's file: { $choices }
trail-circulation-settings-add-exception-reason = Desk exception reason added: { $name }
trail-circulation-settings-rename-exception-reason = Desk exception reason renamed: { $name }
trail-circulation-settings-retire-exception-reason = Desk exception reason retired: { $name }
trail-appearance-save = Appearance saved
trail-appearance-logo = Logo replaced
trail-appearance-remove-logo = Logo deleted
trail-appearance-background = OPAC background chosen
trail-appearance-background-image = OPAC background image replaced
trail-appearance-remove-background-image = OPAC background image deleted
trail-appearance-icon = Browser icon replaced
trail-appearance-remove-icon = Browser icon deleted
trail-appearance-carousel = Carousel changed
trail-appearance-languages = OPAC languages changed
trail-appearance-forms = Form of dates, times and amounts changed
trail-appearance-discovery = What search engines are told changed
trail-subscriptions-create = Subscription created
trail-subscriptions-edit = Subscription changed
trail-subscriptions-edit-history = Subscription history changed
trail-subscriptions-renew = Subscription renewed
trail-subscriptions-renew-batch = Subscription renewed together with others, in a batch
trail-subscriptions-change-batch = Subscription changed together with others, in a batch
trail-subscriptions-undo-batch = Batch { $batch } undone
trail-subscriptions-close = Subscription closed
trail-subscriptions-reopen = Subscription reopened
trail-subscriptions-delete = Subscription deleted
trail-serial-issues-add = Issue added
trail-serial-issues-change = Issue changed
trail-serial-issues-delete = Issue deleted
trail-serial-issues-generate = Next issues expected
trail-serial-issues-mark-late = Issues marked late
trail-routing-lists-change = Routing list changed
trail-routing-lists-place-holds = Holds placed for the routing list
trail-acquisitions-edit-basket = Basket changed
trail-acquisitions-set-basket-users = Basket managers changed
trail-acquisitions-close-basket = Basket closed
trail-acquisitions-reopen-basket = Basket reopened
trail-acquisitions-delete-basket = Basket deleted
trail-acquisitions-mail-basket-order = Order sent by e-mail
trail-acquisitions-attach-document = Document attached
trail-acquisitions-detach-document = Document deleted
trail-acquisitions-add-field = Field of purchases created
trail-acquisitions-edit-field = Field of purchases changed
trail-acquisitions-delete-field = Field of purchases deleted
trail-acquisitions-fill-fields = Fields of the library filled
trail-acquisitions-migrate-koha-fields = Fields of purchases brought from Koha
trail-acquisitions-edit-basket-group = Basket group changed
trail-acquisitions-close-basket-group = Basket group closed
trail-acquisitions-reopen-basket-group = Basket group reopened
trail-acquisitions-delete-basket-group = Basket group deleted
trail-acquisitions-add-order-line = Order line added
trail-acquisitions-add-order-line-and-record = Order line added with a new record
trail-acquisitions-edit-order-line = Order line changed
trail-acquisitions-remove-order-line = Order line deleted
trail-acquisitions-cancel-order-line = Order line cancelled
trail-acquisitions-transfer-order-line = Order line moved to another basket
trail-acquisitions-duplicate-order-lines = Order lines copied
trail-acquisitions-move-order-lines = Order lines moved to another budget
trail-acquisitions-change-delivery-date = Expected delivery changed
trail-acquisitions-undo-receipt = Receipt undone
trail-acquisitions-edit-invoice = Invoice changed
trail-acquisitions-close-invoice = Invoice closed
trail-acquisitions-reopen-invoice = Invoice reopened
trail-acquisitions-delete-invoice = Invoice deleted
trail-acquisitions-merge-invoices = Invoices merged
trail-acquisitions-change-invoice-adjustment = Adjustment added
trail-acquisitions-add-budget = Budget added
trail-acquisitions-edit-budget = Budget changed
trail-acquisitions-copy-budget = Budget copied
trail-acquisitions-delete-budget = Budget deleted
trail-acquisitions-add-fund = Fund added
trail-acquisitions-edit-fund = Fund changed
trail-acquisitions-delete-fund = Fund deleted
holds-suspended = Suspended, place { $position } in the queue
holds-suspended-until = Suspended until { $date }, place { $position } in the queue
holds-suspend = Suspend
holds-suspend-until = Until (optional)
holds-resume = Resume
hold-suspension-changed = Hold updated.
hold-error-suspend-set-aside = The item is already set aside for this hold, so it cannot be suspended.
holds-place-title = Place a hold
holds-level-record = Any item of the record
holds-level-item = This item
holds-pickup-label = Pick up at
holds-pickup-item-home = The home branch of the Item
holds-pickup-item-holding = The branch where the Item is
holds-first-day = First day it is wanted (optional)
holds-first-day-required = First day it is wanted
holds-last-day = Last day it is still wanted (optional)
holds-last-day-required = Last day it is still wanted
holds-note = Note (optional)
holds-note-of = Note: { $note }
holds-starts = from { $date }
holds-ends = until { $date }
holds-place = Place hold
title-holds = Place holds on titles
title-holds-back = Back to the catalog
title-holds-none = Select the titles in the catalog or in a library list, and choose “Place holds on the selected”.
title-holds-titles = Titles
title-holds-patron = Patron
title-holds-patron-hint = Card number, ID number or name.
title-holds-for = Who are the holds for?
title-holds-place = Place the holds
title-holds-selection = Place holds on the selected
title-holds-one = Place hold
title-holds-one-label = Place a hold on this instance for a patron
title-holds-record = Open the patron’s record, with the holds
title-holds-placed = { $count ->
    [one] { $count } hold placed.
   *[other] { $count } holds placed.
}
title-holds-some = { $count ->
    [0] No hold was placed. See why beside each title.
    [one] { $count } hold placed. The titles below were left out; see why beside each one.
   *[other] { $count } holds placed. The titles below were left out; see why beside each one.
}
title-holds-pick = Choose which patron the holds are for.
title-holds-patron-missing = Type the patron’s card number or name.
title-holds-patron-unknown = No patron was found with these words. Check them, or search on the Patrons page.
title-holds-no-item = This title has no item with a barcode, so there is nothing to hold.
title-holds-one-at-a-time = The library chose to place holds on one title at a time, under “Holds” in Policy choices. Open each title and place its hold there.
title-holds-too-many = Select at most { $most } titles at a time.
hold-placed = Hold placed, place { $position } in the queue.
hold-cancelled = Hold cancelled.
checkin-hold-cancelled-on-request = The hold that waited for this Item was cancelled, as its patron had asked.
checkin-hold-reserved = It fills a hold to pick up at { $branch }.
checkin-hold-in-transit = It was sent for a hold to pick up at { $branch }.
checkin-hold-waiting = It is already waiting here for its hold.
checkin-hold-note = Note of the hold: { $note }
checkin-hold-set-aside = Set aside for the hold
hold-set-aside-done = It is set aside for the hold.
hold-set-aside-waiting = Put it on the hold shelf; it waits until { $date }.
hold-set-aside-transit = Send it to { $branch } for the hold.
hold-error-wrong-item = This item cannot fill this hold.
hold-error-item-on-loan = This item was lent in the meantime, so the hold was not set aside and keeps its place in the queue. The next return of the item offers the hold again.
holds-waiting = Waiting until { $date }
holds-asked-to-cancel = the patron asked to cancel; check the Item in to end the hold
holds-in-transit = In transit to the pickup branch
hold-error-unknown-branch = No such pickup branch.
hold-error-unknown-hold = This patron has no such hold.
hold-error-pickup = The item cannot be picked up at this branch.
hold-error-restricted = The patron is suspended and cannot place holds.
hold-error-expired = The enrolment has ended, and the library takes no hold from the patron on their own.
hold-error-debt = The patron owes more than the limit for holds.
hold-error-hold-limit = The patron has as many holds as allowed.
hold-error-item-already = The patron already has a hold on this item.
hold-error-not-allowed = The circulation rules allow no holds here.
hold-error-record-limit = The patron has as many holds on this record as allowed.
hold-error-day-limit = The patron placed as many holds today as allowed.
hold-error-too-many = The patron has as many holds as the rules allow.
hold-error-not-reservable = This item cannot be held.
hold-error-other-branch = Only patrons of the item's branch may hold it.
hold-error-transfer-limit = The item may not travel to that pickup library.
hold-error-out-of-circulation = This item is lost, withdrawn or not for loan, so it cannot be held. Choose another item, or any item of the record.
hold-error-damaged = This item is damaged, and the library takes no hold on damaged items (Administration, Holds). Choose another item, or change its status when it is repaired.
hold-error-already-lent = The patron already has this title on loan, and the library takes no hold on it then (Administration, Holds). Renew the loan, or place the hold after the return.
hold-error-on-shelf = This item is on the shelf, and the rule “Holds on items on the shelf” here is “If any unavailable” (0, also its value when no rule is set): only an item on loan or set aside can be held. Lend the item now, or change the rule under Administration, Circulation rules.
hold-error-other-on-shelf = An item of this record is on the shelf, and the rule “Holds on items on the shelf” here is “If all unavailable” (2): holds wait until every item is out. Lend the item on the shelf now, or change the rule under Administration, Circulation rules.
hold-error-item-choice-not-allowed = The rule “Item-level holds in the OPAC” here is “N”: the patron holds the next item available only. Hold the record, or change the rule under Administration, Circulation rules.
hold-error-item-choice-required = The rule “Item-level holds in the OPAC” here is “F”: the patron must choose the item. Hold one item, or change the rule under Administration, Circulation rules.
hold-error-set-aside = The item is set aside for the patron; only the desk can cancel it now.
hold-error-not-set-aside = The hold is in the queue, not waiting for pickup, so it can be cancelled at once.

## Overdue notices by e-mail (docs/specs/circulation/notices.md)

notice-overdue-subject-1 = Overdue items at { $library }
notice-overdue-subject-2 = Second notice: overdue items at { $library }
notice-overdue-subject-3 = Last notice: overdue items at { $library }
notice-overdue-body =
    Dear { $name },

    According to our records, these items borrowed from { $library } are overdue:

    { $items }

    Please return or renew them as soon as possible.

    { $library }
notice-overdue-item = - { $title } ({ $barcode }), due { $date }
notice-hold-subject = Your hold is waiting at { $library }
notice-hold-body =
    Dear { $name },

    The item you asked for is waiting for you at { $library }:

    { $items }

    You can pick it up until { $date }.

    { $library }
notice-hold-item = - { $title } ({ $barcode })
notice-overdue-report-subject = Overdue notices to print at { $library }: { $count }
notice-overdue-report-body =
    { $count ->
        [one] 1 overdue notice of today is for a patron without an e-mail address, and waits to be printed.
       *[other] { $count } overdue notices of today are for patrons without an e-mail address, and wait to be printed.
    }

    To print: Circulation, Printed notices, at { $library }. The patrons are named there, and not in this message.
notice-items-left-out = { $count ->
    [one] - and 1 more item that does not fit on this form. Ask the library for the full list.
   *[other] - and { $count } more items that do not fit on this form. Ask the library for the full list.
}
notice-hold-placed-subject = Your hold at { $library } is confirmed
notice-hold-placed-body =
    Dear { $name },

    We received your hold for this title:

    { $title }

    We will tell you when it is ready for pickup at { $library }.

    { $library }
notice-hold-to-library-subject = New hold: { $title }
notice-hold-to-library-body =
    A hold was placed.

    Title: { $title }
    Patron: { $name }, card { $card }
    Pickup at: { $pickup }
notice-hold-cancelled-subject = Your hold at { $library } was cancelled
notice-hold-cancelled-body =
    Dear { $name },

    We cancelled your hold for this title:

    { $title }

    Reason: { $reason }

    { $library }
notice-hold-reminder-subject = Your hold still waits at { $library } until { $date }
notice-hold-reminder-body =
    Dear { $name },

    These holds are still waiting for you at { $library }, until { $date }:

    { $items }

    After that day they may go to another patron. If you do not need them any more, please tell the library.

    { $library }
notice-welcome-subject = Welcome to { $library }
notice-welcome-body =
    Dear { $name },

    You are now a patron of { $library }. Your card number is { $card }.

    If you have any question about your account, please contact the library.

    { $library }
notice-password-subject = The password of your account at { $library } changed
notice-password-body =
    Dear { $name },

    The password of your account at { $library } has been changed.

    If you did not change it or ask for the change, please contact the library.

    { $library }
notice-payment-subject = Your payment at { $library }
notice-payment-body =
    Dear { $name },

    We received your payment of { $amount }. It went to:

    { $lines }

    { $library }
notice-writeoff-subject = Charges written off at { $library }
notice-writeoff-body =
    Dear { $name },

    { $library } wrote off { $amount } of what you owed. It went to:

    { $lines }

    { $library }
notice-payment-line = - { $what }: { $paid } paid, { $remaining } left
notice-expiry-subject = Your enrolment at { $library } is about to end
notice-expiry-body =
    Dear { $name },

    Your enrolment at { $library } ends on { $date }.

    Come to the library to renew it and keep borrowing.

    { $library }
notice-enrolment-renewed-subject = Your enrolment at { $library } was renewed
notice-enrolment-renewed-body =
    Dear { $name },

    You renewed your enrolment at { $library }. It is now valid until { $date }.

    If you did not ask for this, please contact the library.

    { $library }
notice-advance-subject = Items due soon at { $library }
notice-advance-body =
    Dear { $name },

    These items borrowed from { $library } are due soon:

    { $items }

    Please return or renew them by then.

    { $library }
notice-due-subject = Items due today at { $library }
notice-due-body =
    Dear { $name },

    These items borrowed from { $library } are due today:

    { $items }

    Please return or renew them today.

    { $library }
notice-due-item = - { $title } ({ $barcode }), due { $date }
notice-renewal-subject = Automatic renewal at { $library }
notice-renewal-body =
    Dear { $name },

    { $library } tried to renew these loans for you:

    { $items }

    { $library }
notice-renewed-subject = Items renewed at { $library }
notice-renewed-body =
    Dear { $name },

    These items were renewed:

    { $items }

    { $library }
notice-checkout-subject = Items checked out at { $library }
notice-checkout-body =
    Dear { $name },

    You checked out these items at { $library }:

    { $items }

    Thank you for your visit.

    { $library }
notice-checkin-subject = Items returned at { $library }
notice-checkin-body =
    Dear { $name },

    These items were returned at { $library }:

    { $items }

    Thank you.

    { $library }
notice-claim-issue = { $title } (ISSN { $issn }): { $number }, expected on { $date }
notice-claim-issue-no-issn = { $title }: { $number }, expected on { $date }
notice-claim-no-date = no date
notice-renewal-renewed = - { $title } ({ $barcode }), renewed until { $date }
notice-renewal-last = - { $title } ({ $barcode }), renewed until { $date }. This was the last automatic renewal.
notice-renewal-refused = - { $title } ({ $barcode }), due { $date }, not renewed: { $reason }
notice-renewal-on-site = it is an on-site loan.
notice-renewal-left-out = the library does not renew items like this one.
notice-renewal-too-late = it is past the time allowed for automatic renewal.
notice-renewal-too-soon = it is too soon to renew it.
notice-renewal-too-many = you have reached the maximum number of renewals.
notice-renewal-restricted = your registration is suspended.
notice-renewal-expired = your enrolment has ended.
notice-renewal-overdue = you have overdue items.
notice-renewal-owing = you owe more than the library allows.
notice-renewal-on-hold = another patron has a hold on it.
notice-mobile-overdue = { $library }: overdue items: { $items }.
notice-mobile-hold = { $library }: your hold { $items } is waiting for you until { $date }.
notice-mobile-hold-reminder = { $library }: your hold { $items } still waits for you, until { $date }.
notice-mobile-expiry = { $library }: your enrolment ends on { $date }. Renew it to keep borrowing.
notice-mobile-enrolment-renewed = { $library }: your enrolment was renewed. It is valid until { $date }.
notice-mobile-advance = { $library }: due soon: { $items }.
notice-mobile-due = { $library }: due today: { $items }.
notice-mobile-renewal = { $library }: automatic renewal: { $items }.
notice-mobile-checkout = { $library }: you borrowed { $items }. Thank you for your visit!
notice-mobile-renewed = { $library }: renewed { $items }.
notice-mobile-checkin = { $library }: you returned { $items }. Thank you!
notice-mobile-item-due = { $title } (due { $date })
notice-mobile-not-renewed = { $title } (not renewed)
notice-suggestion-body =
    Dear { $name },

    You suggested that the library acquire:

    { $title }
    Author: { $author }

    { $decision }

    { $library }
notice-suggestion-accepted-subject = Your purchase suggestion was accepted
notice-suggestion-accepted-body = The library accepted your suggestion. It will be ordered as soon as possible, and you will hear from us again when it is ordered and when it arrives.
notice-suggestion-rejected-subject = Your purchase suggestion was declined
notice-suggestion-rejected-body =
    The library decided not to acquire it this time.

    Reason: { $reason }
notice-suggestion-ordered-subject = Your purchase suggestion was ordered
notice-suggestion-ordered-body = The library ordered it. You will hear from us again when it is ready for loan. { $hold }
notice-suggestion-available-subject = Your purchase suggestion is available
notice-suggestion-available-body = It is now part of the collection and ready for loan. { $hold }
notice-suggestion-no-author = not given
notice-suggestion-no-reason = not given
notice-suggestion-hold-offered = To keep it for you, place a hold in your account, under Purchase suggestions.
notice-suggestion-hold-placed = You already have a hold on it, and we will tell you when it is waiting for you.
notice-claim-subject = Claim of serial issues not received
notice-claim-body =
    To { $vendor },

    We have not received the issues below. Please send them, or tell us when they will be sent.

    { $issues }

    Thank you.
notice-order-subject = Order { $basket }
notice-order-body =
    To { $vendor },

    Please order for the library:

    { $lines }

    Thank you.
notice-order-line = { $title }: { $quantity } × { $price } { $currency }
notice-order-line-no-currency = { $title }: { $quantity } × { $price }
notice-order-claim-subject = Item not received
notice-order-claim-body =
    To { $vendor },

    We have not received the items below. Please send them, or tell us when they will be sent.

    { $lines }

    Thank you.
notice-order-claim-line = { $title }: basket { $basket }, closed on { $closed }; { $remaining } of { $quantity } copies not received; { $price } each.
notice-order-claim-line-isbn = { $title } (ISBN { $isbn }): basket { $basket }, closed on { $closed }; { $remaining } of { $quantity } copies not received; { $price } each.
notice-order-claim-price = { $price } { $currency }
notice-mobile-suggestion-accepted = { $library }: your suggestion { $title } was accepted.
notice-mobile-suggestion-rejected = { $library }: your suggestion { $title } was declined. Reason: { $reason }
notice-mobile-suggestion-ordered = { $library }: your suggestion { $title } was ordered. { $hold }
notice-mobile-suggestion-available = { $library }: your suggestion { $title } is available for loan. { $hold }
notice-mobile-serial-alert = { $library }: new issue of { $title }: { $issue }, at { $branch }.
notice-serial-alert-subject = New issue available: { $title }
notice-serial-alert-body =
    Dear { $name },

    A new issue of a periodical you asked to be told about has arrived:

    { $title }
    Issue: { $issue }
    Published: { $published }
    Where: { $branch }

    { $library }
notice-serial-alert-no-date = not given
due-notices-title = Notices about loans
due-notices-hint = E-mails about loans and holds: loans due soon or today, the result of automatic renewals, a hold waiting for pickup, and each checkout and return. "One e-mail for all" sends a single e-mail for the day instead of one per loan or hold.
due-notices-language = Language of the library's messages
due-notices-advance = E-mail before the due date
due-notices-days = Days before
due-notices-digest = One e-mail for all loans due that day
due-notices-due = E-mail on the due date
due-notices-renewal = E-mail with the result of automatic renewals
due-notices-renewal-digest = One e-mail for all loans of the day
due-notices-hold = E-mail when a hold is waiting
due-notices-hold-digest = One e-mail for all holds waiting that day
due-notices-checkout = E-mail at each checkout
due-notices-checkout-renewal = E-mail at each checkout and renewal
due-notices-checkin = E-mail at each return
due-notices-suggestion = E-mail with the library's answer to each purchase suggestion
due-notices-serial = E-mail when a new issue arrives of a periodical with an alert asked for
due-notices-expiry = E-mail when the enrolment is about to end
due-notices-hold-reminder = E-mail to remind of a hold not picked up yet
due-notices-mobile = Message to the phone
auto-renew-patron = Renew this patron's loans automatically
auto-renew-own = Renew my loans automatically
auto-renew-hint = Loans the library's rules allow are renewed once a day, when they could be renewed at the desk.
loans-auto-renew = Automatic renewal
loans-auto-renew-refused = Automatic renewal: not renewed, { $reason }
due-notices-no-email = This patron has no e-mail address, so these notices do not go out.
due-notices-other-email = These notices do not go out: the library sends them to the other e-mail address, which this patron does not have. Add it to the record, or change which address gets the notices in Policy choices.
due-notices-no-email-own = The library has no e-mail address of yours for these notices, so they do not go out. Ask at the desk to add one.
due-notices-saved = Notices saved.
due-notices-error-days = The notice before the due date goes out 1 to 30 days before.
due-notices-error-digest = The checkout and return messages have no digest.
board-new-title = New note
board-edit-title = Edit note
board-text = Note text
board-text-placeholder = Write a message for the board…
board-kind = Kind
board-kind-staff = Team
board-kind-institutional = Institutional
board-kind-personal = Personal
board-kind-urgent = Urgent
board-public = Also show on the online catalog (OPAC)
board-public-admin = Only administrators publish notes on the OPAC.
board-save = Save note
board-cancel = Cancel
board-remove = Delete note
board-edit = Edit
board-opac-badge = OPAC
board-arrivals = Your order arrived
board-arrival = { $count ->
    [one] 1 copy, { $day }
   *[other] { $count } copies, { $day }
}
board-arrivals-more = { $count ->
    [one] And 1 more.
   *[other] And { $count } more.
}
board-arrivals-seen = Seen
board-error-empty = The note cannot be empty.
board-error-long = The note is longer than 1,400 characters.
board-error-full = The board already keeps 50 notes. Delete an old one first.
board-error-stale = Someone changed this note meanwhile. Your text is below; save again to replace theirs.
home-pending-overdue = { $count ->
    [one] 1 loan overdue
   *[other] { $count } loans overdue
}
home-pending-holds = { $count ->
    [one] 1 hold on the shelf
   *[other] { $count } holds on the shelf
}
home-pending-cancellations = { $count ->
    [one] 1 patron asked to cancel a waiting hold
   *[other] { $count } waiting holds whose patrons asked to cancel
}
home-pending-notices = { $count ->
    [one] 1 notice to print
   *[other] { $count } notices to print
}
home-pending-expiring = { $count ->
    [one] 1 subscription to renew
   *[other] { $count } subscriptions to renew
}
opac-hello = Hello, { $name }!
opac-signed-in-hint = You are signed in to your patron account.
opac-my-account = My account
opac-sign-out = Sign out
opac-login-invalid = Card number or password is wrong.
opac-login-locked = Too many attempts; try again later.
opac-login-unavailable = Sign-in is unavailable right now; try again shortly.
opac-password-forgot = Forgot your password?
opac-password-ask-hint = Type your card number or your e-mail address. If they belong to an account with an e-mail address, we send a link to choose a new password.
opac-password-who = Card number or e-mail
opac-password-ask = Send the link
opac-password-sent = If this card number or e-mail belongs to an account with an e-mail address, a link to choose a new password is on its way. It works once, for 2 days.
opac-password-back = Back to sign in
opac-password-choose = Choose a new password
patron-password-hint-own = At least 8 characters, and not your card number or your ID number.
opac-password-repeat = Repeat the password
opac-password-save = Save the password
opac-password-mismatch = The two passwords are not the same.
opac-password-gone = This link no longer works. Ask for a new one.
opac-password-ask-again = Ask for a new link
opac-password-done = Your password changed. You can sign in with it now.
opac-password-change = Change password
opac-password-current = Current password
opac-password-wrong-current = The current password is not right.
opac-password-staff-set = The library set this password for you. Choose one that only you know to go on to your account.
opac-password-unchanged = The new password is the one you already have. Choose another one.
opac-password-changed = Your password changed. Other places where you were signed in were signed out.
opac-policy = Privacy policy
opac-policy-read = Read the library's privacy policy (opens in another tab)
opac-policy-closed = The library needs you to accept its privacy policy before you use your account.
opac-policy-question = Do you accept the library's privacy policy?
opac-policy-accept = I accept the library's privacy policy
opac-policy-refuse = I do not accept it
opac-policy-refuse-hint = If you do not accept, you are signed out and the account stays closed until you accept. You can come back to this page and change your answer.
opac-policy-closing-before = If you do not accept and do not change your answer within { $days ->
    [one] one day
   *[other] { $days } days
}, the library closes your account: your enrolment ends and your holds are cancelled.
opac-policy-closing-until = You can change your answer until { $date }. After that the library closes your account: your enrolment ends and your holds are cancelled.
opac-policy-closing-done = The library closed your account because you did not accept the policy: your enrolment ended and your holds were cancelled. To use the library again, accept the policy and ask the library staff to renew your enrolment.
opac-policy-save = Save my answer
opac-policy-saved = Your answer about the privacy policy was saved.
opac-policy-choose = Choose one of the two answers.
opac-policy-required = To create an account here you need to accept the library's privacy policy.
opac-policy-accepted-on = You accepted on { $date }.
opac-policy-refused-on = You said on { $date } that you do not accept.
opac-policy-reminder = You have not accepted the library's privacy policy yet.
opac-policy-answer = Read and answer
opac-policy-rights = Whatever you answer, you can see what the library keeps about you, download it and ask to have it erased on the page
opac-privacy = Privacy
opac-privacy-intro = What the library keeps about you, for how long, and how often library staff opened your record. You can also download a copy of all of it.
opac-privacy-kept-title = What we keep
opac-privacy-kept-patron = Your record: name, card number, ID number, contact and address
opac-privacy-kept-additional-fields = Additional details on your record
opac-privacy-kept-former-cards = Card numbers you used before
opac-privacy-kept-loans = Loans now open
opac-privacy-kept-loan-notes = Your notes about loans now open
opac-privacy-kept-notice-loan-notes = Your notes about loans in messages to the library
opac-privacy-kept-returned-loans = Returned loans linked to you
opac-privacy-kept-holds = Holds now open
opac-privacy-kept-ended-holds = Ended holds linked to you
opac-privacy-kept-account-lines = Debts and payments
opac-privacy-kept-account-offsets = Payments applied to debts
opac-privacy-kept-return-claims = Books you said you had already returned
opac-privacy-kept-offline-lines = What you did at the desk while the system was out
opac-privacy-kept-discharges = Statements that you owed nothing
opac-privacy-kept-restrictions = Suspensions and blocks
opac-privacy-kept-notices = Notices sent to you
opac-privacy-kept-notice-items = Items named in your notices
opac-privacy-kept-notice-suggestions = Decisions on purchase suggestions in your notices
opac-privacy-kept-notice-serial-issues = New issues named in your alerts
opac-privacy-kept-notice-cancelled-holds = Cancelled holds named in your notices
opac-privacy-kept-notice-placed-holds = New holds named in your notices
opac-privacy-kept-notice-payments = Payments named in your receipts by e-mail
opac-privacy-kept-notice-payment-lines = Charges listed in your receipts by e-mail
opac-privacy-kept-message-preferences = Your choices of messages
opac-privacy-kept-messages = Messages to you and about you
opac-privacy-kept-batches = What the library changed in your record together with those of other patrons
opac-privacy-kept-telegram-links = Telegram chats linked to you
opac-privacy-kept-suggestions = Your purchase suggestions
opac-privacy-kept-record-reports = Mistakes you reported in records of the catalog
opac-privacy-kept-lists = Lists you keep or that are shared with you
opac-privacy-kept-serial-alerts = Alerts of new issues you asked for
opac-privacy-kept-routing-lists = Routing lists that name you
opac-privacy-kept-card-batches = Card batches that name you
opac-privacy-kept-report-results = Report results of the library that show you
opac-privacy-kept-guarantors = Your guarantors
opac-privacy-kept-guarantees = Patrons you are the guarantor of
opac-privacy-kept-detail-request = Your request to change your details, waiting
opac-privacy-kept-erasure-request = Your request to erase your data
opac-privacy-kept-donor = Your record as a donor of the library
opac-privacy-kept-password-recovery = A link to choose a password, waiting
opac-privacy-kept-origins = Systems your record came from
opac-privacy-kept-record-access = Times library staff opened your record
opac-privacy-kept-policy-consent = Your answer to the library's privacy policy
opac-privacy-kept-other = Other records ({ $key })
opac-privacy-periods-title = For how long
opac-privacy-history-kept-days = You keep a reading history: the items you return and your ended holds stay linked to you for { $days ->
    [one] 1 day
   *[other] { $days } days
}, then the library keeps them without your name.
opac-privacy-history-kept = You keep a reading history: the items you return and your ended holds stay linked to you until you stop keeping it.
opac-privacy-history-not-kept = You do not keep a reading history: when you return an item or a hold of yours ends, the library keeps it without your name.
opac-privacy-history-choose = Choose whether to keep a reading history
opac-privacy-expired-days = If your enrolment expires, your record is anonymized { $days ->
    [one] 1 day
   *[other] { $days } days
} after the expiry date, unless a loan, a hold or a debt is still open.
opac-privacy-expired-kept = Your record stays after your enrolment expires, until the library anonymizes it.
opac-privacy-suggestions-days = A purchase suggestion that no longer waits for a decision is deleted { $days ->
    [one] 1 day
   *[other] { $days } days
} after its last change.
opac-privacy-suggestions-kept = Your purchase suggestions stay until the library deletes them.
opac-privacy-account = Your debts and payments stay as the library's financial record, also after your record is anonymized.
opac-privacy-notices-copied = The library receives a copy of each notice it sends you by e-mail. That copy stays in the library's mailbox for as long as the library keeps it there, also after your data are erased here.
opac-privacy-openings-title = Who opened your record
opac-privacy-openings-intro = How many times library staff opened your record, saw your full ID number or copied your data, per month. Staff names are not shown.
opac-privacy-openings-none = Library staff have not opened your record.
opac-privacy-month = Month
opac-privacy-opened = Record opened
opac-privacy-id-number-shown = ID number shown
opac-privacy-copied = Data copied
opac-privacy-download-title = Download my data
opac-privacy-download-hint = A file with everything the library keeps about you, the same file the library would give you. Type your password again, since someone else may use this computer.
opac-privacy-password = Password
opac-privacy-download = Download my data
opac-privacy-wrong-password = The password is not right.
opac-privacy-correct-title = Correct my data
opac-privacy-correct = Ask to change my details
opac-privacy-correct-desk = If something on your record is wrong, ask the library to correct it at the desk.
opac-privacy-erase-title = Erase my data
opac-privacy-erase-hint = You can ask the library to remove your name, card number, ID number, contacts and access to this account for good. The items you returned, your ended holds, and your debts and payments stay without your name. A member of the library staff answers the request.
opac-privacy-erase-password-hint = Type your password, since someone else may use this computer.
opac-privacy-erase-obstacles = The library can only do it once nothing is open. You still have { $loans ->
    [0] { $holds ->
        [one] 1 hold
       *[other] { $holds } holds
    }
    [one] { $holds ->
        [0] 1 item on loan
        [one] 1 item on loan and 1 hold
       *[other] 1 item on loan and { $holds } holds
    }
   *[other] { $holds ->
        [0] { $loans } items on loan
        [one] { $loans } items on loan and 1 hold
       *[other] { $loans } items on loan and { $holds } holds
    }
}.
opac-privacy-erase-owed = You owe { $amount }. It does not prevent the request, and the debt stays in the library's financial record.
opac-privacy-erase-closing-before = If you ask and do not withdraw the request within { $days ->
    [one] one day
   *[other] { $days } days
}, the library closes your account: your enrolment ends and your holds are cancelled.
opac-privacy-erase-closing-until = You can withdraw the request until { $date } and keep your account. After that the library closes it: your enrolment ends and your holds are cancelled.
opac-privacy-erase-closing-done = The library closed your account because of this request: your enrolment ended and your holds were cancelled.
opac-privacy-erase = Ask to erase my data
opac-privacy-erase-asked = Your request was sent to the library.
opac-privacy-erase-waiting = You asked on { $date }. The request waits for the library's answer.
opac-privacy-erase-withdraw = Withdraw the request
opac-privacy-erase-withdrawn = You withdrew the request. Your data stay as they are.
opac-privacy-erase-declined = On { $date } the library declined your request for this reason:
opac-privacy-program-title = About the program
opac-privacy-program-hint = This page is about what your library keeps. What the Elzevir program connects to over the internet, such as the services book covers come from, is in its own policy.
opac-privacy-forget-title = Forget my history
opac-privacy-forget-hint = Take your name off the items you returned and the holds of yours that ended. The library keeps them without your name, for its statistics, and neither you nor the staff will see them as yours again.
opac-privacy-forget-which = What to forget
opac-privacy-forget-loans = Returned loans
opac-privacy-forget-holds = Ended holds
opac-privacy-forget-all = Both
opac-privacy-forget-confirm = I understand this cannot be undone
opac-privacy-forget = Forget
opac-privacy-forget-unconfirmed = Tick the box that says you understand this cannot be undone.
opac-privacy-forgotten = { $loans ->
    [one] 1 returned loan
   *[other] { $loans } returned loans
} and { $holds ->
    [one] 1 ended hold
   *[other] { $holds } ended holds
} no longer carry your name.
opac-registration-open = Create an account
opac-registration-title = Create an account
opac-registration-hint = Fill in your details and choose a password. The library confirms your registration at your next visit.
opac-registration-submit = Create account
opac-registration-done = Your account is ready. Your card number is { $card }: sign in with it and your password.
opac-registration-duplicate = An account with these details may already exist; ask at the library.
opac-registration-age-limit = This date of birth is past the greatest age for registering here. Check the date, or ask at the library.
opac-registration-no-cardnumber = The library cannot give out a card number now; ask at the library.
opac-registration-sent = A link to create your account went to { $email }. Open it within 2 days; it works once.
opac-registration-confirm-hint = Your e-mail address is confirmed. Create the account to get your card number.
opac-registration-gone = This link no longer works; fill in the form again.
opac-registration-again = Fill in the form again
opac-registration-mail-failed = The library could not send the e-mail now; try again later.
opac-registration-mail-subject = Confirm your library account
opac-registration-mail-body = Someone asked for a library account with this e-mail address. To create it, open this link within 2 days:

    { $link }

    If you did not ask for it, ignore this message: no account is created.
opac-password-mail-subject = Choose a new password for the library catalog
opac-password-mail-body = Someone asked to change the password of your library account. To choose a new one, open this link within 2 days:

    { $link }

    The link works once. If you did not ask for it, ignore this message: your password stays as it is.
opac-account-branch = Library
opac-account-category = Category
opac-account-expires = Enrolment valid until
opac-enrolment-ending = Your enrolment ends on { $date }. Please talk to the library to renew it.
opac-enrolment-ended = Your enrolment ended on { $date }. Please talk to the library to renew it.
opac-enrolment-ending-renewable = Your enrolment ends on { $date }. You can renew it here.
opac-enrolment-ended-renewable = Your enrolment ended on { $date }. You can still renew it here.
opac-self-renewal-title = Renew my enrolment
opac-self-renewal-dates = Your enrolment is valid until { $now }. Once renewed, it will be valid until { $renewed }.
opac-self-renewal-check = Check what the library knows about you
opac-self-renewal-change = Something changed: ask to correct it
opac-self-renewal-missing = not given
opac-self-renewal-unanswered = Answer every question with yes or no.
opac-self-renewal-do = Renew
opac-self-renewal-done = Your enrolment was renewed until { $date }.
opac-self-renewal-answered-no = This renewal has to be made at the library. Please bring a document.
opac-self-renewal-not-offered = Your enrolment is renewed at the library. Please talk to the staff.
opac-self-renewal-restricted = You cannot renew your enrolment here while your account has a restriction. Please talk to the library.
opac-self-renewal-early = Your enrolment can be renewed here from { $date } on.
opac-self-renewal-late = Your enrolment could be renewed here until { $date }. Please talk to the library to renew it.
opac-self-renewal-debt = You cannot renew your enrolment here: { $owed } is owed, and the limit is { $limit }. Please talk to the library.
opac-self-renewal-no-later-day = Renewing now would not give your enrolment more time. Please talk to the library.
opac-hold-place = Place a hold
opac-save-record = Save record
opac-cite = Cite
opac-cite-list = Cite these titles
opac-cite-title = Cite
opac-cite-back = Back to the record
opac-cite-back-list = Back to the list
opac-cite-copy-all = Copy all
opac-cite-copy-failed = The browser did not let the text be copied. Select it and copy it by hand.
opac-cite-check = Made from the library's record. Check it against the work before you hand in your text.
opac-cite-files = Files for reference managers
opac-cite-left-out = { $count ->
    [one] 1 title of the list has no reference, because its record is incomplete.
   *[other] { $count } titles of the list have no reference, because their records are incomplete.
}
opac-hold-hint = The first copy to come free is set aside for you at the library you choose; we let you know when it is waiting.
opac-hold-choose-hint = The library asks you to choose the item. It is set aside for you at the library you choose when it comes free; we let you know when it is waiting.
opac-hold-which = Which item
opac-hold-next-available = The next item available
opac-hold-which-several = Which items
opac-hold-none-is-next = Leave them all unchecked for the next item available.
opac-hold-items-choose = Check at least one item.
opac-hold-items-placed = { $count ->
    [0] No hold was placed. See why beside each item.
    [one] { $count } hold placed; the checked items were left out.
   *[other] { $count } holds placed; the checked items were left out.
}
opac-hold-item-due = due { $date }
opac-hold-confirm = Confirm hold
opac-hold-back = Back to the record
opac-hold-waiting = Waiting for you until { $date }
opac-holds-none = You have no holds.
opac-hold-placed = Hold placed. You will be told when the item is waiting.
opac-hold-cancelled = Hold cancelled.
opac-hold-suspended = Hold suspended. It keeps its place in the queue.
opac-hold-resumed = Hold resumed.
opac-hold-suspend-set-aside = This item is already set aside for you, so the hold cannot be suspended.
opac-hold-ask-cancel = Ask to cancel
opac-hold-asked = You asked to cancel this hold. It ends when the library takes the item off the hold shelf.
opac-hold-cancel-asked = Request made. The hold ends when the library takes the item off the hold shelf.
opac-hold-back-in-queue = This hold went back to the queue; you can cancel it now.
opac-hold-set-aside = This item is already set aside for you; to cancel, please ask at the library desk.
opac-hold-pickup-change = Change the pickup branch
opac-hold-pickup-now = It is picked up at { $branch } now. Your place in the queue does not change.
opac-hold-pickup-save = Save the pickup branch
opac-hold-pickup-none = Under the library’s rules, no other branch can hand over this item. To pick it up elsewhere, ask at the library desk.
opac-hold-pickup-back = Back to your account
opac-hold-pickup-changed = Pickup branch changed.
opac-hold-pickup-waiting = The item already waits for you at the pickup branch, so the branch no longer changes here: pick it up there, or ask at the library desk.
opac-hold-pickup-off = The library does not let you change the pickup branch of this hold as it stands now. Ask at the library desk.

# A patron's note about a loan (docs/specs/circulation/loan-notes.md)
opac-loan-note = Your note
opac-loan-note-write = Write a note
opac-loan-note-change = Change the note
opac-loan-note-title = Note about a loan
opac-loan-note-label = What should the library know about this item?
opac-loan-note-hint = For example, a torn page or a missing disc. The staff read it. Up to { $most } characters; leave it empty to remove the note.
opac-loan-note-save = Save the note
opac-loan-note-saved = Note saved. The staff will read it.
opac-loan-note-removed = Note removed.
loan-note-error-off = The library does not take notes about loans on the account. Tell the library desk.
loan-note-error-no-loan = This item is not on loan to you, so it has no note.
loan-note-error-too-long = The note is too long: write up to 500 characters.
tool-loan-notes = Patrons’ notes on loans
loan-notes-title = Patrons’ notes on loans
loan-notes-hint = What patrons wrote on their account about an item they have. A note nobody has seen stays here after the return; marked as seen, it goes with the loan.
loan-notes-off = The library does not take notes about loans now. An administrator turns them on under Policy choices, in “Holds and loan period”.
loan-notes-none-new = No note waits to be seen.
loan-notes-none = There are no notes.
loan-notes-total = { $count ->
    [one] 1 note
   *[other] { $count } notes
}
loan-notes-which = Show
loan-notes-new = Not seen yet
loan-notes-all = All
loan-notes-branch = Branch of the loan
loan-notes-every-branch = Every branch
loan-notes-filter = Show the notes
loan-notes-select = Choose the note on { $title }
loan-notes-item = Item
loan-notes-note = Note
loan-notes-patron = Patron
loan-notes-loan-branch = Branch
loan-notes-state = Situation
loan-notes-returned = Item returned
loan-notes-seen = Seen
loan-notes-not-seen = Not seen
loan-notes-mark-seen = Mark as seen
loan-notes-mark-new = Mark as not seen
loan-notes-marked = { $count ->
    [0] Nothing changed: the notes chosen were already so, or changed since the page opened.
    [one] 1 note marked.
   *[other] { $count } notes marked.
}
loan-notes-error-none = Choose at least one note.
loan-notes-error-too-many = Choose at most 100 notes at once.
hub-pending-claimed-items = { $count ->
    [one] 1 book to look for that a patron says was returned
   *[other] { $count } books to look for that patrons say were returned
}
hub-pending-loan-notes = { $count ->
    [one] 1 patron’s note on a loan not seen
   *[other] { $count } patrons’ notes on loans not seen
}
checkin-patron-note = Patron’s note of { $date }: { $note }
trail-circ-write-loan-note = Note about the loan written by the patron
trail-circ-remove-loan-note = Note about the loan removed by the patron
trail-circ-claim-returned = The patron said the item was already returned
trail-circ-settle-return-claim-lost = Return the patron claimed: the item was given up as lost
trail-circ-settle-return-claim-withdrawn = Return the patron claimed: recorded by mistake and withdrawn
trail-circ-settle-return-claim-brought = Return the patron claimed: the patron brought the item
trail-circ-issue-discharge = Discharge issued, on the date
trail-circ-close-with-discharge = Discharge issued and record closed
trail-circ-reverse-discharge = Discharge reversed
trail-circ-ask-discharge = Discharge requested
trail-circ-withdraw-discharge-request = Request for a discharge withdrawn by the patron
trail-circ-decline-discharge-request = Request for a discharge declined
trail-circ-issue-discharge-class = Discharge issued, with a class
trail-circ-reverse-discharge-class = Discharge reversed, with its class
trail-circ-open-discharge-class = Discharges for a class started
trail-circ-mark-loan-notes = { $state ->
    [on] Patron’s note about the loan marked as seen
   *[off] Patron’s note about the loan marked as not seen
}
notice-loan-note-subject = Note on a loan: { $title }
notice-loan-note-body = { $name } wrote a note about “{ $title }” ({ $barcode }), on loan from { $library }:

    { $note }

    The patrons’ notes on loans are listed under Circulation.
opac-hold-unavailable = This record cannot be held online.
opac-hold-pickup = The item cannot be picked up at that library; choose another.
opac-hold-first-day-hint = The hold keeps its place in the queue, and no copy is set aside for you before then.
opac-hold-first-day-past = The first day has already gone by; choose today or a later day.
opac-hold-first-day-missing = Choose the first day you want it.
opac-hold-later-day-not-allowed = The library takes no hold for a later day; leave the first day empty.
opac-hold-note-not-allowed = The library takes no note on a hold; leave it empty.
opac-hold-note-too-long = The note has more than 1,000 characters; shorten it.
opac-hold-note-hint = The staff who look for the title read it, for example which volume you need.
opac-hold-last-before-first = The last day comes before the first one; change one of the two.
opac-hold-last-day-missing = Choose the last day you still want it.
opac-hold-last-day-hint = If no copy is free by then, the hold ends by itself.
opac-hold-last-day-past = The last day has already gone by; choose today or a later day.
opac-hold-unknown = This hold was not found on your account.
opac-hold-restricted = While a restriction holds, holds are placed at the library desk.
opac-hold-expired = Your enrolment has ended. Renew it at the library desk to place holds here again.
opac-hold-debt = You owe more than the limit for placing holds; please pay at the library desk.
opac-hold-already = You already have a hold on this record.
opac-hold-already-lent = You already have this title on loan; you can hold it again after you return it.
opac-hold-title-at-pickup = The library you chose has this title on the shelf: borrow it there, or choose another library.
opac-hold-pickup-on-shelf = { $branch } (it is on the shelf there)
opac-hold-too-many = You have as many holds as allowed.
opac-hold-not-allowed = This record cannot be held under the library's rules.
opac-hold-on-shelf = A copy is on the shelf at the library, so the library’s rules take no hold now: borrow it at the desk.
opac-hold-item-not-allowed = The library’s rules take holds on this record for the next item available only; choose that option.
opac-hold-item-required = The library’s rules ask you to choose the item; choose one of the list.
opac-holds-selected = Place holds on the selected
opac-holds-several = Place holds on several titles
opac-holds-hint = On each title, the first copy to come free is set aside for you at the library you choose; we let you know when it is waiting.
opac-holds-confirm = Confirm holds
opac-holds-none-picked = Select at least one title first.
opac-holds-all-placed = Holds placed. You will be told when each item is waiting.
opac-holds-placed = { $count ->
    [0] No hold was placed.
    [one] { $count } hold placed; the titles below were left out.
   *[other] { $count } holds placed; the titles below were left out.
}
opac-holds-mine = See your holds
opac-holds-alone = Hold this title by itself
opac-holds-alone-of = Hold “{ $title }” by itself
opac-holds-not-now = The library could not answer about this title; try again.
opac-history-title = Reading history
opac-history-kept = The library keeps a record of the items you return, as you agreed.
opac-history-not-kept = The library does not keep a record of the items you return.
opac-history-start = Keep my reading history
opac-history-stop = Stop keeping my reading history
opac-history-started = From now on, the items you return are kept in your reading history.
opac-history-stopped = From now on, the items you return are not kept.
opac-history-open = See my reading history
opac-history-none = No returned loan is kept in your reading history yet.
opac-history-count = { $count ->
    [one] 1 returned loan
   *[other] { $count } returned loans
}
opac-history-page = Page { $page } of { $pages }
opac-history-retention = { $days ->
    [one] Each returned loan is kept for 1 day.
   *[other] Each returned loan is kept for { $days } days.
}
opac-history-order = Order
opac-history-order-date = Latest return first
opac-history-order-title = Title
opac-history-order-author = Author
opac-history-dates = Lent on { $issued }, returned on { $returned }
opac-history-untitled = Title no longer in the catalog
opac-history-pages = Reading history pages
opac-history-found = { $count ->
    [one] 1 returned loan found
   *[other] { $count } returned loans found
}
opac-history-none-found = No returned loan holds these words.
opac-history-search = Search title or author
opac-history-search-go = Search
opac-history-download = Download my reading history
opac-history-column-title = Title
opac-history-column-author = Author
opac-history-column-issued = Lent on
opac-history-column-returned = Returned on
opac-ended-holds-title = Ended holds
opac-ended-holds-open = See my ended holds
opac-ended-holds-kept = The holds you picked up or that were cancelled, kept with your name because you keep a reading history.
opac-ended-holds-none = No ended hold is kept with your name.
opac-ended-holds-count = { $count ->
    [one] 1 ended hold
   *[other] { $count } ended holds
}
opac-ended-holds-line = Placed on { $placed } for { $branch }, ended on { $ended } · { $end }
opac-ended-holds-picked-up = Picked up
opac-ended-holds-cancelled = Cancelled
opac-ended-holds-cancelled-for = Cancelled: { $reason }
opac-ended-holds-pages = Ended holds pages
opac-renewals-left = { $count ->
    [0] No renewals left
    [one] One renewal left
   *[other] { $count } renewals left
}
opac-renewed = Renewed “{ $title }”; it is now due { $date }.
opac-renewed-plain = The loan was renewed.
opac-renew-at-desk = While a restriction holds, loans are renewed at the library desk.
opac-renew-no-loan = This loan was not found on your account.
opac-renew-on-site = A loan inside the library is not renewed.
opac-renew-left-out = The library does not renew items like this one.
opac-renew-too-many = This loan has no renewals left.
opac-renew-overdue = Overdue loans block renewals; please return them.
opac-renew-owing = You owe more than the limit for renewing; please pay at the library desk.
opac-renew-on-hold = Someone else is waiting for this item, so it cannot be renewed.
opac-renew-too-soon = It is too soon to renew this loan.
opac-renew-too-late = The time to renew this loan has ended; please return it or talk to the library desk.
opac-renew-no-due-date = The library has no open day for a new due date; please ask at the desk.
opac-renew-restricted = While a restriction holds, loans are renewed at the library desk.
opac-renew-expired = Your enrolment has ended. Renew it at the library desk to renew loans here again.
opac-owes = You owe { $amount }.
opac-suspended = Your borrowing is suspended until { $date }.
opac-suspended-lifted = Your borrowing is suspended; please talk to the library.
opac-restricted-overdues = Your borrowing is blocked because of overdue items; please return them and talk to the library.
opac-restricted-closing = Your record at the library was closed on { $date }, with the statement that you owed nothing. To borrow again, talk to the library.
opac-suspension-ask = Ask the library for the reason.
opac-suspension-late = You returned on { $returned } an item due on { $due }, { $late ->
    [one] 1 day late.
   *[other] { $late } days late.
}
opac-suspension-claimed = You told us on { $date } that you had returned it, and the days after that do not count.
opac-suspension-days = { $period ->
    [one] Each day late suspends
   *[other] Every { $period } days late suspend
} for { $days ->
    [one] 1 day.
   *[other] { $days } days.
}
opac-suspension-notice = Overdue notice { $level } was sent to you.
opac-restricted-failed-notice = Your borrowing is blocked because a message from the library did not reach you; check your e-mail address and mobile number and talk to the library.
opac-messages-title = { $count ->
    [one] A message from the library
   *[other] { $count } messages from the library
}
opac-message-read = I have read it
opac-message-was-read = The message was marked as read.
opac-message-gone = That message is no longer open.
opac-loans-none = You have no loans.
opac-fines-title = Fines and payments
opac-fines-none = Nothing to pay.
opac-fines-hint = Fines are paid at the library desk.
patron-password-title = OPAC password
patron-password-none = This patron has no password and cannot sign in to the OPAC.
patron-password-set = This patron can sign in to the OPAC with the card number and a password.
patron-password-new = New password
patron-password-hint = At least 8 characters, and not the card number or the ID number. Tell the patron in person; it is never shown again.
patron-password-first = The first time they sign in, the patron has to choose another one.
patron-password-save = Set password
patron-password-remove = Remove OPAC access
patron-password-saved = The OPAC password was saved.
patron-password-removed = The patron can no longer sign in to the OPAC.
patron-password-short = The password needs at least 8 characters.
patron-password-long = The password can have at most 128 characters.
patron-password-guessable = The password cannot be the card number or the ID number.

import-origin = Source installation for local identifiers
import-local-notes = Local note visibility
import-notes-default = Keep existing visibility (staff for new notes)
import-notes-staff = Staff only
import-notes-public = Publish in the catalog
import-notes-invalid = Choose a valid note visibility.

repository-search-title = Institutional repository

desk-title = Institutional repository
desk-draft = Draft
desk-published = Published
desk-withdrawn = Withdrawn
desk-public-page = View in the public catalog
desk-withdraw = Withdraw deposit
desk-publish = Publish deposit
desk-files = Files
desk-staff = Staff only
desk-public = Public
desk-current = Current version
desk-no-current = No current version
desk-new-version = File for the new version
desk-upload = Upload version
desk-versions = Versions
desk-col-version = Version
desk-col-uploaded = Uploaded
desk-col-operator = By
desk-col-name = File name
desk-col-size = Size
desk-col-status = Status
desk-col-actions = Actions
desk-status-current = Current
desk-status-older = Older
desk-status-withdrawn = Withdrawn
desk-operator-offline = Command line
desk-move-earlier = Move up
desk-move-later = Move down
desk-print-note = This Instance is a printed edition: its files are a digital copy of it.
desk-no-versions = No version uploaded yet.
desk-row-download = Download
desk-row-withdraw = Withdraw
desk-confirm-withdraw = Confirm withdrawal
desk-together = Withdraw the deposit too: this is its current public primary file
desk-file-name = File label
desk-role = Role
desk-primary = Primary
desk-supplement = Supplement
desk-administrative = Administrative
desk-label = Label
desk-access = Access
desk-add-file = Add logical file
desk-collections = Collections
desk-find-collection = Filter available collections by name
desk-collection = Available collection
desk-join = Associate collection
desk-collection-name = New collection name
desk-create-collection = Create collection
desk-create-draft = Create draft for this instance
digital-card-title = Digital files
digital-card-add = Digital files
digital-card-add-label = Create a digital deposit for this Instance
digital-card-empty = No files yet
digital-card-manage = Manage
digital-card-download = Download
digital-card-view = View
digital-card-close = Close the file
digital-card-new-notice = To start a digital deposit, open the Instance it belongs to and use "+ Digital files" in its block.
desk-file-policy = A deposit can have one primary file. Choose public access for that file to publish. Administrative files require staff-only access.
desk-error-invalid_request = Check the form fields and try again.
desk-error-invalid_multipart = The file transfer was incomplete or exceeded the size limit. Select the file and try again.
desk-error-upload_timeout = The upload timed out while waiting for data.
desk-error-invalid_csrf = Reopen the form and submit it with your current session.
desk-error-login_required = Sign in to the staff interface to open the repository.
desk-error-permission_denied = This operation requires cataloging permission.
desk-error-instance_not_found = No catalog instance has this number.
desk-error-instance_has_deposit = This instance already has a deposit.
desk-error-deposit_already_exists = A deposit already exists. Open it using the instance number.
desk-error-not_visible = The requested deposit, file, collection or version is unavailable.
desk-error-withdrawn = The deposit was withdrawn.
desk-error-invalid_state = This action is unavailable for the selected file or deposit. To publish, verify that the instance is visible and the public primary file has a current version.
desk-error-version_conflict = The current version has changed. Reopen the deposit and check it before uploading again.
desk-error-operation_conflict = This upload form was already used for different data. Open the deposit again to start a new upload.
desk-error-too_large = The file exceeds the upload limit of 1 GiB.
desk-error-upload_busy = Another upload is in progress. Try again when it finishes.
desk-error-insufficient_space = The institution has insufficient free space for this upload.
desk-error-checksum_mismatch = The file checksum differs from the expected checksum.
desk-error-object_unavailable = The stored file is missing or failed its integrity check.
desk-error-unavailable = The repository is temporarily unavailable. Try again shortly.
desk-error-commit_unknown = The upload result could not be confirmed. Retry the same form with the same file.
desk-hidden = This instance is hidden in the public catalog.

## Inventory (docs/specs/catalog/inventory.md)
tool-inventory = Inventory
inventory-title = Inventory
inventory-intro = Read the barcodes off the shelf. Each Item read is marked as seen that day and is no longer lost; the report lists what is wrong. An Item on loan is only reported: return it at the desk.
inventory-area = Part of the collection
inventory-branch = Branch
inventory-holding = The branch where the Item is now (else the one that owns it)
inventory-sublocation = Shelving place
inventory-collection = Collection
inventory-from = Call numbers from
inventory-to = to
inventory-any = Any
inventory-expected = Expected on the shelf
inventory-not-seen-since = Not seen since
inventory-skip-on-loan = Leave out Items on loan
inventory-skip-waiting = Leave out Items waiting for a hold
inventory-reading = Reading
inventory-seen-on = Seen on
inventory-barcodes = Barcodes
inventory-barcodes-hint = One per line, or separated by spaces, commas or semicolons; a scanner that ends each code with Enter writes them this way. At most 20,000.
inventory-compare = Also list the expected Items that were not read
inventory-out-of-order = Also check the shelf order of the Items read
inventory-run = Read and show the report
inventory-run-csv = Read and download the report (CSV)
inventory-report = Report
inventory-summary = { $read } read, { $marked } marked as seen, { $expected } expected on the shelf.
inventory-left-out = Left out: { $repeated } repeated, { $too_long } too long, { $unprintable } with characters that do not print.
inventory-no-problems = Nothing wrong.
inventory-barcode = Barcode
inventory-item-title = Title
inventory-call-number = Call number
inventory-problems = Problems
inventory-problem-unknown-barcode = no Item has this barcode
inventory-problem-withdrawn = withdrawn
inventory-problem-checked-out = on loan
inventory-problem-wrong-place = wrong place
inventory-problem-set-aside = set aside for a hold, so it belongs on the hold shelf
inventory-problem-was-lost = was lost, found
inventory-problem-out-of-order = out of order
inventory-problem-not-scanned = not read
inventory-problem-no-barcode = no barcode
inventory-error-no-barcodes = Read at least one barcode, or ask for the list of the expected Items.
inventory-error-too-many = A reading has at most 20,000 barcodes.
inventory-error-date = The day of the reading is not a date.
shelf-title = Inventory at the shelf
shelf-open-link = Read at the shelf, with an answer for each book
shelf-by-list = Read a list instead
shelf-intro = Read the barcodes book by book. Each reading answers at once: in place, out of order, from another shelf, on loan, lost or unknown.
shelf-new = New session
shelf-open-sessions = Open sessions
shelf-ended-sessions = Sessions that ended
shelf-order = Shelf order
shelf-order-by = The books stand by
shelf-order-hint = The order says which books are out of place among their neighbors, and what a range of call numbers takes in.
shelf-order-ddc = Dewey (CDD)
shelf-order-udc = UDC (CDU)
shelf-order-lcc = Library of Congress
shelf-order-other = Another order, not checked
shelf-start = Start the session
shelf-session = Inventory session { $number }
shelf-opened = opened on { $when } by { $who }
shelf-opened-unknown = opened on { $when }
shelf-ended = ended on { $when }
shelf-whole = Whole collection
shelf-range = call numbers from { $from } to { $to }
shelf-range-from = call numbers that start with { $from }
shelf-range-to = call numbers up to { $to }
shelf-counts = Books read: { $read } · Need attention: { $attention }
shelf-counts-live = Books read: {"{read}"} · Need attention: {"{attention}"}
shelf-other-sessions = Other sessions
shelf-read = Read
shelf-lines = Readings, the latest first
shelf-in-place = In place
shelf-read-before = Already read on { $when } by { $who }
shelf-read-before-unknown = Already read on { $when }
shelf-belongs = By its record it belongs to { $place }
shelf-read-after = It was read after { $last }
shelf-between = It goes between { $before } and { $after }
shelf-after = It goes after { $before }, at the end
shelf-before = It goes before { $after }, at the start
shelf-line-waiting = Waiting to be sent
shelf-waiting = Readings waiting on this device: {"{count}"}.
shelf-offline = There is no connection. Go on reading: they are sent by themselves when it is back.
shelf-sign-in = Your sign-in ended. Load this page again and sign in: they are sent then.
shelf-ended-waiting = The session ended before they arrived. They stay on this device.
shelf-unsaved = This browser does not keep data, so do not close this page before they are sent.
shelf-missing = Missing
shelf-missing-hint = Books this session expects on its shelves and nobody read in it, in shelf order.
shelf-missing-total = { $count ->
    [0] Nothing is missing.
    [one] One book missing
   *[other] { $count } books missing
}
shelf-attention = Needs attention
shelf-attention-hint = Readings of this session with something to solve, in the order they were read. A line stays after its case is solved.
shelf-attention-total = { $count ->
    [0] No reading needs attention.
    [one] One reading
   *[other] { $count } readings
}
shelf-page = page { $page } of { $pages }
shelf-csv = Download all as CSV
shelf-check-in = Return it at the desk
shelf-is-on-loan = on loan
shelf-last-seen = Last seen
shelf-when-read = Read
shelf-read-at = { $when }, { $who }
shelf-read-at-unknown = { $when }
shelf-sound = Sound when a book needs attention
inventory-only-with = Only some policies or situations
inventory-only-with-hint = Without a mark, every book is expected. With marks, a book has to have one of the marks of each group.
shelf-end = End the session
shelf-end-hint = No more books can be read in it. What was marked as seen stays marked.
shelf-end-confirm = End it now
shelf-error-unknown = There is no such inventory session.
shelf-error-ended = This session ended on { $when }. Open another one to go on reading.
shelf-error-backwards = The range of call numbers ends before it starts. Check the two ends and the shelf order.
shelf-error-not-a-barcode = This reading is not a barcode. Read the book again.

reports-title = Reports
reports-intro = Counts read from the catalog and the circulation, each also as a CSV file.
reports-circulation = Circulation by branch and category
reports-circulation-hint = Loans issued and returned between two days, both included, by branch and patron category.
reports-collection = Collection by class and content
reports-collection-hint = Items not withdrawn, by Dewey main class of the call number and by kind of content.
reports-patrons = Active patrons
reports-patrons-hint = Patrons by home branch and category, and those who borrowed on the day given or after it.
reports-payments = Payments received by method
reports-payments-hint = Payments received from patrons between two days, both included, by branch and payment method, and the refunds handed to them. A voided payment is not counted.
reports-payments-refused = Only an account that receives payments reads this report. Whoever manages staff accounts gives that permission.
reports-method = Method
reports-method-none = Not stated
reports-refunds = Refunds handed to the patron
reports-entries = Entries
reports-received = Received
reports-handed-back = Handed back
reports-no-branch = No branch
reports-gifts = What came without a purchase
reports-gifts-hint = Gifts and exchanges received between two days, both included, one to a line, with how many copies came and what became of them.
reports-gift-copies = Copies that came
reports-from = From
reports-to = To
reports-since = Borrowed since
reports-show = Show
reports-csv = Download as CSV
reports-bad-day = Type the days as dates.
reports-bad-period = The period ends before it starts.
reports-unknown = There is no such report.
reports-daily-returns = Daily returns at assigned branches
reports-return-date = Return date
reports-returns-empty = No returns on this page for the selected day and assigned branches.
reports-receiving-branch = Receiving branch
reports-return-time = Returned at
reports-open-loans = Open loans at assigned branches
reports-open-loans-empty = No open loans at your assigned branches.
reports-branches-yours = You see individual loans and returns at: { $branches }. These are your report branches; whoever manages staff accounts grants them.
reports-branches-none = This account has no report branches, so these pages list nothing. Whoever manages staff accounts grants them on the account's page, under Staff profiles.
reports-due-before = Due before
reports-show-overdue = Show overdue loans
reports-all-open = Show all open loans
reports-days-overdue = Days overdue
reports-due-date = Due date
reports-open-loans-order = The first due first.
reports-item-gone = Item deleted
reports-branch = Branch
reports-category = Category
reports-checkouts = Checkouts
reports-returns = Returns
reports-local-uses = In-house uses
reports-class = Class
reports-content = Content
reports-items = Items
reports-patron-count = Patrons
reports-active = Active
reports-total = Total
reports-no-category = No category
reports-no-class = No class
reports-no-content = Not described

## Item statuses at the desk (docs/specs/circulation/lost-items.md)
item-status-title = Item status
item-status-find = Find
item-status-hint = Mark an item lost, damaged or withdrawn. Marking lost an item on loan ends the loan and charges the patron, if the library chose to charge.
item-status-call-number = Call number
item-status-where = At
item-status-loan = Loan
item-status-none = None
item-status-since = since { $date }
item-status-not-found = No item has the barcode { $barcode }.
item-status-saved = Saved.
item-status-charged = The patron was charged { $amount }.
item-status-forgiven = The overdue fine still owed was forgiven: { $amount }.
item-status-loan-ended = The loan ended.
item-status-transfer-cancelled = Its transfer was cancelled.
return-claims-title = Returns the patron claims
return-claims-link = Says they returned it
return-claims-claimed = Claimed returned
return-claims-record-link = Returns the patron claims: { $total }
return-claims-total = { $count ->
        [one] 1 claim
       *[other] { $count } claims
    }, { $open } open
return-claims-warning = { $count ->
        [one] This patron said once that a book was already returned.
       *[other] This patron said { $count } times that a book was already returned.
    }
return-claims-see = See the claims
return-claims-term = { $days ->
        [one] A claim still open after 1 day is given up as lost by itself.
       *[other] A claim still open after { $days } days is given up as lost by itself.
    }
return-claims-new = The patron says they already returned a book
return-claims-no-loans = No loan of this patron can be claimed: there is none, or each one already has its claim.
return-claims-hint = The loan stays open and its fine stops growing while the book is looked for. When the book turns up at a desk or in an inventory, the claim settles by itself in the patron's favor.
return-claims-book = Book on loan
return-claims-note = What the patron said
return-claims-note-hint = Optional: when and where it was returned, and to whom. Only the staff read it.
return-claims-charge = Charge the patron now for the loss
return-claims-always-charges = The library chose to charge for the loss at each claim. The charge is given back if the book turns up.
return-claims-never-charges = The library chose not to charge for lost items, so the claim charges nothing.
return-claims-give-back = Give back what was already charged for the loss of this book
return-claims-open = Record the claim
return-claims-made-title = Claims
return-claims-none = This patron never said a book was already returned.
return-claims-made = Claimed on { $date }.
return-claims-charged = The patron was charged for the loss.
return-claims-paid = The charge for the loss was settled, so the loan ended. The book is still looked for.
return-claims-outcome-found = Found on { $date }.
return-claims-outcome-brought = Brought by the patron on { $date }.
return-claims-outcome-lost = Given up as lost on { $date }.
return-claims-outcome-withdrawn = Recorded by mistake and withdrawn on { $date }.
return-claims-found-later = The book turned up on { $date }.
return-claims-note-shown = Note: { $note }
return-claims-book-deleted = An item that was deleted since
return-claims-open-hint = If the book is in hand, check it in: that settles the claim. Giving it up ends the loan and charges the loss as for any lost item. Withdrawing undoes a claim recorded by mistake.
return-claims-lost-status = Status it gets
return-claims-give-up = Give up as lost
return-claims-withdraw = Recorded by mistake
return-claims-was-brought = The patron brought it
return-claims-opened = Claim recorded. Look for the book on the shelf.
return-claims-given-up = The book was given up as lost.
return-claims-withdrawn = Claim withdrawn. The loan goes on as before.
return-claims-brought = Recorded that the patron brought the book.
discharges-title = Discharge
discharges-record-link = Issue the discharge, the statement that this patron owes nothing
discharges-on-date-title = Statement on the date
discharges-on-date-hint = It says that today the patron has no loans and owes nothing. Nothing else changes: they go on borrowing.
discharges-closing-title = Close the record
discharges-closing-hint = For a patron who leaves the library: graduation, transfer, moving away. It issues the same statement and closes the record, all at once:
discharges-closing-holds = { $count ->
    [one] The hold is cancelled, without a notice. It does not come back, even if the closing is reversed.
   *[other] The { $count } holds are cancelled, without a notice. They do not come back, even if the closing is reversed.
}
discharges-closing-restricts = The patron no longer borrows or places holds, until the closing is reversed.
discharges-closing-enrolment = The enrolment, valid until { $date }, ends today.
discharges-closing-confirm = The patron is leaving the library
discharges-close = Close the record and issue the statement
discharges-closing-unconfirmed = Nothing changed. To close the record, check "The patron is leaving the library" and send it again.
discharges-closed = Record closed and statement issued. Print it below.
discharges-closed-now = The record is closed.
discharges-closed-by = Closed by { $login } on { $date }.
discharges-closed-on = Closed on { $date }.
discharges-closed-hint = While the closing holds, no other statement is issued. If the patron came back, or it was a mistake, reverse the closing below.
discharges-closed-already = The statement was not issued: the record is already closed.
discharges-reversal-reason = Why it is reversed
discharges-reversal-on-date = Reversing it makes its code no longer valid. Nothing else changes.
discharges-reversal-closing = Reversing it makes its code no longer valid and takes the restriction off. The enrolment ends again on the day it did before, unless it was renewed since. The cancelled holds do not come back.
discharges-reverse = Reverse the statement
discharges-reversed = Statement reversed.
discharges-reversed-by = Reversed by { $login } on { $date }.
discharges-reversed-on = Reversed on { $date }.
discharges-lifted-before = It came from the previous system, where it no longer kept the record closed.
discharges-reversed-already = It was already reversed, and nothing changed now.
discharges-unknown = This statement no longer exists. Open the page again.
discharges-reason-required = Write the reason: a statement is reversed only with one.
discharges-reason-long = The reason is too long: write at most 500 characters.
discharges-warnings = None of this stops the statement, but check it first:
discharges-warn-credit = The patron has { $amount } of unused credit.
discharges-warn-guarantees = The patrons they are the guarantor of owe { $amount }.
discharges-warn-holds = { $count ->
    [one] The patron has 1 hold.
   *[other] The patron has { $count } holds.
}
discharges-warn-restrictions = { $count ->
    [one] The patron has 1 restriction in force.
   *[other] The patron has { $count } restrictions in force.
}
discharges-issue = Issue the statement on the date
discharges-stopped-title = What stops the statement
discharges-stopped = The library issues the statement only to a patron with no loans and no debt. What stops it now:
discharges-stopped-loans = { $count ->
    [one] 1 item on loan
   *[other] { $count } items on loan
}
discharges-stopped-debt = { $amount } owed
discharges-credit-may-pay = There is { $amount } of unused credit. Apply it to the debt in the account.
discharges-see-loans = Go to the loans
discharges-see-account = Go to the account
discharges-issued = Statement issued. Print it below.
discharges-refused = The statement was not issued: the patron has a loan or a debt. See below what stops it.
discharges-not-offered = This library does not issue discharges. Whoever keeps the circulation policy turns them on in Administration, Policy choices, Discharge.
discharges-unknown-patron = This patron record no longer exists. Search for the patron again.
discharges-issued-title = Statements issued
discharges-none = No statement was issued to this patron.
discharges-kind-on-date = On the date
discharges-kind-closing = Closing
discharges-issued-on = Issued on { $date }
discharges-code = Code: { $code }
discharges-no-code = It came from the previous system and has no code.
discharges-print = Print the statement
discharge-paper-title = Discharge statement
discharge-paper-on-date = We state that { $name } had, on { $date }, no loans and no debts with this library.
discharge-paper-closing = We state that { $name } had, on { $date }, no loans and no debts with this library, and that their enrolment was closed on that day.
discharge-paper-issued = Issued on { $date }.
discharge-paper-id-number = ID number: { $number }
discharge-paper-check = Check this statement at { $address }
discharge-paper-check-on-site = Check this statement on the library's website, at /nada-consta
discharges-asked-by-patron = Asked by the patron on { $date }
discharges-asked-at-desk-by = Recorded at the desk by { $login } on { $date }
discharges-asked-at-desk = Recorded at the desk on { $date }
discharges-asked = Request recorded. Whoever issues discharges answers it.
discharges-asked-already = The patron already has a request waiting, made on { $date }. Nothing changed.
discharges-not-waiting = This request no longer waits: the patron withdrew it, or it was answered at another desk.
discharges-request-title = Request that waits
discharges-request-hint = Issuing below the statement that was asked for answers the request. If it cannot be issued, decline it.
discharges-request-waits = Whoever issues discharges answers it.
discharges-decline-reason = Why it is declined (the patron reads it)
discharges-decline = Decline the request
discharges-declined = Request declined. The patron reads the reason on their account.
discharges-ask-title = Request the discharge
discharges-ask-hint = Your account does not issue discharges. Record the request in the patron's name, and whoever issues them answers it.
discharges-ask-kind = Which statement
discharges-ask-closing-hint = The patron is leaving the library. When it is issued, the holds are cancelled and the record is closed.
discharges-ask = Record the request
discharge-class-title = Discharges for a class
discharge-class-hint = Issue the statement that they owe nothing to many patrons at once, such as a class that graduates. First you see who can have it and who cannot; nothing is issued before you confirm.
discharge-class-on-date-hint = They go on using the library, and nothing else changes.
discharge-class-closing-hint = They leave the library: the holds are cancelled, the record is restricted and the enrolment ends.
discharge-class-leaving = All these patrons are leaving the library
discharge-class-unconfirmed = Nothing changed. To close the records, check "All these patrons are leaving the library" and send it again.
discharge-class-see = See who can have it
discharge-class-preview = Nothing was issued yet
discharge-class-count = { $count ->
    [0] None of these patrons can have the statement now
    [one] 1 patron can have the statement
   *[other] { $count } patrons can have the statement
}
discharge-class-closes = Their records are closed: no more loans or holds until the closing is reversed
discharge-class-holds = { $count ->
    [one] 1 hold of theirs is cancelled
   *[other] { $count } holds of theirs are cancelled
}
discharge-class-cannot = { $count ->
    [one] 1 patron cannot have it; the reason is below
   *[other] { $count } patrons cannot have it; the reasons are below
}
discharge-class-do = { $count ->
    [one] Issue 1 discharge
   *[other] Issue { $count } discharges
}
discharge-class-left = Left out, and why
discharge-class-left-hint = The reason is the one of the day the statements were issued. Once it is solved, issue the statement on the page of the patron, or in another class.
discharge-class-can = Who can have it
discharge-class-empty = No patron was chosen. Type or scan the card numbers.
discharge-class-long = { $count } card numbers were typed, and a class takes at most { $limit }. Split the list.
discharge-class-moved = Nothing was issued. The preview said { $seen } patrons, and now { $now } can have the statement: something changed at another desk meanwhile. See the new preview and confirm again.
discharge-class-stopped = It stopped before the end. The statements already issued stay, and are in the list of classes below.
discharge-class-closed-before = The record was already closed
discharge-class-before = Classes before
discharge-class-none = No class yet.
discharge-class-number = Class
discharge-class-when = When
discharge-class-result = Result
discharge-class-one = Class { $class }
discharge-class-state-done = { $issued } of { $asked } patrons have the statement
discharge-class-state-stopped = Not finished: { $issued } of { $asked } patrons have the statement
discharge-class-state-reversed = Reversed; { $issued } of { $asked } patrons had the statement
discharge-class-done = Statements issued. Print each one below.
discharge-class-reversed-now = The statements of the class were reversed.
discharge-class-reversed = Reversed on { $about }
discharge-class-paper = Paper
discharge-class-print-of = Print the statement of { $name }
discharge-class-is-reversed = Reversed
discharge-class-nobody = No statement of this class is in the records.
discharge-class-reverse = Reverse the whole class
discharge-class-reversal-on-date = The codes are no longer valid. Nothing else changes.
discharge-class-reversal-closing = The codes are no longer valid and the restrictions come off. Each enrolment ends again on the day it did before, unless it was renewed since. The cancelled holds do not come back.
discharge-class-reverse-do = { $count ->
    [one] Reverse 1 statement
   *[other] Reverse { $count } statements
}
discharge-class-unknown = This class no longer exists. Open the list again.
discharge-class-ended = This class has already ended. Issue the statements that are missing in another class.
discharge-class-reversed-already = This class was already reversed, and nothing changed now.
discharge-class-size = The number of patrons sent does not fit in one step. Open the page again and see the preview.
discharge-requests-title = Requests for a discharge
discharge-requests-hint = The patrons who asked for the statement that they owe nothing, the oldest first. Open the patron to issue it or to decline the request.
discharge-requests-none = No request waits.
discharge-requests-range = Requests { $first } to { $last } of { $total }
discharge-requests-kind = Statement
discharge-requests-asked = Request
discharge-requests-ready = Nothing. It can be issued.
opac-discharge-title = Discharge
opac-discharge-intro = A statement from the library that you have no loans and owe nothing.
opac-discharge-closed = Your record was closed on { $date }, with a discharge. If you are coming back to the library, talk to the staff at the desk.
opac-discharge-waiting = You asked for the statement "{ $kind }" on { $date }. The request waits for the library's answer.
opac-discharge-withdraw = Withdraw the request
opac-discharge-withdrawn = You withdrew the request.
opac-discharge-declined = On { $date } the library declined your request for the statement "{ $kind }" for this reason:
opac-discharge-stopped = The library issues the statement only to a patron with no loans and no debt. What stops it now:
opac-discharge-stopped-next = Return the items and pay the debt at the library, and then ask here. See the details in
opac-discharge-on-date = On the date
opac-discharge-on-date-hint = To enrol again, renew a grant or for an administrative process. It says that today you have no loans and owe nothing. You go on using the library.
opac-discharge-ask-on-date = Ask for the statement on the date
opac-discharge-closing = Closing
opac-discharge-closing-hint = For those who are leaving: graduation, transfer, moving away. When the library issues it, your holds are cancelled, your enrolment ends and you can no longer borrow.
opac-discharge-closing-confirm = I am leaving the library
opac-discharge-ask-closing = Ask for the closing statement
opac-discharge-closing-unconfirmed = Nothing was asked. To ask for the closing statement, check "I am leaving the library" and send it again.
opac-discharge-asked = Your request was sent to the library.
opac-discharge-issued-now = Your statement was issued. Print it below.
opac-discharge-asked-already = You already have a request waiting, made on { $date }. Nothing changed.
opac-discharge-refused = The request was not sent: you have a loan or a debt. See below what stops it.
opac-discharge-not-offered = The library does not issue discharges here now. Ask at the desk.
opac-discharge-not-waiting = This request no longer waits: the library already answered it, or you withdrew it.
opac-discharge-reversed = The library reversed this statement on { $date }, and its code no longer holds.
opac-discharge-lifted-before = It came from the previous system, where it no longer held.
discharge-check-title = Check a discharge
discharge-check-hint = Type the code printed at the foot of the statement: 16 letters and digits.
discharge-check-code = Code
discharge-check-do = Check
discharge-check-confirmed = Confirmed.
discharge-check-on-date = On { $date }, this patron had no loans and no debts with the library.
discharge-check-closing = On { $date }, this patron had no loans and no debts with the library, and their enrolment was closed.
discharge-check-initials = Initials of the name
discharge-check-branch = Library
discharge-check-compare = Compare the initials, the day and the library with the paper you received.
discharge-check-not-confirmed = Not confirmed.
discharge-check-not-confirmed-next = Compare the code with the paper and try again. If it is still not confirmed, talk to the library that issued it.
discharge-check-wait = Too many codes were not confirmed. Wait { $minutes ->
    [one] 1 minute
   *[other] { $minutes } minutes
} and try again.
claims-list-title = Books to look for that patrons say they returned
claims-list-intro = Books on loan that a patron says are already back. They are in the order of the shelves, and no patron is named.
claims-list-intro-branch = Books on loan that a patron says are already back, and that should be at { $branch }. They are in the order of the shelves, and no patron is named. To see another branch, change it in the header.
claims-list-next = When you find one, check it in: that settles the claim and leaves the list. One seen in an inventory leaves it too.
claims-list-empty = No book to look for.
claims-list-range = Books { $first } to { $last } of { $total }.
claims-list-location = Location
claims-list-call-number = Call number
claims-list-made = Claimed on
claims-list-no-location = No location
claims-list-no-call-number = No call number
return-claim-error-loan = This patron no longer has this loan. Open the record again to see it as it is now.
return-claim-error-claimed = This loan already has a claim that the item was returned.
return-claim-error-note = A note has at most 1,000 characters.
return-claim-error-unknown = This patron has no such claim.
return-claim-error-open = This claim is still open: the item was not found yet.
return-claim-error-settled = This claim was already settled meanwhile. Open the record again to see how.
item-status-error-unknown = No such item.
item-status-error-stale = Someone changed this status meanwhile; check it and try again.
item-status-error-number = Choose a status from the list.
item-status-error-label = A name has 1 to 80 characters.
item-status-error-taken = Another number of this status has this name.
item-status-error-withdraw-on-loan = This item is on loan, and the library chose not to withdraw items on loan. Next: take the item back, then withdraw it, or change the choice under Administration.
item-status-error-withdraw-in-transit = This item is on its way to another branch, and the library chose not to withdraw items in transit. Next: check the item in where it arrives, then withdraw it, or change the choice under Administration.
status-names-title = Status names
status-names-hint = Name the numbers your library uses for each status. A number without a name shows the generic name.
status-names-number = Number
status-names-label = Name
status-names-remove = Remove name
desk-status-title = When the Item passes the desk
desk-status-hint = The library can say which "not for loan" status an Item gets when it is returned or lent: for example, an Item on order becomes available when it is returned for the first time. A circulation policy with a rule of its own does not follow the rules for all.
desk-status-empty = No rule: returning and lending leave the status as it is.
desk-status-moment = When
desk-status-check-in = The Item is returned
desk-status-check-out = The Item is lent
desk-status-from = Status it has
desk-status-to = Status it gets
desk-status-only-tell = Keep the status and tell the staff
desk-status-remove = Remove rule
desk-status-saved = Rules of the desk saved.
desk-status-error-number = The status must be a number from -99 to 99.
desk-status-error-same = The rule gives the status the Item already has. Choose another one.
desk-status-error-checkout = When an Item is lent, the rule must give a status. Telling the staff works only for returns.
desk-status-error-fills = Only a status below zero can be left out of the holds. An Item with one above zero fills no hold already.
shelf-rule-title = Where the Item goes when it passes the desk
shelf-rule-hint = The library can say that an Item changes location when it is returned or lent: for example, a returned Item goes to the shelving cart, or a new book goes to the shelves after its first loan. A rule for every Item of a branch counts alone, and the other rules of that branch do not. An Item that only passes through a location goes back to its own when it is lent.
shelf-rule-empty = No rule: returning and lending leave the Item in its location.
shelf-rule-branch = Branch
shelf-rule-from = Items
shelf-rule-to = Location it goes to
shelf-rule-any = Every Item
shelf-rule-nowhere = Items without a location
shelf-rule-own = Its own location
shelf-rule-no-location = No location
shelf-rule-in-passing = { $place }, in passing
shelf-rule-passing = Only passes through: the Item keeps its own location
shelf-rule-error-same = The rule sends the Items to the location they already have. Choose another one.
shelf-rule-error-branch = The rule uses a location of another branch. Choose locations of the same branch.
no-renewal-title = Items whose loans are not renewed
no-renewal-hint = For example, a library may leave the collection of new books out of renewals, so that each one goes around sooner. One of these is enough for the loan not to be renewed, at the desk, in the OPAC, at the self-service terminal or by itself. How many times the others are renewed is in the circulation rules.
no-renewal-empty = None: every loan is renewed as the circulation rules say.
no-renewal-items = Items
no-renewal-remove = Renew again
no-renewal-group-collections = Collections
no-renewal-group-locations = Locations
no-renewal-group-policies = Circulation policies
no-renewal-no-collection = Items without a collection
no-renewal-no-location = Items without a location
no-renewal-collection = Items of the collection { $place }
no-renewal-location = Items of the location { $place }
no-renewal-policy = Items of the circulation policy { $policy }
no-renewal-status = Items marked: { $status }
no-renewal-error-number = No Item is marked with this status. Choose another one.
no-renewal-error-unknown = The library no longer has this collection, location or policy. Choose another one.
no-hold-status-title = Statuses whose Items fill no hold
no-hold-status-hint = An Item with a "not for loan" status above zero fills no hold. One with a status below zero, such as on order, is set aside for the first hold when it is returned. Put here the ones below zero that should not be, such as an Item still being processed.
no-hold-status-empty = None: every status below zero fills holds.
no-hold-status-number = Status number, from -99 to -1
no-hold-status-remove = Fill holds again
checkin-place-moved = The Item goes from "{ $from }" to "{ $to }".
checkin-status-moved = The status of the Item changed from "{ $from }" to "{ $to }".
checkin-status-told = Status of this Item: { $status }.
checkin-lost-refunded = The replacement charge was refunded: { $amount }.
checkin-processing-refunded = The processing fee was refunded: { $amount }.
checkin-lost-fine-restored = The overdue fine stopped by the loss counts again.
found-item-came-back-late = No money was given back: the item was lost for { $days } days, and the library gives nothing back from { $limit } days on (Administration, Debt and fines). To give it back anyway, refund the charge on the patron's account.
found-item-paid-long-ago = No money was given back: the replacement was paid { $days } days ago, and the library gives it back only up to { $limit } days after the payment (Administration, Debt and fines). To give it back anyway, refund the charge on the patron's account.
credits-paid-by-themselves = Credits paid { $amount } of what the patron owed.
credits-renewed-loans = { $count ->
    [one] That paid the fine of a late loan, and the loan was renewed.
   *[other] That paid the fines of { $count } late loans, and the loans were renewed.
}
checkin-lost-fine-charged = The overdue fine up to today was charged: { $amount }.

import-postgres-file = PostgreSQL dump (text or custom format)
import-postgres-inventory = Inspect PostgreSQL tables
import-pg-table = Source table
import-pg-columns = COPY columns
import-pg-rows = Rows
import-pg-nulls = Null fields
import-pg-empty = Empty fields
import-pg-large-objects = Large objects not read
import-pg-large-objects-help = They are files kept inside the database, such as covers or digital copies, and not table rows.

import-dump-file = Database dump
import-dump-open = See the tables of the dump
import-dump-help = A database dump has many tables in one file. Choose the tables that a recipe will read. Only names and row counts are shown, never what is in the rows.
import-dump-title = Tables of the dump
import-dump-choose-help = Mark the tables you want. Under each one, mark the columns that should stay out, such as passwords and images. The chosen tables become a new source set, and the dump stays as it is.
import-dump-total = Tables in the dump: { $count }
import-dump-leave-out = Columns to leave out
import-dump-columns = Columns: { $count }
import-dump-partial = missing in some rows, so it has to stay out
import-dump-unnamed = The dump does not say the names of its columns, so it cannot be used.
import-dump-empty = This dump has no table.
import-dump-stage = Make a source set with these tables
import-dump-choose = No table was marked. Mark at least one.
import-dump-too-many = A source set takes up to 64 tables. Mark fewer, and make another set with the rest.
import-dump-refused = The set was not made, and what you marked is still here. The details say which table, column and row were refused. Next: mark that column to stay out, or take the table off.
import-dump-unread = The tables of this file could not be read. The details say where the reading stopped. Next: check that the file is a PostgreSQL or MySQL dump, and bring it again if it is cut short.
import-dump-kept = The dump is still stored
import-dump-kept-help = Its chosen tables are in this set now. If you need no other table, you can delete the set that holds the dump, with these files:
import-dump-remove = Delete the dump

import-source-set = Source set
import-source-files = Files from the same source installation
import-source-stage = Stage source set
import-source-position = Member
import-source-hint = Detected format (provisional)
import-source-bytes = Bytes
import-source-duplicate = Same content as member
import-source-verify = Verify source integrity
import-source-verified = All source files verified.
import-source-koha-backup = Full Koha backup
import-source-parent = SHA-256 of the original archive
import-rel-method = Source of field mappings
import-rel-explicit = Explicit recipe
import-rel-plan = Recipe JSON (v2). Use each source’s SHA-256 from the inventory, or null for an absent role.
import-rel-from = First child row to show
import-rel-review = Review relationships
import-rel-datasets = Source datasets
import-rel-role = Dataset role
import-rel-absent = Parent dataset absent
import-rel-parents = Distinct linked parents
import-rel-max = Maximum children per parent
import-rel-evidence = Recipe, digests, row decisions and byte offsets
import-rel-many = Many to one
import-rel-one = One to one
import-rel-resolved = Resolved
import-rel-missing = Missing component
import-rel-null = Null component
import-rel-empty = Empty component
import-rel-invalid = Invalid component
import-rel-conflict = Contradictory identity
import-rel-duplicate = Duplicate child identity
import-rel-orphan = Orphan reference
import-rel-ambiguous = Ambiguous parent
import-rel-cardinality = Cardinality conflict
import-rel-page = Source rows on this page (line @ byte offset)
import-rel-child = Child
import-rel-outcome = Decision
import-rel-target = Parent candidates
import-rel-lineage = Ancestors
import-recipe-text = Import recipe (JSON, version 1 or 2). It names each source by its SHA-256 from the inventory.
import-recipe-review = Rehearse recipe
import-propose = Propose recipe
import-propose-help = Reads every table of the set, finds the columns that refer to other tables and proposes a draft recipe. Nothing is imported or saved, and every column waits for your decision.
import-propose-title = Proposed recipe
import-propose-nothing-stored = Nothing is saved yet. Choose what is in doubt, propose again if you like, then review the recipe.
import-propose-subject = Table that describes the titles
import-propose-written = References in the draft
import-propose-child = Column
import-propose-parent = Refers to
import-propose-by = Decided by
import-propose-by-you = You
import-propose-by-values = The values
import-propose-by-source = The dump
import-propose-primary = Primary keys declared by the dump
import-propose-declared = declared by the dump
import-propose-disagreements = The dump and the values disagree
import-propose-disagreements-help = The dump declares that these columns refer to one table, and their values point to another. Choose the right one, or leave it undecided.
import-propose-with-orphans = References with rows that match nothing. Declare them in the recipe text if you confirm them.
import-propose-orphans = Rows that match nothing
import-propose-orphan-values = Values that match nothing
import-propose-alternatives = References in doubt
import-propose-alternatives-help = The values alone do not settle these columns. Choose the table each one refers to, or leave it undecided.
import-propose-rows = Rows
import-propose-distinct = Different values
import-propose-none = Leave undecided
import-propose-matched = Rows that match
import-propose-weight = Weight
import-propose-competing = other tables hold the same values
import-propose-again = Propose again with these choices
import-propose-review = Review this recipe
import-recipe-offerable = Recipe ready for import
import-recipe-blocked = Recipe complete, but the rehearsal found problems
import-recipe-draft = Draft recipe: a decision is pending or no column maps to the title
import-recipe-digest = Recipe SHA-256
import-recipe-valid = Valid rows
import-recipe-invalid = Invalid rows
import-recipe-blank = Blank rows
import-recipe-first-invalid = First invalid row
import-recipe-keys = Primary keys
import-recipe-blank-keys = Blank keys
import-recipe-duplicate-keys = Duplicate keys
import-recipe-references = References
import-recipe-blank-references = Blank references
import-recipe-unresolved = References without a parent
import-recipe-orphans = Orphan rows
import-recipe-orphans-left-out = Left out, as confirmed
import-recipe-personal = Preserved columns that look like personal data
import-recipe-personal-hint = Most cells in these columns look like e-mail addresses, CPFs or phone numbers, and an import does not keep personal data. Change these columns to “ignore” so nothing of them is kept, or map them to a description field.
import-recipe-ignore = Ignore: keep nothing of this column
import-recipe-download = Download the saved recipe
import-recipe-columns = Destination of each column
import-recipe-header = Header
import-recipe-apply = Rehearse with these choices
import-recipe-diagnosis = Column diagnosis
import-recipe-diagnosis-help = What the rehearsal saw in each column with a destination or in a key, before you decide. A cleaning step changes only how the value is read; the file you sent stays as it is.
import-recipe-column-values = Filled values
import-recipe-column-findings = What was seen
import-recipe-column-step = Cleaning
import-recipe-column-key = Key only
import-recipe-column-first = first in row
import-recipe-column-refused = Refused by the destination
import-recipe-column-refused-before = Refused without the cleaning
import-recipe-column-cleaned = Rewritten by the cleaning
import-recipe-column-several = More than one value where one fits
import-recipe-column-blank = Blank
import-recipe-column-blank-required = Blank, but required
import-recipe-column-spaced = With spaces around the value
import-recipe-form-plain = Digits only
import-recipe-form-separated = Digits with separators
import-recipe-form-iso = Date as year-month-day
import-recipe-form-day-first = Date with the day first
import-recipe-form-month-first = Date with the month first
import-recipe-form-day-or-month-first = Date with the day or the month first
import-recipe-form-year-first = Date with the year first, in another spelling
import-recipe-form-other = In another form
import-recipe-step-none = No cleaning
import-recipe-step-trim = Remove spaces around the value
import-recipe-step-identifier = Remove hyphens, spaces and full stops from numbers
import-recipe-step-date-dmy = Read dates as day, month, year
import-recipe-step-date-mdy = Read dates as month, day, year
import-recipe-step-date-ymd = Read dates as year, month, day
import-recipe-step-left = refused values left:
import-recipe-canonical = Recipe in canonical form
import-recipe-again = Rehearse again
import-recipe-write = Write to catalog
import-recipe-write-help = Writes the main table's rows in pages of 1,024. Each page shows what it will do and is written only when you confirm it. Stored records are never changed.
import-recipe-match = Match existing records by
import-recipe-match-default = ISBN, then ISSN, when the recipe maps them
import-recipe-match-isbn = ISBN
import-recipe-match-issn = ISSN
import-recipe-match-none = No matching
import-recipe-create-anyway = Create a new record even when one matches
import-recipe-write-review = Review the next page
import-recipe-page-review = Review of the next page
import-recipe-written = Page written to the catalog
import-recipe-page = Rows
import-recipe-rule = Matching:
import-recipe-created = Records created
import-recipe-bound = Rows linked to records
import-recipe-sample = First new records
import-recipe-new = New records
import-recipe-imported = Already imported, unchanged
import-recipe-differs = Already imported, different
import-recipe-matched = Matched to an existing record or to an earlier row
import-recipe-refused = Refused
import-recipe-preserved = Preserved columns, kept outside the description
import-recipe-other-members = Other tables, not written
import-recipe-kept = Preserved columns kept with the records of this page
import-recipe-kept-column = Column
import-recipe-kept-cells = Filled cells kept
import-recipe-differs-rows = Rows already imported with different values
import-recipe-row = Row
import-recipe-properties = Differing fields
import-recipe-change = What changed
import-recipe-edited-here = Edited in Elzevir
import-recipe-changed-source = Changed in the source
import-recipe-refused-rows = Rows that cannot be written, so this page cannot be confirmed
import-recipe-confirm = Write this page
import-recipe-next = Review the next page
import-recipe-items = Items
import-recipe-items-on-subject = The Items are described on the main table's rows, in its Item columns above.
import-recipe-item-columns = Destination of each column of the Items table
import-recipe-without-barcode = Accept Items without a barcode; they are written without one
import-recipe-items-again = Review this page again with this choice
import-recipe-items-new = New Items
import-recipe-items-imported = Items already imported, unchanged
import-recipe-items-differs = Items already imported, different
import-recipe-items-matched = Matched to existing Items by barcode
import-recipe-items-refused = Refused Items
import-recipe-items-created = Items created
import-recipe-items-bound = Item rows linked to existing Items
import-recipe-items-sample = First new Items
import-recipe-items-barcode = Barcode
import-recipe-items-call-number = Call number
import-recipe-items-no-barcode = No barcode
import-recipe-items-differs-rows = Item rows already imported with different values
import-recipe-items-refused-rows = Item rows that cannot be written, so this page cannot be confirmed
import-recipe-items-left-out = Item rows left out because they reach no title, never written
import-recipe-items-reason = Reason
import-recipe-item-refused-title = Its title row is refused
import-recipe-item-refused-repeated-identity = Another row has the same key
import-recipe-patrons = Patrons
import-recipe-patrons-text = Import recipe for these patrons (JSON, version 4)
import-recipe-patrons-draft = Draft recipe: a decision, the agency, the enrolment date, the branch or the category is pending
import-recipe-patrons-propose = Propose recipe
import-recipe-patrons-propose-help = Reads the files and proposes a draft recipe from the column names and from columns of ID numbers or e-mail addresses. Nothing is imported, and you review every choice before writing.
import-recipe-patrons-proposed = Proposed from the files
import-recipe-patrons-proposed-column = Column
import-recipe-patrons-proposed-from = Read from
import-recipe-patrons-evidence-header = The column name
import-recipe-patrons-evidence-cpf = ID numbers in its cells
import-recipe-patrons-evidence-email = E-mail addresses in its cells
import-recipe-patrons-other-keys = Other columns that can be the key:
import-recipe-patrons-agency = Agency of the external ids
import-recipe-patrons-enrolled = Enrolment date
import-recipe-patrons-branch = Home branch
import-recipe-patrons-category = Category
import-recipe-patrons-pending = Not chosen yet
import-recipe-patrons-fixed = The same for every row: id
import-recipe-patrons-mapped = Read from column
import-recipe-patrons-values = source values
import-recipe-patrons-rows = Rows
import-recipe-patrons-reasons = Refused rows by reason
import-recipe-patrons-write = Write patrons
import-recipe-patrons-write-help = Writes the patrons in pages of 1,024 rows. Each page shows what it will do and is written only when you confirm it. Stored patrons are never changed, and refused rows are skipped.
import-recipe-patrons-after-catalog = The patron pages come after every catalog page is written. Each page shows what it will do and is written only when you confirm it; stored patrons are never changed.
import-recipe-patrons-written = Page of patrons written
import-recipe-patrons-created = Patrons created
import-recipe-patrons-new = New patrons
import-recipe-patrons-matched = Already imported, unchanged
import-recipe-patrons-differs = Already imported, different; not overwritten
import-recipe-patrons-refused = Refused, not written
import-recipe-patrons-refused-rows = Rows this page skips
import-recipe-patron-key = The key is missing
import-recipe-patron-duplicate-key = The key repeats an earlier row
import-recipe-patron-external-id = The key is too long or has a control character
import-recipe-patron-cardnumber = The card number is missing or too long
import-recipe-patron-surname = The surname is missing or too long
import-recipe-patron-first-name = The first name is too long
import-recipe-patron-cpf = The ID number has invalid check digits
import-recipe-patron-date-of-birth = The date of birth is not a date or falls after enrolment
import-recipe-patron-email = The e-mail address is not valid
import-recipe-patron-phone = The phone number is too long
import-recipe-patron-address = The address is too long
import-recipe-patron-expires = The expiry is not a date or falls before enrolment
import-recipe-patron-staff-note = The staff note is too long
import-recipe-patron-branch = The branch is missing, not in its map or does not exist
import-recipe-patron-category = The category is missing, not in its map or does not exist
import-recipe-patron-duplicate-cardnumber = Another row has the same card number
import-recipe-patron-duplicate-cpf = Another row has the same ID number
import-recipe-patron-cardnumber-taken = Another patron holds this card number
import-recipe-patron-cpf-taken = Another patron holds this ID number
import-recipe-patron-required-field = The category requires an additional field the recipe cannot fill
import-recipe-item-refused-field = A value cannot be stored in its field
import-recipe-item-refused-missing-barcode = No barcode, and Items without one are not accepted
import-recipe-item-refused-repeated-barcode = An earlier row has the same barcode
import-recipe-item-refused-barcode-taken = An Item of another record has this barcode
import-recipe-item-refused-other-instance = Already imported on another record; an Item never moves
import-recipe-refused-ambiguous = Its identifier matches more than one stored record
import-recipe-refused-too-many-copies = It has more copies than one page writes
import-recipe-refused-link = One of its links is refused
import-recipe-links = Links
import-recipe-links-help = Authors, subjects and the place of publication read from the source. Each mapping is added and changed in the recipe text below; a main table column that a mapping reads takes the destination “link”.
import-recipe-link-decision = Link: read by a link mapping
import-recipe-link-role = What it links
import-recipe-link-shape = Where the headings are
import-recipe-link-columns = Columns read
import-recipe-link-counts = Rehearsal
import-recipe-link-contribution = Contributors
import-recipe-link-subject = Subjects
import-recipe-link-place = Place of publication
import-recipe-link-on-subject = In the main table
import-recipe-link-to-one = In a table the main one points to
import-recipe-link-junction = In a table reached through a junction table
import-recipe-link-via = through table
import-recipe-link-heading = Heading
import-recipe-link-kind = Kind
import-recipe-link-relator = Role
import-recipe-link-identifier = Identifier
import-recipe-link-given = Links
import-recipe-link-left-out = Left out (no parent row)
import-recipe-link-blank = Blank headings
import-recipe-link-refused = Refused link rows
import-recipe-link-first-refused = First refused (table.row)
import-recipe-link-row = Link row (table.row)
import-recipe-link-refused-unknown-kind = Its kind is not in the recipe's list
import-recipe-link-refused-dangling = It points to a row that does not exist
import-recipe-link-refused-identifier = Its identifier is neither a web address nor a control number
import-recipe-link-refused-unpaired = Its kinds, roles or identifiers cannot be paired with the headings
import-recipe-link-refused-too-many = The title has too many links
import-recipe-link-refused-heading = The catalog would refuse its heading: its identifiers point to an authority of another kind, or to more than one

import-inspect = Inspect source
import-inspect-reader = Structural reader
import-keys-csv = Compare keys with all other files · UTF-8 CSV (comma)
import-keys-semicolon = Compare keys with all other files · UTF-8 CSV (semicolon)
import-keys-tsv = Compare keys with all other files · UTF-8 TSV
import-composite-csv = Inspect composite keys and paths · UTF-8 CSV (comma)
import-composite-semicolon = Inspect composite keys and paths · UTF-8 CSV (semicolon)
import-composite-tsv = Inspect composite keys and paths · UTF-8 TSV
import-composite-paths = Two-step paths for review
import-roles-csv = Inspect junction tables · UTF-8 CSV (comma)
import-roles-semicolon = Inspect junction tables · UTF-8 CSV (semicolon)
import-roles-tsv = Inspect junction tables · UTF-8 TSV
import-junction-input = Optional JSON plan for a junction or column reader. Leave blank for a fresh review.
import-fields-review = Review description fields
import-fields-help = Choose a Work or Instance text field or an identifier (ISBN, ISSN or DOI) for each column. Use “pending” to decide later or “preserve” to keep the column only in the private original. The check reads all rows without saving records.
import-fields-wait = Decide later
import-fields-keep = Keep only in the original
import-fields-check = Check these choices
import-fields-pending = Some fields need a decision before rows can be checked.
import-fields-title = Select a column for the Work title.
import-fields-checked = All nonblank rows passed the description checks. No records were saved.
import-fields-refused = Review the rows below. At least one description failed or there were no descriptions.
import-fields-valid = Valid descriptions
import-fields-invalid = Invalid descriptions
import-fields-blank = Blank rows
import-fields-preserved = Nonempty cells kept only in the original
import-fields-first = First invalid row including the header
import-fields-plan = Copy the JSON plan for this revision
import-junction-slots = Files in plan order
import-junction-copy = Copy this private JSON plan to check another export from the same source.
import-junction-proposed = Review the proposed mapping. No links have been created.
import-junction-compatible = The current evidence supports the same mapping. No links have been created.
import-junction-origin = The declared source changed. Review the source before reusing a plan.
import-junction-delimiter = The separator differs from the plan. Check the selected reader.
import-junction-none = No single junction satisfies all checks. Review the evidence below.
import-junction-ambiguous = The headers or record columns cannot identify each table unambiguously.
import-junction-layout = The tables, headers or record evidence changed. Review the new layout.
import-junction-changed = The junction or its key assignments changed. Review the references again.
import-roles-total = Possible junctions · no links created
import-roles-left = First key → file · columns
import-roles-right = Second key → file · columns
import-roles-witness = Rows · first parent, junction, second parent
import-roles-distinct = Distinct associations
import-roles-repeated = Repeated associations
import-roles-structural = Many-to-many pattern · check the record classes
import-roles-catalog = Catalog and authority records · verify the role
import-roles-alternatives = Several possible junctions
import-roles-shared = Shared key column
import-roles-branching = Insufficient evidence in both directions
import-roles-junction-records = Record content in the possible junction
import-roles-parent-records = Incomplete or conflicting parent records
import-keys-compared = Column pairs compared
import-keys-overlap = Pairs sharing values · no links created
import-keys-dropped = Files left out by a comparison limit · no pair is a candidate
import-keys-child = Child file · columns
import-keys-member = Parent file number
import-keys-parent = Parent columns
import-keys-blank = Blank references
import-keys-matches = One matching parent
import-keys-orphans = Missing parent
import-keys-multiple = Multiple parents
import-keys-cardinality = Observed relationship
import-keys-candidate = Candidate · verify the roles
import-keys-candidate-orphans = Candidate with orphans · review each missing parent
import-keys-competing = Several keys cover every reference
import-keys-incomplete = Blank or duplicate parent key
import-evidence-csv = Inspect columns · UTF-8 CSV (comma)
import-evidence-semicolon = Inspect columns · UTF-8 CSV (semicolon)
import-evidence-tsv = Inspect columns · UTF-8 TSV
import-evidence-data = Data rows inspected for suggestions only
import-evidence-catalog = Data rows · bibliographic records detected
import-evidence-authorities = Data rows · authority records detected
import-evidence-mixed = Data rows · bibliographic and authority records detected
import-evidence-undetermined = Data rows · record class uncertain
import-evidence-only-catalog = Rows with bibliographic records only
import-evidence-only-authorities = Rows with authority records only
import-evidence-both = Rows with both record classes
import-evidence-neither = Rows without a recognized record prefix
import-evidence-unresolved = Rows with at least one invalid or unresolved record
import-evidence-records = Records in cells
import-evidence-summary = Bibliographic { $catalog } · authorities { $authorities } · invalid { $invalid } · unresolved { $unresolved }
import-evidence-review-records = Review embedded records
import-evidence-filled = Filled cells
import-evidence-distinct = Distinct values
import-evidence-capped = More than 256
import-evidence-zeroes = Numbers with leading zeroes
import-evidence-label = Header suggests
import-evidence-isbn = Valid ISBNs
import-evidence-issn = Valid ISSNs
import-evidence-doi = Recognized DOIs
import-evidence-targets = Possible destinations
import-evidence-likely = Likely · review before mapping
import-evidence-competing = Another column suggests the same destination
import-evidence-ambiguous = Ambiguous · review the evidence
import-evidence-incompatible = Values contradict the header
import-evidence-unmapped = No suggestion
import-inspect-xml = MARCXML report
import-inspect-measure = Table or measure
import-inspect-records = Bibliographic descriptions
import-inspect-proposals = External copy proposals
import-inspect-internal = Embedded holdings (952)
import-inspect-first = First 50 source locations
import-inspect-offset = First tuple (byte)
import-inspect-columns = Columns or tuple width
import-inspect-pending = Unevaluated expressions
import-inspect-proposed = External holding proposed
import-inspect-conflict = Identifiers disagree
import-inspect-duplicate = Repeated barcode
import-inspect-review = Review external fields
import-inspect-embedded = Embedded holdings present
import-inspect-line = Line
import-inspect-prefix = Prefix (byte)
import-inspect-xml-start = XML (byte)
import-inspect-suffix = External block (byte)
import-inspect-end = Exclusive end (byte)
import-authority-records = MARC21 authorities
import-authority-unqualified = Records without a qualified key
import-authority-conflicts = Records with a duplicate key
import-authority-variants = Variant forms
import-authority-resolved = References resolved within this file
import-authority-pending = Pending references
import-authority-unprojected = Fields with unprojected information
import-patron-plan = Patron mapping (JSON)
import-patron-review = Review patron registrations
patron-batches-title = Changes to many patrons
patron-batches-hint = Each change of many patrons at once has a number. Open one to see who changed, or to undo it as a whole.
patron-batches-found = { $count ->
    [0] No change of many patrons yet
    [one] 1 batch
   *[other] { $count } batches
}
patron-batch-pages = Pages
patron-batch-number = Batch
patron-batch-change = Change
patron-batch-made = Made on
patron-batch-state = Result
patron-batch-state-done = { $changed } of { $asked } patrons changed
patron-batch-state-stopped = Not finished: { $changed } of { $asked } patrons changed
patron-batch-state-undone = Undone; { $changed } of { $asked } patrons had changed
patron-batch-change-expires = End of the enrolment: { $day }
patron-batch-change-category = Category: { $category }
patron-batch-change-with-expires = , with the enrolment until { $day }
patron-batch-change-with-notices = , with the notices of the category
patron-batch-change-branch = Home branch: { $branch }
patron-batch-change-field = { $field }: { $value }
patron-batch-value-category = { $category }, enrolled until { $day }
patron-batch-gone = number { $number } (deleted)
patron-batch-title = Batch { $batch }
patron-batch-new-title = Change many patrons
patron-batch-new-hint = Choose the patrons and the change, and see what it would do. Nothing is written before you confirm.
patron-batch-who = Which patrons
patron-batch-by-sent = { $count ->
    [one] 1 patron sent by another page
   *[other] { $count } patrons sent by another page
}
patron-batch-by-cards = The card numbers below
patron-batch-cards = Card numbers
patron-batch-cards-hint = One on each line, typed, pasted or read with the scanner. At most 1,000.
patron-batch-by-filter = Everyone who matches what is filled below
patron-batch-any = Any
patron-batch-from = Enrolment ends from
patron-batch-to = to
patron-batch-ages = Age
patron-batch-ages-over = Over the greatest age of their category
patron-batch-ages-under = Under the least age of their category
patron-batch-what = What to change
patron-batch-expires = New end of the enrolment
patron-batch-year = 12 months from today is { $day }.
patron-batch-what-hint = A batch changes one thing. Mark it and fill in the box beside it; the other boxes do not count.
patron-batch-choose = Choose
patron-batch-new-category = New category
patron-batch-new-branch = New branch
patron-batch-new-value = New value of { $field }
patron-batch-clear = Leave it empty
patron-batch-field-only = Only for the category { $category }.
patron-batch-move-hint = Nothing was changed yet. Choose what every patron of the batch takes from the new category, and see what will change.
patron-batch-move-notices = Use the notices of the category in place of each patron's own
patron-batch-see = See what will change
patron-batch-preview = What will change
patron-batch-changing = { $count ->
    [0] No patron would change
    [one] 1 patron changes
   *[other] { $count } patrons change
}
patron-batch-right = { $count ->
    [one] 1 patron already has this value
   *[other] { $count } patrons already have this value
}
patron-batch-gone-since = { $count ->
    [one] 1 patron was anonymized or deleted since, and is left out
   *[other] { $count } patrons were anonymized or deleted since, and are left out
}
patron-batch-left-category = { $count ->
    [one] 1 patron is left as they are: the field { $field } is not for their category
   *[other] { $count } patrons are left as they are: the field { $field } is not for their category
}
patron-batch-left-waiting = { $count ->
    [one] 1 registration waiting for acceptance is left as it is; accept it in the list of registrations
   *[other] { $count } registrations waiting for acceptance are left as they are; accept them in the list of registrations
}
patron-batch-left-guarantor = { $count ->
    [one] 1 patron is left as they are: they have a guarantor, and the new category is not for who has one; change them on their record
   *[other] { $count } patrons are left as they are: they have a guarantor, and the new category is not for who has one; change them on their records
}
patron-batch-outside-ages = { $count ->
    [one] 1 of them would be outside the ages of { $category }
   *[other] { $count } of them would be outside the ages of { $category }
}
patron-batch-unknown = { $count } card numbers were not found; the first ones are below
patron-batch-not-found = Card numbers not found:
patron-batch-shown = The first { $shown } of { $total }:
patron-batch-do = { $count ->
    [one] Change 1 patron
   *[other] Change { $count } patrons
}
patron-batch-before = Before
patron-batch-after = After
patron-batch-since = (now: { $value })
patron-batch-moved = Nothing was changed. The preview said { $seen } patrons, and now { $now } would change: someone edited a patron meanwhile. See the new preview and confirm again.
patron-batch-stopped = The change stopped before its end. What was done is in the list of batches, where it can be undone.
patron-batch-done = Done.
patron-batch-undone-now = The batch was undone.
patron-batch-undone = Undone on { $about }
patron-batch-changed-since = { $count ->
    [one] 1 patron stays as they are when the batch is undone: they changed since, or the value before no longer exists or fits
   *[other] { $count } patrons stay as they are when the batch is undone: they changed since, or the value before no longer exists or fits
}
patron-batch-undo = Undo this batch…
patron-batch-undo-hint = { $count ->
    [one] 1 patron gets back the value they had before the batch.
   *[other] { $count } patrons get back the value they had before the batch.
}
patron-batch-undo-do = { $count ->
    [one] Undo for 1 patron
   *[other] Undo for { $count } patrons
}
patron-batch-nobody = No patron of this batch is left to show: it changed nobody, or their records were anonymized or deleted.
patron-batch-error-empty = No patron was chosen. Type the card numbers, or fill at least one field of the filter.
patron-batch-error-list = { $count } card numbers were typed, and a list takes at most { $limit }. Split the list, or use the filter.
patron-batch-error-many = The filter finds { $count } patrons, and a batch takes at most { $limit }. Fill another field of the filter.
patron-batch-error-date = A date could not be read. Choose it again.
patron-batch-error-no-date = The new end of the enrolment is missing. Choose the date.
patron-batch-error-no-category = The new category is missing. Choose it, or mark another change.
patron-batch-fee = Enrolment fee: { $amount } added to the account of each patron who changes.
patron-batch-error-no-branch = The new branch is missing. Choose it, or mark another change.
patron-batch-error-no-value = Give { $field } a value, or mark “Leave it empty” when it may be empty; one of the two, not both.
patron-batch-error-form = What was chosen in a list could not be read. Choose it again.
tool-patron-sheet = Import patrons from a Koha spreadsheet
patron-sheet-title = Import patrons from a Koha spreadsheet
patron-sheet-intro = A CSV whose first line names Koha's patron columns (cardnumber, surname, firstname, branchcode, categorycode, patron_attributes, guarantor_id…). Preview first: nothing is written until you send the file again with Import.
patron-sheet-file = CSV file
patron-sheet-matchpoint = Match patrons by (cardnumber, external_id, or the code of a unique additional field)
patron-sheet-overwrite = Overwrite patrons that match
patron-sheet-overwrite-passwords = Also overwrite their OPAC passwords
patron-sheet-preserve-fields = Replace only the additional fields the file names
patron-sheet-preserve = Columns a matched patron keeps (separated by commas)
patron-sheet-expiry = Expiry
patron-sheet-expiry-kept = From the file, else from the category
patron-sheet-expiry-enrolment = From the category, counted from the enrolment
patron-sheet-expiry-today = From the category, counted from today
patron-sheet-expiry-existing = From the category, counted from the current expiry
patron-sheet-defaults = Default values, one COLUMN=VALUE per line
patron-sheet-do-preview = Preview
patron-sheet-do-import = Import
patron-sheet-preview = Preview: nothing was written
patron-sheet-written = Imported
patron-sheet-imported = New patrons
patron-sheet-overwritten = Patrons overwritten
patron-sheet-already = Already in the library
patron-sheet-invalid = Lines refused
patron-sheet-restrictions = Restrictions added
patron-sheet-lines = Lines by number
patron-sheet-line = Line
patron-sheet-why = What happened
patron-sheet-column = Column
patron-sheet-not-kept = Columns the Elzevir does not keep (lines with a value)
patron-sheet-again = To import, choose the file again and press Import.
patron-sheet-unreadable = The file could not be read: it is not a CSV in UTF-8, it is larger than 8 MiB or has more than 10,000 patrons, or a default names a column that is not read.
import-patron-done = Patron import confirmed
import-patron-create = New registrations
import-patron-unchanged = Existing registrations with the same data
import-patron-confirm = Confirm registrations
import-authority-plan = Authority mapping (JSON)
import-authority-review = Review authorities
import-authority-done = Authorities confirmed
import-authority-create = New authorities
import-authority-unchanged = Unchanged authorities
import-authority-confirm = Confirm authorities
import-authority-linked = Linked bibliographic occurrences
import-authority-linked-contributions = Contributions linked in previously imported works
import-authority-local-linked = Local references linked by this selection
import-authority-local-already = Local references already linked
import-authority-local-missing = Local references without a selected authority
import-authority-linked-subjects = Subjects linked in previously imported works
import-authority-pending-contributions = Pending contributions from this origin after approval (previous works)
import-authority-pending-subjects = Pending subjects from this origin after approval (previous works)

studio-title = Report Studio
studio-scope = Each run reads the whole collection of this institution and shows the total.
studio-scope-sql = A query in SQL reads only the first 1,000 rows of its source, in key order, and shows up to 100 results.
studio-all-methods = All editors
studio-method = Editor
studio-blocks = Blocks
studio-sql = Analytical SQL
studio-value = Integer parameter (:value)
studio-preview = Run preview
studio-noscript = Enable JavaScript to edit the blocks. The initial report can be run with this form.
studio-summary-title = Full collection summary
studio-find-column = Find a column
studio-column-hint = Search by label or field ID. Selected columns stay visible. Enter focuses the first available match. Escape clears the search.
studio-column-count = Available matches
studio-column-empty = No matching columns available. Clear the search or review your selection.
studio-columns = Columns in display order
studio-filter = Filter expression
studio-compare-field = Compare a field
studio-all-operators = All operators
studio-compare-hint = Choose a field to see its comparisons and use it when applying an operator. Press Escape in the search box to clear both filters.
studio-find-operator = Find an operator
studio-no-operators = No matching operators.
studio-sockets = Choose an operator, then apply it to a condition socket. You can also drag the operator into the socket. AND, OR and NOT wrap the current condition.
studio-equal = Equals parameter
studio-not-equal = Differs from parameter
studio-less = Less than parameter
studio-less-or-equal = At most the parameter
studio-greater-or-equal = At least the parameter
studio-is-yes = Yes (1)
studio-is-no = No (0)
studio-is-null = Value is missing
studio-is-not-null = Value is present
studio-greater = Greater than parameter
studio-and = Both (AND)
studio-or = Either (OR)
studio-not = Negate (NOT)
studio-undo = Undo
studio-redo = Redo
studio-language = Use one SELECT with a single source ({ $sources }). Compare integer fields with :value. For yes/no fields you can also use = 1 or = 0, as in withdrawn = 0. Use Boolean conditions, CASE, COUNT, SUM, MIN, MAX, AVG, GROUP BY, HAVING and ORDER BY. Use field names without quotes.
studio-dictionary = Data dictionary
studio-template-agents = Bibliographic Agents
studio-agent-grain = One row per catalog Agent, including Agents with no Work contributions.
studio-agent-kind = Agent class (1 Person, 2 Organization, 3 Meeting, 4 Family)
studio-has-contributions = Has at least one Work contribution (1 for yes, 0 for no)
studio-template-contributions = Contributions by Work
studio-contribution-grain = One row per contribution, ordered by work_id and contribution_position. A single Agent can contribute to the same Work more than once.
studio-contribution-position = Position of the contribution within its Work
studio-agent-id = Bibliographic Agent ID
studio-role-id = Controlled role ID (NULL when no coded role is recorded)
studio-primary-flag = Primary contribution (1 for yes, 0 for no)
studio-template-subjects = Catalog subjects
studio-subject-grain = One row per catalog subject, including subjects without a Work assignment.
studio-subject-kind = Subject kind (1 Topic, 2 Place, 3 Person, 4 Title, 5 Genre or form, 6 Temporal term, 7 Organization, 8 Meeting, 9 Family)
studio-has-assignments = Assigned to at least one Work (1 for yes, 0 for no)
studio-template-role-works = Works by contribution role
studio-template-role-instances = Instances by contribution role
studio-template-role-items = Items by contribution role
studio-template-relations = Relationships between Works
studio-relation-grain = One row per link from work_id to related_work_id, ordered by work_id and relation_position. A translation points to its original. Repeated links keep their positions.
studio-relation-position = Relationship position within the source Work
studio-relation-kind = Relationship code (1 translation, 2 adaptation, 3 part, 4 supplement, 5 continuation)
studio-related-work-id = Target Work ID
studio-relation-property = BIBFRAME property (NULL for an unknown code)
studio-related-has-items = Target Work has Items, including withdrawn Items (1 for yes, 0 for no)
studio-template-identifier-works = Works by identifier type
studio-template-identifier-instances = Instances by identifier type
studio-template-identifier-items = Items by identifier type
studio-template-identifiers = Identifiers by Instance
studio-identifier-grain = One row per identifier entry, ordered by instance_id and identifier_position. Repeated entries keep their positions. Values and qualifiers are excluded.
studio-identifier-position = Identifier position within the Instance
studio-identifier-kind = Identifier type (1 ISBN, 2 ISSN, 3 LCCN, 4 EAN, 5 local control number, 6 DOI, 7 ISMN, 8 OCLC)
studio-identifier-class = BIBFRAME identifier class (NULL for an unknown type)
studio-template-languages = Languages by Work
studio-template-related-works = Works by related Work
studio-template-related-instances = Instances by related Work
studio-template-related-items = Items by related Work
studio-template-language-works = Works by language
studio-template-language-instances = Instances by Work language
studio-template-language-items = Items by Work language
studio-language-grain = One row per content language entry, ordered by work_id and language_position. Repeated entries keep their positions. The language of the original is separate.
studio-language-position = Language position within the Work
studio-language-id = Local language term ID (use for integer comparisons)
studio-language-code = Language code such as por or eng (NULL if invalid)
studio-is-first = First entry in catalog order (1 for yes, 0 for no)
studio-template-assignments = Subject assignments by Work
studio-assignment-grain = One row per subject assignment. The key is work_id, subject_position. Repeated assignments retain their positions.
studio-subject-position = Subject position within the Work
studio-subject-id = Catalog subject ID
studio-thesaurus-id = Subject vocabulary term ID (NULL when absent)
studio-uncontrolled-flag = Uncontrolled index term (1 for yes, 0 for no)
studio-template-subject-works = Works by subject
studio-template-subject-instances = Instances by Work subject
studio-template-subject-items = Items by Work subject
studio-template-agent-works = Works by Agent
studio-template-agent-instances = Instances by Work Agent
studio-template-agent-items = Items by Work Agent
studio-template-hubs = Hubs without Works
studio-hub-grain = One row per Hub, including Hubs without Works.
studio-hub-id = Hub ID
studio-has-works = Has at least one Work (1 for yes, 0 for no)
studio-template-holdings-summary = Work holdings summary
studio-template-holdings-summary-hint = Count Works, Instances, Items and withdrawn Items. See the average and maximum number of Items per Work, including Works with no Items.
studio-template-holdings = Holdings by Work
studio-holdings-grain = One row per Work, even when counts are zero. Filters select whole Works. Totals include all Instances and all Items, including withdrawn Items.
studio-template-hub-holdings = Holdings by Hub
studio-hub-holdings-grain = One row per Hub, including Hubs without Works. Each Work and Instance counts once. Item totals include withdrawn Items.
studio-work-count = Number of Works
studio-template-instance-holdings = Holdings by Instance
studio-instance-holdings-grain = One row per Instance, even when it has no Items. Totals include withdrawn Items. Identifier filters match only this Instance.
studio-instance-count = Number of Instances
studio-item-count = Total Items
studio-withdrawn-count = Withdrawn Items
studio-template-works = Works without Items
studio-template-instances = Instances without Items
studio-has-items = Has at least one Item (1 for yes, 0 for no), including withdrawn Items.
studio-work-grain = One row per Work, including Works without Instances. A missing Hub has a NULL ID.
studio-instance-grain = One row per Instance, including Instances without Items. The Hub belongs to the Instance’s Work.
studio-template-bibliographic = Item bibliographic relationships
studio-work = Work ID
studio-hub = Hub ID (optional)
studio-bibliographic-grain = One row per Item. Each Instance belongs to one Work. A Work without a Hub has a NULL hub_id.
studio-grain = One row per Item, including withdrawn Items. All five fields are current, required integers.
studio-item = Item ID
studio-instance = Instance ID
studio-home = Owning branch ID
studio-holding = Holding branch ID
studio-withdrawn = Withdrawn (0 = no, 1 = yes)
studio-entity-item = Item
studio-entity-instance = Instance
studio-entity-work = Work
studio-field-last-seen = Last seen on
studio-field-lost-status = Lost status
studio-field-lost-on = Lost since
studio-field-damaged-status = Damaged status
studio-field-damaged-on = Damaged since
studio-field-withdrawn-status = Withdrawal status
studio-field-withdrawn-on = Withdrawn since
studio-field-not-for-loan-status = Not for loan status
studio-field-classification-scheme = Classification scheme
studio-entity-hub = Hub
studio-entity-agent = Agent
studio-entity-subject = Subject
studio-entity-branch = Branch
studio-field-branch-id = Branch ID
studio-field-agent-kind = Agent class
studio-field-subject-kind = Subject class
studio-relation-primary-agent = Main entry
studio-entity-contribution = Contribution
studio-entity-work-subject = Subject of a Work
studio-entity-work-language = Language of a Work
studio-entity-work-relation = Relationship between Works
studio-entity-identifier = Identifier
studio-relation-related-work = Related Work
studio-many-instances = Instances
studio-many-assignments = Works with this subject
studio-field-has-items = Has Items
studio-field-thesis = Thesis or course completion paper
studio-field-has-works = Has Works
studio-field-has-contributions = Credited on a Work
studio-field-has-assignments = Used on a Work
studio-field-first = First on the record
studio-field-publication-year = Publication year
studio-field-role-term = Role as written
studio-field-language-code = Language code
studio-field-bibframe-property = BIBFRAME property
studio-field-bibframe-class = BIBFRAME class
studio-entity-loan = Loan
studio-many-loans = Loans
studio-entity-patron = Patron
studio-field-on-loan = On loan
studio-field-loan-count = Times lent
studio-field-loan-id = Loan number
studio-field-loan-open = Still on loan
studio-field-issued-on = Checked out on
studio-field-issued-at = Checked out on, with the time
studio-field-issued-hour = Hour of the checkout
studio-field-due-on = Due on
studio-field-due-at = Due on, with the time
studio-field-overdue = Overdue
studio-field-days-overdue = Days overdue
studio-field-returned-on = Returned on
studio-field-returned-at = Returned on, with the time
studio-field-returned-hour = Hour of the return
studio-field-renewals = Renewals
studio-field-renewed-on = Last renewed on
studio-field-renewed-at = Last renewed on, with the time
studio-field-auto-renew = Renewed automatically
studio-field-on-site = For use on site
studio-field-loan-category = Patron category
studio-field-patron-id = Patron number
studio-field-patron-name = Name (surname, preferred or first name)
studio-field-last-issued-on = Last checkout on
studio-field-open-loan-count = Items on loan now
studio-field-anonymized = Anonymized
studio-relation-loan-branch = Checkout branch
studio-relation-return-branch = Return branch
studio-entity-movement = Circulation movement
studio-entity-desk-exception = Desk exception
studio-entity-opac-sign-ins = Sign-ins to the OPAC
studio-many-movements = Circulation movements
studio-many-patrons = Patrons
studio-field-branch-granted = One of my report branches
studio-field-patron-category-id = Patron category number
studio-field-movement-kind = Movement
studio-field-happened-on = Happened on
studio-field-happened-at = Happened on, with the time
studio-field-happened-hour = Hour it happened
studio-field-renewed-by = Renewed by
studio-field-exception-kind = Exception in
studio-field-exception-on = Opened on
studio-field-exception-at = Opened at
studio-field-exception-reason = Reason for the exception
studio-field-exception-staff = Staff account that opened it
studio-relation-exception-branch = Branch of the exception
studio-field-sign-ins-day = Day of the sign-ins
studio-field-sign-ins-category = Category of the patrons who signed in
studio-field-sign-ins = Sign-ins
studio-relation-movement-branch = Branch of the movement
studio-movement-checkout = Checkout
studio-movement-return = Return
studio-movement-renewal = Renewal
studio-movement-in-house = In-house use
studio-renewed-by-staff = Staff, at a desk
studio-renewed-by-patron = The patron, on the OPAC or by the API
studio-renewed-by-self-check = The patron, at a self-check machine
studio-renewed-by-automatic = Automatic renewal
studio-renewed-imported = Brought from another system
studio-entity-patron-field-value = Additional field of a patron
studio-field-patron-field-value-id = Additional field value number
studio-field-patron-field = Additional field
studio-field-patron-field-value = Value of the additional field
studio-entity-hold = Hold
studio-many-holds = Holds
studio-field-hold-id = Hold number
studio-field-hold-active = Active
studio-field-hold-standing = State of the hold
studio-field-hold-channel = Placed by
studio-field-placed-on = Placed on
studio-field-hold-position = Place in the queue
studio-field-item-level = For one item
studio-field-suspended-until = Suspended until
studio-field-waiting-since = Waiting since
studio-field-pickup-by = Pickup by
studio-field-hold-starts-on = First day it is wanted
studio-field-hold-wanted-until = Last day it is still wanted
studio-field-cancel-requested = Patron asked to cancel
studio-field-hold-ended-on = Ended on
studio-field-hold-ended-at = Ended at
studio-field-cancellation-reason = Reason for cancellation
studio-relation-pickup-branch = Pickup branch
studio-hold-queued = In the queue
studio-hold-suspended = Suspended
studio-hold-in-transit = In transit to the pickup branch
studio-hold-waiting = Waiting for pickup
studio-hold-by-staff = Staff
studio-hold-by-patron = The patron, on the OPAC or by the API
studio-hold-by-routing-list = Routing list
studio-hold-imported = Brought from another system
studio-hold-by-suggestion = A purchase suggestion
studio-entity-account-line = Account line
studio-many-account-lines = Account lines
studio-field-line-id = Line number
studio-field-line-debit = Is a debit
studio-field-line-kind = Type of account line
studio-field-line-void = Voided
studio-field-line-amount = Amount
studio-field-line-outstanding = Outstanding
studio-field-line-owed = Owed
studio-field-line-created-on = Posted on
studio-field-line-created-at = Posted at
studio-field-line-changed-on = Last changed on
studio-field-line-payment-method = Payment method
studio-relation-line-branch = Branch of the account line
studio-entity-transfer = Transfer
studio-field-transfer-id = Transfer number
studio-field-in-transit = In transit
studio-field-sent-on = Sent on
studio-field-sent-at = Sent at
studio-field-arrived-on = Arrived on
studio-field-arrived-at = Arrived at
studio-relation-from-branch = Branch it left
studio-relation-to-branch = Branch it goes to
studio-entity-notice = Notice
studio-field-notice-id = Notice number
studio-field-notice-kind = Type of notice
studio-field-notice-channel = Channel
studio-field-notice-state = State of the notice
studio-field-queued-on = Written on
studio-relation-notice-branch = Branch of the notice
studio-entity-subscription = Subscription
studio-many-subscriptions = Subscriptions
studio-field-subscription-id = Subscription number
studio-field-subscription-closed = Closed
studio-field-starts-on = Starts on
studio-field-ends-on = Ends on
studio-field-grace-days = Days of grace
studio-field-adds-items = Makes items on arrival
studio-field-subscription-note = Note
studio-field-subscription-staff-note = Staff note
studio-field-issue-count = Number of issues
studio-relation-subscription-branch = Branch of the subscription
studio-entity-serial-issue = Serial issue
studio-many-issues = Issues
studio-field-issue-id = Record number of the issue
studio-field-issue-state = State of the issue
studio-field-issue-planned-on = Planned for
studio-field-issue-published-on = Published on
studio-field-issue-printed-date = Date as printed
studio-field-issue-written-number = Number written by staff
studio-field-issue-claims = Times claimed
studio-field-issue-claimed-on = Last claimed on
studio-field-issue-note = Note about the issue
studio-entity-vendor = Vendor
studio-field-vendor-id = Vendor number
studio-field-vendor-active = Active vendor
studio-entity-budget = Budget
studio-field-budget-id = Budget number
studio-entity-fund = Fund
studio-field-fund-id = Fund number
studio-field-warn-amount = Amount that gives a warning
studio-field-fund-notes = Notes of the fund
studio-relation-parent-fund = Fund above
studio-many-funds-below = Funds below
studio-entity-basket = Basket
studio-field-basket-id = Basket number
studio-field-basket-closed = Closed basket
studio-entity-order-line = Order line
studio-many-order-lines = Order lines
studio-field-order-line-id = Order line number
studio-field-received = Copies received
studio-field-list-price = List price
studio-field-line-currency = Currency of the list price
studio-field-estimated-with-tax = Estimated cost of one copy, with tax
studio-field-estimated-without-tax = Estimated cost of one copy, without tax
studio-field-unit-with-tax = Actual price of one copy, with tax
studio-field-unit-without-tax = Actual price of one copy, without tax
studio-field-cost-with-tax = Cost of the line, with tax
studio-field-cost-without-tax = Cost of the line, without tax
studio-field-line-tax = Tax
studio-field-received-on = Received on
studio-field-cancelled-on = Cancelled on
studio-field-cancel-reason = Reason for the cancellation
studio-field-line-claimed-on = Last claimed on
studio-entity-invoice = Invoice
studio-field-invoice-id = Record number of the invoice
studio-field-invoice-number = Invoice number
studio-field-invoice-closed = Closed invoice
studio-field-invoice-closed-on = Invoice closed on
studio-field-adjustments = Adjustments
studio-field-invoice-lines = Lines received on it
studio-entity-suggestion = Purchase suggestion
studio-many-suggestions = Purchase suggestions
studio-field-suggestion-id = Suggestion number
studio-field-suggestion-status = Status of the suggestion
studio-field-suggestion-cost = Expected cost
studio-field-suggested-on = Suggested on
studio-field-managed-on = Looked at on
studio-field-accepted-on = Accepted on
studio-field-rejected-on = Declined on
studio-field-staff-reason = Reason of the decision
studio-field-suggestion-staff-note = Staff note
studio-field-archived = Archived
studio-export = Download preview
studio-rerun = Each download runs the current draft again. It includes up to 100 result rows from the current sample.
studio-sampled = Source rows in sample
studio-returned = Result rows shown
studio-partial-source = The source contains additional rows outside this sample.
studio-partial-result = Additional result rows were omitted from this preview.
studio-invalid-blocks = The block definition is invalid or exceeds the editor limits.
studio-invalid-query = The query could not run. Check the source dictionary, supported SQL, integer parameter and preview limits.
studio-up = Move up
studio-down = Move down
studio-remove = Remove
studio-apply = Apply operator
studio-socket = Condition
studio-field = Field
studio-empty = No filter
studio-name = Report name
studio-save = Save privately
studio-revision = Revision
studio-new = New report / My reports
studio-new-sql = New query in SQL
studio-sql-query = Query
studio-sql-title = Report in SQL
studio-sql-edit = Change the query
studio-sql-scope = A query reads the whole collection and joins the relations below. The columns it names are copied before it runs, whatever its conditions say, so the same report built from blocks is faster. In a very large library, name only the columns you need.
studio-sql-values = Amounts are in cents, yes is 1 and no is 0, days are written as 2026-01-31, and the names of a fixed list are the terms of BIBFRAME. The day of the run is :today.
studio-sql-relations = What a query can read
studio-sql-joining = Each relation has one row for each of what it names. A column that leads to another relation holds the id of its row, as in JOIN work ON work.id = instance.work.
studio-sql-leads-to = id of a row of
studio-sql-source = This is the query of revision { $revision }. Saving makes it the latest one.
studio-sql-copied = This is the query of “{ $name }”, revision { $revision }. Give the copy a name of its own and save it.
studio-sql-not-saved = Not saved: this query cannot run. Run it to see what to change.
studio-sql-not-allowed = Your account may not run reports in SQL. Ask whoever keeps the staff accounts for the permission “{ $permission }”.
studio-sql-long = The query has more than { $limit } characters. Shorten it.
studio-sql-not-one-read = A report in SQL is one query that reads, starting with SELECT or WITH. Remove what comes after it, or whatever changes data.
studio-sql-no-relation = There is nothing named “{ $name }” to read. The list of what a query can read is at the end of this page.
studio-sql-no-column = No column is named “{ $name }”. Look for its name in the relation, at the end of this page. A text goes between single quotes.
studio-sql-ambiguous = More than one relation has a column named “{ $name }”. Write the relation before it, as in instance.{ $name }.
studio-sql-no-function = The function “{ $name }” cannot be used in a report, or not with what was given to it.
studio-sql-no-parameter = A query does not take a value as “{ $name }”. Write :today for the day of the run, or a colon and the name of a question.
studio-sql-clock = Use :today for the day of the run. The clock of the computer that keeps Elzevir may be in another time zone.
studio-sql-syntax = The query stops making sense at “{ $name }”. Look at what comes just before it.
studio-sql-incomplete = The query ends before it is complete. Look for a parenthesis or a quote that was not closed.
studio-sql-complex = The query is too large to run. It can show { $columns } columns at most. Name the columns you need, or split it in two reports.
studio-sql-unshowable = One of the columns is neither a text nor a number, and cannot be shown.
studio-sql-heavy = The texts of this answer are too long for a page. Show fewer columns or join fewer texts.
studio-sql-other = The query cannot run. The database says: { $name }
studio-sql-slow = The query was stopped because it took more than { $seconds } seconds. Look for a JOIN without its ON, which pairs every row with every other, or build the report from blocks.
studio-sql-slow-copy = The report was stopped because it took more than { $seconds } seconds, still copying { $relations }. Name fewer columns, or build the report from blocks, which read only the rows they show.
studio-sql-large = What this query reads of { $relations } does not fit in the room a report has. Name fewer columns, or build the report from blocks, which read only the rows they show.
studio-sql-asks = Questions when the report runs
studio-sql-asks-how = Give each question a short name, in lower-case letters, digits, and _. The query reads one answer as :name, as in WHERE home_branch = :branch, and several as a relation, as in WHERE barcode IN codes. An answer is never part of the query. Clear the name and the words of a question to remove it.
studio-sql-ask = Question { $count }
studio-sql-ask-name = Name in the query
studio-sql-ask-title = What the person reads
studio-sql-ask-answer = Answer
studio-sql-ask-text = Text
studio-sql-ask-number = Whole number
studio-sql-ask-day = Date
studio-sql-ask-amount = Amount in money
studio-sql-ask-list = Chosen from a list
studio-sql-ask-many = How many
studio-sql-ask-one = One
studio-sql-ask-several = Several
studio-sql-answers = Answers for this run
studio-sql-ask-too-many = A report asks { $most } questions at most. Remove some.
studio-sql-ask-no-name = A question has no name in the query. Give it one, or clear its words to remove it.
studio-sql-ask-bad-name = “{ $name }” cannot be the name of a question. Start with a letter and use only lower-case letters without accents, digits, and _.
studio-sql-ask-taken = The name “{ $name }” is taken by something the query can read already. Give the question another.
studio-sql-ask-repeated = Two questions are named “{ $name }”. Change one.
studio-sql-ask-bad-title = What the person reads has at most 100 characters, on one line.
studio-sql-ask-no-list = There is no list “{ $name }” to choose from. Choose another answer for the question.
studio-sql-ask-added = The query asks for “{ $name }”, which was not a question yet. It was added below: say what its answer is and run the report again.
studio-sql-ask-is-several = The question “{ $name }” takes several answers. Write IN { $name } instead of = :{ $name }, or let it take one.
studio-sql-ask-is-one = The question “{ $name }” takes one answer. Write = :{ $name } instead of IN { $name }, or let it take several.
studio-sql-ask-unused = The query does not use the question “{ $name }”. Write :{ $name } where its answer goes, or IN { $name } when it takes several, or remove the question.
studio-favorites-only = Favorites only
studio-favorite = Add to favorites
studio-unfavorite = Remove from favorites
studio-category = Category
studio-all-categories = All categories
studio-no-category = No category
studio-set-category = Save category
studio-library-saving = Saving your change…
studio-library-categorized = Category updated.
studio-library-added = Report added to favorites.
studio-library-removed = Report removed from favorites.
studio-library-skipped = An additional change was not sent. Check the list before trying again.
studio-library-error = Could not update the report. Please try again.
report-all-title = Reports of the institution
report-all-about = Everyone who opens the Report Studio opens, runs, and changes these reports. Each account still sees only what its own permissions let it see.
report-all-about-run = Everyone who may run reports opens these. Each account sees only what its own permissions let it see.
report-all-empty = The institution has no report yet. Give it one of yours, from its revision history, in the
report-all-empty-run = The institution has no report you can run yet. Whoever writes reports adds them here.
report-all-count = { $total ->
    [one] 1 report. Page { $page } of { $pages }.
   *[other] { $total } reports. Page { $page } of { $pages }.
 }
report-all-open = Details
report-all-saved-by = Revision { $number }, saved by { $who } at { $when } (UTC).
report-all-saved = Revision { $number }, saved at { $when } (UTC).
report-all-delete = Delete this report
report-all-delete-about = It stops existing for everyone, with all its revisions. Copies already made stay with whoever made them. The History keeps its title.
report-all-delete-now = Delete for everyone
report-kept-title = Kept result
report-kept-list = Kept results
report-kept-none = Nothing is kept of this report. Run it, then choose "Keep this result".
report-kept-keep = Keep this result
report-kept-keep-about = Runs the whole report again with the same answers and keeps what it gives, as a record of today.
report-kept-when = Run at
report-kept-who = Run by
report-kept-by-address = { $who }, by address
report-kept-by-schedule = { $who }, schedule "{ $name }"
report-kept-size = Lines
report-kept-until = Kept until
report-kept-no-limit = Somebody deletes it
report-kept-not-yours = It reads what your account may not
report-kept-is-emptied = Emptied: a patron in it was anonymized
report-kept-about = Run at { $when } by { $who }. It does not change, and it is kept until { $until }.
report-kept-about-no-limit = Run at { $when } by { $who }. It does not change, and it is kept until somebody deletes it.
report-kept-emptied = Run at { $when } by { $who }. A patron in it was anonymized, merged into another, or deleted, so its lines, totals, and answers are gone. Run the report again to have a result of today.
report-kept-open-report = Open the report
report-kept-answers = Answers it ran with
report-kept-run-again = Run again with these answers
report-kept-delete = Delete this kept result
report-kept-delete-about = It stops existing for everyone who runs this report. The report stays, and so does the note in the History that it was kept.
report-kept-delete-now = Delete the kept result
report-kept-deleted = The kept result was deleted.
report-kept-gone = This kept result is not here: it was deleted, its time ended, or this report is not among those your account runs. The page of the report lists what is kept.
report-kept-branches = This result was read with branches that are not granted to your account: { $branches }. It cannot be shown in part, because its totals add them up. Run the report to have a result of your branches, or ask an administrator to grant them.
report-kept-funds = This result was read with funds your account may not use. It cannot be shown in part, because its totals add them up. Run the report to have a result of your funds.
report-kept-lines = Nothing was kept: a kept result has up to { $most } lines, and this one has more. Add a filter to the report, or take the result as a file.
report-kept-bytes = Nothing was kept: the text of a kept result has up to { $most } MB, and this one has more. Take out a column, add a filter, or take the result as a file.
report-kept-patrons = Nothing was kept: a kept result reads personal data of up to { $most } patrons, and this one reads of more. Add a filter to the report.
report-kept-many = Nothing was kept: this report has { $most } kept results already, the most it can have. Delete one of them first.
report-kept-changed = Nothing was kept: the report changed, or a patron in the result was anonymized, while it ran. Run it again.
report-kept-failed = Nothing was kept, because the library database did not answer. Try again.
report-all-delete-kept = { $kept ->
    [one] 1 kept result of it goes too.
   *[other] { $kept } kept results of it go too.
}
report-all-delete-schedules = { $schedules ->
    [one] A schedule goes with it.
   *[other] { $schedules } schedules go with it.
}
report-all-refused = Nothing was changed: the report or the group is not there any more, or your account may not change it. Open the page again to see how it stands.
report-all-behind = Nothing was saved: { $who } saved a newer revision at { $when } (UTC). Open the current revision and make your change there.
report-all-taken = Nothing was saved: another report has this title. Choose another one.
report-all-full = Nothing was saved: there can be { $most } reports here, and all are in use. Delete one first.
report-group = Group
report-subgroup = Subgroup
report-group-any = Any group
report-group-none = No group
report-group-invalid = A name takes up to 60 characters in one line, and a subgroup needs a group.
report-address-title = Result by address
report-address-hint = A program or a page of the library's site can read the result of this report by itself. While an answer is within its validity, the report does not run again.
report-address-validity = Give the same answer again for
report-address-off = Does not answer by address
report-address-5 = 5 minutes
report-address-15 = 15 minutes
report-address-60 = 1 hour
report-address-360 = 6 hours
report-address-1440 = 1 day
report-address-10080 = 7 days
report-address-is = It answers in JSON at
report-address-parameters = Its questions go in the address as parameters:
report-address-key = Whoever asks sends a key, and reads what the account of the key may read.
report-address-public-by = Public: it answers anybody, without a key, with the branches and funds of { $who }, who marked it.
report-address-close = Stop answering the public
report-address-open = Make it public
report-address-open-about = It will answer anybody, without a key, with the branches and funds your account has for reports. It stops if your account is disabled or loses the permission of the system.
report-address-open-now = Answer the public
report-address-personal = It cannot be public, because it reads personal data of patrons: { $field }.
report-address-lines = It cannot be public, because each line of it is about one person: { $entity }. A report that only counts or adds them can.
report-address-administrator = Only an administrator (permission of the system) makes a report public.
report-address-sql = A report written in SQL, or one that only opens in the editor, does not answer by address. Save it in blocks to mark it.
report-keys-title = Report keys
report-keys-about = A key lets a program read, by address, the marked reports your account may run. It opens nothing else of Elzevir, and stops if your account does.
report-keys-none = Your account has no key.
report-key-name = Name
report-key-made-on = Created on
report-key-until = Works until
report-key-last-run = Last run asked with it
report-key-never = None yet
report-key-new = New key
report-key-new-hint = Give it the name of what will use it, such as the site or the spreadsheet.
report-key-days = How long it works
report-key-days-of = { $days } days
report-key-create = Create key
report-key-made = The key was created. Copy it now: it is not shown again.
report-key-made-label = The key
report-key-invalid = No key was created: a name takes 1 to { $most } characters in one line, and the time is one of those offered.
report-key-many = No key was created: your account has { $most }, the most it can have. Delete one that is not used.
report-key-delete = Delete
report-key-delete-about = Whatever uses this key stops reading the reports at once.
report-key-delete-now = Delete the key

# Reports on a schedule (reports.md, "Reports on a schedule").
report-schedules-title = Schedules
report-schedule-about = The report runs by itself on the days and at the time you set, with what your account may read, and its result stays on the page of the report. Each schedule keeps its last { $results } results.
report-schedule-name = Name of the schedule
report-schedule-when = When
report-schedule-last = Last run
report-schedule-next = Next run
report-schedule-account = Account
report-schedule-never = It has not run yet
report-schedule-is-paused = Paused
report-schedule-unfinished = It began and did not end: the server stopped. The next run follows the schedule.
report-schedule-daily = Every day, at { $time }
report-schedule-weekly = { $days }, at { $time }
report-schedule-monthly = Day { $day } of the month, at { $time }
report-schedule-pause = Pause
report-schedule-resume = Resume
report-schedule-delete = Delete
report-schedule-delete-about = The report no longer runs by itself on these days. The results it gave stay until their validity ends.
report-schedule-delete-now = Delete the schedule
report-schedule-new = New schedule
report-schedule-change = Change the schedule
report-schedule-days = Days
report-schedule-of-week = On days of the week
report-schedule-of-month = On a day of the month
report-schedule-month-day = Day
report-schedule-month-hint = In a month without that day, it runs on the last one.
report-schedule-time = Time
report-schedule-answers = What it asks
report-schedule-answers-hint = A day told by its place is read again on every run: "first day of last month" is always of the month before.
report-schedule-make = Create the schedule
report-schedule-save = Save the schedule
report-schedule-the-day = The day
report-schedule-place-day = The day written beside
report-schedule-place-today = Today
report-schedule-place-yesterday = Yesterday
report-schedule-place-month-start = First day of this month
report-schedule-place-last-month-start = First day of last month
report-schedule-place-last-month-end = Last day of last month
report-schedule-place-year-start = First day of this year
report-schedule-place-last-year-start = First day of last year
report-schedule-place-last-year-end = Last day of last year
report-schedule-made = The schedule was created.
report-schedule-changed = The schedule was saved.
report-schedule-paused = The schedule is paused.
report-schedule-resumed = The schedule runs again from now on.
report-schedule-deleted = The schedule was deleted.
report-schedule-gone = Nothing changed: this schedule was changed or deleted in another window, or you no longer run this report. The list above is up to date.
report-schedule-no-name = Write a name for the schedule, with up to { $most } characters.
report-schedule-no-day = Pick at least one day.
report-schedule-no-time = Write the time, as hours and minutes.
report-schedule-many = This report has { $most } schedules already, the most it can have. Delete one of them to create another.
report-schedule-names-somebody = This report cannot have a schedule: "{ $question }" asks for something that says who a patron is, and a schedule would keep the answer.
report-schedule-sql = A report written in SQL has no schedule, because Elzevir does not keep its results. Its result can be taken as a file. Written in blocks, it can have one.
report-schedule-stopped-account = No result: the account no longer enters or runs this report. Someone who runs it can create another schedule.
report-schedule-stopped-permission = No result: the report reads something the account has no permission to see. Ask an administrator for the permission, or delete the schedule.
report-schedule-stopped-questions = No result: the report changed and asks something else. Open the schedule and answer again.
report-schedule-stopped-slow = No result: the report took too long. Ask for less, such as a shorter period.
report-schedule-stopped-large = No result: it is larger than what is kept. Ask for less, such as a shorter period.
report-schedule-stopped-failed = No result: the server failed, or something in the result changed while it ran. The next run follows the schedule.
report-schedule-gave = Gave a result
report-schedule-lines = { $lines ->
    [one] { $lines } line
   *[other] { $lines } lines
}
report-key-deleted = The key was deleted.
report-key-gone = This key had already been deleted.
report-shelf-title = Where it stands
report-shelf-hint = Pick a group that is there or write a new one. Without a group, the report is listed first.
report-groups-title = Groups of reports
report-groups-about = Giving a group the name of another joins the two.
report-groups-empty = There is no group yet. One is created when a report is put in it.
report-group-count = { $count ->
    [0] No reports
    [one] 1 report
   *[other] { $count } reports
 }
report-group-rename = Rename
report-group-delete = Delete
report-group-delete-about = Its reports stay, with no group. The subgroups inside it are deleted too.
report-group-delete-now = Delete the group
report-give-title = Give to the institution
report-give-about = The report leaves yours, with its revisions, and becomes everyone's. Whoever opens the Report Studio can run it, change it, and delete it. To keep one for yourself, make a copy.
report-give-name = Write a title of up to 100 characters.
report-give-now = Give to everyone
studio-saved-by = Saved by
studio-received = Shared with me
studio-sharing = Share this revision
studio-sharing-note = Review the title and definition before sharing. The recipient can save a private copy. Revoking access or saving a new revision prevents future opens. Copies already made stay with the recipient.
studio-recipient = Staff login
studio-share = Share as draft
studio-revoke = Revoke access
studio-share-error = Cannot share this revision. Check the login, permissions, existing grants and limits.
studio-runs = My recent runs
studio-runs-note = Last 20 prepared responses, newest first. A file entry shows that the file was prepared, even if the download did not finish.
studio-run-time = Time (UTC)
studio-run-definition = Report
studio-run-operation = Operation
studio-run-output = Output
studio-run-draft = Draft
studio-run-screen = Screen
studio-run-preview = Preview
studio-run-page = Live page
studio-run-count = Full count
studio-run-full = All matching rows
studio-run-kept = Kept result
studio-run-address = Answer by address
studio-run-report = Run report
studio-run-result = Result
studio-run-none = No line passes the filter of this report with these answers.
studio-run-lines = { $total ->
    [one] 1 line
   *[other] { $total } lines
} in the whole report. Page { $page } of { $pages }.
studio-lines-per-page = Lines per page
studio-lines-show = Show
studio-file-title = Download the whole report
studio-file-note = The file has every line of the report, not only this page, in this order and with these answers. The report runs again to make it.
studio-file-not-allowed = Your account may not download reports. Ask whoever keeps the staff accounts for the permission “{ $permission }”.
studio-file-rows = { $format } holds at most 1,048,576 rows, headings included, and this report has more. Download it as CSV, or ask for fewer lines, such as those of one branch.
studio-file-cell = One text of this report is too long for { $format }, which holds at most 32,767 characters in a cell. Download the report as CSV or JSON.
studio-file-size = The file would be larger than the server makes. Ask for fewer lines, such as those of one branch, or take columns out of the report.
studio-file-failed = The server could not write the file. Try again; if it happens again, tell whoever runs the server to look at the free space on its disk.
studio-run-busy = Two reports are already running. Wait for one of them to end and run this one again.
studio-run-too-long = The answers are too long to be sent at once. Shorten the pasted list, or run the report for one part of it at a time.
studio-run-not-allowed = Your account may no longer open the Report Studio, so the report did not run. Ask whoever keeps the staff accounts.
studio-run-forbidden = This report reads the field { $field }, which needs the permission “{ $permission }”. Ask whoever keeps the staff accounts for it, or remove the field from the report.
studio-run-closed = This report reads “{ $entity }”, which needs the permission “{ $permission }”. Ask whoever keeps the staff accounts for it.
studio-run-branches = Loans counted here are those lent or returned at: { $branches }. These are your report branches; whoever manages staff accounts grants them.
studio-run-no-branches = This account has no report branches, so no loan is counted here. Whoever manages staff accounts grants them on the account's page, under Staff profiles.
studio-run-changed = This report changed after the page opened. Open it again to see what it asks now.
studio-run-slow = The report was stopped because it took more than { $seconds } seconds. Ask for fewer rows, such as a shorter period or one branch.
studio-run-slow-no-filter = The report was stopped because it took more than { $seconds } seconds. It has no filter, so it reads every row there is. Add a filter to it.
studio-run-failed = The report could not be read now. Try again; if it happens again, tell whoever runs the server.
studio-ask-choose = Choose one
studio-ask-list = One on each line. Blank lines do not count.
studio-ask-list-days = One date on each line, as year, month and day: 2026-12-31. Blank lines do not count.
studio-ask-missing = This question needs an answer.
studio-ask-number = This is not a whole number. Write only its digits, such as 42.
studio-ask-day = This is not a date of the calendar. Write year, month and day, such as 2026-12-31.
studio-ask-amount = This is not an amount. Write it with up to two decimal places, such as 12.50.
studio-ask-line = Line { $line }: { $why }
studio-ask-not-offered = This value is not in the list, or is no longer. Choose again.
studio-ask-several = This question takes one answer only.
studio-ask-too-many = The list has { $given } values. The most is { $most }.
studio-measure-count = { $field }: how many
studio-measure-distinct = { $field }: how many different
studio-measure-sum = { $field }: sum
studio-measure-mean = { $field }: mean
studio-measure-least = { $field }: least
studio-field-or = { $first }, or { $second }
studio-measure-share = { $measure } (%)
studio-run-no-value = No value
studio-run-too-wide = The report has a column for each value of a field, and here it can have { $most }. There are more. Filter the report to fewer values, or group its lines by that field.
studio-run-totals = Total of the report
studio-number-opens = Press a number to open the rows it is made of, in another tab.
studio-number-total-apart = The totals add up only the lines this report keeps, and they are not all on this page. To open the rows of a total, show more lines per page.
studio-number-blocks = Open these rows in the blocks
studio-number-name = Rows of “{ $name }”
studio-number-none = This number has no list of rows. Go back to the report and run it again.
studio-number-no-day = This line stands for a date that is not in the calendar, so its rows cannot be asked for by day. Open the total of the report and look for that date in the list.
studio-number-too-much = The rows of this number cannot be listed: telling them apart takes more values than a report can hold. Open one line instead of the total.
studio-send-title = Send the whole result to a tool
studio-send-note = Every Item of the report goes, not only those on this page. The tool opens in another tab, and nothing changes until you confirm there.
studio-send-item-batch = Change or delete in batch
studio-send-item-labels = Add to a label batch
studio-send-patron-batch = Change patrons in batch
studio-send-patron-cards = Add to a card batch
studio-send-none-holds = Elzevir has no tool yet that changes many holds at once. Each one is changed on the record of its title or of its patron.
studio-send-note-patrons = Every patron of the report goes, not only those on this page. The tool opens in another tab, and nothing changes until you confirm there. The History of your account notes that you sent them.
studio-send-record-batch = Change records in batch
studio-send-library-list = Add to a library list
studio-send-record-deletion = Delete records in batch
studio-send-note-records = Every record of the report goes, not only those on this page. The tool opens in another tab, and nothing changes until you confirm there.
studio-send-none = That tool does not take what this report lists. Run the report again and choose one of the tools it offers.
studio-send-forbidden = “{ $tool }” needs a permission this account does not have: { $permission }. Whoever manages the staff accounts can give it.
studio-sent-items = { $count ->
    [0] The report has no Item now. Go back to it and run it again.
    [one] { $count } Item of the report is ready to go.
   *[other] { $count } Items of the report are ready to go.
}
studio-sent-left = The report has { $total } Items, and { $left } of them are not here. Filter the report to fewer, and send the rest after these.
studio-sent-patrons = { $count ->
    [0] The report has no patron now. Go back to it and run it again.
    [one] { $count } patron of the report is ready to go.
   *[other] { $count } patrons of the report are ready to go.
}
studio-sent-left-patrons = The report has { $total } patrons, and { $left } of them are not here. Filter the report to fewer, and send the rest after these.
studio-sent-part-patrons = Open with patrons { $first } to { $last }
studio-sent-records = { $count ->
    [0] The report has no record now. Go back to it and run it again.
    [one] { $count } record of the report is ready to go.
   *[other] { $count } records of the report are ready to go.
}
studio-sent-left-records = The report has { $total } records, and { $left } of them are not here. Filter the report to fewer, and send the rest after these.
studio-sent-part-records = Open with records { $first } to { $last }
studio-sent-parts = The tool takes up to { $most } at a time, so they are in { $parts } parts. Each opens in another tab: finish one, close it, and open the next from here.
studio-sent-part = Open with Items { $first } to { $last }
studio-chart-name = { $measure }, for each { $groups }
studio-chart-series = { $chart }, with a series for each { $field }
studio-chart-first-series = The chart has the first { $count } values of { $field }. The table has the others.
studio-chart-table = The table below has the same numbers.
studio-chart-first = The chart draws the first { $shown } lines of { $total }, in the order of the table. To see others in it, sort the report by a heading, or give it a filter.
studio-chart-rest = The rest
studio-chart-below-zero = A part of this report is under zero, so its lines are not parts of a whole. Choose bars to draw them.
studio-chart-no-whole = There is nothing to add up in this report, so there are no parts to draw.
studio-field-main-class = Main class (Dewey)
studio-part-year = { $field }: year
studio-part-month = { $field }: month
studio-part-week = { $field }: week from
studio-part-month-of-year = { $field }: month of the year
studio-part-day-of-month = { $field }: day of the month
studio-part-weekday = { $field }: day of the week
studio-month = { $month } { $year }
studio-measure-greatest = { $field }: greatest
studio-editor-title = Report from blocks
studio-editor-edit = Change the blocks
studio-editor-start = Open the first group of blocks and take the one that lists or the one that sums up. The others fit inside it.
studio-editor-noscript = Building a report with blocks needs JavaScript, which is off in this browser. A saved report runs without it.
studio-editor-failed = The blocks could not be opened. Load the page again. The saved report has not changed.
studio-editor-gaps = Not ready: the blocks marked below are not finished. Choose one to go to it.
studio-editor-saved = Saved as revision { $revision }.
studio-editor-sound = Every place is filled now.
studio-editor-undo = Undo
studio-editor-redo = Redo
studio-editor-newer-open = See revision { $revision } in another tab
studio-editor-newer-over = Save mine over it
studio-try-title = Result of the blocks
studio-try-none = Run the report to see its first lines here. It does not have to be saved.
studio-try-answer = This report asks something. Answer and run it.
studio-try-refused = The server did not accept this report, so it did not run. Look for a block that says something another one does not allow.
studio-try-failed = The report did not run. Check the connection and that you are still signed in, and try again. Your blocks have not changed.
studio-editor-source = These are the blocks of revision { $revision }. Saving makes them the latest one.
studio-editor-copied = These are the blocks of “{ $name }”, revision { $revision }. Give the copy a name of its own and save it.
studio-editor-refused-name = Not saved: the report needs a name of up to { $limit } characters.
studio-editor-refused-long = Not saved: the report is too long. Written out it takes { $size } characters, and the limit is { $limit }. Take out columns, conditions, or values.
studio-editor-refused-invalid = Not saved: the server did not accept this report. Look for a block that says something another one does not allow.
studio-editor-refused-newer = Not saved: revision { $revision } was saved after you opened this report. Your blocks are still here. See what changed, and save yours over it if they are the right ones.
studio-editor-refused-same-name = Not saved: you already have a report with this name. Choose another name.
studio-editor-refused-revisions = Not saved: this report has reached the limit of revisions. Build it as a new report.
studio-editor-refused-reports = Not saved: you have { $limit } reports, which is the limit for each person.
studio-editor-refused-other = Not saved: the library of reports refused it. Load the page again in another tab and check the report there.
studio-block-rows = List each { $entity }
studio-block-summary = Summarize by group each { $entity }
studio-block-ask = asking
studio-block-columns = showing
studio-block-order = sorted by
studio-block-where = only where
studio-block-groups = one line for each
studio-block-across = and a column for each
studio-block-value = value of { $field }
studio-block-measures = measuring
studio-block-totals = adding up
studio-block-total = the column { $column }
studio-block-last-line = last line with the totals: { $totals }
studio-block-keep = only the lines where
studio-block-chart = with the chart
studio-block-drawing = { $drawing } of { $measure }, { $series }
studio-block-series-single = one for each line
studio-block-series-of = with a series for each { $field }
studio-block-chart-bars = bars
studio-block-chart-lines = lines
studio-block-chart-shares = parts of the whole
studio-block-limit = first lines only: { $limit }
studio-block-gap-in = { $gap } In “{ $block }”.
studio-block-gap-report = The report has no block yet. Start with the one that lists or the one that sums up.
studio-block-gap-second = There is one report already. Take this block out, or the other one.
studio-block-gap-loose = This block is outside the report. Fit it in its place, or delete it.
studio-block-gap-entity = Choose what the report is about.
studio-block-gap-column = Add at least one column under “showing”.
studio-block-gap-measure = Add at least one measure under “measuring”.
studio-block-gap-field = Choose a field.
studio-block-gap-shown = Choose one of the groups or measures of this summary to sort by.
studio-block-gap-listed = A summary has no column of a list. Take this block out of it.
studio-block-gap-again = This is in the report already. Choose another, or delete this block.
studio-block-gap-total = Choose a column of numbers or amounts to add up.
studio-block-gap-joined = These values cannot be joined in one text. Choose how to count or measure them.
studio-block-gap-chart = Choose one of the measures of this summary to draw.
studio-block-gap-chart-series = The series come from the last of two groups, or from the values that are columns. Add one of them, or choose “one for each line”.
studio-block-gap-chart-group = A chart needs groups. Add one under “one line for each”.
studio-block-gap-chart-share = Parts of the whole are of a measure shown as a percentage. Add one under “measuring” and choose it here.
studio-block-gap-instead = Choose another field to read when the first one has no value.
studio-block-gap-list = Choose what the report looks for.
studio-block-gap-test = Choose what the field is compared by.
studio-block-gap-value = Give the value to compare with.
studio-block-gap-question = Choose the question whose answer is used here.
studio-block-gap-unused = No condition uses the answer to this question. Use it, or delete the question.
studio-block-gap-condition = Put a condition in here.
studio-block-gap-limit = Write how many lines, from 1 to 4,294,967,295.
studio-block-column = { $field } headed { $title }
studio-block-listed = of the list { $many }, { $read }: { $field } headed { $title }
studio-block-joined = joined in one text
studio-block-sort = { $field } { $direction }
studio-block-ascending = in ascending order
studio-block-descending = in descending order
studio-block-measure = { $measure }: { $field } headed { $title }
studio-block-measure-count = how many
studio-block-measure-count-share = percentage of the whole, counting
studio-block-measure-distinct = how many different
studio-block-measure-sum = sum
studio-block-measure-sum-share = percentage of the whole, adding up
studio-block-measure-average = mean
studio-block-measure-least = least or earliest
studio-block-measure-greatest = greatest or latest
studio-block-kept = { $measure }: { $field }
studio-block-counted = of the list { $many }, { $measure }: { $field }
studio-block-question = ask for { $title }
studio-block-test-equal = is
studio-block-test-not-equal = is not
studio-block-test-less = is less than
studio-block-test-at-most = is at most
studio-block-test-more = is more than
studio-block-test-at-least = is at least
studio-block-test-less-text = comes before
studio-block-test-at-most-text = is or comes before
studio-block-test-more-text = comes after
studio-block-test-at-least-text = is or comes after
studio-block-test-less-day = is before
studio-block-test-at-most-day = is on or before
studio-block-test-more-day = is after
studio-block-test-at-least-day = is on or after
studio-block-test-starts-with = starts with
studio-block-test-contains = contains
studio-block-test-one-of = is one of
studio-block-test-one-of-answers = is one of the answers to
studio-block-test-missing = has no value
studio-block-test-present = has a value
studio-block-test-yes = is yes
studio-block-test-no = is no
studio-block-entry = the value { $value }
studio-block-all = all of these
studio-block-any = any of these
studio-block-not = not true that
studio-block-some = has at least one of { $many } where
studio-block-or = or, with no value,
studio-block-or-add = With no value, read another field
studio-block-or-remove = Read one field less
studio-block-answer = the answer to { $question }
studio-block-today = today, { $count } days { $direction }
studio-block-month = first day of the month, { $count } months { $direction }
studio-block-year = first day of the year, { $count } years { $direction }
studio-block-earlier = before
studio-block-later = after
studio-block-choose = choose…
studio-block-search = Type to find
studio-block-found = Choices: { $count }
studio-block-part-report = Report
studio-block-part-shown = What it shows
studio-block-part-conditions = Conditions
studio-block-part-values = Values and questions
studio-blockly-alt-key = Alt
studio-blockly-announce-cant-scroll-further = There is nothing more this way.
studio-blockly-announce-move-after = Moving { $block } after { $other }.
studio-blockly-announce-move-around = Moving { $block } around { $other }.
studio-blockly-announce-move-before = Moving { $block } before { $other }.
studio-blockly-announce-move-canceled = The block went back to its place.
studio-blockly-announce-move-inside = Moving { $block } inside { $other }.
studio-blockly-announce-move-of = { $block } of { $other }
studio-blockly-announce-move-to = Moving { $block } to { $other }.
studio-blockly-announce-move-workspace = Moving { $block } on the board, outside other blocks.
studio-blockly-announce-scrolled-down = The board moved down.
studio-blockly-announce-scrolled-left = The board moved left.
studio-blockly-announce-scrolled-right = The board moved right.
studio-blockly-announce-scrolled-up = The board moved up.
studio-blockly-aria-label-button = button
studio-blockly-aria-label-heading = heading
studio-blockly-aria-type-field-checkbox = checkbox
studio-blockly-aria-type-field-dropdown = choice
studio-blockly-aria-type-field-image = image
studio-blockly-aria-type-field-input = box
studio-blockly-aria-type-field-number = number
studio-blockly-aria-type-field-text-input = text
studio-blockly-backspace-key = Backspace
studio-blockly-block-label-begin-prefix = Start of { $place }
studio-blockly-block-label-begin-stack = Start of the blocks
studio-blockly-block-label-collapsed = folded
studio-blockly-block-label-container = block that holds others
studio-blockly-block-label-disabled = turned off
studio-blockly-block-label-has-branches = places for blocks: { $count }
studio-blockly-block-label-has-input = has a place to fill
studio-blockly-block-label-has-inputs = has places to fill
studio-blockly-block-label-replaceable = can be replaced
studio-blockly-block-label-stack-blocks = blocks in this stack: { $count }
studio-blockly-block-label-statement = block
studio-blockly-block-label-toolbox-category = { $name }, group of blocks
studio-blockly-block-label-value = value
studio-blockly-bubble-label-default = Note
studio-blockly-bubble-label-warning = Warning: { $text }
studio-blockly-caps-lock-key = Caps Lock
studio-blockly-clean-up = Line up the blocks
studio-blockly-close = Close
studio-blockly-collapsed-warnings-warning = There are warnings inside this folded block.
studio-blockly-collapse-all = Fold every block
studio-blockly-collapse-block = Fold this block
studio-blockly-command-key = Command
studio-blockly-context-menu-key = Menu
studio-blockly-control-key = Ctrl
studio-blockly-copy-shortcut = Copy
studio-blockly-current-block-announcement = This block: { $block }
studio-blockly-cut-shortcut = Cut
studio-blockly-delete-all-blocks = Delete all { $count } blocks?
studio-blockly-delete-block = Delete this block
studio-blockly-delete-key = Delete
studio-blockly-delete-x-blocks = Delete { $count } blocks
studio-blockly-dialog-cancel = Cancel
studio-blockly-dialog-ok = OK
studio-blockly-disable-block = Turn this block off
studio-blockly-duplicate-block = Duplicate
studio-blockly-enable-block = Turn this block on
studio-blockly-end-key = End
studio-blockly-enter-key = Enter
studio-blockly-escape = Esc
studio-blockly-expand-all = Unfold every block
studio-blockly-expand-block = Unfold this block
studio-blockly-external-inputs = Places below one another
studio-blockly-field-label-checkbox-checked = Checked
studio-blockly-field-label-checkbox-unchecked = Not checked
studio-blockly-field-label-edit-prefix = Change { $field }
studio-blockly-field-label-empty = empty
studio-blockly-field-label-option-index = Option { $number }
studio-blockly-help = Help
studio-blockly-help-prompt = Press { $key } for the keys of the editor.
studio-blockly-home-key = Home
studio-blockly-icon-label-default = Sign
studio-blockly-icon-label-warning-closed = Open the warning
studio-blockly-icon-label-warning-open = Close the warning
studio-blockly-inline-inputs = Places side by side
studio-blockly-input-label-empty = Empty
studio-blockly-input-label-end-statement = End of { $place }
studio-blockly-input-label-index = place { $number }
studio-blockly-input-label-statement = place for blocks
studio-blockly-input-label-value = place for a value
studio-blockly-insert-key = Insert
studio-blockly-keyboard-nav-block-navigation-hint = Use { $key } to move inside a block.
studio-blockly-keyboard-nav-constrained-move-hint = Choose the place with the arrows and press { $key } to leave the block there.
studio-blockly-keyboard-nav-copied-hint = Copied. Press { $key } to paste.
studio-blockly-keyboard-nav-cut-hint = Cut. Press { $key } to paste.
studio-blockly-keyboard-nav-flyout-label-hint = Choose a block with the arrows, or press { $key } for the next heading.
studio-blockly-keyboard-nav-unconstrained-move-hint = Hold { $key } and use the arrows to move anywhere, then press { $accept } to leave the block there.
studio-blockly-keyboard-nav-workspace-navigation-hint = Use the arrows to go from block to block.
studio-blockly-no-parent-announcement = This block is not inside another.
studio-blockly-page-down-key = Page Down
studio-blockly-page-up-key = Page Up
studio-blockly-parent-blocks-announcement = It is inside: { $blocks }
studio-blockly-paste-shortcut = Paste
studio-blockly-pause-key = Pause
studio-blockly-redo = Redo
studio-blockly-reset-zoom = Usual size
studio-blockly-screenreader-hint = Use the arrows to go from block to block. Press { $key } to turn the screen reader mode on or off.
studio-blockly-screenreader-mode-disabled = The screen reader mode is off. Press { $key } to turn it on.
studio-blockly-screenreader-mode-enabled = The screen reader mode is on. Press { $key } to turn it off.
studio-blockly-shift-key = Shift
studio-blockly-shortcuts-abort-move = Put the block back in its place
studio-blockly-shortcuts-cleanup = Line up the blocks
studio-blockly-shortcuts-delete = Delete
studio-blockly-shortcuts-disconnect = Take the block out of the others
studio-blockly-shortcuts-duplicate = Duplicate
studio-blockly-shortcuts-escape = Leave
studio-blockly-shortcuts-extended-information = Say all about this block
studio-blockly-shortcuts-finish-move = Leave the block here
studio-blockly-shortcuts-focus-toolbox = Go to the groups of blocks
studio-blockly-shortcuts-focus-workspace = Go to the board
studio-blockly-shortcuts-information = Say what this block is
studio-blockly-shortcuts-jump-block-end = Go to the end of the block
studio-blockly-shortcuts-jump-block-start = Go to the start of the block
studio-blockly-shortcuts-jump-bottom-stack = Go to the last block of the stack
studio-blockly-shortcuts-jump-first-block = Go to the first block
studio-blockly-shortcuts-jump-last-block = Go to the last block
studio-blockly-shortcuts-jump-next-page = Go one page down
studio-blockly-shortcuts-jump-previous-page = Go one page up
studio-blockly-shortcuts-jump-top-stack = Go to the first block of the stack
studio-blockly-shortcuts-move-down = Move down
studio-blockly-shortcuts-move-left = Move left
studio-blockly-shortcuts-move-right = Move right
studio-blockly-shortcuts-move-up = Move up
studio-blockly-shortcuts-navigate-down = Next
studio-blockly-shortcuts-navigate-left = Out of the block, or back in it
studio-blockly-shortcuts-navigate-right = Into the block, or on in it
studio-blockly-shortcuts-navigate-up = Previous
studio-blockly-shortcuts-next-heading = Next heading
studio-blockly-shortcuts-next-stack = Next stack of blocks
studio-blockly-shortcuts-perform-action = Change or confirm
studio-blockly-shortcuts-previous-heading = Previous heading
studio-blockly-shortcuts-previous-stack = Previous stack of blocks
studio-blockly-shortcuts-scroll-down = Scroll down
studio-blockly-shortcuts-scroll-left = Scroll left
studio-blockly-shortcuts-scroll-right = Scroll right
studio-blockly-shortcuts-scroll-up = Scroll up
studio-blockly-shortcuts-show-context-menu = Open the menu
studio-blockly-shortcuts-show-tooltip = Show the hint
studio-blockly-shortcuts-start-move = Move the block
studio-blockly-shortcuts-start-move-stack = Move the block and those below it
studio-blockly-shortcuts-toggle-screenreader-mode = Turn the screen reader mode on or off
studio-blockly-space-key = Space
studio-blockly-tab-key = Tab
studio-blockly-undo = Undo
studio-blockly-unnamed-key = key without a name
studio-blockly-workspace-contents-blocks-many = Stacks of blocks on the board: { $count }.
studio-blockly-workspace-contents-blocks-one = One stack of blocks on the board.
studio-blockly-workspace-contents-blocks-zero = No blocks on the board.
studio-blockly-workspace-label-1-stack = one stack of blocks
studio-blockly-workspace-label-flyout-workspace = Blocks of { $name }
studio-blockly-workspace-label-many-stacks = stacks of blocks: { $count }
studio-blockly-workspace-label-plain = Board of blocks.
studio-blockly-workspace-roledescription = board
studio-blockly-zoom-in = Larger
studio-blockly-zoom-out = Smaller
studio-mine = My reports
studio-save-refused = Save refused. Check the title, SQL or definition limits. If another revision was saved, reopen it before editing.
studio-to-blocks = Open this query as blocks
studio-convert-statement = To convert this draft, use one SELECT statement written in ASCII.
studio-convert-limit = The draft exceeds the block editor’s size limit. Shorten the SQL or simplify the filter.
studio-convert-columns = Select source fields by name and list each field only once.
studio-convert-aggregation = Choose a supported aggregate for each measure. COUNT and COUNT(DISTINCT field) accept all fields. SUM, AVG, MIN and MAX require holdings quantities. Keep HAVING in SQL.
studio-convert-grouping = Start with the grouping fields followed by measures. Use the same fields in the same order in GROUP BY and ORDER BY. Sort each field in ascending order.
studio-convert-source = Use FROM with a single published source without aliases or joins.
studio-convert-filter = Block filters compare fields using =, <>, !=, <, <=, >, or >=. Complete each condition. Blocks apply NOT first, then AND, then OR. Use parentheses to change the order.
studio-convert-parameter = Blocks require :value in lowercase on the right. Only yes/no fields also accept = 1 or = 0.
studio-sql-position = Line { $line }, column { $column }
studio-convert-order = To convert this draft, use ORDER BY with the source key in ascending order. For contributions, subject assignments or languages, use work_id followed by contribution_position, subject_position or language_position respectively. For Work relationships, use work_id followed by relation_position.
studio-convert-extra = This draft contains an additional clause or statement. Blocks support a single query ending in ORDER BY with the complete source key in ascending order.
reports-chart = Chart
reports-chart-scope = Largest groups in the full report, ranked by count. Totals are excluded.
reports-chart-omitted = Additional groups in the table:
studio-search = Search reports
studio-recent = Recently saved
studio-sort = Sort by
studio-prev = Previous page
studio-page-size = Reports per page
studio-outdated = This output is from a previous run. Run the report again to apply your changes.
studio-next = Next page
studio-matches = { $total ->
    [one] 1 report found
   *[other] { $total } reports found
}. Page { $page } of { $pages }.
studio-no-match = No saved report matches this search.
studio-csv-options = CSV options
studio-csv-semicolon = Use a semicolon separator
studio-csv-bom = Include a UTF-8 byte order mark (BOM)
studio-edit-revision = Edit from this revision
studio-edit-source = Editing from revision
studio-edit-append = Save to add a new revision to this report.
studio-history = Revision history
studio-open-current = Open current report
studio-saved-at = Saved at (UTC)
studio-actions = Actions
studio-copy = Make a copy
studio-copy-source = Copy of
studio-copy-name = Choose a new name and save to add this report to your library.
studio-definition-download = Download definition
studio-import-definition = Import definition
studio-definition-file = Report definition (JSON, up to 32 KiB)
studio-template-search = Find a template
studio-template-search-hint = Type words from the title in any order. Enter moves to the first match. Escape clears the search.
studio-template-clear = Clear template search
studio-template-count = Matching templates:
studio-template-empty = No matching templates. Try fewer words or clear the search.
studio-ready = Ready reports
studio-ready-hint = Each opens as a copy saved in My reports, ready to run.
studio-ready-authors = Titles by author
studio-ready-publishers = Publishers with the most titles
studio-ready-circulation = Checkouts, returns, renewals, and in-house uses by branch
studio-ready-patrons = Registered and active patrons by category
studio-ready-lost = Lost Items and what replacing them costs
studio-ready-exceptions = Desk exceptions by reason
studio-ready-sign-ins = Sign-ins to the OPAC by category
studio-ready-from = From
studio-ready-to = To
studio-ready-branches = Branches
studio-ready-since = Active if they borrowed since
studio-ready-registered = Registered patrons
studio-ready-active = Active patrons
studio-ready-group-catalog = Catalog
studio-ready-group-items = Items
studio-ready-group-loans = Loans
studio-ready-group-loans-patrons = Loans, with the patron
studio-ready-group-patrons = Patrons
studio-ready-group-census = Census of Higher Education (Inep, Brazil), library
studio-ready-group-census-note = They follow the 2025 manual of the institution module. Answer the day with December 31 of the year of the Census, and the loans with January 1 and December 31. First run the titles to check: what is there is in none of the counts. Seats, trained patrons, loans between libraries, and copies of documents are not recorded in Elzevir: fill them in by hand.
studio-ready-census-day = Day of reference
studio-ready-census-printed-books = Census: titles of printed books
studio-ready-census-printed-serials = Census: titles of printed serials
studio-ready-census-other-titles = Census: titles of other materials
studio-ready-census-online-titles = Census: electronic titles
studio-ready-census-home-loans = Census: loans to take home
studio-ready-census-titles-to-check = Census: titles to check before counting
studio-ready-works-by-number = Works in a range of numbers
studio-ready-publication-years = Publications between two years
studio-ready-items = Every Item, newest accession first
studio-ready-items-in-full = Every Item in full
studio-ready-items-on-the-shelf = Items between two call numbers
studio-ready-items-without-barcode = Items with no barcode
studio-ready-items-not-seen = Items not seen since a day
studio-ready-withdrawn-items = Withdrawn Items
studio-ready-checkouts-by-day = Checkouts of each day, Monday to Friday
studio-ready-titles-by-loans = Titles by returned loans
studio-ready-titles-on-loan = The 20 titles most on loan now
studio-ready-titles-on-loan-with-author = The 50 titles most on loan now, with the author
studio-ready-open-loans = Open loans
studio-ready-open-loans-with-field = Open loans, with an additional field of the patron
studio-ready-overdue-loans = Overdue loans, longest first
studio-ready-due-today = Loans due today
studio-ready-lent-today = Checkouts made today
studio-ready-lent-today-by-material = Checkouts made today, of one material
studio-ready-returned-loans = Returned loans, latest first
studio-ready-loan-history = Every loan, open and returned
studio-ready-latest-renewals = The 200 latest renewals
studio-ready-patrons-by-enrolment = Patrons by day of enrolment
studio-ready-patrons-by-loans = The 10 patrons with the most returned loans
studio-ready-patrons-who-owe = The 50 patrons who owe the most
studio-ready-holds-from-patrons = Holds patrons placed themselves
studio-ready-not-seen-since = Not seen since
studio-ready-additional = Additional field
studio-ready-not-saved = The report was not saved. My reports already has one with this title, which you can open there, or already has 100 reports, the most it holds.
report-panel-title = Library numbers
report-panel-intro = What the library follows. Each number is the total of a report: open the report to see how it is made up.
report-panel-open = Open the report
report-panel-lines = Lines
report-panel-items = Items in the collection
report-panel-titles = Titles in the catalog
report-panel-checkouts = Checkouts this month
report-panel-loans = Open loans
report-panel-overdue = Overdue loans
report-panel-holds = Holds in progress
report-panel-pickups = Holds ready for pickup
report-panel-patrons = Registered patrons
report-panel-owed = Owed by patrons
report-panel-count-items = Items
report-panel-count-titles = Titles
report-panel-count-checkouts = Checkouts
report-panel-count-loans = Loans
report-panel-count-holds = Holds
report-panel-count-patrons = Patrons
report-panel-count-owed = Amount owed
report-panel-branches = The numbers of loans, holds, patrons, and accounts are of your report branches: { $branches }. Whoever manages staff accounts grants them.
report-panel-no-branches = Your account has no report branches, so the numbers of loans, holds, patrons, and accounts are zero. Whoever manages staff accounts grants them on the account's page, under Staff profiles.
report-panel-late = There was no time to count this one: the reports before it took too long. Open the report to see it.
report-panel-only-runs = Your account opens the reports of the institution pinned here. To open the other numbers it needs the permission “{ $permission }”. Ask whoever keeps the staff accounts for it.
report-panel-before = This number is of an earlier revision: the report was changed after it was pinned, and it opens as it is now.
report-panel-unseen = Numbers your account does not see
report-panel-choice = Reports pinned to this page
report-panel-pin-hint = Pin reports of the institution, up to { $most } in all. To pin one of yours, first give it to the institution, from its revision history. Everyone who opens this page sees the title and can open the report; each person's permissions still decide what it counts. A report that asks something when it runs, that reads patron data, or that is written in SQL cannot be pinned.
report-panel-pin-label = Report
report-panel-pin = Pin to this page
report-panel-again = { $name } (saved again after it was pinned)
report-panel-none-offered = The institution has no other report that can be pinned.
report-panel-on-page = On this page now
report-panel-remove = Remove from this page
report-panel-pinned = “{ $name }” is on this page now.
report-panel-removed = The report left this page. It is still among the reports of the institution.
report-panel-full = This page already has all the pinned reports it holds. Remove one to pin another.
report-panel-asks = This report asks something each time it runs, and nobody is here to answer. Replace the question with a fixed value or a relative date, such as the first day of this month, and save it.
report-panel-personal = This report reads personal data of patrons, which this page never does. Take those fields out of its columns, groups, order, and filter, and save it.
report-panel-not-blocks = This report is written in SQL or in a form this page does not run. Build it with blocks to have it here.
report-panel-not-of-all = The report was not pinned: only a report of the institution can be. If it is yours, first give it to the institution, from its revision history.
report-panel-changed = The report was not pinned: it was saved again after this page opened. Choose it again.
studio-templates = Report templates
studio-patrons = Registered and active patrons
studio-fund-editor = Edit fund balances
studio-fund-balances = Fund balances
studio-fund-allocated = Allocated
studio-fund-grain = One row per permitted fund, including zero amounts.
studio-fund-scope = Select a budget and up to 100 funds by code prefix. Available equals allocated minus ordered and spent on the fund’s own lines and invoice charges. Cancelled lines are excluded. To find overdrawn funds, filter for available amounts below zero. Filters and exports use six decimal places. Reopening clears the budget and prefix and resets the amount to zero.
studio-fund-select = Select a budget
studio-amount = Amount (:value)
studio-amount-invalid = Enter a non-negative amount with up to 12 whole digits and 6 decimal places, such as 1234.567891.
studio-fund-orders = Ordered amount by fund
studio-fund-hint = Each fund includes only its own unreceived order lines in the library’s currency, and the adjustments of open invoices that encumber it. Cancelled lines are excluded. The total covers the matching funds you may use, before rounding to cents.
studio-fund-budget = Budget
studio-fund-prefix = Fund code starts with (optional)
studio-fund-limit = More than 100 funds match. Enter a longer code prefix to show or download a complete total.
studio-fund-empty = No budgets are available.
studio-patrons-editor = Edit patron counts by branch
studio-patrons-grain = One row per assigned home branch, including branches with no registrations.
studio-patrons-scope = Active patrons borrowed at any branch on or after the selected date. Anonymized registrations are excluded. Filters apply to the first 1,000 assigned home branches in name order. Preview and download up to 100 rows. Reopening resets the date to one year ago and the filter value to zero.
studio-patrons-compare = Compare assigned branches
studio-patrons-hint = Count each patron once by current home branch and category. Active patrons borrowed at any branch on or after the selected date. Anonymized registrations are excluded.
studio-patrons-range = Choose only a start date for patron activity.
studio-circulation = Checkouts and returns
studio-explain = Explain this preview
studio-explain-scope = Last preview from { $from } to { $to }, inclusive. Assigned branches sampled · { $sampled }. Branches shown · { $shown }. Only displayed rows count below.
studio-explain-filter = Block filters applied to branch totals before display.
studio-explain-condition = { $field } · { $operator } · { $value }
studio-explain-empty = No matching rows in this sample. This does not establish zero activity.
studio-explain-checkouts = Checkouts at the issuing branch
studio-explain-returns = Returns at the receiving branch
studio-explain-uses = In-house uses at the recording branch, including repeated uses
studio-explain-events = { $measure } · { $events }. Branches with activity · { $active } of { $shown }.
studio-guided = Describe a circulation report
studio-guided-request = What would you like to compare?
studio-guided-hint = Compare checkouts, returns or in-house uses at your assigned branches. Enter dates as YYYY-MM-DD for up to 366 days.
studio-guided-period = Instead of dates, try “today”, “yesterday”, “this month”, “last month” or “in the last 30 days” (2 to 366 days including today). Review the dates in the library’s time zone before running.
studio-guided-example = Compare checkouts and returns by branch from 2026-03-01 to 2026-03-31
studio-guided-private = The assistant prepares editable blocks locally. Leave out personal details. You choose when to preview or save.
studio-guided-condition = To filter one of your counts, end the request with a condition such as “with at least 10 checkouts”. You can also use “at most”, “more than”, “fewer than” or “exactly” with a whole number.
studio-guided-refused = No draft created. Check the period and use each measure once. You can filter one selected measure with a single condition.
studio-guided-open = Review blocks
studio-circulation-editor = Edit circulation by branch
studio-circulation-grain = One row per assigned branch, including branches with no activity.
studio-circulation-scope = Choose up to 366 local days. Filters apply to totals for the first 1,000 assigned branches in name order. Preview and download up to 100 rows. Reopening resets the dates to this month through today and the filter value to zero.
studio-circulation-compare = Circulation by branch
studio-circulation-compare-hint = Compare all assigned branches over up to 366 days. Checkouts count at the issuing branch, returns at the receiving branch and in-house uses where they were recorded. Each event uses its local date.
studio-circulation-hint = Choose one assigned branch and up to 366 days. Each checkout counts at the issuing branch and each return at the receiving branch, on its local date. Only groups with activity appear.
studio-circulation-none = No branches are assigned to you for circulation reports: your account has no report branches. Whoever manages staff accounts grants them on the account's page, under Staff profiles.
studio-circulation-range = Choose an inclusive period of up to 366 days.
studio-circulation-day = Local date
studio-circulation-grouping = Group by
studio-circulation-category = Patron category
studio-circulation-category-results = Totals by patron category
studio-circulation-category-hint = Open loans use the patron’s current category. After the return, both the checkout and the return use the category recorded at the return.
studio-circulation-results = Daily totals
studio-template-holding = Items by holding branch
studio-no-template-branches = This institution has no branches to select.
studio-template-owning-summary = Holdings by owning branch
studio-template-holding-summary = Holdings by holding branch
studio-template-branch-summary-hint = Each branch counts all Items, including withdrawn Items, and counts each Instance and Work once. Shared Instances and Works count in each branch where they appear.
studio-template-owning = Items by owning branch
studio-template-withdrawn = Withdrawn items
studio-open-draft = Open as draft
studio-import-invalid = Choose a valid report definition, up to 32 KiB.
import-mixed-review = Review source dependencies
import-mixed-plan = Mixed SQL mapping (JSON)
import-mixed-catalog = Catalog
import-movement-plan = Circulation mapping (JSON)
import-movement-review = Review loans and returns
import-movement-confirm = Confirm loans and returns
import-movement-done = Circulation import completed
import-movement-open = Open loans to add
import-movement-identified = Returns retaining the patron
import-movement-anonymous = Returns with anonymous history
import-movement-existing = Events already imported
import-movement-missing-patron = Pending for a missing patron
import-movement-missing-item = Pending for a missing item
import-movement-missing-both = Pending for both patron and item
import-movement-same-item = Pending for another event on the same item
import-movement-partial = Circulation imported with pending events
import-movement-pending = Only resolved item histories can be imported. Keep this batch and its mapping. After importing missing patrons or items, review the same batch again.
import-mixed-descriptions = Descriptions
import-mixed-items = Items
import-mixed-patrons = Patrons
import-mixed-authorities = Authorities
import-mixed-contributions = Contributions
import-mixed-movements = Circulation transactions
import-mixed-role = Dataset
import-mixed-ready = Source keys resolved
import-mixed-outside = Source rows outside the selection
import-mixed-open = Open loans with resolved keys
import-mixed-returned = Returned loans with resolved keys
import-selected-help = Choose at least one class. Supply a mapping for each registration class to include, or select a catalog member.
import-combined-review = Review selected records
import-combined-confirm = Confirm selected records
import-combined-done = Selected records imported
import-page-committed = Committed descriptions
import-page-end = Descriptions through this page
import-page-total = Total descriptions
import-page-next = Review next page
import-joint-copy = Optional catalog mapping for PostgreSQL COPY or MariaDB descriptions and items (JSON)
import-joint-member = Optional catalog member
import-joint-create = Bibliographic records to create
import-joint-existing = Records previously imported
import-joint-items = Items to create
import-joint-without-barcode = Selected items without a barcode
import-source-without-barcode = Items without a barcode in the whole source
import-joint-shared-controls = Shared bibliographic control numbers in this selection
import-joint-pending = Bibliographic headings with unresolved identifiers
tool-staff-profiles = Staff profiles
tool-contents = News and pages
tool-suggestions = Purchase suggestions
tool-suggestion-new = Suggest a purchase
tool-suggestion-reasons = Purchase suggestion reasons
# News and pages (docs/specs/interface/news-and-pages.md).
contents-title = News and pages
contents-closure = Draft a closure announcement
contents-closure-hint = Choose up to 31 consecutive closed days, starting today or later. The branch calendar supplies the dates. Leave the last day blank for a single day.
contents-closure-start = First closed day
contents-closure-end = Last closed day (optional)
contents-closure-prepare = Prepare editable news
contents-closure-title = { $branch } — Closure
contents-closure-day = The branch will be closed on { $day }.
contents-closure-period = The branch will be closed from { $first } through { $last }.
contents-closure-review = Unsaved suggestion from the branch calendar. Check the dates, audience and preview before saving. Saving can publish this announcement immediately.
contents-closure-invalid = No suggestion prepared. Go back to News and select up to 31 consecutive days marked closed, starting today or later.
contents-closure-confirm = I checked the dates, text and audience.
contents-new-news = + News
contents-new-page = + Page
contents-news = News
contents-pages = Pages
contents-none-news = No news yet. News are dated announcements, such as a holiday closing.
contents-none-pages = No pages yet. Pages are lasting texts, such as the loan rules or the opening hours.
contents-status = Status
contents-status-scheduled = Scheduled
contents-status-published = Published
contents-status-expired = Expired
contents-period-head = Period
contents-period = { $from } – { $until }
contents-period-open = From { $from }
contents-period-until = Until { $until }
board-kind-news = News
board-news-read = Read
home-pages = Library pages
content-published-on = Published on { $day }
content-back-home = ← Home
content-all-news = All news
content-no-news = No news right now.
contents-add-image = Add image
contents-image-hint = PNG, JPEG, GIF or WebP, up to 5 MB. The image goes where the cursor is.
contents-image-description = Image description
contents-image-sending = Sending the image…
contents-image-too-big = The image is larger than 5 MB.
contents-image-kind = Only PNG, JPEG, GIF and WebP images can be added.
contents-image-failed = The image could not be sent. Try again.
contents-error-images-full = The library already keeps 10,000 images.
contents-audience-opac = OPAC
contents-audience-staff = Staff interface
contents-audience-both = OPAC and staff interface
contents-every-branch = Every branch
contents-back = ← News and pages
contents-new-news-title = New news item
contents-edit-news-title = Edit news item
contents-new-page-title = New page
contents-edit-page-title = Edit page
contents-field-title = Title
contents-field-text = Text
contents-text-hint = Markdown: **bold**, *italics*, [link](https://example.org), "- " for a list, "## " for a heading. HTML is shown as text.
contents-field-published = Published on
contents-field-expires = Expires after
contents-expires-hint = Empty: shown with no end. Still shown on its expiry day.
contents-field-audience = Shown on
contents-field-branch = Branch
contents-field-position = Position
contents-position-hint = Optional, 1 to 9,999. Contents with a position come first.
contents-save = Save
contents-preview = Preview
contents-preview-empty = Press Preview to see the text as patrons will.
contents-md-bar = Text formatting
contents-md-bold = Bold
contents-md-italic = Italic
contents-md-heading = Heading
contents-md-subheading = Subheading
contents-md-list = List
contents-md-numbered = Numbered list
contents-md-link = Link
contents-md-quote = Quote
contents-md-table = Table
contents-md-notice = Notice
# The labels of the notice boxes of Markdown (page-builder.md, item 31).
markdown-notice-note = Note
markdown-notice-tip = Tip
markdown-notice-important = Important
markdown-notice-warning = Warning
markdown-notice-caution = Caution
contents-md-sample-text = text
contents-md-sample-heading = Heading
contents-md-sample-item = Item
contents-md-sample-column = Column
contents-preview-pane = Preview
contents-preview-loading = Drawing the preview…
contents-preview-frame = The page as patrons will see it
contents-preview-width = Preview width
contents-preview-phone = Phone
contents-preview-full = Full width
contents-preview-theme = Preview colors
contents-preview-light = Light
contents-preview-dark = Dark
contents-editor-view = Show
contents-editor-edit = Edit
contents-preview-stale = The preview shows the last version that could be drawn.
contents-cancel = Cancel
contents-remove = Delete…
contents-remove-warning = Patrons will no longer see it. This cannot be undone.
contents-remove-confirm = Delete for good
contents-saved = Saved.
contents-removed = Deleted.
contents-error-title-empty = Give it a title.
contents-error-title-long = The title can have at most 250 characters.
contents-error-title-control = The title must fit on one line.
contents-error-text-empty = Write the text.
contents-error-text-long = The text can have at most 200,000 characters.
contents-error-position = The position is a whole number from 1 to 9,999.
contents-error-expires = The last day cannot come before the first.
contents-error-date = Write the day as a date.
contents-error-full = The library already keeps 5,000 news and pages. Delete old ones first.
contents-error-stale = Someone changed this meanwhile. Your text is still here; saving again replaces their change.
contents-error-branch = That branch no longer exists.
contents-new-block = + Area entry
contents-areas = Site areas
contents-none-areas = No area entries yet. An area entry is a text shown in a fixed place of the site, such as the address at the foot of the catalog.
contents-new-block-title = New area entry
contents-edit-block-title = Edit area entry
contents-field-place = Place
contents-place-hint = The footer, the sign-in places and the search without a result show only blocks for every branch. In a block for the search without a result, {"{words}"} becomes what the visitor searched, in the text or in the address of a link.
contents-place-opac-home = OPAC home, under the noticeboard
contents-place-opac-footer = Foot of every OPAC page
contents-place-opac-sign-in = OPAC patron sign-in
contents-place-opac-maintenance = OPAC while closed for maintenance
contents-place-opac-no-results = OPAC search without a result
contents-place-staff-home = Staff home, under the noticeboard
contents-place-staff-sign-in = Staff sign-in page
contents-place-routing-slip = Routing slip of serials
contents-error-block-branch = This place shows only blocks for every branch. Choose "Every branch" or another place.
contents-field-address = Address
contents-address-hint = Lowercase letters without accents, digits and hyphens, such as opening-hours. Leave it empty to make it from the title. A changed address keeps the old one working.
contents-copy-address = Copy address
contents-address-copied = Address copied.
contents-error-slug-long = The address has more than 80 characters.
contents-error-slug-characters = The address takes only lowercase letters without accents, digits and single hyphens between them, such as opening-hours.
contents-error-slug-digits = The address cannot be digits only: add a word.
contents-error-slug-taken = Another page has this address. Choose another one.
contents-status-draft = Draft
contents-field-first-day = First day
contents-field-last-day = Last day
contents-window-hint = Optional, by the library's calendar. Outside these days patrons do not see the page; it is still shown on its last day.
contents-field-links = Where patrons find it
contents-link-home = Home list
contents-link-home-hint = Listed under the board of the home page of its interface.
contents-link-footer = Footer links
contents-link-footer-hint = In the row of links at the foot of every OPAC page. Only for an OPAC page for every branch.
contents-links-standalone = With neither ticked, the page opens only by its address.
contents-save-draft = Save draft
contents-publish = Publish
contents-unpublish = Return to draft
contents-unpublish-hint = Patrons stop seeing the page; its address and text stay.
contents-published = Published.
contents-unpublished = The page is a draft again.
contents-reach-draft = Patrons do not see this page until it is published.
contents-reach-address = Patrons find this page at { $address }.
contents-reach-home = It is listed under the board of the home page.
contents-reach-footer = It is linked at the foot of every OPAC page.
contents-reach-standalone = No list shows it: share its address to bring patrons to it.
contents-error-footer = Only an OPAC page for every branch can go in the footer links.
# The choice of the OPAC's language, in the bar and at the foot (docs/specs/opac/language.md, item 13).
language-choice = Language
footer-links-label = Library pages
contents-tabs = Kinds of content
contents-filter = Filter by title
contents-filter-apply = Filter
contents-show-expired = Show expired
contents-none-match = Nothing here matches the filter.
contents-changed = Last change
contents-actions = Actions
contents-view = View
contents-duplicate = Duplicate
contents-copy-suffix = { $title } (copy)
contents-duplicated = A draft copy was made. Change what you need and publish it.
contents-languages = Languages of this text
contents-language-own = main text
contents-language-missing = not written
contents-language-written = written
contents-language-behind = to review
contents-language-hint = The title and the text that people who read the OPAC in { $language } see. Dates, branch, address and the rest are those of the main text. While there is nothing written here, they see the main text.
contents-language-behind-hint = The main text was saved after this one. Check that they still say the same.
contents-language-original = Main text, to translate from
contents-language-remove = Delete the text in { $language }…
contents-language-remove-warning = People who read that language will see the main text again.
contents-language-saved = Text saved.
contents-language-removed = Text deleted. People who read that language see the main text again.
contents-history = { $count ->
    [one] Earlier versions (1)
   *[other] Earlier versions ({ $count })
}
contents-history-hint = Each save keeps what the page said before, up to the last 20 versions. Restoring puts a version back into the form; nothing changes until you save.
contents-history-view = View
contents-history-restore = Restore
contents-history-restored = The version saved on { $when } is in the form. Save to keep it, or leave without saving to keep the page as it is.
contents-history-viewing = Earlier version, saved on { $when }. Patrons see the current page, not this one.
contents-link-standalone = Standalone
contents-preview-draft = Preview: patrons do not see this page until it is published.
contents-preview-scheduled = Preview: patrons see this from its first day.
contents-preview-expired = Preview: patrons no longer see this; its last day has passed.
contents-blocks-legend = Blocks
contents-blocks-hint = The page is drawn from these blocks, in this order. Moving, adding or removing a block changes only this form; "Save" or "Publish" keeps it.
contents-block-number = Block { $number }: { $type }
contents-block-type-text = Text
contents-block-up = Move up
contents-block-down = Move down
contents-block-duplicate = Duplicate
contents-block-remove = Remove
contents-block-more = More
contents-block-drag = Drag { $block }
contents-block-drag-hint = Drag to move, or press Alt+↑ and Alt+↓
contents-block-moved = { $type } moved to position { $position } of { $count }.
contents-block-removed = { $type } removed.
contents-block-about-text = Paragraphs, headings, lists and pictures, written in Markdown.
contents-block-about-hero = A large title with a short line and up to two buttons, to open the page.
contents-block-about-links = Buttons, tiles or a list that lead to pages, searches or other sites.
contents-block-about-cards = Up to six short cards, written here or showing a branch's contact.
contents-block-added = { $type } added at position { $position } of { $count }.
contents-block-undo = Undo
contents-block-add = Add block
contents-block-add-type = Type of the new block
contents-convert = Convert to blocks
contents-convert-hint = Puts the whole text in one Text block. A page in blocks does not go back to a single text.
contents-error-in-block = Block { $number }, { $type }: { $problem }
contents-error-no-blocks = A page in blocks needs at least one block.
contents-error-many-blocks = A page holds at most 40 blocks.
contents-error-blocks-long = The texts of the blocks together are longer than 200,000 characters.
contents-error-blocks-here = News and the sign-in areas are written in Markdown only.
contents-error-footer-blocks = The footer is on every page, so it takes Text and Links blocks only.
contents-block-type-hero = Hero
contents-block-type-links = Links
contents-item-legend = Item { $number }
contents-links-heading = Heading (optional)
contents-links-style = Drawn as
contents-links-hint = Fill one item per service; an item whose label, page, text and description are empty is left out. Save to get another empty item.
contents-style-buttons = Buttons in a row
contents-style-tiles = Tiles, like the staff home
contents-style-list = A list
contents-item-description = Description (tiles and list)
contents-item-icon = Icon
contents-icon-none = No icon
contents-icon-book = Book
contents-icon-calendar = Calendar
contents-icon-clock = Clock
contents-icon-news = News
contents-icon-lists = Lists
contents-icon-repository = Repository
contents-icon-search = Search
contents-icon-patrons = People
contents-icon-place = Place
contents-icon-phone = Phone
contents-icon-email = E-mail
contents-icon-wireless = Wireless network
contents-icon-computer = Computer
contents-icon-form = Form
contents-icon-accessibility = Accessibility
contents-icon-children = Children
contents-error-in-item = Block { $number }, { $type }, item { $button }: { $problem }
contents-error-item-label-long = The label is longer than 60 characters.
contents-error-description-empty = Write the description.
contents-error-description-long = The description is longer than 160 characters.
contents-error-description-control = The description has a line break.
contents-error-many-items = A Links block holds at most 12 items.
contents-error-no-items = Fill at least one item.
contents-block-type-cards = Cards
contents-card-legend = Card { $number }
contents-cards-heading = Heading (optional)
contents-cards-hint = Fill one card per subject, such as opening hours or how to sign up; a card whose title, text and link are empty is left out. The link is optional. Save to get another empty card.
contents-showcase-heading = Heading
contents-showcase-source = Shows
contents-showcase-new-titles = New titles
contents-showcase-list = List: { $name }
contents-showcase-list-gone = A list that is no longer public
contents-showcase-collection = Digital collection: { $name }
contents-showcase-collection-gone = A digital collection that no longer exists
contents-showcase-search = Saved search: { $name }
contents-showcase-search-gone = A saved search that no longer exists
contents-showcase-count = Titles (4 to 24)
contents-showcase-hint = Only titles the OPAC shows, with a cover and a copy that is not lost or withdrawn, appear; in a digital collection the published deposit counts as the copy. A saved search is read as the OPAC reads it, without the staff's own fields and filters. A source that becomes private or is deleted shows nothing.
contents-showcase-empty = No titles to show
contents-showcase-see-all = See all
contents-card-title = Title
contents-card-text = Text (Markdown, optional)
contents-card-icon = Icon
contents-card-link-label = Link label (optional)
contents-error-in-card = Block { $number }, { $type }, card { $button }: { $problem }
contents-error-card-title-empty = Give the card a title.
contents-error-card-title-long = The card's title has more than 80 characters.
contents-error-card-title-control = The card's title has a line break.
contents-error-card-text-long = The card's text has more than 2,000 characters.
contents-error-many-cards = A Cards block holds at most 6 cards.
contents-error-no-cards = Fill at least one card.
contents-card-shows = This card shows
contents-card-written = What I write below
contents-card-branch = Contact of { $branch }
contents-card-address = Address
contents-card-phone = Phone
contents-card-email = E-mail
contents-card-site = Website
contents-error-branch-card-written = A contact card takes its data from the branch: clear its title, icon, text and link, or choose "What I write below".
contents-hero-title = Title
contents-hero-subtitle = Subtitle (optional)
contents-hero-tone = Colors
contents-hero-height = Height
contents-hero-image = Background image (optional)
contents-hero-image-hint = Add an image, or type the address of one already sent, such as /media/12. It is decoration: the text stays on a panel of the chosen colors.
contents-hero-focus = Part of the image in view
contents-focus-top = Top
contents-focus-center = Middle
contents-focus-bottom = Bottom
contents-error-hero-image = The image must be one sent here, with an address such as /media/12.
contents-block-type-columns = Columns
contents-block-about-columns = Two cells side by side, each a text or an image, one under the other on phones.
contents-block-type-showcase = Showcase
contents-block-about-showcase = A strip of covers from the catalog: the new titles, a public list, a digital collection or a saved search.
contents-columns-ratio = Widths
contents-ratio-even = Half and half
contents-ratio-wide-left = Wider left
contents-ratio-wide-right = Wider right
contents-cell-left = Left cell (first on phones)
contents-cell-right = Right cell
contents-cell-holds = Holds
contents-cell-text = Text
contents-cell-image = Image
contents-cell-image-address = Image address
contents-cell-image-hint = Add an image, or type the address of one already sent, such as /media/12.
contents-cell-description = Description of the image
contents-cell-description-hint = What the image shows, for patrons who cannot see it.
contents-cell-caption = Caption (optional)
contents-error-in-cell = Block { $number }, { $type }, cell { $button }: { $problem }
contents-error-cells = A Columns block has two cells.
contents-error-cell-text-empty = Write the cell's text, or make it an image.
contents-error-cell-text-long = The cell's text has more than 20,000 characters.
contents-error-cell-no-image = Add the cell's image, or make it a text.
contents-error-showcase-count = Choose from 4 to 24 titles.
contents-error-image-description-empty = Describe the image for patrons who cannot see it.
contents-error-image-description-long = The image's description has more than 250 characters.
contents-error-image-text-control = The image's description and caption take a single line.
contents-error-caption-long = The caption has more than 250 characters.
contents-error-missing-image = Block { $number }: the image is no longer kept; add it again.
contents-error-missing-branch = Block { $number }: a card shows a branch that no longer exists; choose another.
contents-tone-accent = Library accent
contents-tone-dark = Dark
contents-tone-light = Light
contents-height-compact = Compact
contents-height-tall = Tall
contents-button-legend = Button { $number }
contents-button-label = Label
contents-button-destination = Goes to
contents-button-page = Page
contents-button-no-page = Choose a page
contents-button-page-draft = { $title } (not shown to patrons now)
contents-button-text = Search words, path or address
contents-button-hint = For a page, choose it in the list. For a catalog search, type the words; for a path of this site, start with /; for an outside address, start with https://, mailto: or tel:. Leave the label empty for no button.
contents-button-new-tab = Open in a new tab
contents-destination-page = A page
contents-destination-news = The news
contents-destination-search = A catalog search
contents-destination-account = The patron account
contents-destination-path = A path of this site
contents-destination-outside = An outside address
contents-destination-unavailable = Destination unavailable: patrons do not see this page now, so they do not see this button.
contents-link-new-tab = (opens in a new tab)
contents-link-outside = (leaves the site)
contents-link-outside-new-tab = (leaves the site, in a new tab)
contents-error-in-button = Block { $number }, { $type }, button { $button }: { $problem }
contents-error-block-title-empty = Give it a title.
contents-error-block-title-long = The title is longer than 120 characters.
contents-error-block-title-control = The title has a line break.
contents-error-subtitle-empty = Write the subtitle.
contents-error-subtitle-long = The subtitle is longer than 240 characters.
contents-error-subtitle-control = The subtitle has a line break.
contents-error-label-empty = Give the button a label.
contents-error-label-long = The label is longer than 40 characters.
contents-error-label-control = The label has a line break.
contents-error-many-buttons = A Hero holds at most 2 buttons.
contents-error-no-page = Choose the page.
contents-error-search-empty = Type the search words.
contents-error-search-long = The search words are longer than 256 characters or have a line break.
contents-error-path = The path must start with one /, with no space.
contents-error-unsafe = The address must start with https://, http://, mailto: or tel:, with no space.
contents-error-address-long = The address is longer than 2,000 characters.
staff-profiles-title = Staff profiles
staff-profiles-hint = A profile is a named set of permissions. Editing a profile changes every account that follows it, at once.
staff-profiles-name = Name
staff-profiles-permissions = Permissions
staff-profiles-new = New profile
staff-profiles-create = Create profile
staff-profiles-accounts = Staff accounts
staff-profiles-login = Login
staff-profiles-profile = Profile
staff-profiles-own = Own permissions
staff-profiles-give = Give profile
staff-profiles-followers = Accounts that follow it: { $count }
staff-profiles-none = None
staff-profiles-undecided-title = Check who may do what cannot be undone
staff-profiles-undecided-hint = These profiles got the permissions below in the update or in the switch from Koha, so that nobody lost anything they could do. No person has chosen them yet. Open each profile, leave ticked only what the work needs, and save: the profile then leaves this list, with or without the box.
staff-profiles-saved = Profile saved.
staff-profiles-removed = Profile deleted.
staff-profiles-given = Profile given.
staff-profiles-invalid-name = A profile name has 1 to 80 characters.
staff-profile-name-taken = Another profile is already called “{ $name }”.
staff-profile-too-many = The library already has 100 profiles.
staff-profile-in-use = Accounts still follow this profile: { $count }. Give them another profile first.
staff-profile-gone = That profile or account no longer exists.
staff-profile-last-administrator = No account would keep the staff profiles and accounts permission with access to the staff interface.
staff-permission-staff_interface = Staff interface
staff-permission-assistant = Assistant: ask about the catalog in your own words
staff-permission-system = System: Koha switch report, previous copies, reports for the public, and the AI Center
staff-permission-tasks = Automatic tasks: what the server does by itself, and running one now
staff-permission-circulation_policy = Circulation policy: loan, renewal and hold rules, calendar and transfer limits
staff-permission-money_policy = Money and patron blocks: fines, fees, suspensions, debt limits and exception reasons
staff-permission-privacy_policy = Privacy policy: how long a service in progress stays on an idle screen
staff-permission-notices_policy = Notices: their texts and when they go out
staff-permission-catalog_policy = Catalog policy: automatic barcodes, call number profiles and author tables
staff-permission-catalog_servers = Catalog servers: the list of catalogs of other libraries that records are copied from
staff-permission-opac_appearance = Portal and appearance: how the portal looks, public notes and the capture station
staff-permission-cataloguing = Cataloging
staff-permission-fast_cataloging = Minimal records at the desk
staff-permission-public_lists = Library lists in the OPAC
staff-permission-operate_desk = Operate the desk: lend, take back and renew
staff-permission-manage_restrictions = Manage restrictions: restrict a patron and lift a restriction
staff-permission-circulation_back_office = Circulation back office: transfers, holds to set aside and Item statuses
staff-permission-desk_exception = Desk exceptions: go past a rule that the block matrix sends to an exception, giving a reason
staff-permission-choose_due_date = Choose the due date: lend with a due date other than the loan period's; after it, a desk exception is also needed
staff-permission-see_patrons = See patrons: find them and open their records
staff-permission-see_other_branch_patrons = See patrons of other branches: those enrolled outside the branches where the account works
staff-permission-edit_patrons = Register and edit patrons
staff-permission-merge_patrons = Merge patrons (cannot be undone)
staff-permission-anonymize_patrons = Anonymize and delete patrons (cannot be undone)
staff-permission-patron_privacy = Patron privacy: export their data
staff-permission-run_reports = Run the institution's reports
staff-permission-report_studio = Report studio
staff-permission-report_sql = Report SQL
staff-permission-report_export = Report export
staff-permission-holds = Holds for patrons
staff-permission-reorder_holds = Reorder a hold queue
staff-permission-issue_discharges = Issue the discharge of a patron
staff-permission-reverse_discharges = Reverse the discharge of a patron
staff-permission-receive_payments = Receive payments and settle debts
staff-permission-write_off = Write off debts and void credits
staff-permission-manual_charges = Manual charges and credits: post one on a patron's account, with a reason
staff-permission-discount = Discount: take part or all of a charge off it, with a reason
staff-permission-refund = Refund: give back what was paid of a charge, with a reason
staff-permission-staff_accounts = Staff profiles and accounts
staff-permission-news_and_pages = News and pages
staff-permission-serial_settings = Serial frequencies and patterns
staff-permission-create_subscriptions = Create serial subscriptions
staff-permission-edit_subscriptions = Edit serial subscriptions
staff-permission-delete_subscriptions = Delete serial subscriptions
staff-permission-receive_issues = Receive serial issues
staff-permission-claim_issues = Claim serial issues
staff-permission-renew_subscriptions = Renew serial subscriptions
staff-permission-check_expiry = Check the expiry of serial subscriptions
staff-permission-routing_lists = Keep the routing lists of serial subscriptions
staff-permission-purchase_suggestions = Purchase suggestions
staff-permission-currencies = Currencies and exchange rates
staff-permission-vendors = Vendors and their contacts
staff-permission-contracts = Vendors' contracts
staff-permission-labels_and_cards = Labels and patron cards: sheets, printers and designs
staff-permission-change_item_fields = Change some fields of Items: in Item batches, the ones the library chose
staff-permission-delete_items = Delete Items, one at a time or from a list
staff-permission-delete_records = Delete Instances, Works and Hubs, and restore what was deleted
staff-permission-purge_bin = Delete for good what is in the bin (cannot be undone)
staff-permission-merge_records = Merge duplicate records, and undo a merge
staff-permission-budgets = Budgets and closing the year
staff-permission-funds = Funds one may use
staff-permission-all_funds = Every fund, whoever it names
staff-permission-orders = Baskets one created or manages
staff-permission-all_orders = Every basket, whoever created it
staff-permission-invoices = Invoices: create, change and close them
staff-permission-reopen_invoices = Reopen closed invoices
staff-permission-merge_invoices = Merge invoices
staff-permission-delete_invoices = Delete invoices
staff-permission-gifts = Donors, gifts and exchanges
staff-permission-receive = Late orders, claims and receiving
staff-permission-delete_baskets = Delete baskets they manage, cancelling their lines
staff-permission-basket_groups = Basket groups: group closed baskets, print, reopen and delete the groups
staff-permission-about-staff_interface = Sign in and see the catalog, the reports of the whole institution and the internal noticeboard. Every account that works needs it.
staff-permission-about-assistant = Opens the conversation beside the screens, once the library turns it on in the AI Center. What the person writes and what is found in the catalog go to the library's AI provider, and each question counts in the daily limits. Shows nothing the account could not already see, and no patron.
staff-permission-about-system = Opens the report of the switch from Koha and the memory report, and changes the "Staff and access" choices, such as who may change the accounts that have this permission. Changes no other rule and shows no patron.
staff-permission-about-tasks = Shows when fines, notices, renewals and the other tasks of the server ran, and lets the person run one now. A task already done today does not run twice.
staff-permission-about-circulation_policy = Opens Circulation rules, Policy choices, Library calendar and Transfer limits. Risk: a change holds for every loan made from then on.
staff-permission-about-money_policy = In Circulation rules and Policy choices, changes what is charged and what stops a patron; also the block matrix and the reasons for an exception. Risk: a wrong value charges or blocks patrons.
staff-permission-about-privacy_policy = In Policy choices, changes the privacy choices, such as how long a service in progress at the desk lasts without activity. Shows no patron.
staff-permission-about-notices_policy = Opens Notices, under Administration. Risk: the texts go to patrons as they are written there.
staff-permission-about-catalog_policy = Opens Catalog settings. The barcodes and call numbers of new Items follow them. Also says what the public does not see.
staff-permission-about-catalog_servers = Adds, changes and removes the catalogs that a search for a new record asks. The change holds for the whole team at once.
staff-permission-about-opac_appearance = Opens Appearance and AI for cataloging, and writes public notes. Whoever visits the portal sees the change at once.
staff-permission-about-cataloguing = Add, edit and import records, Items and authorities; the inventory; branches and policies; label batches. Deleting Items is a permission of its own.
staff-permission-about-fast_cataloging = On the desk, creates a minimal record for a book of the library that nobody cataloged, so that it can be lent. The record stays hidden from the public until whoever catalogs reviews it. Whoever has Cataloging does not need it.
staff-permission-about-public_lists = Opens Library lists: create, fill, publish and delete them. The portal shows the published ones to everyone.
staff-permission-about-operate_desk = Opens Return, Renewal, Printed notices and the patron's record at the desk, where it can show the full ID number. Each opening of a record is logged. Holds and payments are permissions of their own.
staff-permission-about-manage_restrictions = On the patron's record, restricts a patron with a reason, and lifts a restriction or a suspension before its end. Goes together with the desk.
staff-permission-about-circulation_back_office = Opens Holds to pull, Transfers, Item status, the patrons’ notes on loans and the reasons for cancelling a hold. It lends nothing.
staff-permission-about-desk_exception = At checkout and renewal, goes ahead where the rules would refuse. Each exception is logged with its reason. Risk: it goes past the library's limits.
staff-permission-about-choose_due_date = At checkout, chooses a due date other than the loan period's. A date after the loan period also needs desk exception. Each choice is logged.
staff-permission-about-see_patrons = Opens Patrons and Card batches and shows personal data. Changes nothing.
staff-permission-about-see_other_branch_patrons = Changes nothing for an account that works at every branch. Without it, an account limited to some branches finds and opens only their patrons.
staff-permission-about-edit_patrons = New patron, the edit form, Patron categories, Additional patron fields, the spreadsheet import, enrolment renewal and the requests waiting for staff. Shows and changes personal data.
staff-permission-about-merge_patrons = On the patron's record, joins two records of the same person into one. Risk: it cannot be undone.
staff-permission-about-anonymize_patrons = On the patron's edit form, erases who the person is and keeps only numbers for statistics, or deletes a record made by mistake, with which nothing ever happened. Risk: the data cannot be recovered.
staff-permission-about-patron_privacy = On the patron's edit form, downloads everything the library keeps about the person. Risk: the file leaves the system with personal data.
staff-permission-about-run_reports = Opens the reports of the institution, answers their questions, and runs them, without writing or changing any. The studio runs them too. A report with patrons asks as well for the permission to see patrons.
staff-permission-about-report_studio = Opens Report Studio and its templates, over the whole institution's inventory.
staff-permission-about-report_sql = In Report Studio, writes the query of a report in SQL. It only reads. Goes together with the studio.
staff-permission-about-report_export = In Report Studio, downloads the rows of a report as a file. Goes together with the studio.
staff-permission-about-holds = Opens Holds waiting for pickup and Hold queues by title, and places, cancels and suspends holds on the patron's record.
staff-permission-about-reorder_holds = On the hold queue of a title, moves a hold to another position, with a reason that stays in the History. Goes together with Holds for patrons, which opens the queue.
staff-permission-about-issue_discharges = On the patron record, issues and prints the statement that the patron has no loans and owes nothing. Goes together with Operate the desk, which opens the record.
staff-permission-about-reverse_discharges = On the patron record, takes back a statement that the patron owes nothing, with a reason. If it closed the record, the patron may borrow again. Goes together with Operate the desk, which opens the record.
staff-permission-about-receive_payments = On the patron's account, records a payment, or settles a debt by replacement or compensation. It does not forgive debts.
staff-permission-about-write_off = On the patron's account, forgives a debt or voids a credit. Risk: the library gives up money it was owed.
staff-permission-about-manual_charges = On the patron's record, puts a debt or an amount in the patron's favour on the account. Goes together with the desk.
staff-permission-about-discount = On the patron's record, lowers a charge that still owes. Goes together with the desk.
staff-permission-about-refund = On the patron's record, gives back what was paid, in the patron's hand or as credit. Goes together with the desk.
staff-permission-about-staff_accounts = Opens Staff profiles: accounts, passwords and what each person may do. Risk: whoever has it can give any other permission.
staff-permission-about-news_and_pages = Opens News and pages: writes, publishes and deletes what the portal and the staff interface show.
staff-permission-about-serial_settings = Opens Serial frequencies and Serial numbering patterns, which every subscription uses.
staff-permission-about-create_subscriptions = Opens New subscription.
staff-permission-about-edit_subscriptions = On a subscription's page, changes its data, closes it and opens it again.
staff-permission-about-delete_subscriptions = On a subscription's page, deletes it. Risk: the subscription cannot be recovered.
staff-permission-about-receive_issues = On a subscription's page, marks the issues that arrived, and adds, changes or deletes them.
staff-permission-about-claim_issues = Opens Serial claims and writes to the vendor about late and missing issues.
staff-permission-about-renew_subscriptions = Renews one subscription on its page, or several from the list.
staff-permission-about-check_expiry = Opens Expiring subscriptions. Changes nothing.
staff-permission-about-routing_lists = On a subscription's page, keeps and prints the list of who reads each issue. Shows patrons' names.
staff-permission-about-purchase_suggestions = Opens Purchase suggestions: accepts, refuses and answers them, suggests for a patron, and keeps the reasons.
staff-permission-about-currencies = Opens Currencies: the exchange rates that new orders use, and the library's own currency.
staff-permission-about-vendors = Opens Vendors and Payment methods: adds, changes and deletes vendors and their contacts.
staff-permission-about-contracts = On a vendor's page, adds, changes and deletes the contracts.
staff-permission-about-labels_and_cards = Opens the sheets, printer adjustments, designs and images of labels and cards. Printing Item labels needs cataloging.
staff-permission-about-change_item_fields = In Item batches, changes the fields chosen in Administration, Policy choices, group Staff and access, and nothing else of the catalog. Statuses also need the back office of circulation. Who catalogs does not need it.
staff-permission-about-delete_items = Deletes an Item in the catalog, or many in Item batches. Goes together with cataloging. Deleted Items go to the bin, from which this permission also restores them.
staff-permission-about-delete_records = Deletes a whole record from the catalog, with its Items, and restores from the bin what was deleted. Goes together with cataloging.
staff-permission-about-purge_bin = Deletes for good what is in the bin of the catalog. Goes together with deleting records. Risk: the records cannot be recovered.
staff-permission-about-merge_records = Merges two records of the same resource into one, and undoes a merge, whoever did it. Goes together with cataloging.
staff-permission-about-budgets = Opens Budgets: adds, changes, locks and deletes them, and closes the year.
staff-permission-about-funds = On a budget's page, adds, changes and deletes the funds that name this person or nobody.
staff-permission-about-all_funds = On a budget's page, uses and changes every fund, also those that name someone else.
staff-permission-about-orders = Opens Baskets and orders: creates baskets, and changes the ones this person created or manages. Risk: an order commits money of a fund.
staff-permission-about-all_orders = Opens Baskets and orders and changes every basket, also other people's. Risk: an order commits money of a fund.
staff-permission-about-invoices = Opens Invoices: creates, changes and closes them, with their adjustments.
staff-permission-about-reopen_invoices = On an invoice's page, opens a closed invoice again. Goes together with invoices. Risk: it changes accounts already closed.
staff-permission-about-merge_invoices = Opens Merge invoices and joins invoices of the same vendor into one. Risk: it cannot be undone.
staff-permission-about-delete_invoices = On an invoice's page, deletes it. Risk: the invoice cannot be recovered.
staff-permission-about-gifts = Opens Donors, registers and corrects who gives material to the library, and erases their data. Risk: erased data does not come back.
staff-permission-about-receive = Opens Late orders, claims them from the vendor, and receives what arrived.
staff-permission-about-delete_baskets = On the page of a basket this person manages, deletes it and cancels its lines. Goes together with baskets. Risk: it cannot be undone.
staff-permission-about-basket_groups = On a vendor's basket groups, joins closed baskets into one order to send. Goes together with baskets.
staff-login-disabled = This account is disabled. Ask whoever manages staff accounts.
staff-refusal-title = You may not open this screen
staff-refusal-fact = The account { $login } does not have the permission this screen asks for.
staff-refusal-fact-screen = The account { $login } does not have the permission that “{ $screen }” asks for.
staff-refusal-asks = It asks for the permission “{ $permission }”.
staff-refusal-asks-any = It asks for one of these permissions: { $permissions }.
staff-refusal-unexplained = The screen did not say which permission it asks for.
staff-refusal-follows = This account follows the profile “{ $profile }”.
staff-refusal-own = This account follows no profile; it has its own permissions.
staff-refusal-holders = Profiles that have it: { $profiles }.
staff-refusal-no-holder = No profile has it yet.
staff-refusal-next = Ask whoever manages staff accounts at your library to give this account one of these profiles.
staff-refusal-next-review = Ask whoever manages staff accounts at your library to review this account's permissions.
staff-not-found-title = Nothing at this address
staff-not-found-text = Nothing answers at { $address }. The address may be mistyped, or what it showed no longer exists.
staff-not-found-search = Type in the search field above to look for what you wanted.
staff-busy-title = The system did not finish
staff-busy-fact = The system is busy at this moment and did not finish what was asked.
staff-busy-check = Go back, see whether it was recorded, and if it was not, try again. What was already recorded before is safe.
staff-busy-next = If this repeats, tell whoever looks after the server.
opac-busy-next = If this repeats, tell the library.
staff-page-home = Back to the home
staff-account-password = Password
staff-account-set-password = Set password
staff-account-state = State
staff-account-active = Active
staff-account-inactive = Disabled
staff-account-disable = Disable
staff-account-enable = Enable
staff-account-new = New staff account
staff-account-create = Create account
staff-account-opened = Account created.
staff-account-password-set = Password set. The account's open sessions ended.
staff-account-disabled = Account disabled. Its open sessions ended.
staff-account-enabled = Account enabled.
staff-account-invalid-login = A login has 1 to 64 letters, digits, dots, underscores or hyphens, without spaces or accents.
staff-account-invalid-password = A password has at least 8 characters.
staff-account-login-taken = Another account already uses the login “{ $name }”.
staff-account-title = Staff account
staff-account-open = Open the account { $login }
staff-account-page-history = History of this account
staff-reach = Branches where this account works
staff-reach-hint = The permissions of the profile hold only at these branches: the account chooses among them in the header, and lending, returning, receiving payments and sending transfers are refused at any other. What belongs to no branch, such as the catalog, does not change.
staff-reach-everywhere = Every branch, the ones created later too
staff-reach-only = Only the branches ticked below
staff-reach-branches = Branches
staff-reach-save = Save where it works
staff-reach-saved = Saved where this account works.
staff-reach-now-everywhere = Works at every branch.
staff-reach-holds-at = Works at: { $branches }.
staff-reach-nowhere = Works at no branch: the ones it had were deleted.
staff-system-protected = Nothing was saved: this account or profile has the "System" permission, or would get it, and yours does not have it. The library chose that only who has it makes this change ("Staff and access", under Administration, Policy choices). Ask someone whose account has it.
staff-reach-own = This is your own account: another account that manages staff accounts changes where it works.
staff-reach-empty = Tick at least one branch, or choose every branch. To stop an account from working anywhere, disable it.
staff-reach-branch-gone = A branch on the form no longer exists; nothing was changed. Tick the branches again.
staff-reach-refused-title = Not at this branch
staff-reach-refused = This account has the permission "{ $permission }", and not at { $branch }. Nothing was changed.
staff-reach-who-changes = Change the branch in the header and do it again, or ask whoever manages staff accounts to add this one.
staff-report-branches = Report branches
staff-report-branches-scope = This account sees individual loans and returns only at the ticked branches. Granted now: { $count }.
staff-report-branches-no-circulation = Report branches take effect only with the circulation permission, which this account does not have.
staff-report-branches-own-account = This is your own account: you can remove your report branches here, and another account that manages staff accounts grants new ones.
staff-report-branches-none-exist = The institution has no branches yet.
staff-report-branches-save = Save report branches
staff-report-branches-confirm = Revoke these report branches? The account stops seeing their individual loans and returns at once:
staff-report-branches-revoke = Revoke
staff-report-branches-keep = Keep them
staff-report-branches-saved = Report branches saved: { $granted } granted, { $revoked } revoked.
staff-report-branch-own = This account cannot grant a report branch to itself. Another account that manages staff accounts must do it.
staff-report-branch-gone = A branch on the form no longer exists; the other changes were saved.

## What the public searched for and did not find (docs/specs/opac/searches-without-result.md)
missed-title = Searches without a result
missed-intro = What the public searched for in the online catalog and did not find. A term here may be a book to buy, another name for a subject you have, or noise.
missed-limits = Nobody who searched is recorded. Terms searched only once, and numbers that look like documents or phones, are never shown. A search of the last quarter of an hour may not be here yet, and is lost if the power fails.
missed-kept = Everything is kept for { $value } and then deleted.
missed-kept-nothing = The library chose not to keep these searches: nothing is counted.
missed-kept-change = Change the period
choice-missed-search-days = For how many days are the searches of the public without a result kept?
choice-missed-search-days-search = opac, portal, search, nothing found, no result, terms, days, period, keep, retention, privacy
choice-missed-search-days-no-origin = Koha has no preference for this: it does not count the searches that find nothing.
missed-days-hint = From 0 to 365. Zero counts nothing and deletes what there was. The terms marked as noise are forgotten in the same period.
missed-days-none = no days, nothing counted
missed-days-unsaved = nothing saved (180 days, from Elzevir)
missed-days-source-default = In force: { $value }, from Elzevir. The library saved no period.
missed-days-source-library = In force: { $value }, saved by the library.
missed-days-preview = { $count ->
    [0] nothing kept today is past that period.
    [one] 1 term has searches or a mark past that period, which would be deleted.
   *[other] { $count } terms have searches or a mark past that period, which would be deleted.
}
missed-days-saved = Saved. The list already follows it, and what is past the period is deleted within a quarter of an hour.
missed-days-reset = Go back to 180 days
missed-days-error-days = Nothing was saved: type a number of days from 0 to { $most }.
missed-period = Period
missed-period-days = Last { $days } days
missed-total = { $count ->
    [0] No term was searched twice without a result in this period.
    [one] 1 term
   *[other] { $count } terms
}
missed-term = What was searched
missed-searches = Searches
missed-days = On how many days
missed-last = Last day
missed-now = Finds today
missed-now-count = { $count ->
    [0] Nothing
    [one] 1 record
   *[other] { $count } records
}
missed-now-unknown = Could not check
missed-actions = Actions
missed-suggest = Suggest a purchase
missed-suggest-of = Suggest a purchase: { $term }
missed-authority = Lead to an authority
missed-authority-of = Lead to an authority: { $term }
missed-noise = Noise
missed-noise-of = Noise: { $term }
missed-noise-done = Marked as noise, and no longer counted: { $term }.
missed-count-again = Count again
missed-count-again-of = Count again: { $term }
missed-counted-again = Counted again from now on: { $term }.
missed-pages = Pages of the searches without a result
missed-back = Searches without a result
missed-noise-title = Terms marked as noise
missed-noise-intro = These terms are not counted. Each mark is kept for { $value } at most, because a term may be somebody’s name; if it is still searched, it comes back to the list.
missed-noise-total = { $count ->
    [0] No term is marked as noise.
    [one] 1 term
   *[other] { $count } terms
}
missed-marked = Marked on
missed-authority-title = Lead a term to an authority
missed-authority-intro = Who searches for “{ $term }” will find the records of the authority you choose. The term is added to its search terms and is not shown to the public.
missed-authority-search = Start of the name of the subject, person or organization
missed-authority-find = Find
missed-authority-subjects = { $total ->
    [0] No subject found
   *[other] Subjects: { $shown } of { $total }
}
missed-authority-agents = { $total ->
    [0] No person or organization found
   *[other] People and organizations: { $shown } of { $total }
}
missed-authority-name = Name
missed-authority-works = Works
missed-authority-works-count = { $count }
missed-authority-choose = Choose
missed-authority-choose-of = Choose { $heading }
missed-authority-done = Term added to the authority: { $term }. The search finds it in a few moments.
missed-authority-known = Nothing changed: this authority already has this term. The search may need a few moments to find it.
missed-authority-full = Nothing changed: this authority already has 50 search terms, the most it can have. Remove one in its record first.
missed-authority-changed = Nothing changed: somebody edited this authority at the same moment. Choose it again.
missed-authority-gone = Nothing changed: this authority is no longer in the catalog. Look for it again.

## Guarantors (docs/specs/circulation/guarantors.md)
guarantors-title = Guarantors
guarantors-hint = A guarantor answers for this patron. Type the card number of each guarantor who is a patron; a guarantor outside the library goes by name.
guarantors-patrons = Guarantors who are patrons
guarantors-outside = Guarantor outside the library
guarantors-change = Change guarantors
patron-move-title = New category:
patron-move-hint = Not saved yet. Choose what this patron takes from the new category, and save.
patron-move-expiry = End the enrolment on { $date }, as the category says
patron-move-notices = Use the notices of the category in place of the patron's own
dependent-new = New dependent
dependent-register = Register a dependent
dependent-guarantor = Guarantor
dependent-hint = The fields filled in came from the guarantor's record. Check them before saving.
guarantor-relationship = Relationship
guarantor-outside-name = Name of the guarantor outside the library
guarantor-of = Guarantor
guarantee-of = Answers for
guarantor-outside = (not a patron)
guarantor-missing = This patron's category requires a guarantor, and there is none.
guarantee-rule = Guarantors
guarantee-rule-never = None
guarantee-rule-allowed = Allowed
guarantee-rule-required = Required
guarantee-may-guarantee = May be guarantors
guarantee-limit-guarantees = Guarantees' debt limit
guarantee-limit-family = Family debt limit
patron-category-expiry-notice = Always tell these patrons that their enrolment is about to end
outside-ages-title = Outside the ages of the category
outside-ages-intro = Patrons whose age today is not one of their category's. Nobody loses a loan because of it: change their category when it is time.
outside-ages-intro-branch = Patrons of { $branch } whose age today is not one of their category's. Nobody loses a loan because of it: change their category when it is time. To see another branch, change it in the header.
outside-ages-by-itself = The library chose to have Elzevir change them by itself every day. Who is over the ages here stays for you: they have a guarantor the next category does not take, would not fit its ages either, or came back from a batch somebody undid.
outside-ages-none = No category says its ages yet.
outside-ages-categories = Choose them in the patron categories
outside-ages-over = Over the greatest age
outside-ages-under = Under the least age
outside-ages-unknown = No date of birth
outside-ages-change = Change them
outside-ages-change-to = Change to { $category }
category-ages-title = Ages
category-ages-intro = From which age to which this category goes. Registering someone of another age in it is refused, and the record of who grew past it says so. Growing older never stops a loan or an edit.
category-ages-field-from = From this age
category-ages-field-to = To this age
category-ages-hint = In whole years, both included. Empty: no limit on that side. Who has no date of birth on file is not checked.
category-ages-field-next = Who grows past it goes to
category-ages-next-none = Nobody is proposed another category
category-ages-next-hint = The category the patron should have after the greatest age.
category-ages-from-only = { $from ->
    [one] from 1 year old
   *[other] from { $from } years old
}
category-ages-to-only = { $to ->
    [0] under 1 year old
    [one] up to 1 year old
   *[other] up to { $to } years old
}
category-ages-both = { $to ->
    [one] 1 year old
   *[other] from { $from } to { $to } years old
}
category-ages-age = { $years ->
    [0] Under 1 year old
    [one] 1 year old
   *[other] { $years } years old
}
category-ages-warning = { $age }: the category { $category } is for people { $ages }.
category-ages-warning-edit = Change the category
category-ages-error-outside = The age of this person is not one of the category's, which are beside its name. Choose another category or correct the date of birth.
opac-category-ages-error-outside = The age this date of birth gives is not one the library takes here. Please talk to the library.
category-ages-error-age = The ages go from 0 to 150, in whole years.
category-ages-error-order = The first age is above the second. Correct one of them.
category-ages-error-no-limit = To say where patrons go next, fill in the greatest age of this category.
category-ages-error-next = This category cannot come next. Choose another one.
self-renewal-title = Renewal by the patron
self-renewal-intro = Patrons of this category may renew their own enrolment from their account, without coming to the desk. A restriction stops it, and so does a debt that stops a checkout.
self-renewal-offered = Patrons of this category may renew their own enrolment
self-renewal-before = From how many days before the last day
self-renewal-before-hint = { $count ->
    [0] Empty: only on the last day, because the library does not warn before it.
    [one] Empty: from 1 day before, when the library starts to warn.
   *[other] Empty: from { $count } days before, when the library starts to warn.
}
self-renewal-after = Until how many days after the last day
self-renewal-after-hint = Empty: until the last day, and not after the enrolment ends.
self-renewal-debt-below = Even over the debt limit, while owing less than
self-renewal-debt-hint = Empty: the debt limits of a checkout count.
self-renewal-questions = Questions the patron answers first
self-renewal-questions-hint = One to a line, at most 10, to be answered with yes or no: "Do you still live at the same address?" Who answers no to any of them does not renew.
self-renewal-refusal = What to say to who answers no
self-renewal-refusal-hint = Empty: "This renewal has to be made at the library. Please bring a document."
self-renewal-error-days = The days go from 0 to 32,767, in whole numbers.
self-renewal-error-debt = Type the debt as an amount, such as 12.50.
self-renewal-error-text = There are at most 10 questions, and each text has at most 500 characters.
patron-category-long-overdue = Never declare these patrons' overdue Items lost by themselves
patron-category-shelf-pickup = May always pick a hold up at a library that has the title on the shelf
guarantor-view-title = What the guarantors see
guarantor-view-staff-hint = The guarantors who are patrons see these on their own OPAC account.
guarantor-view-checkouts = Current loans
guarantor-view-fines = Fines and charges
guarantor-view-own-hint = Your guarantors who are patrons may see these on their own account.
guarantor-view-checkouts-own = Let my guarantors see my current loans
guarantor-view-fines-own = Let my guarantors see my fines and charges
guarantor-view-saved = Your choice was saved.
opac-relative-title = Guarantee: { $name }
opac-relative-owes = Owes { $amount }.
opac-relative-loans-none = No loans.
relationships-title = Relationships of guarantors
relationships-hint = One per line, such as mother, father or legal guardian. With none, a guarantor has no relationship.
guarantor-error-not-allowed = This patron's category has no guarantors.
guarantor-error-required = This patron's category requires a guarantor: keep at least one.
guarantor-error-itself = A patron cannot be their own guarantor.
guarantor-error-unknown = No patron has that card number.
guarantor-error-repeated = A guarantor comes twice, or there is more than one guarantor outside the library.
guarantor-error-is-guarantee = That patron has guarantors of their own, so they cannot be a guarantor.
guarantor-error-is-minor = That patron's category cannot be a guarantor.
guarantor-error-patron-is-guarantor = This patron is a guarantor of someone, so they cannot have guarantors.
guarantor-error-relationship = Choose a relationship from the library's list, at most 100 characters each, without repeats.
guarantor-error-invalid = At most 5 guarantors, and the name of the one outside the library from 1 to 256 characters.

## Moving an Item to another record (docs/specs/catalog/moving.md)
move-item-label = Move this item to another record
move-item-title = Move item
move-from = From
move-to = To
move-to-none = Find where it goes below, or drop the item on a record.
move-destination = Find the record by title, author, ISBN or barcode
move-find = Find
move-not-found = Nothing matches. Try other words from the title or the author.
move-already-there = The item already belongs to this record.
move-holds = { $count ->
    [0] No holds name this item.
    [one] 1 hold names this item and moves with it.
   *[other] { $count } holds name this item and move with it.
}
move-record = record { $id }
move-confirm = Move
move-cancel = Cancel
move-stale = Someone else changed this item. Reload the page and try again.
move-failed = The item could not be moved. Try again.

## Moving an Instance to another Work (docs/specs/catalog/moving.md, §4 and §5)
move-instance-label = Move this Instance to another Work
move-instance-button = Move to…
move-instance-title = Move Instance
move-work-none = Find where it goes below, or drop the Instance on a Work.
move-work-destination = Find the Work by title, author, ISBN or barcode
move-work-not-found = Nothing matches. Try other words from the title or the author.
move-instance-already-there = The Instance already belongs to this Work.
move-work-number = Work { $id }
move-instance-items = { $count ->
    [0] It has no items.
    [one] Its 1 item moves with it.
   *[other] Its { $count } items move with it.
}
move-emptied-question = Delete the Work?
move-emptied-why = This is the Work's last Instance. Deleting the Work never deletes its authorities.
move-emptied-yes = Yes
move-emptied-no = No, keep it without Instances
move-work-related = Another Work relates to this Work, so it stays.
move-instance-stale = Someone else changed this Instance. Reload the page and try again.
move-instance-failed = The Instance could not be moved. Try again.
history-instance-moved = Instance moved to another Work
staff-work-empty = No Instance yet. Drop an Instance here or add one.
move-placeholder = Title or author
move-choices = Found
move-choose = Choose one of those found below.

## Deleting a block (docs/specs/catalog/record-bin.md, section 5)
delete-block-button = Delete…
delete-block-label = Delete this block and everything under it
delete-block-title-hub = Delete Hub
delete-block-title-work = Delete Work
delete-block-title-instance = Delete Instance
delete-block-number-hub = Hub { $id }
delete-block-number-work = Work { $id }
delete-block-number-instance = Instance { $id }
delete-block-number-item = Item { $id }
delete-block-count-hub = { $count ->
    [one] 1 Hub
   *[other] { $count } Hubs
}
delete-block-count-work = { $count ->
    [one] 1 Work
   *[other] { $count } Works
}
delete-block-count-instance = { $count ->
    [one] 1 Instance
   *[other] { $count } Instances
}
delete-block-count-item = { $count ->
    [one] 1 Item
   *[other] { $count } Items
}
delete-block-going = Goes to the bin
delete-block-holds = { $count ->
    [one] 1 hold is cancelled, and does not come back with a restore.
   *[other] { $count } holds are cancelled, and do not come back with a restore.
}
delete-block-lists = { $count ->
    [one] It leaves 1 place in a list, which comes back with a restore.
   *[other] It leaves { $count } places in lists, which come back with a restore.
}
delete-block-obstacles = { $count ->
    [one] It cannot be deleted yet: 1 thing stands in the way
   *[other] It cannot be deleted yet: { $count } things stand in the way
}
delete-block-more = { $count ->
    [one] And 1 more.
   *[other] And { $count } more.
}
delete-block-item = Item { $item } of { $title }
delete-block-keep-work-linked = Another description links to this Work
delete-block-keep-hub-linked = Another description links to this Hub
delete-block-too-many = This deletes { $count } blocks and Items, and one deletion takes at most { $max }. Delete the Works one at a time.
delete-block-no-items-permission = It has Items, and your profile does not have the permission “{ $permission }”. Ask whoever manages the staff profiles.
delete-block-open-loan = Open the Item in circulation
delete-block-open-waiting = See the holds waiting for pickup
delete-block-open-holds = See the holds to pull
delete-block-open-transfers = See the transfers
delete-block-open-subscription = Open the subscription
delete-block-open-order = Open the order line
delete-block-open-deposit = Open the deposit
delete-block-open-other = Open that record
delete-block-work-emptied = This is the last Instance of the Work “{ $title }”. What happens to the Work?
delete-block-hub-emptied = This is the last Work of the Hub “{ $title }”. What happens to the Hub?
delete-block-work-stays = The Work stays, without Instances
delete-block-hub-stays = The Hub stays, without Works
delete-block-work-goes = The Work goes too
delete-block-hub-goes = The Hub goes too
delete-block-work-and-hub-go = The Work and its Hub go too
delete-block-work-kept = The Work cannot go: “{ $title }” links to it.
delete-block-hub-kept = The Hub cannot go: “{ $title }” links to it.
delete-block-confirm = Delete
delete-block-changed = Something here changed since you opened this window, and nothing was deleted. Read it again before you delete.
delete-block-refused = Nothing was deleted. See below what stands in the way now.
delete-block-gone = This block is no longer in the catalog. Someone else may have deleted it.
delete-block-failed = It could not be deleted. Try again.
delete-block-done = Sent to the bin
delete-block-holds-cancelled = { $count ->
    [one] 1 hold cancelled
   *[other] { $count } holds cancelled
}
delete-block-above = { $block } stayed in the catalog.
delete-selection-title = Delete the selected families
delete-selection-confirm = { $count ->
    [one] Delete 1 family
   *[other] Delete { $count } families
}
delete-selection-kept = { $count ->
    [one] 1 family stays
   *[other] { $count } families stay
}
delete-selection-gone = { $count ->
    [one] 1 selected family is no longer in the catalog.
   *[other] { $count } selected families are no longer in the catalog.
}
delete-selection-changed = It changed since you selected it. Reload the page before you delete it.
delete-selection-busy = Deleting…
delete-selection-done = { $count ->
    [0] No family was deleted
    [one] 1 family sent to the bin
   *[other] { $count } families sent to the bin
}
delete-selection-stayed = { $count ->
    [one] 1 family stayed, and is still selected
   *[other] { $count } families stayed, and are still selected
}
delete-selection-left = { $count ->
    [one] The catalog stopped answering: 1 family was not tried, and is still selected.
   *[other] The catalog stopped answering: { $count } families were not tried, and are still selected.
}
delete-records-title = Delete the records of the report
delete-records-confirm = { $count ->
    [one] Delete 1 record
   *[other] Delete { $count } records
}
delete-records-kept = { $count ->
    [one] 1 record stays
   *[other] { $count } records stay
}
delete-records-gone = { $count ->
    [one] 1 record of the report is no longer in the catalog.
   *[other] { $count } records of the report are no longer in the catalog.
}
delete-records-done = { $count ->
    [0] No record was deleted
    [one] 1 record sent to the bin
   *[other] { $count } records sent to the bin
}
delete-records-stayed = { $count ->
    [one] 1 record stayed
   *[other] { $count } records stayed
}
delete-records-left = { $count ->
    [one] The catalog stopped answering: 1 record was not tried. Run the report again to send it.
   *[other] The catalog stopped answering: { $count } records were not tried. Run the report again to send them.
}
delete-records-changed = It changed since the preview. Run the report again before you delete it.
delete-records-work-question = If a Work is left without Instances, what happens to it?
delete-records-work-stays = It stays, without Instances
delete-records-work-goes = It goes too, and its Hub stays
delete-records-work-and-hub-go = It goes too, and so does a Hub left without Works
delete-records-hub-question = If a Hub is left without Works, what happens to it?
delete-records-hub-stays = It stays, without Works
delete-records-hub-goes = It goes too
delete-records-bin = Open the bin
history-block-deleted = Deleted: { $block }

# Undoing a change (docs/specs/catalog/undo.md)
undo-title = Undo a change
undo-about = Changed by { $who } on { $when }.
undo-kept = What goes back to what it was
undo-more = { $count ->
    [one] and 1 more
   *[other] and { $count } more
}
undo-hint = Only what this change wrote goes back. What happened since, such as a loan, stays. The History shows both.
undo-confirm = Undo
undo-link = Undo…
undo-redo = Redo
undo-redo-link = Redo…
undo-saved = Saved.
undo-close = Close
undo-working = Undoing…
undo-failed = It could not be undone now. Try again, or open the History of the block.
undo-underneath = What you typed here is kept. The block under it changed when you undid another change: open it again before you save.
undo-nothing = There is nothing to undo here. This change was already undone, another came after it, or it is of a kind with its own way back.
undo-done = { $count ->
    [one] Undone. 1 block is as it was.
   *[other] Undone. { $count } blocks are as they were.
}
undo-done-heading = Undone. The authority is as it was before that change, in every Work that names it.
undo-refused = Nothing was undone.
undo-heading = Authority “{ $heading }”
undo-the-authority = The authority
undo-created = { $count ->
    [one] 1 Item this change created stays in the catalog. Delete it if it should not exist.
   *[other] { $count } Items this change created stay in the catalog. Delete them if they should not exist.
}
undo-left-changed = { $block } stays as it is: { $who } changed it on { $when }. See its History.
undo-left-changed-unknown = { $block } stays as it is: it changed since. See its History.
undo-left-gone = { $block } is no longer in the catalog. If it was deleted, look for it in the bin.
undo-left-barcode = { $block } stays as it is: another Item has the barcode { $barcode } now.
undo-left-branch = { $block } stays as it is: its earlier branch, “{ $name }”, no longer exists.
undo-left-policy = { $block } stays as it is: its earlier circulation policy, “{ $name }”, no longer exists.
undo-left-record = { $block } stays as it is: its earlier record, “{ $name }”, is not in the catalog.
undo-left-heading-agent = Another agent is called “{ $heading }” now. If they are the same, merge the two.
undo-left-heading-subject = Another subject is called “{ $heading }” now. If they are the same, merge the two.
undo-merge-hint = The merge goes back whole or not at all. What happened to the Items since, such as a loan, stays. The History shows both.
undo-merge-back = { $absorbed } comes back to the catalog, apart from { $kept }
undo-merge-done = Merge undone. { $block } is back.
undo-merge-with = Back with it: { $what }.
undo-merge-restored = { $block } left the bin.
undo-merge-refused = The merge was not undone. Settle what is below and try again.
undo-merge-changed = { $block } changed after the merge in: { $parts }. Undo that change first, from the History.
undo-merge-hub-edited = The title or the description of { $block } changed after the merge. Undo that change first, from the History.
undo-merge-hub-changed = { $block } is in another Hub now. Take it back to the Hub the merge left it in.
undo-merge-kept-gone = { $block } is not in the catalog. If it was deleted, restore it from the bin first.
undo-merge-kept-absorbed = { $block } was merged into another since. Undo that other merge first.
undo-merge-elsewhere = { $block } is in another record now. Move it back first.
undo-merge-in-bin = { $block } is in the bin. Restore it first.
undo-merge-named = { $block } points to the block that stayed and changed since. Undo that change first, from the History.
undo-merge-subscription = Subscription { $id } is with another record now.
undo-merge-order-line = Order line { $id } is with another record now.
undo-merge-suggestion = Purchase suggestion { $id } is with another record now.
undo-merge-gift-title = Title { $id } of a gift or exchange is with another record now.
undo-merge-deposit = The deposit in the digital repository is with another record now.
undo-merge-hold = Hold { $id } waits for pickup, or is in transit, with an Item of the other record. Wait for the pickup or cancel the hold.
undo-authority-link = Undo the merge of “{ $heading }”…
undo-authority-hint = The authority comes back with its variant forms, and each Work names it again where it did. What was edited in a Work since stays.
undo-authority-back = “{ $removed }” is an authority again, apart from “{ $kept }”
undo-authority-works = { $count ->
    [0] No Work named it
    [one] { $count } Work that named it
   *[other] { $count } Works that named it
}
undo-authority-done = Merge undone. “{ $heading }” is an authority again.
undo-authority-named = { $count ->
    [0] No Work names it.
    [one] { $count } Work names it again.
   *[other] { $count } Works name it again.
}
undo-authority-left = { $count ->
    [one] { $count } Work stays as it is: it no longer names the other authority in its place, or is not in the catalog.
   *[other] { $count } Works stay as they are: they no longer name the other authority in its place, or are not in the catalog.
}
undo-authority-nothing = There is nothing to undo here. This merge was already undone, or the authority that stayed was deleted.
undo-authority-kept-merged = The authority that stayed was merged into “{ $heading }” since. Undo that merge first, from the History of “{ $heading }”.
undo-authority-later = “{ $heading }” was merged into the same authority since, and a Work named both. Undo that merge first, from the same History.
undo-merge-part-notes = notes
undo-merge-part-relations = relations to other Works
undo-merge-part-description = classes and other properties
keys-block-undo = Undo what was just saved

## The bin (docs/specs/catalog/record-bin.md, section 6)
bin-title = Bin
bin-intro = What was deleted from the catalog, by deletion. Open one to restore it, whole or in part.
bin-search = Title, barcode or number
bin-from = Deleted from
bin-to = Deleted to
bin-filter = Search
bin-total = { $count ->
    [0] Nothing in the bin for this search
    [one] 1 deletion, the newest first
   *[other] { $count } deletions, the newest first
}
bin-what = What was deleted
bin-left = In the bin
bin-when = When
bin-who = Who
bin-pages = Pages of the bin
bin-others = { $count ->
    [one] and 1 more
   *[other] and { $count } more
}
bin-description-only = Description only: it was deleted before the bin kept everything
bin-unknown-who = Unknown
bin-back = Back to the bin
bin-deletion-title = Deletion
bin-deletion-about = Deleted on { $when } by { $who }.
bin-deletion-left = In the bin: { $counts }
bin-restore-all = Restore everything
bin-restore-all-hint = Everything below returns under the same numbers, with the links the blocks had to each other. A block restored alone returns without its links to the ones that stay in the bin.
bin-restore-one = Restore
bin-restore-label = Restore: { $title }
bin-item = Item { $item }
bin-no-permission = To restore it, your profile needs the permission “{ $permission }”. Ask whoever manages the staff profiles.
bin-restored-title = Restored
bin-restored-nothing = Nothing of this deletion is in the bin. It was already restored, or deleted for good.
bin-items-back = { $count ->
    [one] 1 Item is back.
   *[other] { $count } Items are back.
}
bin-described-title = Deleted before the bin kept everything
bin-described-intro = Only its description was kept. It returns from that description, under the same number and the same address.
bin-described-lost-instance = Not kept, and does not return: its covers, its places in lists, the file and the numbers it came with, the purchase suggestion it answered, and what MARC does not say of the description.
bin-described-lost-item = Not kept, and does not return: the serial issue it was and its numbering, its order line, its label batches, and its numbers in other systems.
bin-described-items = Items of this record in the bin. Choose which return with it.
bin-described-record-first = The Item belongs to { $block }, which is not in the catalog. Restore the Instance first.
bin-described-record-gone = The Item belonged to { $block }, which was deleted for good. The Item has no record to return to.
bin-described-record = See the Instance in the bin
bin-unfit-described-instance = { $block } returned from its description. Its covers, lists, source file and what MARC does not say were not kept. Check the record.
bin-unfit-described-item = { $block } returned from its description. Its serial issue, order line and label batches were not kept. Check the Item.
bin-unfit = What could not return as it was
bin-rest = See what is still in the bin
bin-refused-gone = { $block } is no longer in the bin. Nothing was restored.
bin-refused-unreadable = The record kept of { $block } cannot be read. Nothing was restored. Its title and number are still in the bin, for you to catalog it again.
bin-refused-newer = A newer version of Elzevir deleted { $block }. Update this one to restore it. Nothing was restored.
bin-refused-record = The Item belongs to { $block }, which is not in the catalog. Restore the Instance first.
bin-refused-work = { $block }, of this Instance, is not in the catalog nor in the bin. Nothing was restored.
bin-refused-merged = It was merged into another record: { $block }. Only undoing the merge brings it back.
bin-refused-changed = This deletion changed since you opened the page, and nothing was restored. See below what is in the bin now.
bin-missing-branch = Its branch, “{ $name }”, no longer exists. Create a branch with this name and restore the Item again.
bin-missing-policy = Its circulation policy, “{ $name }”, no longer exists. Create a policy with this name and restore the Item again.
bin-missing-record = Its record, “{ $name }”, is not in the catalog. Restore the record first.
bin-unfit-barcode = { $block } returned without the barcode { $barcode }, which { $holder } has now.
bin-unfit-merged = “{ $was }” was merged into “{ $now }”, which is linked instead.
bin-unfit-authority = The authority “{ $name }” had been deleted. One with the same heading is linked, without its variant forms.
bin-unfit-hub = Hub { $number } no longer exists. The Work returned without it.
bin-unfit-work = The relation to Work { $number } was left out: it is not in the catalog.
bin-unfit-statement = A statement of the property { $property } was left out: what it named is not in the catalog, or the property no longer exists.
bin-unfit-class = The class { $class } was left out: it no longer exists in the ontology.
bin-unfit-sublocation = { $block } returned without its shelving place, “{ $name }”, which no longer exists.
bin-unfit-collection = { $block } returned without its collection, “{ $name }”, which no longer exists.
bin-unfit-item = Item { $item } stayed in the bin. { $why }
bin-unfit-list = It did not return to a list that no longer exists.
bin-unfit-label-batch = It did not return to a batch of labels that no longer exists.
bin-unfit-suggestion = It no longer answers a purchase suggestion that changed.
bin-unfit-issue = An Item no longer belongs to a serial issue that changed.
bin-unfit-order-line = An Item did not return to its order line, which changed or already has all its Items.
bin-unfit-gift-title = An Item did not return to the gift or exchange it came in, which changed since. It keeps its source.
bin-unfit-external-number = Its number in the system it came from belongs to another record now.
bin-purge-link = Delete for good…
bin-purge-title = Delete for good
bin-purge-warning = Nobody will be able to bring this back, not even an administrator: only a backup made before today would have it.
bin-purge-stays = The number, the title and the barcodes stay written down, because past loans and orders name them, and the number is never given to another record.
bin-purge-confirm = Delete for good
bin-purge-needed = { $count ->
    [one] This cannot go yet: 1 block deleted another time could not come back without it.
   *[other] This cannot go yet: { $count } blocks deleted another time could not come back without it.
}
bin-purge-needed-by = “{ $name }” ({ $by }) needs { $block }.
bin-purge-needed-open = Restore it or delete it for good first
bin-purge-needed-more = { $count ->
    [one] and 1 more
   *[other] and { $count } more
}
bin-purge-back = Back
bin-purged-title = Deleted for good
bin-purged = Gone from the bin: { $counts }

## How long the bin keeps what was deleted (docs/specs/catalog/record-bin.md, items 47 to 51)
bin-period-title = How long the bin keeps
bin-period-intro = What was deleted from the catalog waits in the bin. After this period it is listed for someone to look at, in the bin and on the Catalog page. Nothing is deleted for good by itself unless the library asks for it below.
choice-bin-days = For how long does the bin keep what was deleted, before listing it for review?
choice-bin-days-search = bin, trash, deleted, days, period, retention, review, purge, cleanup_database, deleted-catalog
choice-channel-catalog = in the catalog
choice-channel-harvest = in the harvest by other catalogs
bin-period-option-for-ever = For ever: nothing is listed for review
bin-period-option-days = For a number of days
bin-period-number = Days
bin-period-for-ever = for ever
bin-period-days = { $count ->
    [one] 1 day
   *[other] { $count } days
}
bin-period-unsaved = nothing saved (for ever, as in Koha)
bin-period-source-default = In force: { $value }, as in a new Koha. The library saved no period.
bin-period-source-library = In force: { $value }, saved by the library.
bin-period-past-now = { $count ->
    [0] No deletion is past it now.
    [one] 1 deletion is past it now.
   *[other] { $count } deletions are past it now.
}
bin-period-past-now-none = Nothing is ever past it.
bin-period-preview = { $count ->
    [0] With this period, no deletion would be listed for review today.
    [one] With this period, 1 deletion would be listed for review today.
   *[other] With this period, { $count } deletions would be listed for review today.
}
bin-period-preview-none = Kept for ever, no deletion would be listed for review.
bin-period-origin = In Koha this is the option --deleted-catalog of the job cleanup_database.pl, which deletes for good. Here the period only lists, unless the library turns the automatic deletion on.
bin-period-saved = Period saved. It counts from the day of each deletion, for what is already in the bin too.
bin-period-reset-done = Back to the default: the bin keeps everything for ever.
bin-period-error-days = Type a whole number of days from 1 to { $most }, or choose “For ever”. Nothing was saved.
bin-period-error-stale = Someone saved the catalog settings after you opened this page. The page now shows what is saved; choose again if needed.
bin-period-open = See the bin
bin-period-kept = Kept in the bin before review: { $value }.
bin-period-past = { $count ->
    [one] 1 deletion is past the period.
   *[other] { $count } deletions are past the period.
}
bin-period-batches = { $count ->
    [one] 1 change in many records or import is past it too.
   *[other] { $count } changes in many records and imports are past it too.
}
bin-period-change = Change the period
bin-period-kept-then-purged = Kept in the bin, then deleted for good by itself: { $value }.
choice-bin-auto-purge = Delete for good, by itself, what is past the period?
choice-bin-auto-purge-search = bin, trash, deleted, purge, automatic, for good, retention, cleanup_database, deleted-catalog
bin-auto-purge-option-no = No: it waits in the list for someone to look at it
bin-auto-purge-option-yes = Yes: once a day, what is past the period is deleted for good
bin-auto-purge-warning = Nobody will be able to bring back what is deleted for good. It starts one day after the last change on this page, so that there is time to undo.
bin-auto-purge-on = Saved. From tomorrow on, what is past the period is deleted for good once a day.
bin-auto-purge-off = Saved. What is past the period waits for someone to look at it.
bin-past-title = Delete for good what is past the period
bin-past-link = Delete for good what is past the period…
bin-past-look = Look at the list first
bin-past-total = { $count ->
    [0] No deletion past the period can be deleted for good now.
    [one] 1 deletion past the period can be deleted for good.
   *[other] { $count } deletions past the period can be deleted for good.
}
bin-past-slice = { $count } go each time, the oldest first.
bin-past-description-only = { $count ->
    [one] 1 other line was deleted before the bin existed, has only a description and stays.
   *[other] { $count } other lines were deleted before the bin existed, have only a description and stay.
}
bin-past-batches = { $count ->
    [one] 1 change in many records or import is past the period too. Afterwards it can no longer be undone; the records stay as they are.
   *[other] { $count } changes in many records and imports are past the period too. Afterwards they can no longer be undone; the records stay as they are.
}
bin-past-emptied = { $count ->
    [one] 1 change in many records or import can no longer be undone.
   *[other] { $count } changes in many records and imports can no longer be undone.
}
bin-past-needed = { $count ->
    [one] 1 deletion stayed, because another one in the bin needs it. Open it from the list to see which.
   *[other] { $count } deletions stayed, because others in the bin need them. Open each one from the list to see which.
}
bin-past-stopped = It stopped before the end because the system was busy or could not write. What is counted above is gone; the rest is still in the bin. Try again.

## Unlinking an authority from Works (docs/specs/catalog/authorities.md, items 17 to 27)
works-dialog = Works
works-dialog-label = See the Works that name this authority
works-dialog-title = Works of the authority
works-dialog-total = { $count ->
    [0] named by no Work
    [one] named by one Work
   *[other] named by { $count } Works
}
works-dialog-none = No Work names it.
works-dialog-more = The first 50 by title are listed; the catalog search shows them all.
works-dialog-search = Search the catalog for it
works-dialog-close = Close

unlink-button = Unlink…
unlink-label = Unlink this authority from Works of this family
unlink-title = Unlink authority
unlink-works = Unlink from which Works?
unlink-none = No Work of this family names this authority any more. Reload the page.
unlink-as-subject = subject
unlink-as-contributor = contributor
unlink-main-entry = main entry
unlink-records = { $count ->
    [one] 1 record
   *[other] { $count } records
}
unlink-main-warning = The Work loses its main entry: its title becomes the main entry in MARC, and the call numbers already on its Items do not change. A new main entry is chosen in the Work form.
unlink-stays = The authority stays in the catalog and in the other Works that name it.
unlink-confirm = Unlink
unlink-stale = Someone else changed one of these Works. Reload the page and try again.
unlink-failed = The authority could not be unlinked. Try again.
unlink-error-not-linked = A Work no longer names this authority. Reload the page.
unlink-error-nothing = Choose a Work.
in-work-button = Correct in one Work only…
in-work-title = Correct the name in one Work only
in-work-which = In which Work is the name wrong?
in-work-name = Name in this Work
in-work-stays = This Work goes to the authority with this name, which is created if there is none. The current authority and the other Works that name it do not change.
in-work-identifiers = The identifiers this Work has for the current name (VIAF, LC and others) are removed, because they say who the other person or subject is.
in-work-confirm = Correct only this Work
in-work-stale = Someone else changed this Work. Reload the page and try again.
in-work-failed = The name could not be corrected. Try again.
in-work-error-same = This is already the authority's name. Type the name this Work should have; if two people share a name, add what tells them apart, such as their dates.
in-work-error-several = More than one authority has this name, so nothing was changed. Open the Work and choose the right one from the suggestions of its contributions or subjects.

## Merging two authorities (docs/specs/catalog/authority-merge.md)
merge-label = Merge this authority into another one
merge-title = Merge authority
merge-removed = Removed
merge-kept = Kept
merge-choose = Choose the authority to keep below.
merge-none-chosen = None chosen yet
merge-find-label = Authority to keep
merge-placeholder = Heading or variant
merge-likely = { $count ->
    [one] 1 likely duplicate of this authority:
   *[other] { $count } likely duplicates of this authority:
}
merge-likely-more = { $count } likely duplicates of this authority. The { $shown } most used:
merge-likely-none = No likely duplicate of this authority. Search for the one to keep.
merge-works = { $count ->
    [one] 1 Work
   *[other] { $count } Works
}
merge-usage = { $works ->
    [one] 1 Work
   *[other] { $works } Works
} · { $records ->
    [one] 1 record
   *[other] { $records } records
}
merge-moves = { $works ->
    [one] 1 Work
   *[other] { $works } Works
} and { $records ->
    [one] 1 record
   *[other] { $records } records
} change.
merge-both = { $count ->
    [one] 1 Work names both and keeps one link.
   *[other] { $count } Works name both and keep one link each.
}
merge-variant = “{ $removed }” becomes a variant form of “{ $kept }”, so searches for it still find these records.
merge-deleted = The removed authority is deleted, and links to it lead to the kept one.
merge-swap = Swap
merge-swap-label = Keep this one and remove the other
merge-confirm = Merge
merge-stale = Someone else changed one of these authorities. Reload the page and try again.
merge-failed = The authorities could not be merged. Try again.
merge-not-found = No authority of the same class starts with that.
merge-error-itself = Choose another authority: this is the same one.
merge-error-kind = Only authorities of the same class merge: a person with a person, a topic with a topic.
merge-error-records = Both have an authority record. Review the two records before merging them.
merge-with-it = Merge with it…

## Merging blocks of the catalog (docs/specs/catalog/record-merge.md, section 8)
merge-record-button = Merge…
merge-record-label = Merge this block with another of the same thing
merge-record-title-hub = Merge Hub
merge-record-title-work = Merge Work
merge-record-title-instance = Merge Instance
merge-record-find-hub = Hub that stays: search for one of its Works
merge-record-find-work = Work that stays: search by title, author, ISBN or barcode
merge-record-find-instance = Instance that stays: search by title, author, ISBN or barcode
merge-record-not-found = Nothing found. Try other words of the title or the author.
merge-record-itself = Choose another block: this is the same one.
merge-record-hindered = These two cannot be merged now
merge-record-related = One of the two is part of the other or points to it. Remove that link before merging.
merge-record-both-deposited = Both have a deposit in the digital repository, and a record can have only one. Settle the deposits before merging.
merge-record-too-much = Together the two have more information than one record holds. Remove what is not needed before merging.
merge-record-choose = Choose what stays
merge-record-choose-why = Here the two say different things, and only one value fits.
merge-record-all-kept = Use everything from the block that stays
merge-record-of-kept = from the block that stays
merge-record-of-absorbed = from the block that goes
merge-record-main = Main entry
merge-record-no = No
merge-record-hub-classes = Hub classes
merge-record-gains = The block that stays gains
merge-record-gains-nothing = Nothing: it already has everything the other says.
merge-record-moves = What moves
merge-record-moves-nothing = Nothing but the description.
merge-record-holds = { $count ->
    [one] 1 hold
   *[other] { $count } holds
}
merge-record-subscriptions = { $count ->
    [one] 1 subscription
   *[other] { $count } subscriptions
}
merge-record-order-lines = { $count ->
    [one] 1 order line
   *[other] { $count } order lines
}
merge-record-suggestions = { $count ->
    [one] 1 purchase suggestion
   *[other] { $count } purchase suggestions
}
merge-record-lists = { $count ->
    [one] The place in 1 list
   *[other] The place in { $count } lists
}
merge-record-covers = { $count ->
    [one] 1 cover
   *[other] { $count } covers
}
merge-record-deposits = { $count ->
    [one] 1 deposit in the digital repository, with its files
   *[other] { $count } deposits in the digital repository, with their files
}
merge-record-named = { $count ->
    [one] 1 other description that points to the block that goes
   *[other] { $count } other descriptions that point to the block that goes
}
merge-record-queue = The hold queue will follow the date of each hold: { $places }.
merge-record-queue-kept = { $place } from the block that stays
merge-record-queue-absorbed = { $place } from the block that goes
merge-record-queue-more = { $count ->
    [one] And 1 more.
   *[other] And { $count } more.
}
merge-record-hub-left = The two Works are in different Hubs. If you choose the other one, “{ $title }” is left without Works. What happens to it?
merge-record-hubs-left = The two Works are in different Hubs, and the Hub you do not choose is left without Works. What happens to it?
merge-record-side-by-side = See the two side by side
merge-record-property = Property
merge-record-added = added
merge-record-undecided = Nothing was merged: there is still something to choose.
merge-record-emptied = Nothing was merged: say what happens to the block that would be left empty.
merge-record-emptied-kept = Nothing was merged: the block that would be left empty cannot go to the bin, because “{ $title }” points to it.
merge-record-stale = Someone changed one of the two since you opened this window, and nothing was merged. Check it again.
merge-record-gone = One of the two is no longer in the catalog, and nothing was merged.
merge-record-failed = The merge did not go through. Try again.
merge-record-done = Merged
merge-record-done-into = { $absorbed } is now part of { $kept }.
merge-record-done-moved = Moved: { $what }.
merge-record-done-emptied = Went to the bin, left with nothing in it: { $block }.
merge-record-open-kept = Open the block that stayed

## Likely duplicate authorities (docs/specs/catalog/authority-merge.md, items 17 and 18)
record-duplicates-title = Possible duplicates
record-duplicates-hint = Records with the same ISBN or ISSN. Merge the ones that are the same, or mark the ones that are not: the volumes of a set, for example, may all carry the ISBN of the set.
record-duplicates-apart-hint = Records with the same number that somebody marked as not the same. “List again” takes that back.
record-duplicates-view-groups = To review
record-duplicates-view-apart = Marked as not the same
record-duplicates-none = No two records share an ISBN or an ISSN.
record-duplicates-apart-none = Nothing was marked as not the same.
record-duplicates-total = { $count ->
    [one] { $count } group
   *[other] { $count } groups
}
record-duplicates-pairs = { $count ->
    [one] { $count } pair
   *[other] { $count } pairs
}
record-duplicates-same-isbn = Same ISBN { $value }
record-duplicates-same-issn = Same ISSN { $value }
record-duplicates-items = { $count ->
    [0] no Items
    [one] 1 Item
   *[other] { $count } Items
}
record-duplicates-more = { $count ->
    [one] And 1 more record with the same number.
   *[other] And { $count } more records with the same number.
}
record-duplicates-wrong-number = So many records with one number usually means that the number is wrong. Correct it in the records instead of merging them.
record-duplicates-merge = Merge…
record-duplicates-merge-label = Merge “{ $title }” into the first record of the group
record-duplicates-first = Most Items
record-duplicates-apart = Not the same
record-duplicates-apart-label = Keep this record apart from the others of the group
record-duplicates-join = List again
record-duplicates-told-apart = Marked. It is in “Marked as not the same”, where it can be taken back.
record-duplicates-listed-again = Taken back. The two are possible duplicates again.
record-duplicates-gone = Nothing was marked: { $record } is no longer in the catalog. The list below is up to date.
record-duplicates-too-many = Nothing was marked: at most { $limit } records at a time.
record-duplicates-pages = Pages of possible duplicates
tool-authority-duplicates = Duplicate authorities
authority-duplicates-title = Likely duplicate authorities
authority-duplicates-hint = Authorities of one class whose headings match once case, accents and final punctuation are ignored, or that carry the same identifier. Merge them into the most used one, or mark the ones that are not the same.
authority-duplicates-views = Which duplicates
authority-duplicates-view-all = All
authority-duplicates-view-identifier = Same identifier
authority-duplicates-none = No likely duplicates.
authority-duplicates-total = { $count ->
    [one] { $count } group
   *[other] { $count } groups
}
authority-duplicates-same-heading = Same heading
authority-duplicates-same-identifier = Same identifier { $value }
authority-duplicates-merge = Merge into the most used
authority-duplicates-most-used = Most used
authority-duplicates-distinct = Not the same
authority-duplicates-distinct-label = Keep this authority apart from the others of the group
authority-duplicates-pages = Pages of groups
authority-duplicates-previous = Previous page
authority-duplicates-next = Next page
authority-list-title = Find an authority
authority-list-filter = Start of a name or of a variant form
authority-list-search = Search
authority-list-empty = Type the start of a name or of a subject, or of one of their variant forms.
authority-list-classes = Classes of authority
authority-list-agents = Agents ({ $count })
authority-list-subjects = Subjects ({ $count })
authority-list-count = { $first }–{ $last } of { $total }: headings that begin with it first, then by how many Works name them.
authority-list-past = No authority on this page; { $total } in all.
authority-list-none = No authority has a name or a variant form that starts with “{ $query }”. Try fewer or shorter words.
authority-list-unavailable = The authority search cannot be read right now. Try again in a moment.
authority-list-also = Also known as: { $forms }
authority-list-works = { $count ->
    [one] 1 Work
   *[other] { $count } Works
}
authority-list-pages = Pages of the list
authority-list-export = Export what this search found
authority-export-title = Export authorities
authority-export-hint = One file with the names and the subjects of the library, their variant forms, their links and their identifiers. Nothing in the catalog changes.
authority-export-classes = Which authorities
authority-export-person = People
authority-export-family = Families
authority-export-organization = Organizations
authority-export-meeting = Meetings
authority-export-title-class = Titles
authority-export-topic = Topics
authority-export-place = Places
authority-export-period = Periods
authority-export-genre-form = Genres and forms
authority-export-found-agents = { $count ->
    [one] The agent that “{ $query }” finds.
   *[other] The { $count } agents that “{ $query }” finds.
}
authority-export-found-subjects = { $count ->
    [one] The subject that “{ $query }” finds.
   *[other] The { $count } subjects that “{ $query }” finds.
}
authority-export-back = Back to the list
authority-export-by-class = Choose by class
authority-export-format = Format
authority-export-marc21 = MARC21 (ISO 2709)
authority-export-marc21-hint = The file other library systems read. An authority that came as a MARC record keeps its notes.
authority-export-marcxml = MARCXML
authority-export-marcxml-hint = The same records as XML, without the size limit of ISO 2709.
authority-export-turtle = RDF (Turtle)
authority-export-turtle-hint = Linked data in MADS/RDF, the vocabulary of the Library of Congress authorities.
authority-export-rdfxml = RDF (RDF/XML)
authority-export-rdfxml-hint = The same linked data as XML.
authority-export-agency = Organization code
authority-export-agency-hint = The library's MARC code. In MARC21 and MARCXML it numbers the authorities made here; the others keep the number they came with.
authority-export-submit = Export
authority-export-no-class = No class is chosen, so there is nothing to export. Choose at least one.
authority-export-bad-agency = “{ $code }” cannot be an organization code: it goes between parentheses in the records, so it cannot be empty or have parentheses. Correct it and export again.
authority-export-none = The library has no authority of what was chosen. Choose other classes or another search.
authority-export-busy = Two exports are already under way. Wait for one to end and export again.
authority-export-failed = The file could not be written. See whether the server's temporary folder has free space and export again.
authority-export-left = { $count ->
    [one] One authority cannot go out in this format:
   *[other] { $count } authorities cannot go out in this format:
}
authority-export-left-more = { $count ->
    [one] And one more.
   *[other] And { $count } more.
}
authority-export-others = { $count ->
    [one] Export the other one
   *[other] Export the other { $count }
}
authority-duplicates-gone = One of these authorities no longer exists. Reload the list.
authority-duplicates-error = Only authorities of one class can be marked as not the same.
tool-authority-unrecorded = Headings without an authority record
unrecorded-headings-title = Headings without an authority record
unrecorded-headings-hint = Agents and subjects that the Works use and the authority file does not have, the most used first. Merge one into its authority, or bring the missing record from another library.
unrecorded-headings-link = Link the ones that match a record
unrecorded-headings-no-records = The library has no authority records, so no heading is waiting for one. The records come with the switch from Koha or from an authority file.
unrecorded-headings-none = Every heading the Works use has its authority record.
unrecorded-headings-total = { $count ->
    [one] 1 heading, page { $page } of { $pages }
   *[other] { $count } headings, page { $page } of { $pages }
}
unrecorded-headings-pages = Pages of headings without an authority record
tool-authority-unused = Unused authorities
unused-authorities-title = Authorities no Work names
unused-authorities-hint = Agents and subjects left without Works, by unlinking or by editing Works. Deleting one changes no record.
unused-authorities-none = No unused authorities.
unused-authorities-total = { $count ->
    [one] One unused authority
   *[other] { $count } unused authorities
}
unused-authorities-records = { $count ->
    [one] One more has its own authority record and waits to be linked, so it is not listed.
   *[other] { $count } more have their own authority record and wait to be linked, so they are not listed.
}
unused-authorities-variants = { $count ->
    [one] 1 variant form
   *[other] { $count } variant forms
}
unused-authorities-select = Select { $heading }
unused-authorities-delete = Delete
unused-authorities-delete-label = Delete this authority
unused-authorities-delete-selected = Delete selected
unused-authorities-pages = Pages of unused authorities
unused-authorities-deleted = { $count ->
    [one] One authority deleted.
   *[other] { $count } authorities deleted.
}
unused-authorities-in-use = A Work now names “{ $heading }”. Nothing was deleted.
unused-authorities-has-record = “{ $heading }” has its own authority record. Nothing was deleted.
unused-authorities-outdated = The list was out of date. Nothing was deleted; here it is again.
unused-authorities-nothing = Select at least one authority to delete.
tool-authority-linking = Link headings to authority records
authority-linking-title = Link headings to authority records
authority-linking-hint = Catalog headings that repeat the authorized form or a variant of exactly one authority record go into that record's authority: their Works move to it and the old heading stays as a variant form. Nothing is written until you confirm.
authority-linking-summary = { $records ->
    [0] No record authority compared
    [one] One record authority compared
   *[other] { $records } record authorities compared
} · { $links ->
    [0] no heading to link
    [one] 1 heading to link
   *[other] { $links } headings to link
} · { $ambiguous ->
    [0] none ambiguous
    [one] 1 ambiguous
   *[other] { $ambiguous } ambiguous
} · { $unmatched ->
    [0] every record found something
    [one] 1 record found nothing
   *[other] { $unmatched } records found nothing
}
authority-linking-none = No heading to link.
authority-linking-links = Headings to link
authority-linking-hidden = { $count ->
    [one] One more heading to link.
   *[other] { $count } more headings to link.
}
authority-linking-confirm = { $count ->
    [one] Link 1 heading
   *[other] Link { $count } headings
}
authority-linking-ambiguous = Ambiguous headings
authority-linking-ambiguous-hint = These headings repeat forms of two or more records, so they stay as they are. Merge each one by hand into the right authority.
authority-linking-done = { $count ->
    [one] One heading linked.
   *[other] { $count } headings linked.
}
authority-linking-changed = The catalog changed since this plan was shown. Nothing was linked; here is the new plan.

## Turning a Hub into a series (docs/specs/catalog/series.md)
series-warning = Different titles in one language: these may be volumes of a series.
series-button = It is a series…
series-button-label = Turn this Hub into a series whose volumes are its Works
series-title = Turn into a series
series-explain = Each Work leaves the Hub and becomes a volume of the series, with its own title. The Hub is deleted; Works, Instances, items and authorities stay.
series-field-title = Series title
series-volumes = Volumes
series-field-number = Number in the series
series-confirm = Turn into a series
series-stale = The Hub or one of its Works changed since this dialog opened. Close it and open it again.
series-failed = The series could not be saved. Try again.
series-error-title = Type the series title.
series-error-title-long = The series title is too long (2,000 characters at most).
series-error-number = A number in the series is too long (64 characters at most).

## Possible duplicates on creation (docs/specs/catalog/record-creation.md, items 29 to 36)
duplicates-title = This may already be in the catalog
duplicates-why-isbn = same ISBN
duplicates-why-title = same title and author
duplicates-open = Open
duplicates-use-work = Add as Instance of this Work
duplicates-hint = Open a record to compare, or create this one anyway.
duplicates-create-anyway = Create anyway
isbn-existing = Already in the catalog:
authority-local = local
authority-works = { $count ->
    [one] in 1 Work
   *[other] in { $count } Works
}
authority-create = Create “{ $name }” as { $kind }
edit-add-subdivision = + Subdivision
edit-column-subdivision = Subdivision
edit-column-subdivision-kind = Kind of subdivision
edit-remove-subdivision = Remove subdivision
edit-error-subdivision-kind = Each subdivision is a topic, a place, a period or a genre/form.
edit-error-uncontrolled = An uncontrolled term has no source and no subdivisions.
edit-error-host-too-many = An Instance can be contained in at most 20 hosts.
edit-error-host-empty = Give the host a title, an ISSN or an ISBN.
edit-error-host-too-long = A host's text or place can have at most 500 characters.
edit-error-host-itself = A record cannot be contained in itself.
edit-error-host-twice = This host is already in the list.
edit-error-host-circle = This host is contained in this record, directly or through another one.
edit-error-host-unknown = This host is not in the catalog any more.
edit-error-host-ambiguous = Another record has the same control number as this host, so the link cannot find it.
edit-scheme-none = No scheme
edit-scheme-ddc = DDC (Dewey)
edit-scheme-udc = UDC (Universal Decimal)
edit-scheme-lcc = LCC (Library of Congress)
edit-other-code = Other…
edit-other-code-label = Scheme code
edit-column-edition = Edition
edit-column-edition-example = e.g. 23
edit-column-version = Full or abridged
edit-version-none = Full or abridged?
edit-version-full = Full
edit-version-abridged = Abridged
edit-error-classification = A classification cannot be stored: check its scheme and edition.
edit-error-authority-link = The control number of an approved authority record is empty or longer than 256 characters.
suggest-sources = Search “{ $name }” in the authority sources
authority-sources-close = Close the authority sources

# The servers records are copied from (docs/specs/catalog/copy-cataloging.md, items 6b to 6h)
sources-title = Servers of other catalogs
sources-hint = A search for a new record asks these catalogs of other libraries, in this order. A change holds for the whole team from the next search on. Each person may choose others in the search itself.
sources-add = New server
sources-new = New server of another catalog
sources-one = Server { $name }
sources-back = Back to the list of servers
sources-tabs = Kind of records
sources-records = What it answers with
sources-records-bibliographic = Bibliographic records
sources-records-authority = Authority records
sources-place = Order
sources-left-out = not asked, past the limit
sources-needs-password = needs its password
sources-alone-failures = paused: several times without an answer
sources-alone-blocked = paused: it blocks this program
sources-alone-less = paused: it asked for fewer searches
sources-alone-address = to correct: the address
sources-alone-port = to correct: the port
sources-alone-certificate = to correct: the certificate
sources-alone-count = { $count ->
    [one] 1 server is not asked now: see why
   *[other] { $count } servers are not asked now: see why
}
sources-name = Name
sources-state = Status
sources-state-any = In use and listed
sources-state-in-use = In use
sources-state-listed = Listed
sources-state-hidden = Hidden
sources-state-alone = Not asked now
sources-about-in-use = In use: a search asks this server.
sources-about-listed = Listed: the server is kept here and a search does not ask it.
sources-about-hidden = Hidden: the server is out of the everyday list and a search does not ask it.
sources-timeout-short = Time limit
sources-format = Format
sources-address = Address
sources-country = Country
sources-country-any = Any country
sources-actions = Actions
sources-order = Sort by
sources-order-search = Order of the search
sources-order-name = Name
sources-filter-words = Name or address
sources-count = { $shown } of { $total } servers shown. A search asks { $asked } of them.
sources-hidden = { $count ->
    [one] Show the hidden one
   *[other] Show the { $count } hidden ones
}
sources-seconds = { $count } s
sources-too-many = { $count } servers are in use, and a search asks at most { $limit }: those from number { $next } on are left out. Each server costs time to every search. Next step: stop asking the ones that seldom help.
sources-empty = No server yet. Next step: “Import a list” shows public servers to choose from, and “New server” takes the address another library publishes for Z39.50 or SRU.
sources-empty-filtered = No server matches these filters. Next step: remove a filter above.
sources-pages = Pages of the list
sources-page = Page { $page } of { $pages }
sources-page-previous = Previous
sources-page-next = Next
sources-do-ask = Ask
sources-do-stop = Stop asking
sources-do-hide = Hide
sources-do-show = Show again
sources-do-up = Move up
sources-do-down = Move down
sources-done-added = “{ $name }” is on the list.
sources-done-saved = “{ $name }” saved. The next search already uses it as it is now.
sources-done-in-use = “{ $name }” is asked from the next search on.
sources-done-listed = “{ $name }” stays on the list and is no longer asked.
sources-done-hidden = “{ $name }” is hidden. Its settings are kept.
sources-done-moved = “{ $name }” changed places in the order.
sources-done-removed = “{ $name }” deleted from the list. Records already copied from it keep their origin.
sources-gone = Nothing was changed: this server is no longer on the list, because someone deleted it.
sources-stale-list = Nothing was changed in “{ $name }”. The list shows it as it is now; press again if the change still makes sense.
sources-changed-by = { $who } changed this server on { $when }, after you opened the page.
sources-changed-by-someone = Someone changed this server after you opened the page.
sources-conflict-next = Nothing was saved. What you typed is still here, and the table shows what differs. Save again to keep yours.
sources-conflict-same = What you typed is the same that is kept now, so there is nothing left to save.
sources-conflict-field = Field
sources-conflict-kept = Kept now
sources-conflict-typed = Typed here
sources-conflict-differs = Differs
sources-conflict-theirs = Discard mine and open the version kept now
sources-what = The server
sources-name-hint = The name is written in each record as its origin. Changing it does not change the records already copied.
sources-country-hint = Two letters, such as BR or US. It may stay blank.
sources-timeout = Time limit, in seconds
sources-protocol = Protocol
sources-ask-now = Ask it from the next search on
sources-host = Address, without the port
sources-port = Port
sources-databases = Databases
sources-databases-hint = The library that runs the server says the name of the database. For more than one, put commas between them.
sources-charset = Character set
sources-charset-auto = As the record says
sources-charset-hint = Change it only when accents come out wrong.
sources-url = Address
sources-version = SRU version
sources-schema = Record schema
sources-schema-hint = “marcxml” is the usual one. For records in BIBFRAME, write the name this server gives, such as “bibframe2” or “lc_bf_instance”.
sources-indexes = Search indexes
sources-indexes-hint = How this server names each field of a search, such as “bath.isbn”. A field left blank is searched in the index of any field.
sources-attributes = Search attributes
sources-attributes-hint = Only for a server whose library asks for it. They are pairs of numbers of the Bib-1 list, separated by spaces, such as “1=4 5=100”. A field left blank uses the pairs shown in it.
sources-attributes-every = In every search
sources-attributes-every-hint = The pairs of “In every search” join those of each field. When both have a pair with the same first number, the one of the field counts.
sources-access = Login and password
sources-access-hint = Only for a server that asks for them. The library that runs the server gives them.
sources-group = Group
sources-login = Login
sources-password = Password
sources-password-hint = The password stays in a file of this computer that only Elzevir reads, out of the database, of the backups and of the exported list. Z39.50, and an address that starts with http://, send it without encryption, so do not use here a password that opens anything else.
sources-password-kept = The password is kept. Leave its field blank to keep it, or type another one to replace it.
sources-password-needed = This server needs its password, and no search asks it until you type it here.
sources-password-again = The password you typed is never shown again. Type it once more before saving.
sources-no-password = This server takes no password. Erase the one of this list
sources-own-network = This server is on the library’s own network
sources-own-network-hint = Mark it only for a server inside the library or the institution it belongs to. Without the mark, Elzevir does not follow an address that leads into the private network, even when another library publishes it.
sources-own-network-short = On the library’s own network
sources-index-any = Any field
sources-index-isbn = ISBN
sources-index-issn = ISSN
sources-index-title = Title
sources-index-author = Author
sources-index-name = Any name
sources-index-personal-name = Person
sources-index-corporate-name = Organization
sources-index-meeting-name = Meeting
sources-index-uniform-title = Uniform title
sources-index-subject = Subject
sources-index-year = Year of publication
sources-index-lc-call-number = LC call number
sources-index-dewey = Dewey number
sources-index-control-number = Control number
sources-index-standard-identifier = Standard number
sources-remove = Delete this server
sources-remove-warning = Its address and settings stop existing. Records already copied from it keep their origin. To stop using it and keep the settings, hide it in the list instead.
sources-remove-confirm = Delete the server
sources-error-name = the name needs 1 to { $limit } characters. Write the name of the library or of the catalog.
sources-error-taken = the list already has a { $protocol } server named “{ $name }”, and the name tells the origin of a record. Choose another name, such as the name of the library with the city.
sources-error-timeout = the time limit “{ $value }” is not a whole number from 1 to { $limit }. Write the seconds the server has to answer.
sources-error-country = “{ $value }” is not a country of two letters. Write the two letters, such as BR, or leave it blank.
sources-error-url = “{ $value }” is not an SRU address. It starts with http:// or https:// and goes without the part after the question mark.
sources-error-url-login = the address has a login or a password before the “@”. Take them out of the address and write them in the fields of the login and the password.
sources-error-schema = the record schema needs 1 to { $limit } characters. Write the one the server offers, such as marcxml.
sources-error-attributes = “{ $value }” is not a list of attributes. Write up to { $limit } pairs of numbers separated by spaces, such as “1=4 5=100”, or leave it blank for the usual ones.
sources-error-attributes-use = the attributes of a field need a pair that starts with 1, which says where to search, such as “1=4” for title. Add it, or leave the field blank for the usual ones.
sources-error-index = this search index does not fit the server or is longer than { $limit } characters. Check it with the library that runs the server.
sources-error-host = “{ $value }” is not the address of a Z39.50 server. Write only the name, such as z3950.example.org; the port has its own field.
sources-error-port = the port “{ $value }” is not a number from 1 to 65535. Most Z39.50 servers use 210.
sources-error-databases = each database needs a name of 1 to { $limit } characters. The library that runs the server says which one it is.
sources-error-authority-syntax = Elzevir reads authority records in MARC 21 only. Choose MARC 21 as the format.
sources-error-charset = the { $charset } character set does not go with { $format }. Choose “As the record says” or UTF-8.
sources-error-choice = one of the choices is not among those offered. Choose again.
sources-error-group = the group has more than { $limit } characters, or one that is not text. Copy it from what the library that runs the server sent.
sources-error-login = the login has more than { $limit } characters, or one the server cannot take; in SRU it has no colon. Copy it from what the library that runs the server sent.
sources-error-password = the password has more than { $limit } characters, or one that is not text. Copy it from what the library that runs the server sent.
sources-error-password-address = the address changed, and the password kept goes only to the address it was typed for. Type the password of the new address, or say that it takes none.
sources-test = Test this server
sources-test-do = Test
sources-test-do-named = Test: { $name }
sources-try = Try now
sources-try-named = Try now: { $name }
sources-try-hint = Next step: use “Try now”. If the server answers, the next search asks it.
sources-try-fixed = Next step: correct the server above and save. If the other library corrected it on its side, use “Try now”.
sources-try-passed = The next search asks this server again.
sources-health = How it has been answering
sources-health-asked = Nothing stands in the way: no pause, and nothing to correct.
sources-health-slower = It asked for fewer searches, so until { $when } the servers of the same provider are asked one at a time.
sources-moved-short = moved: see the new address
sources-moved = The server says it moved for good to “{ $address }”. The searches follow it, and the address kept here is still the old one. Next step: open the form with the new address, test it and save.
sources-moved-use = Open the form with the new address
sources-days-none = No search asked it in the last { $days } days.
sources-days-some = In the last { $days } days it answered { $answered } of the { $asked } times a search asked it.
sources-days = Day by day
sources-day = Day
sources-day-total = Total
sources-day-answered = Answered
sources-day-time = Usual time
sources-day-no-name = No address
sources-day-no-connection = No connection
sources-day-no-answer = No answer
sources-day-blocked = Blocked
sources-day-less = Asked for fewer
sources-test-word = Word to look for
sources-test-hint = The test makes one search and reads one record, with the fields as they are on this page, and saves nothing. With the word left blank it looks for “{ sources-test-word-title }” in titles, or for “{ sources-test-word-person }” in names of persons.
sources-test-word-title = life
sources-test-word-person = Smith
sources-test-read = It works. The search for “{ $word }” found { $count } { $count ->
    [one] record
   *[other] records
}, and the first one was read: “{ $record }”.
sources-test-nothing = The server answered, and the search for “{ $word }” found nothing, so no record was read. Next step: test with a word its catalog surely has.
sources-test-failed = The test stopped at “{ $step }”.
sources-test-stopped = stopped here
sources-test-unsaved = The test used what is typed below, which is not saved yet.
sources-test-millis = { $count } ms
sources-test-step-name = Find the address
sources-test-step-connection = Connect
sources-test-step-security = Check the certificate
sources-test-step-greeting = Start the conversation
sources-test-step-search = Search
sources-test-step-record = Read a record
sources-test-no-address = No computer on the network answers to the name “{ $address }”. Next step: check the address with what the other library publishes.
sources-test-timed-out = The server did not answer within its time limit of { $limit } s. Next step: try again later, or give it a longer time limit.
sources-test-timed-out-name = The address of the server’s name did not come in { $limit } s. Next step: try again. If it repeats, tell whoever looks after the network of your library.
sources-test-timed-out-connection = The connection did not open in { $limit } s. Next step: check the address and the port. If they are right, ask whoever looks after the network of your library whether it blocks this port.
sources-test-not-listening = The computer at “{ $address }” exists, and nothing answers on this port. Next step: check the port with what the other library publishes.
sources-test-broken = The server closed the connection without answering. Next step: check that the protocol and the port are the ones the other library publishes, and try again later.
sources-test-insecure = The certificate of “{ $address }” is not valid, so the connection was not used. Next step: tell the library that runs the server.
sources-test-not-public = “{ $address }” leads to an address inside a private network, so nothing was asked. Next step: if the server is of this library, mark “This server is on the library’s own network” on its page. If it is of another library, check the address it publishes.
sources-test-refused = The server refused, and said: “{ $said }”. Next step: check the databases, the format and the search indexes with the library that runs it.
sources-test-not-sent = The search found records, and the server sent none. Next step: choose another format, or another record schema.
sources-test-unreadable = A record came, and it is not one Elzevir can use. Next step: check whether the server answers with bibliographic or authority records, then its format and its character set.
sources-not-saved = Not saved: { $why }
sources-not-tested = Not tested: { $why }
sources-error-word = the word to look for has more than { $limit } characters. Write one word.
sources-choice = Servers asked: { $asked } of { $total }
sources-choice-hint = Choose which servers your searches ask. The choice is yours alone, and stays for the next searches.
sources-choice-reset = Go back to the choice of the library
sources-choice-none = No server is asked. Next step: tick at least one above.
sources-choice-failed = The choice was not kept, because the system did not answer. Next step: tick it again.
sources-import = Import a list
sources-export-json = Export the list (JSON)
sources-export-csv = Export for a spreadsheet (CSV)
sources-starting-title = Public servers
sources-starting-about = Elzevir comes with a list of libraries that let others copy their records. None of them is in use: you see the list and choose.
sources-starting-see = See the public servers
sources-starting-hint = Tick the ones the library wants, starting with those of its own country and language. They enter as listed: they are kept, and the search does not ask them until someone on the staff says so.
sources-starting-known = Published at { $place }. Last answered on { $day }.
sources-import-title = Import a list of servers
sources-import-file = The file
sources-import-other = Read another file
sources-import-hint = Use the list exported from another Elzevir, a spreadsheet saved as CSV, a JSON or YAML file, or the “z3950servers” table of Koha in SQL. The file is read and shown first, and nothing enters until you confirm. A password in the file is not kept.
sources-import-choose-file = File with the list
sources-import-read = Read the file
sources-import-summary = { $total ->
        [one] 1 server in the file
       *[other] { $total } servers in the file
    }: { $new } new, { $listed } left out as repeated and { $problems } with a problem. Nothing has entered yet.
sources-import-unread = The file has fields Elzevir does not use, and their content was not read: { $fields }.
sources-import-new = New servers
sources-import-new-hint = The ones ticked enter as listed: they are kept, and the search does not ask them until someone on the staff says so.
sources-import-enters = Enters
sources-import-choose = Import “{ $name }”
sources-import-renamed = In the file its name is “{ $name }”. The list already has a server with that name.
sources-import-confirm = Import the ones ticked
sources-import-none-chosen = Nothing entered, because no new server is ticked. Next step: tick at least one.
sources-import-done = { $count ->
        [0] No server entered, because the list already had them all.
        [one] 1 server entered, and the search does not ask it yet. Next step: test the server and press “Ask” if you want to use it.
       *[other] { $count } servers entered, and the search does not ask them yet. Next step: test the ones you care about and press “Ask” on each.
    }
sources-import-problems = Servers with a problem
sources-import-here = Repeated servers
sources-import-number = No. in the file
sources-import-why = Why it does not enter
sources-import-listed = Already on the list, with the name “{ $name }”.
sources-import-repeated = The same as no. { $number } of this file.
sources-import-no-kind = The protocol is missing. Write z3950 or sru in the “kind” field.
sources-import-choice = The “{ $field }” field says “{ $value }”. Write one of these: { $takes }.
sources-import-other-protocol = A { $protocol } server has no “{ $field }” field. Delete its value or correct the protocol.
sources-import-too-big = Nothing was read: the file has more than { $limit } MiB. Next step: split the list into smaller files.
sources-import-too-many = Nothing was read: the file has more than { $limit } servers. Next step: split the list into smaller files.
sources-import-not-text = Nothing was read: the file is not UTF-8 text. Next step: in a spreadsheet, save it as “CSV UTF-8”.
sources-import-broken = Nothing was read: line { $line } of the file is incomplete or breaks the format. Next step: correct the line, or export the list again.
sources-import-no-servers = Nothing was read: the file has no list of servers. Next step: export a list and use that file as a model. In CSV, the first line has the names of the columns.
sources-import-password = It needs a password, which no file brings. No search asks it until you type the password on its page.
sources-koha-transformation = In Koha its records went through a transformation (XSLT), which does not come.
sources-koha-attributes = In Koha its searches had attributes that Elzevir does not read. Test it with a title you know.
sources-koha-libraries = In Koha only some libraries used it. Here it is for all of them.
sources-koha-options = In Koha it had an SRU option Elzevir does not have.
sources-koha-fields = In Koha it had a search index Elzevir does not use.
sources-koha-charset = The character set of Koha does not come. Elzevir reads what the record says.
sources-koha-time-limit = Its time limit was above the longest one and was reduced.
sources-koha-name = Its name was missing or too long. Check how it is now.
sources-koha-no-address = The address is empty or is not that of a server. Correct the address in the file.
sources-koha-no-database = The database has a name the search does not take. Correct the name in the file.
sources-koha-no-format = Elzevir does not read the record format it asks for. It reads MARC 21, and UNIMARC in bibliographic records only.
trail-source-server-about = Server { $name }
trail-source-server-gone = Server number { $number }, deleted
trail-source-server-back = Back to the server
trail-sources-add-server = Server added
trail-sources-enter-servers-of-file = Server read from the elzevir.toml file
trail-sources-migrate-koha-servers = Server brought from Koha
trail-sources-import-servers = Server imported from a file
trail-sources-edit-server = Server changed:
trail-sources-edit-server-whole = Server changed (no earlier entry in the History to compare with)
trail-sources-set-server-state-in-use = Put in use
trail-sources-set-server-state-listed = Left on the list, no longer asked
trail-sources-set-server-state-hidden = Hidden
trail-sources-move-server-up = Moved up in the order
trail-sources-move-server-down = Moved down in the order
trail-sources-remove-server = Server deleted


# The assistant (docs/specs/interface/assistant.md)
assistant-title = AI assistant
assistant-new = New conversation
assistant-help = Local help
assistant-log = Conversation
assistant-you = You asked
assistant-ask = Ask about the catalog or about Elzevir
assistant-send = Send
assistant-privacy = What you write, the name of the open screen and what is found in the catalog and in the help go to { $provider } ({ $model }). Do not write names or data of patrons. The conversation is not saved.
assistant-privacy-patrons = What you write, the name of the open screen and what is found in the catalog and in the help go to { $provider } ({ $model }). Of the patron you choose, only numbers and dates go. Do not write names or data of patrons. The conversation is not saved.
assistant-patron-choose = Choose a patron
assistant-patron-chosen = Patron of the question:
assistant-patron-search = Search for a patron
assistant-patron-hint = Read the card, or type the card number, the ID number or the name. This search stays in the library.
assistant-patron-find = Search
assistant-patrons-none = No patron found.
assistant-patrons-more = { $count ->
    [one] There is 1 more. Type more of the name.
   *[other] There are { $count } more. Type more of the name.
}
assistant-about-patron = About the patron you chose
assistant-patron-loading = Opening the patron's card…
assistant-patron-gone = This card is no longer here. Ask again.
assistant-lost-patrons = The patrons could not be read. Try again in a moment.
assistant-patrons-off = The library does not accept questions about patrons to the assistant. Whoever looks after the AI Center can change that.
assistant-failed-patrons = The assistant answers about patrons only to people whose account may operate the circulation desk. Whoever manages the staff profiles can give this permission.
assistant-failed-cataloguing = The assistant prepares changes to records only for people whose account may catalog. Whoever manages the staff profiles can give this permission.
assistant-failed-reports = The assistant finds reports only for people whose account may use the Report Studio. Whoever manages the staff profiles can give this permission.
assistant-patron-loans = { $loans ->
    [0] No loans
    [one] 1 loan
   *[other] { $loans } loans
}{ $overdue ->
    [0] {""}
   *[other] , { $overdue } overdue
}
assistant-patron-next-due = Next due date: { $date }
assistant-patron-holds = { $holds ->
    [one] 1 hold
   *[other] { $holds } holds
}{ $ready ->
    [0] {""}
   *[other] , { $ready } ready for pickup
}
assistant-patron-enrolment = Enrolment valid until { $date }
assistant-patron-clear = Nothing stops a checkout, a renewal or a hold.
assistant-patron-read-at = As it was at { $time }
assistant-proposal = Proposal of the assistant
assistant-proposal-loading = Opening the proposal…
assistant-proposal-gone = This proposal is no longer here, and it can no longer be confirmed. Ask again.
assistant-proposal-expired = The time to confirm this proposal passed, and nothing was changed. Ask again to have it as it is now.
assistant-proposal-discarded = Discarded. Nothing was changed.
assistant-proposal-running = Being done now. The patron's record shows the result.
assistant-proposal-done = Confirmed. What happened:
assistant-proposal-discard = Discard
assistant-proposal-until = Nothing was changed yet. It may be confirmed until { $time }.
assistant-renewal-title = Renewal of loans:
assistant-renewal-would = { $count ->
    [one] 1 loan would be renewed.
   *[other] { $count } loans would be renewed.
}
assistant-renewal-days = Due { $before }, renewed until { $after }.
assistant-renewal-fine = Fine for the delay: { $amount }.
assistant-renewal-still-overdue = Still overdue after the renewal, which counts from the old due date.
assistant-renewal-not = Would not be renewed: { $loans }. { $why }
assistant-renewal-none = None of these loans can be renewed now, so there is nothing to confirm.
assistant-renewal-confirm = { $count ->
    [one] Renew 1 loan
   *[other] Renew { $count } loans
}
assistant-renewal-changed = The loans changed after they were shown, so none was renewed. Ask again to have them as they are now.
assistant-renewal-busy = The system is busy, and no loan was renewed. Ask again in a moment.
assistant-renewal-unsure = The renewal did not end as expected, and some loans may have been renewed. Look at the due dates on the patron's record before renewing again.
assistant-edit-title = Change of a record:
assistant-edit-title-subjects = More subjects for a record:
assistant-edit-before = Now: { $value }
assistant-edit-after = After: { $value }
assistant-edit-empty = (empty)
assistant-edit-existing = Subjects it has now, which stay: { $subjects }
assistant-edit-no-subjects = It has no subject now.
assistant-edit-editions = { $count ->
    [one] This is part of the work, and the library has 1 edition of it.
   *[other] This is part of the work, so its { $count } editions will show the change.
}
assistant-edit-confirm = { $count ->
    [one] Change 1 field
   *[other] Change { $count } fields
}
assistant-edit-confirm-subjects = { $count ->
    [one] Add 1 subject
   *[other] Add { $count } subjects
}
assistant-edit-running = Being done now. The record in the catalog shows the result.
assistant-edit-saved = The record was changed.
assistant-edit-undo = Undo this change…
assistant-edit-changed = The record or the subject changed after this was shown, so nothing was changed. Ask again to have it as it is now.
assistant-edit-refused = The catalog did not accept this change, and nothing was changed. Open the record and change it in its form, which shows what each field needs.
assistant-edit-busy = The system is busy, and nothing was changed. Ask again in a moment.
assistant-edit-unsure = The change did not end as expected. Open the record to see whether it was changed before trying again.
assistant-name-title = Correction of a name:
assistant-name-reach = { $works ->
    [0] No work has this name now, so no record changes.
    [one] Changes 1 work and { $instances ->
        [one] 1 record
       *[other] { $instances } records
    }.
   *[other] Changes { $works } works and { $instances ->
        [one] 1 record
       *[other] { $instances } records
    }.
}
assistant-name-old-form = The old form stays as a variant, so whoever searches for it still finds the records.
assistant-name-one-work = If the name is wrong in one work only, do not confirm: open the name in the catalog and use "Correct in one Work only…".
assistant-name-confirm = { $works ->
    [0] Correct the name
    [one] Correct in 1 work
   *[other] Correct in { $works } works
}
assistant-name-saved = The name was corrected.
assistant-name-changed = The name, or how many works have it, changed after it was shown, so nothing was changed. Ask again to see how it is now.
assistant-name-refused = The catalog did not accept this correction, and nothing was changed. Open the name in the catalog and correct it there.
assistant-name-unsure = The correction did not end as expected. Open the name in the catalog to see whether it changed before you try again.
assistant-deposit-title-start = Start a digital deposit:
assistant-deposit-title-publish = Publish digital files:
assistant-deposit-start = It starts as a draft that only the staff see. Then you send the files on the screen of the deposit.
assistant-deposit-publish = Anybody will be able to find it in the public catalog. The address stays for good: if the deposit is withdrawn later, a notice takes its place.
assistant-deposit-again = This deposit was public before and was withdrawn.
assistant-deposit-file-public = Anybody will be able to open it.
assistant-deposit-file-staff = Only the staff can open it.
assistant-deposit-file-empty = Has no content yet, so it does not show.
assistant-deposit-confirm-start = Start the deposit
assistant-deposit-confirm-publish = Publish the deposit
assistant-deposit-running = It is being done now. The screen of the deposit shows the result.
assistant-deposit-started = The deposit was started as a draft. Open it to send the files.
assistant-deposit-published = The deposit is public. To take it back, open it and withdraw it.
assistant-deposit-changed = The deposit or the record changed after it was shown, so nothing was done. Ask again to see how it is now.
assistant-deposit-unsure = This did not end as expected. Open the deposit to see how it is before you try again.
assistant-key-own = Your own key answers here. Only you use it, and the use goes to your account.
assistant-key-library = The library's key answers here. The use goes to the library's account.
assistant-key-use-own = Use a key of my own
assistant-no-key = No access key answers you yet. The library has none for the assistant, and accepts that each person uses a key of their own.
assistant-no-key-register = Register my key
assistant-destination-changed = Whose key answers, or the provider, changed while this panel was open. Your question was not sent. See above the button who answers now and send it again.
assistant-start = Ask in your own words. The assistant searches the library's catalog and the help of Elzevir, and shows the records and screens it found. It does not change anything by itself: what it prepares is done only when you confirm it with the button.
assistant-example-available = Which novels can be lent now?
assistant-example-subject = What do we have about gardening in Spanish?
assistant-example-clue = A patron wants a book about a whale and a captain. Do we have it?
assistant-example-screen = Where do I register a holiday?
assistant-waiting = Looking for the answer…
assistant-queued = Other questions of the library are being answered. Yours is in the queue…
assistant-searching = Looking it up in Elzevir…
assistant-stop = Stop
assistant-stopped = You stopped this answer. What was written and found until then stays here.
assistant-about = About:
assistant-open-record = Open record:
assistant-open-screen = Open screen:
assistant-open-leave = Leave it out of the question
assistant-due = next due { $date }
assistant-more-holdings = { $count ->
    [one] and 1 more place
   *[other] and { $count } more places
}
assistant-ready = Answer ready.
assistant-ended = The previous conversation ended. This one starts from the beginning.
assistant-items = { $items ->
    [one] 1 Item
   *[other] { $items } Items
}, { $available ->
    [0] none available
    [one] 1 available
   *[other] { $available } available
}
assistant-no-items = No Items
assistant-searches = { $count ->
    [one] The search that was made
   *[other] The { $count } searches that were made
}
assistant-found = { $count ->
    [0] No records found.
    [one] 1 record found.
   *[other] { $count } records found.
}
assistant-approximate = Only words with a similar spelling were found.
assistant-open-search = Open in search
assistant-report = Report found by the assistant
assistant-report-own = From your reports
assistant-report-received = Shared with you
assistant-report-ready = Ready report: take your copy on the page that opens
assistant-report-blank = you answer it on the page
assistant-report-open = Open the report
assistant-report-not-run = Nothing was run. Check the answers and run it on its page.
assistant-new-report = New report, prepared by the assistant
assistant-new-report-lists = Each line is one: { $rows }
assistant-new-report-adds = Each line adds up several: { $rows }
assistant-new-report-shows = Shows
assistant-new-report-asks = Asks each time
assistant-new-report-open = Open in the editor
assistant-new-report-not-saved = Nothing was saved or run. Check the blocks, above all the conditions, before you use it.
assistant-empty = Write a question.
assistant-too-long = The question is too long. It can have up to { $limit } characters.
assistant-busy = The previous question is still being answered. Wait for it to finish.
assistant-lost = The server did not answer. Your question is still in the field. Try again.
assistant-signed-out = Your session ended. Sign in again to continue.
assistant-closed = The assistant is turned off. The local help still works.
assistant-limit-institution = The library reached its daily limit of AI requests ({ $limit }), set in the AI Center under Administration. New questions can be asked after midnight. The catalog search works as always.
assistant-limit-operator = You reached your daily limit of AI requests ({ $limit }), set for each person in the AI Center under Administration. You can ask again after midnight. The catalog search works as always.
assistant-failed-ceiling = The answer took too long and was interrupted. If something was found, it is below. Try a simpler question.
assistant-failed-permission = Your account does not have the permission to use the assistant. Whoever manages the staff profiles can give it.
assistant-failed-reading = The data of the library could not be read. Try again in a moment.
assistant-failed-network = The AI provider did not answer. Try again in a few minutes. The catalog search works as always.
assistant-failed-credit = The library's account with the AI provider has no credit or reached its limit. Tell whoever looks after the AI Center.
assistant-failed-settings = The AI provider refused the library's key or model. Tell whoever looks after the AI Center.
assistant-failed-credit-own = Your account with the AI provider has no credit or reached its limit. The question was not repeated with another key. See your account on the provider's site, or delete your key under My AI key.
assistant-failed-settings-own = The AI provider refused your key or your model. The question was not repeated with another key. Check them under My AI key.
assistant-failed-provider = The AI provider sent an answer that could not be used. Try again or ask in another way.
assistant-failed-server = This server could not start the conversation. Try again, and if it continues, tell whoever looks after the server.

## The catalog settings (docs/specs/catalog/automatic-barcodes.md, item 17).
ai-usage-today = Today's usage
ai-usage-used = Authorizations
ai-usage-limit = Daily limit
ai-usage-left = Remaining
ai-usage-unlimited = No daily limit
ai-usage-details = View requests and tokens
ai-usage-questions = Questions to the assistant
ai-usage-photos = Photo batches
ai-usage-failed = Failures
ai-usage-open = No recorded outcome
ai-usage-input = Input tokens
ai-usage-cached = { $count } from the provider’s cache
ai-usage-output = Output tokens
ai-usage-reported = Requests with token counts
ai-usage-partial = Totals include only provider-reported counters. Usage for the remaining requests is unknown.
ai-usage-note = Each request counts across the institution, including one that failed or was interrupted. A request that never left the server does not count. The count resets at midnight.
ai-usage-error = Today's usage is unavailable.
ai-settings-current = In use now
ai-settings-off = Disabled
ai-settings-next = After the next server restart
ai-settings-privacy = Staff can send photographs and, for suggestions, an ISBN to the selected provider. Check its privacy and retention policy before enabling capture.
ai-settings-vision = Photographs
ai-settings-text = Suggestions
ai-settings-empty = No vision profiles available. Ask the server operator to configure a provider in elzevir.toml.
ai-settings-missing = The saved profile changed or was deleted. Choose another profile or disable capture.
ai-settings-confirm = I confirm this choice will take effect after the server restarts.
ai-settings-save = Save selection
ai-settings-saved = Selection saved. Restart the server to apply it.
ai-settings-stale = Another administrator saved a change. Reload the page and review your selection.
ai-settings-invalid = Select an available option and confirm your choice.
ai-center-title = AI Center
ai-center-on = AI is on. { $provider } answers.
ai-center-off = AI is off
ai-center-off-next = To turn it on, choose the provider and type the key, test a model and choose the functions. No file needs editing and the server does not restart. Cataloging by hand works either way.
ai-center-not-working = AI is on, but it is not answering
ai-center-no-key = There is no access key. Type it below.
ai-center-key-elsewhere = The saved key belongs to another provider address, so it is not used. Type the key of the provider below.
ai-center-failed = The server could not start it. Type the key again below. If that does not help, ask whoever looks after the server to run the diagnosis.
ai-center-turn-off = Turn AI off
ai-center-provider-heading = 1. Provider and key
ai-center-provider = Company that answers for the AI
ai-center-choose = Choose
ai-center-other = Other, compatible with OpenAI or Anthropic
ai-center-other-legend = Other provider
ai-center-name = Name to show
ai-center-address = Complete address
ai-center-address-hint = It begins with https:// and usually ends with /chat/completions. Addresses inside the local network are not accepted.
ai-center-protocol = Format
ai-center-protocol-chat = OpenAI (chat/completions)
ai-center-protocol-messages = Anthropic (messages)
ai-center-key = Access key
ai-center-key-hint = The key stays only on this library's server. After it is saved, this page shows only its last four characters.
ai-center-key-keep = Leave this field empty to keep the saved key.
ai-center-keys-where = Where do I get a key?
ai-center-provider-save = Save and check the key
ai-center-key-saved = Key ending in { $ending }, saved on { $when }.
ai-center-key-saved-short = Key saved on { $when }.
ai-center-key-other = The key saved on { $when } belongs to another address and is not used.
ai-center-key-unusable = There is a key file on the server and it cannot be used. Type the key again to replace it.
ai-center-key-library = This is the library's key: everyone with the permission uses it, and the use goes to that account.
ai-center-whose = Whose key is this?
ai-center-whose-library = The library's: everyone with the permission uses it, and the use goes to this account.
ai-center-whose-mine = Only mine: nobody else uses it.
ai-center-whose-hint = With "Only mine", the others who have the permission may also register a key of their own, and photographs and cataloging suggestions stay off until the library has a key.
ai-center-own-heading = A key for each person
ai-center-own-what = Besides the library's key, or in place of it, each person can use a key of their own in the assistant. It serves only that person, the use goes to their account and does not count in the limits set here.
ai-center-own-offer = Let whoever has the permission of the assistant use a key of their own
ai-center-own-sends = The questions and the records found then go to the company that person chose, under that person's agreement with it. Turning this off stops these keys at once.
ai-center-own-count = { $count ->
    [0] Nobody has a key of their own.
    [one] One person has a key of their own. Only its owner sees it.
   *[other] { $count } people have a key of their own. Only its owner sees each one.
}
ai-center-own-save = Save this choice
ai-center-own-saved = Choice saved. It is already in force.
ai-center-patrons-heading = Questions about patrons
ai-center-patrons-what = Whoever operates the desk may choose a patron and ask, for example, whether there is anything overdue. They may also ask to prepare the renewal of the loans, and only their button on the screen renews. It comes turned off.
ai-center-patrons-offer = Accept questions about patrons
ai-center-patrons-sends = Sends only numbers and dates: how many loans, overdue loans, holds and unpaid charges, how many reasons stop a checkout, and how many loans a renewal would renew. It holds for the library's key and for the keys of each person.
ai-center-patrons-never = Never sends the name, documents, contact, titles, amounts or reasons. Elzevir shows those on the screen, straight from this server. Each question about a patron is recorded in the patron's history.
ai-center-patrons-save = Save this choice
ai-center-no-functions = The library's AI is off, because no function is on. The other choices are kept.
ai-center-key-remove = Delete the key
ai-center-key-remove-confirm = Delete the key from the server and turn AI off.
ai-center-listed = The provider accepted the key and listed { $count } models.
ai-center-not-listed = The provider did not list its models. { $cause }
ai-center-models-heading = 2. Models and test
ai-center-models-hint = A model is the version of the AI that does the work. Choose from the provider's list or type its name.
ai-center-models-later = Available after the provider and the key are saved.
ai-center-test-hint = The test sends a short question and a drawing made by Elzevir, and nothing about the library. The provider may charge a small amount.
ai-center-models-test = Save and test
ai-center-models-save = Save without testing
ai-center-test-heading = Test of { $when }
ai-center-detail = Technical detail:
ai-center-functions-heading = 3. What AI does
ai-center-functions-later = Available after a model is chosen.
ai-center-functions-start = Save and turn AI on
ai-center-functions-save = Save functions
ai-center-never-sent = In these functions, Elzevir adds no patron data to what it sends.
ai-center-needs-model = Choose a model in step 2.
ai-center-needs-test = The model needs to pass the image test in step 2.
ai-center-needs-tool-test = The model needs to ask Elzevir for data in the test of step 2.
ai-center-conversation-users = { $count ->
    [0] No account has the permission to use it yet. It is given in a staff profile.
    [one] One account may use it.
   *[other] { $count } accounts may use it.
 }
ai-center-conversation-profiles = Staff profiles
ai-center-provider-saved = Provider saved.
ai-center-models-saved = Models saved.
ai-center-tested = Test finished. The result is in step 2.
ai-center-functions-saved = Functions saved. They are already in force.
ai-center-turned-on = AI is on. Nobody needs to restart the server.
ai-center-turned-off = AI is off, also for whoever uses a key of their own. The other choices are kept.
ai-center-key-removed = The library's key was deleted and its AI is off.
ai-use-conversation = Conversation
ai-use-photos = Reading photographs
ai-use-suggestions = Cataloging suggestions
ai-sends-conversation = Sends what the staff member asks, the catalog records, names and subjects found for it, how many digital files a record has and how many tasks wait at the desk when they ask about that. When they ask for a report, sends the names of the reports they may open and of what each one shows and asks, with short lists to choose from, such as the branches, and never a line of a report. When they ask for a new one, it writes the report and leaves it in the editor for them to review, and sends the names of what a report can be made of. When asked, it prepares the change of a field, more subjects for a record, the correction of a name or the publication of digital files, which only the button of someone who may catalog makes. The conversation is not saved.
ai-sends-photos = Sends the images of the book that the cataloger chooses, of its pages or covers.
ai-sends-suggestions = Sends the ISBN and the names of the missing fields, when the cataloger asks while reviewing a photograph.
ai-proof-no-model = Without a model, this use stays off.
ai-proof-tool-untested = Needs a model that can ask Elzevir for data. This one was not tested yet.
ai-proof-tool = This model asked Elzevir for data in the test.
ai-proof-tool-failed = This model did not ask Elzevir for data in the test. Choose another.
ai-proof-text = Any model that answers questions will do.
ai-proof-image-untested = Needs a model that reads images. This one was not tested yet.
ai-proof-image = This model read the test image.
ai-proof-image-failed = This model did not read the test image. Choose another.
ai-step-answer-passed = It answered the question.
ai-step-answer-not-shown = It did not answer the question.
ai-step-answer-skipped = The question was not sent.
ai-step-answer-failed = It did not answer the question. { $cause }
ai-step-tool-passed = It asked Elzevir for data, as the test wanted.
ai-step-tool-not-shown = It did not ask Elzevir for data.
ai-step-tool-skipped = Asking Elzevir for data was not tested.
ai-step-tool-failed = It could not ask Elzevir for data. { $cause }
ai-step-image-passed = It read the test image.
ai-step-image-not-shown = It did not read the test image.
ai-step-image-skipped = Reading an image was not tested.
ai-step-image-failed = It could not read the test image. { $cause }
ai-cause-key = The provider refused the key. Check that it was copied whole and is still valid.
ai-cause-network = The provider did not answer. Check the server's internet connection or try again in a few minutes.
ai-cause-limit = The provider account has no credit or reached its limit. Check it on the provider's site.
ai-cause-not-found = The provider does not know this model or this address. Check the name.
ai-cause-provider = The provider did not accept the request for this model.
ai-cause-server = This server could not prepare the connection. Ask whoever looks after it.
ai-refused-stale = Someone else saved a change while this page was open. The page now shows what is saved. Review it and try again.
ai-refused-no-provider = Choose a provider.
ai-refused-name = The name of the provider or model is empty or too long.
ai-refused-address = The address was not accepted. It must be complete, begin with https:// and be outside the local network.
ai-refused-no-model = { $function }: choose a model in step 2.
ai-refused-not-proven = { $function }: the model { $model } has not passed the test. Test it in step 2 or choose another.
ai-refused-need-photos = Cataloging suggestions are asked for while reviewing a photograph. Turn on reading photographs too.
ai-first-heading = Before you start
ai-first-what = AI answers staff questions about the catalog, reads photographs of a book and suggests how to fill in its record. It does not change anything by itself: a person checks and confirms everything.
ai-first-sends = To do that, the questions, the records found, the pages photographed, the ISBN and the names of the missing fields go to a company outside the library, over the internet.
ai-first-never = No patron data goes with them. Questions about patrons are a separate choice, which comes turned off. The access key stays on this server.
ai-first-cost = The company charges for the use, in the account that you open there. Here you can set a daily limit of requests.
ai-center-step-done = Done
ai-center-limits-hint = To hold back the spending, set how many requests a day are allowed:
ai-diagnosis-heading = Diagnosis, for whoever is helping you
ai-diagnosis-hint = Copy this text when you ask for help. It does not have the access key.
ai-diagnosis-none = none
ai-diagnosis-on = on
ai-diagnosis-off = off
ai-diagnosis-version = Elzevir version
ai-diagnosis-state = State
ai-diagnosis-provider = Provider
ai-diagnosis-address = Address
ai-diagnosis-format = Format
ai-diagnosis-dialect = Names of the parameters
ai-diagnosis-key = Key
ai-diagnosis-conversation = Conversation
ai-diagnosis-photos = Reading photographs
ai-diagnosis-suggestions = Cataloging suggestions
ai-diagnosis-limit = Daily limit of the library
ai-diagnosis-own-keys = Keys of each person
ai-diagnosis-patrons = Questions about patrons
ai-diagnosis-limit-person = Daily limit of each person
ai-diagnosis-listing = Last answer to the list of models
ai-use-title = AI use and limits
ai-use-link = Use by person, and daily limits
ai-use-people = Use by person
ai-use-period = Period shown
ai-usage-days-1 = Today
ai-usage-days-7 = Last 7 days
ai-usage-days-30 = Last 30 days
ai-usage-days-90 = Last 90 days
ai-usage-gone = Account that no longer exists
ai-use-none = Nobody used AI in this period.
ai-use-person = Person
ai-use-function = Function
ai-use-requests = Requests
ai-use-unknown = unknown
ai-use-cost = Tokens are the measure that the company charges by. What it reads from its cache, a few minutes after reading it the first time, costs less. The price is in its own table and in your account there.
ai-limits-heading = Daily limits
ai-limits-hint = The count begins again at midnight. Leave a field empty for no limit. Zero stops every new request.
ai-limits-institution = Requests a day in the whole library
ai-limits-operator = Requests a day for each person
ai-limits-by-file = The library's limit is { $limit } requests a day. It comes from ai_daily_limit in the server's elzevir.toml and can only be changed there.
ai-limits-save = Save limits
ai-limits-saved = Limits saved. They count from the next request.
ai-limits-not-saved = The limits could not be saved. Try again.
ai-refused-limit = A limit is a whole number, such as 50, or an empty field. Nothing was changed.
ai-refused-no-function = Choose at least one function.
ai-refused-denied = Your account may not change the AI Center.
ai-refused-key = This does not look like an access key. Copy it again from the provider's site, without spaces in the middle.
ai-refused-no-key = Type the access key of this provider.
ai-refused-whose = Say whose key this is: the library's or only yours. Nothing was saved.
ai-refused-choose-model = Choose at least one model to test.
ai-refused-busy = Another test is running. Wait for it to finish.
ai-refused-key-file = The server could not write or read its key file. Ask whoever looks after the server.
ai-refused-not-started = The change could not be put in force now. Try again. If it goes on, ask whoever looks after the server.
ai-refused-open-connection = The key was not received because this connection is not protected. Open this page by an https:// address, or on the server's own computer, and type it there.
own-key-title = My AI key
own-key-before = What to know about a key of your own
own-key-only-you = Only you use it. No other person's question goes out with it, and the use goes to your account with the provider.
own-key-no-switch = If it fails or its credit ends, the assistant tells you. It does not go on with the library's key by itself.
own-key-conversation = It serves the conversation with the assistant. Reading photographs and cataloging suggestions use the library's key.
own-key-sends = Your questions and the records found go to the company you choose, under your agreement with it. Do not write names or data of patrons.
own-key-server = It is kept in a file on the library's server. No screen shows it to anyone, but whoever controls that computer can reach its files. The library's History shows that you saved a key and for which company.
own-key-state-own = You use your own key: { $provider } ({ $model }).
own-key-state-library = You use the library's key: { $provider } ({ $model }).
own-key-state-none = No key answers you yet
own-key-next-type = To use a key of your own, choose the provider and type the key below, then test a model.
own-key-next-test = Your key is saved but does not answer yet. Test a model in step 2.
own-key-not-offered = This library does not accept keys of each person at the moment. Whoever looks after the AI Center decides that.
own-key-kept = This library stopped accepting keys of each person. Yours is kept and nobody uses it. You can delete it below.
own-key-model-heading = 2. Model and test
own-key-test = Save and test
own-key-tested = Test finished. The result is in step 2.
own-key-remove = Delete my key
own-key-remove-confirm = Delete my key from the server.
own-key-removed = Your key was deleted from the server. To cancel it for good, delete it on the provider's site too.
own-key-refused-denied = To use a key of your own, your account needs the permission to use the assistant. Whoever manages the staff profiles can give it. Nothing was saved.
ai-settings-by-file = On this server the file elzevir.toml decides about AI, so the provider and the key are not changed on this page.
trail-ai-about = AI Center
trail-ai-back = Back to the AI Center
trail-ai-select-capture = Profile of elzevir.toml chosen
trail-ai-connect = Provider chosen: { $name }
trail-ai-models = Models chosen: { $name }
trail-ai-tested = Model tested: { $name }
trail-ai-functions-none = Every function turned off
trail-ai-functions-photos = Functions on: reading photographs
trail-ai-functions-photos-suggestions = Functions on: reading photographs and cataloging suggestions
trail-ai-functions-conversation = Functions on: conversation
trail-ai-functions-conversation-photos = Functions on: conversation and reading photographs
trail-ai-functions-conversation-photos-suggestions = Functions on: conversation, reading photographs and cataloging suggestions
trail-ai-own-keys = { $state ->
    [on] Keys of each person accepted
   *[off] Keys of each person no longer accepted
}
trail-ai-patrons = { $state ->
    [on] Questions about patrons accepted
   *[off] Questions about patrons no longer accepted
}
trail-ai-own-key-saved = Saved a key of their own: { $name }
trail-ai-own-model = Chose the model of their own key: { $name }
trail-ai-own-tested = Tested the model of their own key: { $name }
trail-ai-own-key-removed = Deleted their own key
trail-ai-limits = Daily limits changed
trail-ai-turn-on = AI turned on
trail-ai-turn-off = AI turned off
trail-ai-key-saved = Access key saved
trail-ai-key-removed = Access key deleted and AI turned off

tool-catalog-settings = Catalog settings
catalog-settings-title = Catalog settings
catalog-settings-intro = How the catalog works for every staff member. Each change applies to the next save.
catalog-settings-barcode = Automatic barcodes
catalog-settings-barcode-hint = A new Item saved with an empty barcode gets one in this format. A typed barcode is always kept.
catalog-settings-from-file = The format now comes from elzevir.toml ({ $format }). Saving here replaces it.
barcode-format-off = Off
barcode-format-off-hint = Staff type each barcode, as Koha does by default.
barcode-format-incremental = Incremental
barcode-format-incremental-hint = The highest barcode made of digits, plus one: 1, 2, 3.
barcode-format-annual = Annual
barcode-format-annual-hint = The year, a hyphen and a number that starts again each year: 2026-0001.
barcode-format-branch = Branch, year and month
barcode-format-branch-hint = The home branch's barcode prefix, the year and month, and a number shared by the branches that starts again each month: CENTRO26120001.
barcode-format-ean13 = EAN-13
barcode-format-ean13-hint = Thirteen digits, the last one a check digit, counting on from the highest valid one.
catalog-settings-next = Next barcode: { $barcode }
catalog-settings-next-branch = Next barcode, for { $branch }: { $barcode }
catalog-settings-next-none = No barcode is made.
catalog-settings-next-no-prefix = No branch has a barcode prefix yet, so this format cannot make a barcode.
catalog-settings-to-branches = Give a branch a barcode prefix
catalog-settings-next-exhausted = No EAN-13 barcode is left after the highest one.
catalog-settings-next-all-taken = Every barcode tried after the next one is taken.
catalog-settings-save = Save
catalog-settings-saved = Catalog settings saved.
catalog-settings-error-stale = Someone changed the catalog settings meanwhile. Review them and save again.
catalog-settings-error-format = Choose one of the formats.

# The modules (docs/specs/operations/modules.md, items 21 to 26).
modules-title = Modules
modules-intro = A module is a part of the system that a library may not want. Switched off, it leaves every menu, page and address, as if it had never been here. Nothing is deleted: switched on again, it shows what it had.
modules-back = Back to the modules
modules-is-on = On
modules-is-off = Off
modules-never-changed = As every library starts.
modules-chosen = Chosen by the library.
modules-ask-off = Switch off…
modules-ask-on = Switch on…
modules-do-off = Switch off: { $module }
modules-do-on = Switch on: { $module }
modules-cancel = Cancel
modules-heading-off = Before switching off
modules-heading-on = Before switching on
modules-kept = Nothing is deleted. Backups, and the rules about how long data is kept, go on as before.
modules-switched-off = The module “{ $module }” is off.
modules-switched-on = The module “{ $module }” is on.
modules-error-stale = Someone switched this module after you opened the page. Read how it is now and decide again.
modules-error-already-on = This module was already on.
modules-error-already-off = This module was already off.
trail-modules-off = Module “{ $module }” switched off
trail-modules-on = Module “{ $module }” switched on
module-repository = Digital repository
module-repository-about = The files the library keeps or publishes, such as theses, photographs and documents.
module-repository-off = { $published ->
        [0] No published deposit leaves the portal.
        [one] 1 published deposit leaves the portal, with its files, and its address stops answering.
       *[other] { $published } published deposits leave the portal, with their files, and their addresses stop answering.
    }
module-repository-on = { $published ->
        [0] There is no published deposit to show in the portal.
        [one] 1 published deposit comes back to the portal, with its files, at the address it had.
       *[other] { $published } published deposits come back to the portal, with their files, at the addresses they had.
    }
module-repository-holds = In all, the repository keeps { $drafts ->
        [one] 1 draft
       *[other] { $drafts } drafts
    } and { $files ->
        [one] 1 file
       *[other] { $files } files
    }.
module-repository-records-off = { $records ->
        [one] 1 record leaves the portal too, because the public has nothing else to use in it.
       *[other] { $records } records leave the portal too, because the public has nothing else to use in them.
    }
module-repository-records-on = { $records ->
        [one] 1 record comes back to the portal with its deposit.
       *[other] { $records } records come back to the portal with their deposits.
    }

# The sets offered for harvest (docs/specs/opac/oai-pmh.md, item 11i).
harvest-sets-title = Harvest by other catalogs
harvest-sets-hint = A set is a part of the catalog that another library or a portal can copy on its own, such as a digital collection. Each one follows a search of the OPAC: what enters or leaves the search enters or leaves the set. What the public does not see is in no set.
harvest-sets-address = Other catalogs harvest from this address:
harvest-sets-off = Nobody can harvest now: the harvest server is off in the server's configuration (the [oai] section of elzevir.toml). The sets are kept and start to be offered when it is turned on.
harvest-sets-total = { $count ->
        [0] No set yet. Without sets, only the whole catalog is offered.
        [one] { $count } set
       *[other] { $count } sets
    }
harvest-sets-new = New set
harvest-sets-one = Set { $name }
harvest-sets-back = Back to the sets
harvest-sets-name = Name
harvest-sets-spec = Code of the set (setSpec)
harvest-sets-spec-hint = The other catalogs ask for the set by this code. Use letters without accents, digits, hyphen and underscore; a colon puts one set inside another, as in theses:law. Changing it interrupts whoever already harvests the set.
harvest-sets-source = What is in it
harvest-sets-other = Another search, written in the next field
harvest-sets-source-saved = Saved searches
harvest-sets-search = Another search of the OPAC
harvest-sets-source-hint = Choose from the list, or leave “Another search” and paste the address of a search made in the OPAC. A saved search that the OPAC cannot make whole is not in the list.
harvest-sets-description = Description (optional)
harvest-sets-description-hint = For whoever harvests: what the set has and for whom it is.
harvest-sets-now = Records now
harvest-sets-count = { $count ->
        [0] No record
        [one] { $count } record
       *[other] { $count } records
    }
harvest-sets-stopped = The OPAC no longer makes this search whole, so the set stopped following the catalog. Open it and choose again.
harvest-sets-preview = See how many records
harvest-sets-previewed = { $count ->
        [0] Not saved yet. No record would be in this set now.
        [one] Not saved yet. { $count } record would be in this set now.
       *[other] Not saved yet. { $count } records would be in this set now.
    }
harvest-sets-see = See them in the OPAC
harvest-sets-saved = Set saved. The next harvest already has it.
harvest-sets-deleted = Set deleted. Its records stay in the catalog.
harvest-sets-delete = Delete this set
harvest-sets-delete-warning = The other catalogs can no longer ask for this set, and the protocol has no way to tell them. No record is deleted from the catalog.
harvest-sets-delete-confirm = Delete the set
harvest-sets-error-spec = Nothing was saved: the code has 1 to { $limit } characters, only letters without accents, digits and - _ . ! ~ * ' ( ), with a colon between levels.
harvest-sets-error-taken = Nothing was saved: another set already has the code { $spec }. Choose another.
harvest-sets-error-name = Nothing was saved: the name has 1 to { $limit } characters.
harvest-sets-error-description = Nothing was saved: the description has { $given } characters, and the most is { $limit }.
harvest-sets-error-empty = Nothing was saved: say what is in the set. Choose from the list, or write another search.
harvest-sets-error-search = Nothing was saved: the OPAC would not make this search whole, or it finds the entire catalog, so the set would have more than you chose. Choose from the list, or make the search in the OPAC and paste its address.
harvest-sets-error-many = Nothing was saved: the library already has { $limit } sets, the most it keeps. Delete one first.
harvest-sets-error-gone = Nothing was saved: someone deleted this set meanwhile.
harvest-sets-error-stale = Nothing was saved: someone changed this set meanwhile. What you typed is still here; save again to keep yours.
harvest-items-title = Items in the harvest
choice-harvest-items = Send the items with the records that other catalogs harvest?
choice-harvest-items-search = harvest, oai, oai-pmh, items, copies, union catalog, share, 952, include_items, OAI-PMH:ConfFile
harvest-items-no = No: only the description of each title goes out
harvest-items-yes = Yes: also each item the public sees, with barcode, branch, location, call number, situation and public note. Never the staff note, the price or who sold or donated it
harvest-items-records = { $count ->
    [0] No record of the OPAC has items now.
    [one] 1 record of the OPAC has items now.
   *[other] { $count } records of the OPAC have items now.
}
harvest-items-again = When this changes, whoever harvests receives them again. The Dublin Core format never carries items.
harvest-items-saved = Saved. The next harvest already follows it.
harvest-items-error-stale = Nothing was saved: someone changed the catalog settings meanwhile. The choice below is the one in force now; choose again and save.

# What the public does not see by rule (docs/specs/catalog/opac-visibility.md, items 18 to 21).
opac-rules-title = What the public does not see
opac-rules-intro = Items that match any rule marked here leave the OPAC, the API and the search by other libraries. The staff still sees and circulates them.
opac-rules-now-none = No rule hides anything now.
opac-rules-now = The rules saved hide { $copies ->
        [one] { $copies } item
       *[other] { $copies } items
    } now, and { $records ->
        [0] no record leaves the OPAC
        [one] { $records } record leaves the OPAC
       *[other] { $records } records leave the OPAC
    } with them.
opac-rules-preview = Preview, not saved: the rules marked below hide { $copies ->
        [one] { $copies } item
       *[other] { $copies } items
    }, and { $records ->
        [0] no record leaves the OPAC
        [one] { $records } record leaves the OPAC
       *[other] { $records } records leave the OPAC
    } with them.
opac-rules-hide = Hide the items that are
opac-rules-group-status = Lost, damaged or in another situation
opac-rules-group-policy = Of a circulation policy
opac-rules-group-collection = In a collection
opac-rules-group-sublocation = In a shelving location
opac-rules-group-home = Of a home branch
opac-rules-group-holding = Now at a branch
opac-rules-marked = { $count ->
        [one] ({ $count } marked)
       *[other] ({ $count } marked)
    }
opac-rules-copies = { $count ->
        [0] no item
        [one] { $count } item
       *[other] { $count } items
    }
opac-rules-any = { $status }, whatever the reason
opac-rules-one-status = { $status }: { $name }
opac-rules-emptied = When all the items of a record are hidden
opac-rules-emptied-leaves = The record leaves the OPAC too
opac-rules-emptied-stays = The record stays, without items
opac-rules-emptied-default = This is the default, the same as in Koha.
opac-rules-emptied-library = The library chose this.
opac-rules-emptied-hint = A record with a published file or an address to read it online never leaves.
opac-rules-exempt = Patron categories that see these items all the same
opac-rules-exempt-hint = Signed in to the OPAC, patrons of these categories find and place holds on what the rules hide. A record hidden one by one, in its own form, stays hidden from them too.
opac-rules-saved = Rules saved. They are already in force.
opac-rules-error-stale = Nothing was saved: someone changed these rules meanwhile. Your marks are still here; the numbers above are of the rules saved now. Save again to replace them.
opac-rules-error-too-many = Nothing was saved: { $given } rules are marked and the library keeps at most { $limit }. Unmark some and save again.
opac-rules-error-unregistered = Nothing was saved: a branch, shelving location, collection or circulation policy you marked was deleted meanwhile. It is no longer in the list; save again.
opac-rules-error-category = Nothing was saved: a patron category you marked was deleted meanwhile. It is no longer in the list; save again.
opac-rules-error-no-status = Nothing was saved: number 0 of “{ $status }” means an item with nothing wrong. Mark another number.
opac-on-order-title = Items on the way
choice-opac-on-order = Say in the OPAC how many items of a title were ordered and did not come yet?
choice-opac-on-order-search = opac, on order, ordered, on the way, purchase, acquisition, coming, OPACAcquisitionDetails
opac-on-order-no = No: the public sees a title only by the items the library has
opac-on-order-yes = Yes: “On the way”, with how many, in the search and on the record. Never the vendor or the price
opac-on-order-titles = { $count ->
    [0] No title of the OPAC has items on the way now.
    [one] 1 title of the OPAC has items on the way now.
   *[other] { $count } titles of the OPAC have items on the way now.
}
opac-on-order-saved = Saved. It is already in force.
opac-on-order-error-stale = Nothing was saved: someone changed the catalog settings meanwhile. The choice below is the one in force now; choose again and save.
opac-on-the-way = { $count ->
    [one] On the way: 1 item ordered
   *[other] On the way: { $count } items ordered
}

## What waits for the cataloger (docs/specs/catalog/quality-rules.md, section 5).
opac-report-link = Report a mistake
opac-report-title = Report a mistake in this record
opac-report-intro = Is something wrong on this page, such as the author, the title, the subject or the description? Tell the library, and whoever looks after the catalog will check it.
opac-report-label = What is wrong?
opac-report-hint = Up to { $most } characters. Say what is wrong and, if you know, what is right. Do not write personal data, such as phone numbers or documents.
opac-report-named = Tell the library who I am, so that it can ask me about it
opac-report-send = Send
opac-report-sent = Thank you. The library received your message and will check the record.
opac-report-back = Back to the record
opac-report-error-off = Nothing was sent: the library no longer takes these messages here. Ask at the desk.
opac-report-error-record = Nothing was sent: this record is no longer in the catalog.
opac-report-error-short = Nothing was sent: write at least { $least } characters.
opac-report-error-long = Nothing was sent: the text is longer than { $most } characters. Shorten it and send again.
opac-report-error-record-full = Nothing was sent: several people already reported mistakes in this record, and the library has yet to check them. Thank you for telling us.
opac-report-error-too-many = Nothing was sent: too many messages are waiting for the library. Try again in a few days, or tell someone at the desk.
record-reports-title = Mistakes reported by the public
record-reports-intro = What visitors and patrons said is wrong in a record, the oldest first. Open the record, correct what has to be corrected, and mark the line as solved. A solved line is deleted after 180 days.
record-reports-off = Nobody can report a mistake now: the choice is off.
record-reports-choice = Change who can report
record-reports-total = { $count ->
        [0] No mistake waiting
        [one] 1 mistake waiting
       *[other] { $count } mistakes waiting
    }
record-reports-total-all = { $count ->
        [0] No mistake reported
        [one] 1 mistake reported, counting the solved ones
       *[other] { $count } mistakes reported, counting the solved ones
    }
record-reports-show-all = Show the solved ones too
record-reports-show-waiting = Show only those waiting
record-reports-record = Record
record-reports-text = What the person wrote
record-reports-sent = Sent on
record-reports-action = Action
record-reports-named = Sent by a patron who said who they are. Whoever works with patrons can see who.
record-reports-named-open = Open the record of the patron who sent it
record-reports-solved-on = Solved on { $day }
record-reports-solve = Solved
record-reports-solve-of = Solved: { $title }
record-reports-reopen = Reopen
record-reports-reopen-of = Reopen: { $title }
record-reports-solved-done = Marked as solved.
record-reports-reopened-done = It waits on the list again.
record-reports-gone = Nothing changed: this line was no longer as you saw it. Someone marked it before you, or the record was deleted.
record-reports-pages = Pages of the mistakes reported
choice-record-reports = Who can report a mistake in a record of the OPAC?
choice-record-reports-search = opac, portal, mistake, error, wrong, report, correction, record, concern, OpacCatalogConcerns
record-reports-option-nobody = Nobody: the OPAC does not offer it
record-reports-option-patrons = Patrons signed in to their account
record-reports-option-anyone = Anyone who reads the record, without signing in. A hidden field and limits keep programs out
record-reports-value-nobody = nobody
record-reports-value-patrons = patrons signed in
record-reports-value-anyone = anyone
hub-pending-record-reports = { $count ->
        [one] 1 mistake reported by the public
       *[other] { $count } mistakes reported by the public
    }
to-catalog-title = Titles received to catalog
to-catalog-intro = The first copy of each of these titles came on an order, as a gift or in an exchange, and its record may still be as short as it was written then. A title leaves by itself when its record has everything the library expects, or when you say its cataloging is done.
to-catalog-total = { $count ->
        [0] No title waits for cataloging.
        [one] 1 title waits for cataloging.
       *[other] { $count } titles wait for cataloging.
    }
to-catalog-what = Title
to-catalog-received = Received on
to-catalog-missing = Still missing
to-catalog-finish = Cataloging done
to-catalog-finish-of = Cataloging done: { $title }
to-catalog-done = Off the list: { $title }.
to-catalog-done-untitled = The title is off the list.
to-catalog-gone = Nothing changed: this title was no longer on the list. Someone finished it, its record became complete, or its arrival was undone.
to-catalog-pages = Pages of the titles received
desk-record-heading = Minimal record at the desk
desk-record-intro = For a book of the library that nobody has cataloged. The record is born hidden from the public and waits for the cataloger, and the book can be lent at once.
desk-record-barcode = Barcode
desk-record-title = Title
desk-record-author = Author (optional)
desk-record-isbn = ISBN (optional)
desk-record-policy = Circulation policy
desk-record-branch = The Item is created at { $branch }, the branch where you are working.
desk-record-create = Create the record
desk-record-create-anyway = Create anyway
desk-record-no-branch = An Item needs a branch, and there is none where you may work. Whoever catalogs creates branches in Registers; whoever manages the staff accounts says where each account works.
desk-record-findings = Check before creating
desk-record-open = Open the record
desk-record-found-isbn-barcode = The code { $code } is the ISBN printed on the book, the same on every copy of the edition. Read the library's label instead, if there is one.
desk-record-found-alike = The collection already has the barcode { $barcode }, on “{ $title }”. It may be this same book, with a worn label.
desk-record-found-same-isbn = “{ $title }” already has this ISBN. This may be one more copy of it, which whoever catalogs adds to that record.
desk-record-taken = Nothing was created: the barcode { $barcode } is already on “{ $title }”.
desk-record-created = Created: “{ $title }”, barcode { $barcode }. It can be lent now.
desk-record-created-patron = “{ $title }” has a minimal record now, with the barcode { $barcode }. The public does not see it, and it waits for the cataloger.
desk-record-list = See the ones that wait for review
desk-record-offer = The book is the library's and nobody has cataloged it?
desk-record-offer-hint = Write a minimal record and lend it now. It is born hidden from the public and waits for the cataloger.
desk-record-offer-ask = If the book is the library's and nobody has cataloged it, someone with the permission “Create a minimal record at the desk” registers it, and then it can be lent.
desk-record-create-lend = Create and lend
desk-record-create-anyway-lend = Create anyway and lend
desk-record-error-barcode-empty = Read or type the barcode of the label.
desk-record-error-barcode = A barcode has at most 64 characters and no space in the middle.
desk-record-error-policy = Choose the circulation policy.
desk-records-title = Minimal records to review
desk-records-intro = The desk created these records to lend a book that was not cataloged. The public does not see them. Complete each one in the catalog, and then say here whether the public may see it.
desk-records-total = { $count ->
        [one] 1 record waits for review
       *[other] { $count } records wait for review
    }
desk-records-since = Created on
desk-records-by = Created by
desk-records-review = Review
desk-records-show = Reviewed: show in the OPAC
desk-records-show-of = Reviewed, show in the OPAC: { $title }
desk-records-keep = Reviewed: keep hidden
desk-records-keep-of = Reviewed, keep hidden: { $title }
desk-records-done = Off the list: { $title }.
desk-records-done-untitled = The record is off the list.
desk-records-gone = Nothing changed: this record was no longer on the list. Someone reviewed it, or it went to the bin.
desk-records-pages = Pages of the minimal records

## Default values of a new record (docs/specs/catalog/record-creation.md, items 37 to 46).
defaults-title = Default values of a new record
defaults-intro = What a new record starts with, one set for each content type. Each value comes marked in the form until who catalogs confirms or changes it. Stored records never change.
defaults-open-catalog = To add or change a set, open a new record in the catalog, fill in what repeats and choose “Keep as default values”.
defaults-none = No default values yet: a new record starts as a printed book.
defaults-remove = Remove
defaults-remove-of = Remove the default values of { $content }
defaults-removed = Default values removed: { $content }.
defaults-stale = Nothing was removed: someone changed these values meanwhile. The page shows them as they are now.
defaults-yes = yes
defaults-start = Start with
defaults-keep = Keep as default values
defaults-replace = Replace the default values
defaults-kept = Kept as the default values of { $content }. Titles, identifiers and links to other records were left out. This record was not created yet.
defaults-replace-ask = { $content } already has default values. Nothing was kept yet: press again to replace them.
defaults-error-content = Choose one content type: the default values are kept for it.
trail-defaults-kept = kept the default values of { $content }
trail-defaults-removed = removed the default values of { $content }
edit-default = default value

## What the library expects of a record (docs/specs/catalog/quality-rules.md).
quality-rules-title = What the library expects of a record
quality-rules-intro = Mark what every record should have. A record without one of the marked properties counts as incomplete. This hides no field, stops nobody from saving a record and changes nothing for the public.
quality-rules-now-none = Nothing is expected of a record yet.
quality-rules-now = { $count ->
        [0] No record is incomplete now.
        [one] { $count } record is incomplete now.
       *[other] { $count } records are incomplete now.
    }
quality-rules-measuring = The catalog is still being read for a rule saved a moment ago, so the counts may still grow.
quality-rules-preview = Preview, not saved: with the marks below, { $count ->
        [0] no record of { $total } is incomplete.
        [one] { $count } record of { $total } is incomplete.
       *[other] { $count } records of { $total } are incomplete.
    }
quality-rules-of-work = Of the Work
quality-rules-of-instance = Of the Instance
quality-rules-of-item = Of every item
quality-rules-marked = { $count ->
        [one] ({ $count } marked)
       *[other] ({ $count } marked)
    }
quality-rules-missing = { $count ->
        [0] no record lacks it
        [one] { $count } record lacks it
       *[other] { $count } records lack it
    }
quality-rules-saved = Rules saved. They are in force now.
quality-suggested-title = From your Koha
quality-suggested-koha = The cataloging frameworks of your Koha required these properties, and nothing asks for them here yet. None counts until you save it.
quality-suggested-group = { $entity }: { $names }
quality-suggested-mark = Mark them below and see the preview
quality-suggested-without = No rule here asks for the same as these fields, also required there: { $fields }.
quality-rules-error-stale = Nothing was saved: someone changed these rules meanwhile. What you marked is still here; the counts above are of the rules saved now. Save again to replace them.
quality-mark = { $count ->
        [one] { $count } missing
       *[other] { $count } missing
    }
quality-field = The library expects a value here
quality-filter = To fill in
quality-filter-any = Any expected property
quality-filter-measuring = The catalog is still being read for a new rule: this list may still grow.

## The library's appearance (docs/specs/interface/appearance.md).
tool-appearance = Appearance
appearance-title = Appearance
appearance-intro = The library's name, logo, color and background, as patrons see them on the OPAC.
appearance-preview = How the OPAC bar looks
appearance-sample-link = A link
appearance-name = Library name
appearance-name-hint = Shown in the OPAC and staff bars and in the browser tab. Leave it empty to show “Elzevir”.
appearance-accent = OPAC color
appearance-accent-hint = Every color was checked for reading in the light and dark themes.
appearance-accent-teal = Teal
appearance-accent-blue = Blue
appearance-accent-indigo = Indigo
appearance-accent-violet = Violet
appearance-accent-rose = Rose
appearance-accent-orange = Orange
appearance-accent-amber = Amber
appearance-accent-green = Green
appearance-accent-graphite = Graphite
appearance-save = Save
appearance-saved = Appearance saved.
appearance-logo = Logo
appearance-logo-current = Current logo
appearance-logo-none = No logo yet: the bars show the name.
appearance-logo-send = Send logo
appearance-logo-hint = PNG, JPEG, GIF or WebP up to 1 MiB, shown at most 40 pixels high. Without an icon of its own, the browser tab shows it too.
appearance-logo-remove = Delete logo
appearance-logo-saved = Logo saved.
appearance-logo-removed = Logo deleted.
appearance-error-name-long = The name has more than 80 characters.
appearance-error-name-control = The name must fit on one line.
appearance-error-accent = Pick a color from the list.
appearance-error-stale = Someone changed the appearance meanwhile. Review it and save again.
appearance-error-logo-big = The logo is larger than 1 MiB.
appearance-error-logo-kind = The logo must be a PNG, JPEG, GIF or WebP image.
appearance-error-images-full = The library already keeps 10,000 images.
appearance-icon = Browser icon
appearance-icon-current = Current browser icon
appearance-icon-none = No icon yet: the browser tab shows Elzevir's.
appearance-icon-logo = No icon yet: the browser tab shows the logo.
appearance-icon-send = Send icon
appearance-icon-hint = The small picture in the browser tab, on the OPAC and the staff pages. PNG, JPEG, GIF or WebP up to 5 MiB; a square drawing with few details reads best. It is made smaller by itself.
appearance-icon-remove = Delete icon
appearance-icon-saved = Browser icon saved.
appearance-icon-removed = Browser icon deleted.
appearance-background = OPAC background
appearance-background-intro = The drawings take the OPAC color. The text of the pages stays on a plain sheet, so it reads well over any of them.
appearance-background-dots = Dots
appearance-background-plain = Plain
appearance-background-waves = Waves
appearance-background-shelf = Bookshelf
appearance-background-reading = Reading
appearance-background-letters = Letters
appearance-background-leaves = Leaves
appearance-background-stars = Constellations
appearance-background-hills = Mountains
appearance-background-tiles = Tiles
appearance-background-contours = Contour lines
appearance-background-aurora = Aurora
appearance-background-confetti = Confetti
appearance-background-image = Your image
appearance-background-save = Save background
appearance-background-saved = Background saved.
appearance-background-own = Your own background
appearance-background-send = Send background
appearance-background-hint = A PNG, JPEG, GIF or WebP picture up to 12 MiB, with at least 600 pixels on its shorter side. A photo from a phone works: it is made smaller by itself, and the place where it was taken is not published.
appearance-background-remove = Delete background image
appearance-languages = OPAC languages
appearance-languages-intro = Whoever visits the OPAC reads it in their own language, among those you offer here. The staff pages stay in the language of this installation.
appearance-languages-first = Main language
appearance-languages-first-hint = Shown to whoever asks for none of the languages offered, and to search engines.
appearance-languages-offered = Languages offered
appearance-languages-offered-hint = The main language is always offered. With two or more, each visitor starts in the language their browser prefers. News, pages and site areas show their main text until somebody writes the text of the other language.
appearance-languages-place = Where visitors change the language
appearance-languages-place-hint = Shown only when there are two or more languages. The browser remembers the choice for a year.
appearance-languages-place-both = In the bar and at the foot of the page
appearance-languages-place-top = In the bar
appearance-languages-place-footer = At the foot of the page
appearance-languages-place-hidden = Nowhere: only the browser decides
appearance-languages-save = Save languages
appearance-languages-saved = OPAC languages saved.
appearance-languages-error = Choose languages from the list.
appearance-languages-error-place = Choose one of the places of the list.
appearance-forms = Dates, times and amounts
appearance-forms-intro = How the OPAC, the staff pages, the notices and the printed slips write them, in every language.
appearance-forms-date = Date
appearance-forms-time = Time
appearance-forms-amount = Amount
appearance-forms-language = As the language of the page does: { $example }
appearance-forms-hint = The mark before the cents is also the one the staff type amounts with. Fields where a date is picked follow the browser, and files to download keep the form programs read.
appearance-forms-save = Save dates, times and amounts
appearance-forms-saved = Dates, times and amounts saved.
appearance-forms-error = Choose one of the forms of the list.
appearance-discovery = Search engines
appearance-discovery-intro = How people who do not know the library find it, and its books, in Google, Bing and other search engines.
appearance-discovery-engines = Let search engines show the OPAC
appearance-discovery-engines-hint = They receive the list of the records everyone sees. Hidden records, the staff pages and patron accounts are never on it. When this is off, each page asks search engines to leave it out, which can take them some weeks.
appearance-discovery-description = The library in a sentence or two
appearance-discovery-description-hint = Up to 300 characters; search engines usually show the first 160. It appears under the name of the library in the results and in the preview of a shared link.
appearance-discovery-save = Save search engines
appearance-discovery-saved = Search engine settings saved.
appearance-discovery-error = The description is longer than 300 characters. Shorten it and save again.
opac-opensearch-description = Search the catalog of { $name }
appearance-background-image-saved = Background image saved and in use.
appearance-background-image-removed = Background image deleted. The drawing chosen before is in use.
appearance-error-background = Choose a background from the list.
appearance-error-background-none = The library keeps no background image. Send one or choose a drawing.
appearance-error-background-big = The background is larger than 12 MiB. Send a smaller picture.
appearance-error-background-small = The background has { $width } × { $height } pixels, and the shorter side needs at least 600. Send a larger picture.
appearance-error-icon-big = The icon is larger than 5 MiB. Send a smaller picture.
appearance-error-icon-small = The icon has { $width } × { $height } pixels, and the longer side needs at least 16. Send a larger picture.
appearance-error-picture-kind = The file must be a PNG, JPEG, GIF or WebP image.
appearance-error-picture-damaged = The image is damaged and cannot be read. Save it again or send another.
appearance-error-picture-pixels = The image has { $width } × { $height } pixels. The most is 10,000 on a side and 40 million in all. Send a smaller picture.
appearance-carousel = Home carousel
appearance-carousel-intro = Covers of new titles or of a published list on the OPAC home. Only titles shown on the OPAC, with a cover from a source and a copy that is not lost or withdrawn, appear.
appearance-carousel-model = Model
appearance-carousel-model-strip = Strip
appearance-carousel-model-coverflow = Coverflow
appearance-carousel-model-spotlight = Spotlight
appearance-carousel-source = Titles from
appearance-carousel-new-titles = New titles
appearance-carousel-count = How many titles
appearance-carousel-count-hint = From 4 to 24.
appearance-carousel-moves = Turns by itself
appearance-carousel-moves-hint = Every 5 seconds, with a Pause button; never for patrons who ask for reduced motion.
appearance-carousel-save = Save carousel
appearance-carousel-saved = Carousel saved.
appearance-carousel-titles = { $count ->
    [one] The carousel shows 1 title now.
   *[other] The carousel shows { $count } titles now.
}
appearance-carousel-covers = Covers in the catalog now: Open Library { $open_library }, Google Books { $google }, Amazon { $amazon }, Internet Archive { $internet_archive }, sent by the library { $local }. Without a cover: { $without }.
appearance-carousel-covers-off = Turned off in elzevir.toml, so the server does not ask: { $sources }.
appearance-carousel-covers-hidden = { $count ->
    [one] 1 of the covers counted comes from a source that is off and does not show to patrons.
   *[other] { $count } of the covers counted come from a source that is off and do not show to patrons.
}
appearance-carousel-covers-search = The server looks for the missing ones every hour while it is on.
appearance-carousel-too-few = With fewer than 4 titles, the home shows the text strip of new titles in place of the carousel.
appearance-carousel-list-gone = The chosen list is no longer published, so the carousel shows new titles.
appearance-carousel-error-list = Choose a published library list or the new titles.
appearance-carousel-error-model = Choose one of the models.
appearance-carousel-error-count = The carousel shows from 4 to 24 titles.

detail-add = + Detail
detail-add-inner = Add a detail to this resource
detail-remove = Remove this line and the ones under it
detail-pick = Choose a property…
detail-pick-anywhere = Of any resource
detail-link-example = https://…
detail-name-example = Name or https://…
detail-open-link = Open the link

## Covers (docs/specs/catalog/covers.md)
covers-menu = Covers
covers-title = Covers
covers-back = Back to the record
covers-none = This record has no cover yet.
covers-alt = Cover of { $title }
covers-main = Main cover
covers-make-main = Make main
covers-remove = Delete
covers-file = Image of the cover
covers-hint = PNG, JPEG, GIF or WebP, up to 5 MB and 10,000 pixels on a side. The cover is kept at up to 600 × 800 pixels, without the photo's metadata.
covers-add-first = Add as the main cover
covers-add = Add cover
covers-full = This record has 10 covers, the most it can have. Delete one to add another.
covers-name-open-library = Open Library
covers-name-google = Google Books
covers-name-amazon = Amazon
covers-name-internet-archive = Internet Archive
covers-source-local = Sent by the library
covers-source-open-library = Open Library, cover { $number }
covers-source-internet-archive = Internet Archive, item { $identifier }
covers-source-google = Google Books: the patron's browser loads this address
covers-source-amazon = Amazon: the patron's browser loads this address
covers-size = { $width } × { $height } pixels
covers-added = Cover added.
covers-removed = Cover deleted.
covers-made-main = Main cover changed.
covers-error-too-big = The image is larger than 5 MB.
covers-error-kind = The file is not a PNG, JPEG, GIF or WebP image.
covers-error-damaged = The image is damaged and cannot be read.
covers-error-pixels = The image has { $width } × { $height } pixels: at most 10,000 on a side and 40 million in all.
covers-look = Look for covers
covers-look-title = Look for covers
covers-look-back = Back to the covers
covers-look-hint = Pictures found at Open Library and the Internet Archive by title and author, those of the same publisher and year first. Choose the one of this edition.
covers-look-none = No picture was found for this title and author.
covers-look-failed = The sources could not be reached. Try again later.
covers-look-choose = Use this cover
covers-look-gone = The chosen picture could not be fetched or is not a usable image.
covers-look-from-open-library = Open Library
covers-look-from-internet-archive = Internet Archive

## Serial frequencies (docs/specs/serials/frequencies-and-patterns.md).
tool-subscriptions = Serial subscriptions
subscriptions-title = Subscriptions
subscriptions-intro = The serials the library receives. Each subscription predicts its next issue from its frequency and numbering.
subscriptions-states = Subscriptions by state
subscriptions-tab-open = Open
subscriptions-tab-expired = Expired
subscriptions-tab-closed = Closed
subscriptions-tab-all = All
subscriptions-search = Search subscriptions
subscriptions-search-hint = Title, ISSN or call number, in any order.
subscriptions-branch = Library
subscriptions-branch-any = Every library
subscriptions-vendor = Vendor
subscriptions-vendor-any = Every vendor
subscriptions-filter = Search
subscriptions-search-clear = Clear the search
subscriptions-total = { $count ->
    [one] { $count } subscription
   *[other] { $count } subscriptions
}
subscriptions-none = No subscription here yet.
subscriptions-none-search = No subscription matches “{ $search }”.
subscriptions-field-title = Title
subscriptions-field-branch = Library and call number
subscriptions-field-frequency = Frequency
subscriptions-field-expected = Next issue
subscriptions-field-end = Ends on
subscriptions-field-state = State
subscriptions-no-expected = No expected issue
subscriptions-no-end = No end date
subscriptions-no-date = No date
subscriptions-state-open = Open
subscriptions-state-expired = Expired
subscriptions-state-closed = Closed
subscriptions-pages = Pages of subscriptions
subscriptions-previous = Previous page
subscriptions-next = Next page
subscription-page-edit = Edit
subscription-delete = Delete this subscription
subscription-delete-warning = Deleting cannot be undone. Its expected issue goes with it. A subscription whose issues were already received cannot be deleted: close it instead.
subscription-delete-confirm = Delete for good
subscription-deleted = Subscription deleted.
subscription-renew = Renew
subscription-close = Close the subscription
subscription-reopen = Reopen the subscription
subscription-done-renewed = Subscription renewed.
subscription-done-closed = Subscription closed. Its expected issue stopped.
subscription-done-reopened = Subscription reopened.
subscription-expiry-soon = This subscription is about to expire: it ends on { $date }.
subscription-expiry-soon-undated = This subscription is about to expire: its next issue reaches its length.
subscription-expiry-expired = This subscription has expired: it ended on { $date }.
subscription-expiry-expired-undated = This subscription has expired: more issues than its length came out.
subscription-renew-title = Renew { $title }
subscription-renew-current = Now it starts on { $start }, lasts { $length } and ends on { $end }.
subscription-renew-start = New start date
subscription-renew-end = End date
subscription-renew-end-hint = An irregular frequency predicts no dates: type the end date, or give the length in issues.
subscription-renew-new-end = The renewal ends on { $date }.
subscription-renew-no-new-end = Type the start date and the length to see when the renewal ends.
subscription-renew-recompute = Show the end date again
subscription-renew-suggestion = Purchase suggestion
subscription-renew-suggestion-hint = Renewing adds a purchase suggestion for the library, with this record.
subscription-renew-note = Note for whoever handles the suggestion
expiry-title = Expiring subscriptions
expiry-intro = Open subscriptions that end before the date you choose, in title order. Renew them one by one, or tick several and renew them together: each starts again on its end date and keeps its own length.
expiry-before = Expiring before
expiry-before-error = Choose a date.
expiry-expired-too = Also show expired
expiry-show = Show
expiry-choose = Choose a date to see the subscriptions that end before it.
expiry-none = No open subscription ends before this date.
expiry-more = Showing the first { $shown }. Choose an earlier date or a branch to see the others.
expiry-tick-column = Select
expiry-tick = Select { $title }
expiry-public-note = OPAC note
expiry-staff-note = Staff note
expiry-renew-selected = Renew selected
expiry-skipped-line = { $title }: { $reason }
expiry-skipped-closed = it is closed.
expiry-skipped-no-end = it has no end date to start again on.
expiry-skipped-no-length = it has no length to keep. Renew it on its own form.
expiry-skipped-irregular = its frequency is irregular, so its end date must be typed. Renew it on its own form.
subscription-batches-title = Changes to many subscriptions
subscription-batches-hint = Each change to many subscriptions at once has a number. Open one to see which subscriptions changed, or to undo it as a whole.
subscription-batches-found = { $count ->
    [0] No batch yet
    [one] { $count } batch
   *[other] { $count } batches
}
subscription-batch-change-these = Change or renew these subscriptions…
subscription-batch-number = Batch
subscription-batch-change = Change
subscription-batch-made = Made on
subscription-batch-state = Result
subscription-batch-title = Batch { $batch }
subscription-batch-changed = { $count ->
    [one] { $count } subscription changed
   *[other] { $count } subscriptions changed
}
subscription-batch-undone = { $changed }; undone on { $about }
subscription-batch-change-renew = Renewal
subscription-batch-change-vendor = Vendor: { $vendor }
subscription-batch-change-place = Where new items go: { $place }
subscription-batch-vendor-gone = deleted vendor
subscription-batch-no-vendor = No vendor
subscription-batch-place-gone = (deleted)
subscription-batch-term = { $start } to { $end }
subscription-batch-term-open = From { $start }, without an end date
subscription-batch-new-title = Change many subscriptions
subscription-batch-new-hint = Choose what to change, see what would change, and only then confirm. A change of many subscriptions can be undone as a whole.
subscription-batch-what = What to change
subscription-batch-what-hint = A batch changes one thing. Mark which, and fill in the field beside it; the other fields do not count.
subscription-batch-renew = Renew
subscription-batch-renew-hint = Each one starts again on its end date and keeps its own length.
subscription-batch-vendor = Vendor
subscription-batch-new-vendor = New vendor
subscription-batch-place = Where new items go
subscription-batch-new-branch = Library
subscription-batch-new-sublocation = Shelving place
subscription-batch-new-collection = Collection
subscription-batch-place-hint = The shelving place and the collection are optional, and must be of the chosen library. Left empty, a subscription already in that library keeps its own.
subscription-batch-choose = Choose
subscription-batch-see = See what will change
subscription-batch-which = { $count ->
    [one] Which subscription ({ $count })
   *[other] Which subscriptions ({ $count })
}
subscription-batch-preview = What will change
subscription-batch-changing = { $count ->
    [0] No subscription will change
    [one] { $count } subscription will change
   *[other] { $count } subscriptions will change
}
subscription-batch-right = { $count ->
    [one] { $count } is already like this
   *[other] { $count } are already like this
}
subscription-batch-left = { $count ->
    [one] { $count } will be left as it is, listed below with the reason
   *[other] { $count } will be left as they are, listed below with the reason
}
subscription-batch-left-title = These will be left as they are:
subscription-batch-do = { $count ->
    [one] Change { $count } subscription
   *[other] Change { $count } subscriptions
}
subscription-batch-do-renew = { $count ->
    [one] Renew { $count } subscription
   *[other] Renew { $count } subscriptions
}
subscription-batch-before = Before
subscription-batch-after = After
subscription-batch-now = (now: { $value })
subscription-batch-given-back = (given back the value before)
subscription-batch-moved = Nothing was changed: someone edited one of these subscriptions after the preview. This is the preview as it is now; check it and confirm again.
subscription-batch-moved-again = Nothing was changed: someone edited one of these subscriptions at the same moment. Ask to see what will change again.
subscription-batch-done = Done. If something is wrong, this batch can be undone below.
subscription-batch-undone-now = The batch was undone.
subscription-batch-changed-since = { $count ->
    [one] { $count } subscription changed again since; undoing leaves it as it is now.
   *[other] { $count } subscriptions changed again since; undoing leaves them as they are now.
}
subscription-batch-kept = { $count ->
    [one] { $count } subscription had changed since, and was left as it was.
   *[other] { $count } subscriptions had changed since, and were left as they were.
}
subscription-batch-undo = Undo this batch…
subscription-batch-undo-hint = Each subscription gets back what it had before. The purchase suggestions a renewal added leave too, while nobody has decided on them.
subscription-batch-undo-do = { $count ->
    [one] Undo it in { $count } subscription
   *[other] Undo it in { $count } subscriptions
}
subscription-batch-none-left = No subscription of this batch is left to show: they were deleted since.
subscription-batch-none-found = The search found no subscription to change.
subscription-batch-none-picked = No subscription is ticked. Tick at least one.
subscription-batch-no-change = Mark what to change.
subscription-batch-too-many = There are { $count } subscriptions here, and a batch takes at most { $limit }. Narrow the search by library, vendor or title.
subscription-batch-size = A batch takes from 1 to 500 subscriptions.
subscription-batch-nothing = None of these subscriptions would change.
subscription-batch-unknown = There is no such batch of subscriptions.
subscription-batch-undone-before = This batch was already undone.
subscription-batch-later = Or leave it for a day
subscription-batch-later-hint = The change is made on that day, without anybody here, in the name of who leaves it. A subscription whose value changes until then is left out, and the batch says which.
subscription-batch-day = Day
subscription-batch-plan = Leave for this day
subscription-batch-bad-day = Nothing was left for later: the day has to be after today and within a year. Choose another day.
subscription-batch-not-waiting = This batch does not wait any more: it was made or called off.
subscription-batch-waiting = Waits for { $day }: { $waiting }
subscription-batch-waiting-count = { $count ->
    [one] 1 subscription
   *[other] { $count } subscriptions
}
subscription-batch-waiting-title = Subscriptions waiting
subscription-batch-planned = Left for { $day }. { $what }
subscription-batch-called-off = Called off on { $about }, before { $day }; nothing changed
subscription-batch-planned-now = Left for later. Until the day, nothing changes, and this batch can be called off here.
subscription-batch-called-off-now = The batch was called off. No subscription changed.
subscription-batch-call-off = Call off this batch
subscription-batch-call-off-hint = Nothing has changed yet. Without the batch, the subscriptions stay as they are.
subscription-batch-gone = Subscription { $number }
subscription-batch-left-changed = it changed after the batch was left for the day
subscription-batch-left-gone = it was deleted before the day
subscription-batch-stopped-permission = Nothing changed: who left the batch no longer has the permission. Someone who has it can make the change again.
subscription-batch-stopped-vendor = Nothing changed: the vendor was deleted or is inactive. Choose another vendor in a new batch.
subscription-batch-stopped-place = Nothing changed: the branch, the shelving place or the collection was deleted. Choose another in a new batch.
subscription-new = New subscription
subscription-edit = Edit subscription
subscription-pick-intro = Which serial will the library receive? Search the catalog by title, ISSN or any words.
subscription-pick-search = Title, ISSN or words
subscription-pick-none = No title matches “{ $search }”. Catalog the serial first, then come back.
subscription-form-back = Back
subscription-form-change-title = Choose another title
subscription-form-step-delivery = 1. Where issues go
subscription-form-step-prediction = 2. Prediction
subscription-form-choose = Choose…
subscription-form-adds-items = Add an item for each issue received
subscription-form-item-policy-hint = New items of received issues start with this policy; you can change it when receiving.
subscription-form-previous-policy-same = Keep the policy it has
subscription-form-previous-policy-hint = When a new issue arrives and the library makes the previous one loanable, its item takes this policy.
subscription-form-no-vendor = No vendor
subscription-form-vendor-hint = The company the library subscribes through. Late issues are claimed from its contacts.
subscription-form-pattern-hint = How issues are numbered. The numbers below follow the pattern saved with the subscription.
subscription-form-counters = The first issue's numbers
subscription-form-counter = Number { $position }
subscription-form-inner = { $every ->
    [one] Issues already counted
   *[other] Issues already counted (it moves every { $every })
}
subscription-form-expected-on = Next issue's date
subscription-form-expected-on-hint = Moving it moves the issue expected now.
subscription-form-length-unit = What the length counts
subscription-form-unit-issues = issues
subscription-form-unit-weeks = weeks
subscription-form-unit-months = months
subscription-form-end = End date
subscription-form-end-hint = Optional with a length; when empty, the length gives it.
subscription-form-grace-hint = Days to wait before an expected issue is late.
subscription-form-step-history = 3. History and latest issues
subscription-form-manual-history = Keep the history by hand
subscription-form-manual-history-hint = Receiving and deleting issues then leave the received and missing lists as typed. An issue added by hand still joins them.
subscription-form-offers-alerts = Patrons may ask to be told of new issues
subscription-form-offers-alerts-hint = Patrons then find a button on the record in the catalog. Turning this off keeps their requests for when it is turned on again.
serial-alert-error-unknown-subscription = This subscription no longer exists.
serial-alert-error-unknown-patron = This patron no longer exists.
serial-alert-error-not-offered = This subscription does not offer alerts of new issues.
serial-alert-error-too-many = You can ask for alerts of at most 500 subscriptions. Stop some before asking for more.
routing-list-error-unknown-subscription = This subscription no longer exists.
routing-list-error-changed = The routing list changed since you opened it. Check it and try again.
routing-list-error-unknown-patron = One of the patrons no longer exists.
routing-list-error-too-many = A routing list holds at most 500 patrons.
routing-list-error-not-on-list = That patron is no longer on the routing list.
routing-list-error-note-too-long = The note may have at most 2,000 characters.
routing-list-title = Routing list for { $title }
routing-list-back = Back to the subscription
routing-list-name = Routing list
routing-list-empty = No one is on this list yet. Add patrons by their card numbers below.
routing-list-position = Position
routing-list-position-of = Position of { $name }
routing-list-patron = Patron
routing-list-home-branch = Home library
routing-list-remove = Remove
routing-list-note = Note printed on every slip
routing-list-note-hint = Up to 2,000 characters. Leave it empty for no note.
routing-list-save = Save
routing-list-delete = Delete the list
routing-list-delete-confirm = Delete every patron and the note of this list?
routing-list-delete-yes = Yes, delete the list
routing-list-add-cards = Card numbers to add
routing-list-add-hint = One per line or separated by spaces. Each patron goes to the end of the list, in the order typed.
routing-list-add = Add to the list
routing-list-added = { $count ->
    [one] { $count } patron was added at the end of the list.
   *[other] { $count } patrons were added at the end of the list.
}
routing-list-already = { $count ->
    [one] { $count } was on the list already.
   *[other] { $count } were on the list already.
}
routing-list-not-found = { $count ->
    [one] { $count } card number found no patron; it is still in the box.
   *[other] { $count } card numbers found no patron; they are still in the box.
}
routing-list-saved = The list was saved.
routing-list-removed = The patron was removed from the list.
routing-list-deleted = The list was deleted.
routing-list-slip-issue = Issue for the slip
routing-list-print-slip = Print slip…
routing-list-no-issue = No issue has arrived or is missing yet, so there is no slip to print.
routing-list-back-to-list = Back to the routing list
routing-slip-title = Title
routing-slip-issue = Issue
routing-slip-name = Name
routing-slip-date-due = Date due
routing-slip-heading = Routing slip for { $title }
routing-list-holds-hint = Printing the slip also places holds on this record in the list's order, picked up at the slip's library, without checking the circulation rules or the patrons' blocks.
routing-slip-holds-done = Holds: { $placed } placed, { $moved } moved to the list's order, { $left } left as they were (held for one item or already set aside).
opac-routing-lists-title = Routing lists
opac-routing-lists-intro = You are on the routing lists of these serial titles. If you wish to make changes, please contact the library.
opac-routing-lists-none = You are currently not listed on any routing lists.
opac-routing-lists-record = Subscription title
patron-routing-lists-title = { $count ->
    [one] On 1 routing list
   *[other] On { $count } routing lists
}
patron-routing-lists-position = Position
subscription-routing-list = Routing list ({ $count })
subscription-routing-create = Create routing list
opac-serial-alert-sign-in = Sign in to be told of new issues
opac-serial-alert-ask = Tell me of new issues
opac-serial-alert-asked = You will be told of new issues.
opac-serial-alert-stop = Stop telling me
opac-serial-alert-ask-title = Alert of new issues
opac-serial-alert-ask-question = Do you want to be told when a new issue of this title arrives? The message goes the way you chose in your message preferences.
opac-serial-alert-confirm = Yes, tell me
opac-serial-alert-cancel = Cancel
opac-serial-alert-back = Go back
opac-serial-alerts-title = Alerts of new issues
opac-serial-alerts-intro = You are told when a new issue of these titles arrives.
opac-serial-alerts-none = You have not asked to be told of new issues. Ask on the page of a title with a subscription.
opac-serial-alerts-record = Title
opac-serial-alerts-asked-on = Asked on
subscription-alerts-title = Alerts of new issues
subscription-alerts-count = { $count ->
    [0] No patron asked to be told of new issues.
    [one] 1 patron asked to be told of new issues.
   *[other] { $count } patrons asked to be told of new issues.
}
subscription-alerts-off = This subscription does not offer alerts now. The requests are kept and act again when its box is turned back on.
subscription-alerts-patron = Patron
patron-serial-alerts-title = { $count ->
    [one] 1 alert of new issues
   *[other] { $count } alerts of new issues
}
patron-serial-alerts-remove = Remove
subscription-form-staff-count = Latest issues shown to staff
subscription-form-opac-count = Latest issues shown in the public catalog
subscription-form-count-hint = 1 to 100. When empty, the library's setting applies.
subscription-form-save = Save subscription
subscription-form-cancel = Cancel
subscription-preview-title = Issues it will receive
subscription-preview-hint = Tick an issue that will not come out. The list follows every change above.
subscription-preview-refresh = Show the issues again
subscription-preview-skip-numbers = Issues that do not come out skip their numbers
subscription-preview-weekdays = Days it does not come out
subscription-preview-comes-out = Does not come out
subscription-preview-skip-issue = { $number } does not come out
subscription-preview-incomplete = The issues show here once the prediction is filled in.
subscription-page-back = All subscriptions
subscription-continued = This title continues as
subscription-situation-title = Situation
subscription-situation-clear = Up to date: nothing to claim, and it does not end soon.
subscription-situation-closed = Closed: no issue is expected or claimed until it is reopened.
subscription-situation-to-claim = { $count ->
    [one] { $count } issue to claim
   *[other] { $count } issues to claim
}
subscription-situation-vendor = From { $name }.
subscription-situation-no-vendor = No vendor: its late issues cannot be claimed.
subscription-situation-choose-vendor = Choose a vendor
subscription-situation-absent = { $count ->
    [one] { $count } issue did not come.
   *[other] { $count } issues did not come.
}
subscription-situation-days-left = { $count ->
    [0] It ends today.
    [one] { $count } day left.
   *[other] { $count } days left.
}
subscription-situation-days-past = { $count ->
    [one] { $count } day ago.
   *[other] { $count } days ago.
}
subscription-situation-nothing-expected = No issue is expected, so none will be marked late.
subscription-claim = Claim issues
subscription-sections = Sections of this subscription
subscription-panel-came = Issues that came
subscription-panel-latest = the latest of { $date }
subscription-panel-absent = Issues that did not come
subscription-cost-year = What it cost in { $year }
figure-rows-open = (opens in another tab: { $what })
subscription-page-expected = Next expected issue
subscription-page-none-expected = No issue is expected.
subscription-page-delivery = Where issues go
subscription-page-branch = Library
subscription-page-sublocation = Shelving location
subscription-page-collection = Collection
subscription-page-item-policy = Circulation policy of new items
subscription-page-previous-policy = Circulation policy of the previous issue
subscription-page-vendor = Vendor
subscription-page-vendor-inactive = { $name } (inactive)
subscription-page-none = None
subscription-page-adds-items = On receiving
subscription-page-adds-items-yes = Adds an item for the issue
subscription-page-adds-items-no = Adds no item
subscription-page-call-number = Call number
subscription-page-prediction = Prediction
subscription-page-frequency = Frequency
subscription-page-pattern = Numbering
subscription-page-language = Language of names
subscription-page-language-library = The library's
subscription-page-language-en = English
subscription-page-language-pt-BR = Portuguese
subscription-page-first-issue = First issue
subscription-page-start = Starts
subscription-page-length = Length
subscription-page-length-issues = { $count ->
    [one] { $count } issue
   *[other] { $count } issues
}
subscription-page-length-weeks = { $count ->
    [one] { $count } week
   *[other] { $count } weeks
}
subscription-page-length-months = { $count ->
    [one] { $count } month
   *[other] { $count } months
}
subscription-page-length-none = Until the end date
subscription-page-end = Ends
subscription-page-end-computed = { $date } (from the length)
subscription-page-renewed = Last renewed
subscription-page-never-renewed = Never renewed
subscription-page-grace = Grace period before late
subscription-page-grace-days = { $count ->
    [0] None
    [one] { $count } day
   *[other] { $count } days
}
subscription-page-irregular = Issues that do not come out
subscription-page-irregular-skip = { $positions } (their numbers are skipped too)
subscription-page-notes = Notes
subscription-page-note = Note in the public catalog
subscription-page-staff-note = Staff note
subscription-page-history = History
subscription-history-period = Period
subscription-history-from-to = { $start } to { $end }
subscription-history-from-current = { $start } to: current
subscription-history-no-start = No start date
subscription-history-staff-note = Staff note on the history
subscription-history-public-note = Public note on the history
subscription-history-kept = Lists kept
subscription-history-kept-manual = By hand
subscription-history-kept-receiving = By receiving
subscription-history-edit = Edit history
subscription-history-title = History of { $title }
subscription-history-intro-receiving = The history is not kept by hand: receiving and deleting issues keep changing the two lists.
subscription-history-intro-manual = The history is kept by hand: receiving and deleting issues leave the two lists as they are.
subscription-history-start = Start date
subscription-history-end = End date
subscription-history-end-hint = Empty while the subscription goes on.
subscription-history-lists-hint = Separate the issues with “; ”.
subscription-history-save = Save history
subscription-page-preview = Issue preview
subscription-page-preview-intro = From the expected issue on, as the subscription predicts them.
subscription-cost = Cost
subscription-cost-none = No order line pays for this subscription.
subscription-cost-unread = The cost could not be read now. Open the page again in a moment.
subscription-cost-years = Cost by year
subscription-cost-years-how = With tax, by the day each line was created, without cancelled lines.
subscription-orders-invoice = Invoice
subscription-orders-title = Order lines
subscription-orders-line = Line
subscription-orders-basket = Basket
subscription-orders-created = Created
subscription-orders-status = Status
subscription-orders-fund = Fund
subscription-orders-copies = Received / ordered
subscription-orders-cost-excluded = Cost without tax
subscription-orders-cost-included = Cost with tax
subscription-page-preview-none = No issue is expected.
subscription-page-position = Position
subscription-page-number = Number
subscription-page-date = Date
subscription-page-irregular-mark = Does not come out
issue-state-expected = Expected
issue-state-arrived = Arrived
issue-state-circulating = Circulating
issue-state-out_for_binding = Out for binding
issue-state-bound = Bound
issue-state-late = Late
issue-state-missing = Missing
issue-state-missing_never_received = Missing: never received
issue-state-missing_sold_out = Missing: sold out
issue-state-missing_damaged = Missing: damaged
issue-state-missing_lost = Missing: lost
issue-state-not_issued = Not issued
issue-state-claimed = Claimed
issue-state-stopped = Stopped
subscription-page-issues = Latest issues
subscription-page-all-issues = { $count ->
    [one] See the { $count } issue
   *[other] See all { $count } issues
}
subscription-page-relations = What this subscription is related to
relation-map-list = List of relationships
relation-map-total = { $count ->
    [one] { $count } relationship
   *[other] { $count } relationships
}
relation-kind-subscription = Subscription
relation-kind-issue = Issue
relation-column-issues = Issues
relation-column-items = Items
relation-subscribes = subscribes to
relation-subscribed-by = subscribed to by
relation-issue-of = issue of
relation-issue = issue
relation-became-item = became the item
relation-from-issue = made from the issue
relation-broken-late = late
relation-broken-claimed = claimed
relation-broken-missing = did not come
relation-broken-overdue = past its date
relation-more-issues = { $count ->
    [one] { $count } other issue
   *[other] { $count } other issues
}
relation-more-items = { $count ->
    [one] and { $count } more item
   *[other] and { $count } more items
}
keys-relation-move = Go to the block beside, above or below, in the drawing of relationships
keys-relation-list = See the relationships of the block as a list, and go to the block at the other end
keys-relation-back = Close the list of relationships and go back to the block
subscription-issues-title = Issues of { $title }
subscription-issues-name = Issues of a subscription
subscription-issues-back = Back to the subscription
subscription-issues-count = { $count ->
    [one] { $count } issue
   *[other] { $count } issues
}
subscription-issues-closed = This subscription is closed: its issues are kept, but no more are received.
subscription-issues-history = Received and missing
subscription-issues-received = Received
subscription-issues-missing = Missing
subscription-issues-none-listed = None yet
subscription-issues-not-issued = Not issued: { $number }
subscription-issues-done = { $count ->
    [one] { $count } issue changed.
   *[other] { $count } issues changed.
}
subscription-issues-done-added = The issue the subscription did not expect was added.
subscription-issues-done-items = { $count ->
    [one] { $count } Item made.
   *[other] { $count } Items made.
}
subscription-issues-done-taken = Barcode { $barcode } of { $issue } is already in use: that copy was not made.
subscription-issues-done-items-deleted = { $count ->
    [one] { $count } Item deleted with them.
   *[other] { $count } Items deleted with them.
}
subscription-issues-done-kept = Item { $barcode } was kept, without its issue: { $reason ->
    [on-loan] it is on loan.
    [fills-hold] it is set aside for a hold.
    [has-holds] a hold asks for it.
    [linked] another record links to it.
    [last-item-for-hold] it is the last Item of a record with holds.
   *[in-transit] it is in transit.
}
subscription-issues-done-deleted = { $count ->
    [one] { $count } issue deleted.
   *[other] { $count } issues deleted.
}
subscription-issues-done-generated = { $count ->
    [one] { $count } issue generated.
   *[other] { $count } issues generated.
}
issues-tick-column = Select
issues-tick-label = Select { $number }
issues-receive-ticked = Receive or change the ticked issues
issues-delete-ticked = Delete the ticked issues
issues-none-ticked = Tick at least one issue first.
issues-stale = An issue changed or was deleted meanwhile. The list shows it as it is now: tick again.
issues-delete-question = { $count ->
    [one] Delete { $count } issue: { $numbers }?
   *[other] Delete { $count } issues: { $numbers }?
}
issues-delete-warning = This cannot be undone. Their numbers leave the received and missing lists, and deleting the expected issue predicts the next one.
issues-delete-confirm = Delete
issues-delete-cancel = Keep them
issues-delete-items = { $count ->
    [one] Also delete their { $count } Item, unless it is on loan, asked for by a hold, linked to another record or in transit.
   *[other] Also delete their { $count } Items. Those on loan, asked for by a hold, linked to another record or in transit stay.
}
issues-delete-items-stay = { $count ->
    [one] Their { $count } Item stays in the catalog, without its issue.
   *[other] Their { $count } Items stay in the catalog, without their issue.
}
issues-generate-title = Generate the next issue
issues-generate-intro = Without opening the form: to move past an issue that has not come, or to receive several in a row.
issues-generate-late = Mark the expected issue late and predict the next
issues-generate-arrived = Mark expected issues arrived, one after the other
issues-generate-count = How many to mark arrived
issues-generate-today = Their planned date is today
issues-generate-button = Generate
issues-generate-bad-count = Mark 1 to 99 issues arrived.
issue-receive = Receive issues
receive-title = Receive issues of { $title }
receive-issues-title = Receive issues
cover-receive-title = Receive issues by the cover
cover-field = Cover barcode or ISSN
cover-receive = Receive
cover-hint = Read one cover after another. The smaller code beside the barcode tells which issue it is; without it, you choose. If the cover has no barcode, type the ISSN.
cover-results = Covers read
cover-count = In this sequence: { $done } received, { $asking } to choose, { $refused } not received.
cover-not-a-code = This is not a serial's cover code. Read the barcode that starts with 977, or type the ISSN.
cover-no-subscription = No subscription has the ISSN { $issn }.
cover-search-catalog = Search the catalog
cover-subscription-closed = Not received: the subscription is closed. Open it to reopen or renew.
cover-nothing-expected = Not received: the subscription expects no issue.
cover-open-form = Open the receiving form
cover-choose-first = Not received yet: choose the issue.
cover-changed = Not received: the issue changed meanwhile. Read the cover again.
cover-absent = { $number } did not come: this cover is the one after it
cover-absent-marked = { $number } marked as missing, never received.
cover-supplement = It is a supplement or a special issue (F7)
cover-supplement-number = Number or name of the supplement
cover-supplement-unnamed = Not received: type the number or the name of the supplement.
cover-supplement-not-chosen = Not received: a supplement has a name typed, and another answer is chosen. Read the cover again and choose one of the two.
cover-supplement-key = Receive a supplement or a special issue
cover-already = { $number } was already received.
cover-received = { $number } received.
cover-not-received = { $number } was not received.
cover-next = Next expected: { $number }, { $day }.
cover-items = { $count ->
    [one] 1 Item made
   *[other] { $count } Items made
}
cover-taken = No Item was made with the barcode { $barcode }, which another Item has.
cover-alerts = { $count ->
    [one] 1 patron asked to be told of new issues.
   *[other] { $count } patrons asked to be told of new issues.
}
cover-choice-title = Which issue of { $title } is it?
cover-choice-hint = Up and down arrows choose, Enter receives, Esc leaves it. Reading another cover leaves it too.
cover-choice-unmatched = The code beside the barcode matches none of the awaited issues.
receive-intro = Change what arrived, what is late or missing, then save: the next expected issue is predicted for you.
receive-none = No issue is expected or late. Add below an issue the subscription did not expect.
receive-new = An issue the subscription did not expect
receive-new-hint = A supplement or special issue, for example. Leave the number empty to add none.
receive-published-on = Date as printed
receive-skipped = Issues to skip
receive-skipped-hint = For issues that came out but that the library will never receive: the next expected number moves on that many more.
receive-save = Save
receive-cancel = Cancel
receive-bad-date = A date is not valid.
receive-items-title = Items of this issue
receive-items-hint = Made when the issue is saved as arrived, one per copy, from what the subscription gives.
receive-items-branch = Library
receive-items-policy = Circulation policy
receive-items-choose = Choose…
receive-items-call-number = Call number
receive-items-enumeration = Enumeration on the Item
receive-items-barcode = Barcode of the first copy
receive-items-barcode-auto = Empty: numbered automatically. The next copies count on from it.
receive-items-barcode-none = Empty: no barcode. The next copies count on from a typed one.
receive-items-copy-number = Copy number
receive-items-copies = Copies
receive-items-made = { $count ->
    [one] This issue has 1 Item.
   *[other] This issue has { $count } Items.
}
receive-items-see = See the Items
receive-items-required = Choose the library and the circulation policy of the Items.
issue-bad-number = The number needs 1 to 255 characters.
issue-published-on-too-long = The date as printed has at most 255 characters.
issue-note-too-long = The note has at most 2,000 characters.
issue-no-published-date = The expected issue needs its published date: the next date is counted from it.
issue-state-not-offered = This state is not offered for the expected issue.
issue-unknown-subscription = This subscription does not exist.
issue-subscription-closed = This subscription is closed: no more issues are received.
issue-unknown = An issue of the form is no longer in this subscription. Open the form again.
issue-stale = Someone changed these issues meanwhile. The form now shows their latest version with what you typed: check it and save again.
issue-repeated = The form lists an issue twice.
issue-none-listed = Change an issue or add one before saving.
issue-too-many-skipped = Skip 0 to 99 issues.
issue-bad-count = Generate 1 to 99 issues.
issue-another-expected = Another issue is already expected: a subscription expects one at a time.
issue-invalid = Some issues need changes: see the reasons beside them.
issue-items-invalid = The Items of some issues need changes: see the reasons in their blocks.
claim-error-unknown-vendor = This vendor no longer exists. Choose the vendor again.
claim-error-no-contact = This vendor has no contact that receives serial claims with an e-mail address. Tick "Receives serial claims" on a contact of the vendor first.
claim-error-other-vendor = An issue of the claim belongs to a subscription of another vendor.
claim-error-not-claimable = An issue of the claim can no longer be claimed: it arrived or changed meanwhile. Open the list again.
claim-error-too-many = One claim can name at most 1,000 issues.
claim-error-no-mail = The claim was not sent: the server has no e-mail set up.
claim-error-mail = The mail server did not take the e-mail, so nothing was recorded. Try again later.
late-order-error-unknown-vendor = This vendor no longer exists. Choose the vendor again.
late-order-error-empty = Tick at least one late line.
late-order-error-too-many = One claim can name at most 1,000 lines.
late-order-error-repeated = A line is named twice in the claim.
late-order-error-unknown-line = A line of the claim no longer exists. Open the list again.
late-order-error-other-vendor = A line of the claim is in a basket of another vendor. Claim one vendor at a time.
late-order-error-stale = The line changed since this page was opened. Open the list again and try once more.
late-order-error-not-waiting = The line is no longer waiting for copies: its basket was reopened, or it was received or cancelled.
late-order-error-not-yours = You may not manage this line's basket.
late-orders-title = Late orders
late-orders-hint = Lines of closed baskets still waiting for copies. The delay counts days since the basket was closed; the expected days filter by the expected delivery date.
late-orders-delay = Delay in days
late-orders-from = Expected from
late-orders-to = Expected until
late-orders-vendor = Vendor
late-orders-all-vendors = All vendors
late-orders-filter = Filter
late-orders-none = Nothing is late.
late-orders-line = Line
late-orders-closed = Closed on
late-orders-closed-days = { $day } ({ $days } days)
late-orders-expected = Expected delivery
late-orders-information = Information
late-orders-no-record = (record deleted)
late-orders-quantity = Quantity
late-orders-cost = Total cost
late-orders-cost-text = { $price } × { $copies } = { $total }
late-orders-basket = Basket
late-orders-basket-text = { $name } ({ $number })
late-orders-basket-created = Basket date
late-orders-branch = Library
late-orders-budget = Budget
late-orders-fund = Fund
late-orders-claims = Claims
late-orders-claimed = Claimed on
late-orders-note = Internal note
late-orders-vendor-note = Vendor note
late-orders-isbn = ISBN
late-orders-total = Total
late-orders-date-saved = The expected date of line { $line } was saved.
late-orders-error-delay = The delay must be a whole number of days from 0 to 999.
late-orders-error-day = Type the day as a date.
late-orders-error-window = The first expected day comes after the last.
late-orders-tick = Tick for the export
late-orders-tick-all = Tick all of this vendor's lines
late-orders-export = Export as CSV
late-orders-error-none-ticked = Tick at least one line to export.
late-orders-csv-closed = Order date
late-orders-csv-expected = Estimated delivery date
late-orders-csv-vendor = Vendor
late-orders-csv-information = Information
late-orders-csv-cost = Total cost
late-orders-csv-basket = Basket
late-orders-csv-claims = Claims count
late-orders-csv-claimed = Claimed date
late-orders-csv-note = Internal note
late-orders-csv-vendor-note = Vendor note
late-orders-csv-isbn = ISBN
late-orders-csv-vendor-text = { $name } ({ $number })
late-orders-csv-author = Author: { $author }.
late-orders-csv-publisher = Published by: { $publisher }.
late-orders-csv-cost-text = { $price } x { $copies } = { $total } ({ $fund })
late-orders-csv-count = Total orders in late
late-orders-claim = Claim from the vendor
late-orders-no-mail = Claims cannot be sent: the server has no e-mail set up.
late-orders-claimed-to = Claim sent to { $to }: { $count } lines claimed.
late-orders-claim-kept = These lines were no longer waiting and got no claim: { $lines }.
late-orders-claim-mail-failed = The claim was not sent: the mail server did not take it. Nothing was recorded.
late-orders-claim-unrecorded = The claim was sent, but it could not be recorded. Do not send it again; check the lines' claims.
late-orders-line-claims = Claims
late-orders-line-claims-value = { $count }: { $days }
late-order-error-no-contact = The vendor has no contact for acquisitions claims with an e-mail address.
claims-title = Claims to vendors
claims-intro = Late and missing issues of open subscriptions, by vendor. Tick the issues to claim and send one e-mail to the vendor's contacts for serial claims.
claims-no-mail = Claims cannot be sent: the server has no e-mail set up. Ask whoever runs the server to set up the notices' e-mail.
claims-none = No issue is late or missing.
claims-vendors = Vendors
claims-vendor-count = { $count ->
    [one] { $count } issue
   *[other] { $count } issues
}
claims-choose = Choose a vendor to see its issues.
claims-vendor-none = This vendor has no issue to claim today.
claims-no-contact = No contact of this vendor receives serial claims. Give a contact an e-mail and tick "Receives serial claims" on the vendor's page.
claims-recipient = { $name } ({ $email })
claims-to = The claim goes to { $to }.
claims-to-copies = The claim goes to { $to }, with a copy to { $copies }.
claims-column-title = Title
claims-column-since = Since
claims-column-claims = Claims
claims-column-claimed = Last claim
claims-never = Never
claims-tick-label = Claim { $number } of { $title }
claims-send = Claim the ticked issues
claims-see = See the message
claims-see-all = Tick all and see the message
claims-preview = { $count ->
    [one] The message for { $count } issue
   *[other] The message for { $count } issues
}
claims-preview-hint = Nothing was sent yet. This is the e-mail the vendor will receive, a single one for all these issues.
claims-send-this = Send this message
claims-done = { $count ->
    [one] The claim of { $count } issue went by e-mail.
   *[other] The claim of { $count } issues went by e-mail.
}
claims-kept = { $count ->
    [one] { $count } issue changed after the list was read, so it was kept as it was and not counted.
   *[other] { $count } issues changed after the list was read, so they were kept as they were and not counted.
}
claims-sent-not-recorded = The e-mail went, but the claim was not recorded: { $reason }
issue-items-too-long = Too long: at most 250 characters.
issue-items-copies = Make 1 to 1,000 copies.
issue-items-copies-need-digits = To make several copies, the barcode must end in a number that the library's barcode format can count on, so that each copy counts on from it.
issue-items-not-listed = This issue is not in the change.
issue-items-twice = This issue has two Item blocks.
issue-items-no-barcode-prefix = The branch of these Items has no barcode prefix, which the barcode format needs for automatic barcodes and for each copy after the first. Give the branch a prefix in Branches and policies, or type a barcode for a single copy.
issue-items-no-automatic-barcode = No automatic barcode is left for these Items. Type a barcode.
subscription-issues-all = Every issue, newest first
subscription-issues-empty = No issues yet.
subscription-issues-number = Number
subscription-issues-state = State
subscription-issues-planned = Planned for
subscription-issues-published = Published on
subscription-issues-note = Note
subscription-page-more = { $count ->
    [one] And { $count } more issue.
   *[other] And { $count } more issues.
}
tool-serial-frequencies = Serial frequencies
serial-frequencies-title = Serial frequencies
serial-frequencies-intro = How often each serial comes out. A subscription picks one, and its next issues are predicted from it. A retired frequency keeps working for the subscriptions that use it and is not offered for new ones.
serial-frequencies-none = No frequency yet.
serial-frequencies-back = Back to the frequencies
serial-frequency-new = New frequency
serial-frequency-edit = Edit frequency
serial-frequency-saved = Frequency saved.
serial-frequency-deleted = Frequency deleted.
serial-frequency-retired = Frequency retired. Subscriptions that use it keep it.
serial-frequency-restored = Frequency back in use.
serial-field-name = Name
serial-field-rule = Rule
serial-field-state = State
serial-field-uses = Subscriptions
serial-uses-none = No subscriptions
serial-uses = { $subscriptions ->
    [one] { $subscriptions } subscription
   *[other] { $subscriptions } subscriptions
}
serial-field-actions = Actions
serial-state-in-use = In use
serial-state-retired = Retired
serial-move-up = Move { $name } up
serial-move-up-short = Move up
serial-move-down = Move { $name } down
serial-move-down-short = Move down
serial-retire = Retire
serial-restore = Bring back
serial-name-factory-hint = Leave empty to keep the standard name, which follows the interface language: { $name }.
serial-rule-choice-irregular = Irregular: no date can be predicted
serial-rule-choice-per-unit = Several issues in each unit of time
serial-rule-choice-every = One issue every so many units of time
serial-field-per-unit = Issues per unit
serial-per-unit-hint = 2 to 99.
serial-field-every = Units between issues
serial-every-hint = 1 to 99.
serial-field-unit = Unit of time
serial-unit-day = Day
serial-unit-week = Week
serial-unit-month = Month
serial-unit-year = Year
serial-save = Save
serial-cancel = Cancel
serial-delete = Delete this frequency
serial-delete-warning = Deleting cannot be undone. To stop offering it while keeping it for the subscriptions that use it, retire it instead.
serial-delete-confirm = Delete for good
serial-rule-irregular = No predictable dates
serial-rule-per-day = { $count } issues per day
serial-rule-per-week = { $count } issues per week
serial-rule-per-month = { $count } issues per month
serial-rule-per-year = { $count } issues per year
serial-rule-every-day = { $count ->
    [one] 1 issue per day
   *[other] 1 issue every { $count } days
}
serial-rule-every-week = { $count ->
    [one] 1 issue per week
   *[other] 1 issue every { $count } weeks
}
serial-rule-every-month = { $count ->
    [one] 1 issue per month
   *[other] 1 issue every { $count } months
}
serial-rule-every-year = { $count ->
    [one] 1 issue per year
   *[other] 1 issue every { $count } years
}
serial-frequency-twice-per-day = 2 per day
serial-frequency-daily = 1 per day
serial-frequency-thrice-per-week = 3 per week
serial-frequency-weekly = 1 per week
serial-frequency-every-two-weeks = 1 every 2 weeks
serial-frequency-every-three-weeks = 1 every 3 weeks
serial-frequency-monthly = 1 per month
serial-frequency-every-two-months = 1 every 2 months
serial-frequency-every-three-months = 1 every 3 months
serial-frequency-twice-per-year = 2 per year
serial-frequency-yearly = 1 per year
serial-frequency-every-two-years = 1 every 2 years
serial-frequency-irregular = Irregular
serial-bad-name = A name needs 1 to 100 characters.
serial-name-taken = Another row already has this name.
serial-bad-description = A description has at most 500 characters.
serial-unknown-row = This row no longer exists.
serial-stale-row = Someone changed this row meanwhile. Open it again to see the change.
serial-row-in-use = { $subscriptions ->
    [one] A subscription uses this row. Retire it instead: it keeps working for that subscription and leaves the list of choices.
   *[other] { $subscriptions } subscriptions use this row. Retire it instead: it keeps working for them and leaves the list of choices.
}
subscription-unknown = This subscription no longer exists.
subscription-stale = Someone changed this subscription meanwhile. Open it again to see the change.
subscription-unknown-instance = This title no longer exists.
subscription-unknown-branch = Choose a library.
subscription-sublocation-of-another-branch = Choose a shelving place of the chosen library.
subscription-collection-of-another-branch = Choose a collection of the chosen library.
subscription-unknown-policy = Choose a circulation policy from the list.
subscription-unknown-vendor = Choose a vendor from the list.
subscription-inactive-vendor = This vendor is inactive. Choose another one, or make it active again.
subscription-unknown-frequency = Choose a frequency.
subscription-unknown-pattern = Choose a numbering.
subscription-retired-frequency = This frequency was retired. Choose another one.
subscription-retired-pattern = This numbering was retired. Choose another one.
subscription-irregular-needs-issues = With an irregular frequency, give the length as a number of issues or type an end date.
subscription-has-issues = { $issues ->
    [one] An issue of this subscription was already handled, so it cannot be deleted. Close it instead.
   *[other] { $issues } issues of this subscription were already handled, so it cannot be deleted. Close it instead.
}
subscription-not-switched = The record, library, frequency or numbering of this Koha subscription did not arrive.
subscription-no-first-issue = Type the date of the first issue.
subscription-no-start = Type the start date.
subscription-no-length-or-end = Give a length or type an end date.
subscription-bad-length = The length must be 1 to 9999.
subscription-end-before-start = The end date comes before the start date.
subscription-bad-grace-period = The grace period must be 0 to 365 days.
subscription-bad-irregular = Issues that will not come out are counted from 1, up to 1000 of them.
subscription-bad-counter = A starting number is out of range.
subscription-call-number-too-long = The call number has at most 255 characters.
subscription-note-too-long = The note has at most 2000 characters.
subscription-staff-note-too-long = The staff note has at most 2000 characters.
subscription-bad-issue-count = The number of latest issues shown must be 1 to 100.
subscription-closed = This subscription is closed. Reopen it before renewing it.
renewal-error-no-start = Type the new start date.
renewal-error-no-length = Type the length of the renewal.
renewal-error-no-length-or-end = Type a length or an end date.
renewal-error-bad-length = The length must be 1 to 9999.
renewal-error-irregular-needs-issues = An irregular frequency counts its length in issues.
renewal-error-end-before-start = The end date comes before the start date.
history-error-no-start = Type the start date.
history-error-end-before-start = The end date comes before the start date.
history-error-received-too-long = The received list has at most 100000 characters.
history-error-missing-too-long = The missing list has at most 100000 characters.
history-error-staff-note-too-long = The staff note has at most 2000 characters.
history-error-public-note-too-long = The public note has at most 2000 characters.
serial-frequency-bad-count = Issues per unit must be 2 to 99, and units between issues 1 to 99.
serial-frequency-both-above-one = A frequency cannot have several issues per unit and several units per issue.
serial-frequency-unknown-unit = Choose a day, week, month or year.

## Serial numbering patterns (docs/specs/serials/frequencies-and-patterns.md).
tool-serial-patterns = Serial numbering patterns
tool-serial-claims = Serial claims
tool-serial-expiry = Expiring subscriptions
serial-patterns-title = Numbering patterns
serial-patterns-intro = How each issue of a serial is numbered: texts, numbers that move from issue to issue, and parts of the publication date. A subscription picks one. A retired pattern keeps working for the subscriptions that use it and is not offered for new ones.
serial-patterns-none = No pattern yet.
serial-patterns-back = Back to the patterns
serial-pattern-new = New pattern
serial-pattern-edit = Edit pattern
serial-pattern-saved = Pattern saved.
serial-pattern-deleted = Pattern deleted.
serial-pattern-retired = Pattern retired. Subscriptions that use it keep it.
serial-pattern-restored = Pattern back in use.
serial-pattern-delete = Delete this pattern
serial-pattern-delete-warning = Deleting cannot be undone. To stop offering it while keeping it for the subscriptions that use it, retire it instead.
serial-field-sample = Sample
serial-field-description = Description
serial-builder = Number as printed
serial-builder-hint = Add the parts of the issue's number in order: texts such as "Vol. ", numbers that move from issue to issue, and parts of the publication date. The sample below shows the first issues.
serial-parts-none = No parts yet. Add a text or a number below.
serial-part-text = Text
serial-part-text-label = Text, with its spaces
serial-part-counter = Number that moves
serial-part-date = Publication date
serial-part-date-label = Which part
serial-part-repeat = Repeats the number { $name }.
serial-part-up = Move part { $number } up
serial-part-down = Move part { $number } down
serial-part-remove = Remove part { $number }
serial-part-remove-short = Remove
serial-part-add = Add:
serial-part-add-text = + Text
serial-part-add-counter = + Number that moves
serial-part-add-date = + Date
serial-parts-counters-full = A pattern has at most three numbers that move.
serial-parts-full = A pattern has at most 20 parts.
serial-value-day = Day (number)
serial-value-day-name = Weekday
serial-value-month = Month (number)
serial-value-month-name = Month (name)
serial-value-year = Year
serial-counter-label = Name
serial-counter-label-example = e.g. Volume
serial-counter-reset = Starts at
serial-counter-add = Adds
serial-counter-every = Every (issues)
serial-counter-ceiling = Starts again after
serial-counter-never = never
serial-counter-display = Shown as
serial-counter-hint = The number starts at its first value and adds its step every so many issues. When it passes "starts again after", it goes back to its first value; leave that empty for a number that never starts again.
serial-sample-hint = One issue a month from today, from each number's first value. The real prediction comes with the subscription and its frequency.
serial-sample-incomplete = Fill in the parts to see the first issues.
serial-preview = Show the sample
serial-display-number = Number
serial-display-day = Day of the week
serial-display-day-short = Day of the week, abbreviated
serial-display-month = Month
serial-display-month-short = Month, abbreviated
serial-display-season = Season
serial-display-season-short = Season, abbreviated
serial-pattern-number = Number
serial-pattern-number-formula = No. {"{"}X{"}"}
serial-pattern-number-label-x = Number
serial-pattern-volume-number-issue = Volume, number, issue
serial-pattern-volume-number-issue-formula = Vol. {"{"}X{"}"}, Number {"{"}Y{"}"}, Issue {"{"}Z{"}"}
serial-pattern-volume-number-issue-label-x = Volume
serial-pattern-volume-number-issue-label-y = Number
serial-pattern-volume-number-issue-label-z = Issue
serial-pattern-volume-number = Volume, number
serial-pattern-volume-number-formula = Vol. {"{"}X{"}"}, No. {"{"}Y{"}"}
serial-pattern-volume-number-label-x = Volume
serial-pattern-volume-number-label-y = Number
serial-pattern-seasonal = Seasonal
serial-pattern-seasonal-formula = {"{"}X{"}"} {"{"}Y{"}"}
serial-pattern-seasonal-label-x = Season
serial-pattern-seasonal-label-y = Year
serial-pattern-bad-formula = Add at least one part; the printed number holds up to 255 characters.
serial-pattern-unknown-placeholder = A text has {"{"}{ $word }{"}"} in braces, which Elzevir does not use. Remove the braces.
serial-pattern-missing-counter = This number needs "Starts at", "Adds" and "Every".
serial-pattern-bad-step = "Every" must be 1 or more.
serial-pattern-out-of-range = Each number must be a whole number from -999999 to 999999.
serial-weekday-0 = Sunday
serial-weekday-1 = Monday
serial-weekday-2 = Tuesday
serial-weekday-3 = Wednesday
serial-weekday-4 = Thursday
serial-weekday-5 = Friday
serial-weekday-6 = Saturday
serial-weekday-short-0 = Sun
serial-weekday-short-1 = Mon
serial-weekday-short-2 = Tue
serial-weekday-short-3 = Wed
serial-weekday-short-4 = Thu
serial-weekday-short-5 = Fri
serial-weekday-short-6 = Sat
serial-month-0 = January
serial-month-1 = February
serial-month-2 = March
serial-month-3 = April
serial-month-4 = May
serial-month-5 = June
serial-month-6 = July
serial-month-7 = August
serial-month-8 = September
serial-month-9 = October
serial-month-10 = November
serial-month-11 = December
serial-month-short-0 = Jan
serial-month-short-1 = Feb
serial-month-short-2 = Mar
serial-month-short-3 = Apr
serial-month-short-4 = May
serial-month-short-5 = Jun
serial-month-short-6 = Jul
serial-month-short-7 = Aug
serial-month-short-8 = Sep
serial-month-short-9 = Oct
serial-month-short-10 = Nov
serial-month-short-11 = Dec
serial-season-0 = Spring
serial-season-1 = Summer
serial-season-2 = Fall
serial-season-3 = Winter
serial-season-short-0 = Spr
serial-season-short-1 = Sum
serial-season-short-2 = Fal
serial-season-short-3 = Win
## Purchase suggestions (docs/specs/acquisitions/suggestions.md)
suggestion-reasons-title = Purchase suggestion reasons
suggestion-reasons-hint = Each list starts empty. A suggestion keeps the name a reason had when it was chosen, so renaming or removing one changes no suggestion.
suggestion-reasons-reader = Reasons patrons give
suggestion-reasons-reader-hint = Offered on the patron's suggestion form.
suggestion-reasons-staff = Reasons staff give
suggestion-reasons-staff-hint = Offered when staff accept, reject or check a suggestion.
suggestion-reasons-empty = No reasons yet.
suggestion-reasons-saved = Saved.
suggestion-reason-error-name = A reason needs a name of 1 to 100 characters.
suggestion-reason-error-taken = Another reason of this list already has this name.
suggestion-reason-error-unknown = This reason no longer exists.
opac-suggestions-title = Purchase suggestions
opac-suggestions-none = You have not suggested any title yet. Suggest one the library does not have.
opac-suggestion-new = Suggest a purchase
opac-suggestion-hint = Tell the library about a title it does not have. You will hear when it decides.
opac-suggestion-required = Required
opac-suggestion-none = None
opac-suggestion-send = Send suggestion
opac-suggestion-anyway = Suggest anyway
opac-suggestion-cancel = Cancel
opac-suggestion-duplicate = The library already has this title. Look at it before suggesting it again:
opac-suggestion-on = suggested on { $date }
opac-suggestion-reason = Library's reason: { $reason }
opac-suggestion-delete = Delete
opac-suggestion-sent = Your suggestion was sent.
opac-suggestion-deleted = Your suggestion was deleted.
opac-suggestion-hold = Place a hold, to pick up at { $branch }
opac-suggestion-waiting = You have a hold on it
staff-suggestion-title = Suggest a purchase
staff-suggestion-hint = For a patron, type their card number; leave it empty for a suggestion of the library itself. The patron's limits do not apply here.
staff-suggestion-card = Patron's card number
staff-suggestion-card-hint = Empty: the library suggests it.
staff-suggestion-duplicate = The catalog already has this title. Look at it before saving the suggestion:
staff-suggestion-save = Save suggestion
staff-suggestion-queue-note = Hold queue on { $date }: { $holds ->
    [one] one hold
   *[other] { $holds } holds
} for { $copies ->
    [0] no Item in circulation.
    [one] one Item in circulation.
   *[other] { $copies } Items in circulation.
}
staff-suggestion-saved = Suggestion saved.
opac-account-suggestions = Purchase suggestions
suggestion-field-title = Title
suggestion-field-author = Author
suggestion-field-publisher = Publisher
suggestion-field-place = Place of publication
suggestion-field-series = Series
suggestion-field-isbn = ISBN
suggestion-field-year = Year of publication
suggestion-field-quantity = Copies
suggestion-field-format = Format
suggestion-field-reason = Reason
suggestion-field-note = Note
suggestion-field-branch = Library
suggestion-status-pending = Requested
suggestion-status-checked = Checked by the library
suggestion-status-accepted = Accepted by the library
suggestion-status-rejected = Declined
suggestion-status-ordered = Ordered by the library
suggestion-status-available = Available in the library
suggestion-error-field = Check the field “{ $field }”.
suggestion-error-missing = Fill in the field “{ $field }”.
suggestion-error-period = You have reached the number of suggestions allowed for this period ({ $limit } in { $days } days).
suggestion-error-open = You have reached the number of open suggestions allowed ({ $limit }).
suggestion-error-identical = You already made this suggestion.
suggestion-error-patron = No patron with this card number can make suggestions.
suggestion-error-branch = This library does not exist.
suggestion-error-record = This record does not exist.
suggestion-error-unknown = This suggestion does not exist.
suggestion-error-not-deletable = The library has started working on this suggestion, so it can no longer be deleted.
suggestion-error-has-order = A suggestion with an order cannot be deleted; archive it instead.
suggestion-error-none-selected = Select at least one suggestion.
suggestion-error-too-many = Select at most 500 suggestions at a time.
suggestion-error-not-staff-status = The library sets this status only through an order.
suggestion-error-manager = This staff account cannot manage purchase suggestions.
suggestion-error-fund = That fund does not exist any more. Choose another one.
suggestion-error-fund-not-yours = You may not order from that fund. Choose one of the funds offered.
suggestion-error-currency = That currency is not offered. Choose one of the library's currencies.
suggestion-error-total = The price times the copies is too large.
worklist-title = Purchase suggestions
worklist-tabs = Suggestions by status
worklist-status-pending = Pending
worklist-status-checked = Checked
worklist-status-accepted = Accepted
worklist-status-rejected = Declined
worklist-status-ordered = Ordered
worklist-status-available = Available
worklist-set-pending = Pending
worklist-set-checked = Checked
worklist-set-accepted = Accepted
worklist-set-rejected = Declined
worklist-set-ordered = Ordered
worklist-set-available = Available
worklist-branch = Library
worklist-branch-any = Every library
worklist-fund-filter = Fund
worklist-fund-any = Every fund
worklist-fund-none = No fund
worklist-fund = Fund: { $fund }
worklist-total = Total: { $total }
worklist-show-archived = Show archived
worklist-filter = Filter
worklist-report = See these suggestions in a report
worklist-empty = No suggestions here.
worklist-search = Search
worklist-search-hint = Words of the title, author, publisher or series, an ISBN, or a patron's card number
worklist-search-clear = Clear search
worklist-empty-search = No suggestion on this tab matches “{ $search }”.
worklist-pick = Select “{ $title }”
worklist-reason = Reason: { $reason }
worklist-library-own = Suggested by the library
worklist-reader-withheld = Suggested by a patron (the name needs the patrons or circulation permission)
worklist-manager = Managed by { $login }
worklist-archived-chip = Archived
worklist-selected = With the selected suggestions
worklist-new-status = New status
worklist-reason-field = Reason
worklist-reason-keep = Keep the current one
worklist-reason-other = Other (type below)
worklist-reason-typed = Other reason
worklist-note = Note for the staff
worklist-change-status = Change status
worklist-unarchive = Bring back
worklist-archive = Archive
worklist-delete = Delete
worklist-delete-warning = The selected suggestions are deleted for good; the patrons no longer see them. To keep them out of the way instead, archive them.
worklist-delete-confirm = Delete for good
worklist-saved-status = Status changed.
worklist-saved-archive = Suggestions archived.
worklist-saved-unarchive = Suggestions brought back.
worklist-saved-delete = Suggestions deleted.
worklist-set-manager = Set manager
worklist-saved-manager = Manager changed.
suggestion-edit-back = Back to the suggestions
suggestion-edit-title = Purchase suggestion
suggestion-edit-reader = Suggested by
suggestion-edit-manager = Manager
suggestion-edit-no-manager = No manager
suggestion-edit-note-hint = Only the staff see this note.
suggestion-cost-legend = Acquisition
suggestion-cost-fund = Fund
suggestion-cost-no-fund = No fund
suggestion-cost-no-funds-hint = There is no fund you may use in an active budget.
suggestion-cost-price = Price of one copy
suggestion-cost-currency = Currency
suggestion-cost-total = Total: { $total }
suggestion-cost-no-total = No price yet.
suggestion-cost-total-hint = The price times the copies (one when none are given), at the currency's rate on the day it is saved.
suggestion-cost-inactive = { $budget } (inactive)
suggestion-error-price = Type the price as a number with up to six decimal places, such as 49.90.
suggestion-edit-save = Save changes
suggestion-edit-gone-account = a deleted account
suggestion-edit-suggested = Suggested on { $day }.
suggestion-edit-suggested-by = Suggested on { $day } by { $login }.
suggestion-edit-accepted = Accepted on { $day } by { $login }.
suggestion-edit-rejected = Declined on { $day } by { $login }.
suggestion-edit-managed = Status last changed on { $day } by { $login }.
suggestion-edit-changed = Last edited on { $day } by { $login }.

## Currencies (docs/specs/acquisitions/budgets.md)
tool-currencies = Currencies
tool-vendors = Vendors
tool-donors = Donors
tool-baskets = Baskets and orders
tool-invoices = Invoices
tool-late-orders = Late orders
currencies-title = Currencies
currencies-hint = The active currency is the library's own: budgets, funds and prices are kept in it, and its rate is always 1. A foreign price times its currency's rate is the price in the library's currency.
currencies-empty = No currency yet. Add the library's own first: it becomes the active one.
currencies-code = Currency
currencies-sample = Written as
currencies-sample-amount = 10.00
currencies-rate = Rate
currencies-state = State
currencies-actions = Actions
currencies-edit = Edit
currencies-delete = Delete
currencies-add = Add a currency
currencies-editing = Edit
currencies-choose = Choose a currency
currencies-symbol = Symbol
currencies-place = Symbol goes
currencies-place-before = Before the amount
currencies-place-after = After the amount
currencies-space = Space between symbol and amount
currencies-rate-hint = How much one unit of this currency is worth in the library's currency, with up to 5 decimal places, such as 5.4321. Left empty for the active currency.
currencies-cancel = Cancel
currencies-state-active = Active (the library's own)
currencies-state-offered = Offered
currencies-state-archived = Archived
currencies-saved = Saved.
currencies-deleted = { $code } deleted.
currencies-took-active = { $code } is now the library's currency, and { $former } is offered. Amounts already stored were not converted.
currencies-error-code = Choose a currency from the ISO 4217 list.
currencies-error-rate = Type the rate as a number with up to 5 decimal places, such as 5.4321.
currencies-error-rate-range = The rate must be above zero and at most 99,999.99999.
currencies-error-symbol = The symbol takes 1 to 5 characters.
currencies-error-taken = This currency is already on the list.
currencies-error-unknown = This currency is no longer on the list.
currencies-error-no-active = The library needs its own currency: the first one is active, and the active one stays so until another is made active.
currencies-error-active-deleted = The active currency cannot be deleted. Make another one active first.
currencies-error-in-use = A purchase suggestion is priced in this currency, so it cannot be deleted. Archive it instead.
vendor-error-name-missing = The vendor needs a name.
vendor-error-name-too-long = The vendor's name takes at most 200 characters.
vendor-error-notes-too-long = The notes take at most 2,000 characters.
vendor-error-too-many-contacts = A vendor has at most 50 contacts.
vendor-error-contact-too-long = This contact has a field longer than it takes: name, position and phones up to 100 characters, e-mail up to 254, notes up to 2,000.
vendor-error-contact-email = This e-mail address is not valid: it needs text before and after one @, with no spaces.
vendor-error-contact-claims-email = A contact that receives serial claims needs an e-mail address, since claims are sent by e-mail.
vendor-error-contact-second-primary = Only one contact can be the primary contact for serials.
vendor-error-contact-acquisitions-email = A contact that receives orders or acquisitions claims needs an e-mail address, since they are sent by e-mail.
vendor-error-contact-second-acquisitions-primary = Only one contact can be the primary contact for acquisitions.
vendor-error-field-too-long = A field is longer than it takes: addresses up to 1,000 characters, website up to 255, phone, fax, account number, type and payment methods up to 100.
vendor-error-delivery-too-long = The delivery time takes at most 999 days.
vendor-error-too-many-payment-methods = A vendor names at most 50 payment methods.
vendor-error-too-many-other-names = A vendor has at most 50 other names.
vendor-error-other-name-too-long = An other name takes at most 200 characters.
vendor-error-other-name-same = This other name is the vendor's own name.
vendor-error-other-name-twice = This other name was typed twice.
vendor-error-unknown-currency = There is no currency { $code } on the currencies page.
vendor-error-archived-currency = The currency { $code } is archived, so it is not offered for vendors.
payment-methods-title = Payment methods
payment-methods-back = Back to the vendors
payment-methods-hint = How the library pays its vendors, such as bank slip or card. The list starts empty. A vendor keeps the names it had when they were chosen, so renaming or removing a method here changes no vendor.
payment-methods-list = Methods
payment-methods-empty = No payment methods yet.
payment-methods-name = Name of the payment method
payment-methods-new = New payment method
payment-methods-saved = Saved.
payment-methods-error-name = A payment method needs a name of 1 to 100 characters.
payment-methods-error-taken = Another payment method already has this name.
payment-methods-error-unknown = This payment method is no longer on the list.
vendor-error-unlisted-payment-method = A payment method is not on the library's list. Add it on the payment methods page first.
vendor-error-tax-rate = The tax rate is a percentage from 0 to 99.99, with up to two decimal places.
vendor-error-discount = The discount is a percentage from 0 to 99.9999, with up to four decimal places.
vendor-error-delivery-days = The delivery time is a whole number of days.
vendor-error-in-field = { $field }: { $reason }
vendor-error-unknown = This vendor is no longer on the list.
vendor-error-stale = Someone changed this vendor while you were editing it. Open it again to see the changes.
vendor-error-in-use = { $count ->
    [one] One subscription names this vendor, so it cannot be deleted. Make it inactive instead.
   *[other] { $count } subscriptions name this vendor, so it cannot be deleted. Make it inactive instead.
}
vendor-error-has-baskets = { $count ->
    [one] One basket names this vendor, so it cannot be deleted. Make it inactive instead.
   *[other] { $count } baskets name this vendor, so it cannot be deleted. Make it inactive instead.
}
vendor-error-has-invoices = { $count ->
    [one] One invoice names this vendor, so it cannot be deleted. Make it inactive instead.
   *[other] { $count } invoices name this vendor, so it cannot be deleted. Make it inactive instead.
}
vendor-error-in-contact = Contact { $number }: { $reason }
vendor-error-in-other-name = Other name { $number }: { $reason }
donors-title = Donors
donors-add = New donor
donors-hint = Who gives books and other material to the library, or exchanges them with it. A gift is not a purchase, so a donor is not a vendor.
donors-empty = There are no donors yet. Register whoever gives material to the library, so that their gifts can be thanked and found later. A gift from someone who prefers not to be named needs no donor.
donors-filter = Search by name or number
donors-filter-apply = Search
donors-count = { $total ->
    [0] No donor found.
    [one] 1 donor.
   *[other] { $pages ->
        [one] { $total } donors.
       *[other] { $total } donors. Page { $page } of { $pages }.
    }
}
donors-pages = Pages of donors
donors-back = All donors
donors-new = New donor
donors-record = Donor
donors-deleted = Donor number { $number } was deleted.
donor-name = Name
donor-kind = Person or institution
donor-kind-person = Person
donor-kind-institution = Institution
donor-email = E-mail
donor-phone = Phone
donor-address = Address
donor-notes = Notes for staff
donor-notes-hint = Do not write the number of an identity document here. The library does not need it to keep a gift.
donor-who = Who the donor is
donor-patron-part = When the donor is a patron of the library
donor-card = Card number
donor-card-hint = With the card number, the name, address and contacts come from the patron's record, so leave them blank above. Otherwise, leave the card number blank.
donor-is-patron = This donor is a patron:
donor-called-patron = A patron of the library (donor { $number })
donor-called-erased = Donor { $number }, data erased
donor-registered = Donor number { $number }, registered on { $day }.
donor-withheld-note = This donor is a patron, and your account may not see patrons' data. You can change the library's notes about the donor.
donor-erased-note = The name, address, contacts and notes of this donor were erased. Only the number is left.
donor-gifts = What came from this donor
donor-gifts-new = Register a gift from this donor
donor-saved = The donor was saved.
donor-erased = The donor's data was erased.
donor-other-open = Open that donor
donor-same-name-anyway = Register anyway
donor-erase = Erase this donor's data
donor-erase-warning = The name, address, contacts and notes will be erased, and so will the link to the patron's record, if there is one. The record of the patron does not change. The donor keeps only the number. Use this when the person asks for it, or when the library no longer needs the data.
donor-erase-understood = I understand this cannot be undone
donor-erase-confirm = Erase the data
donor-erase-unconfirmed = Nothing was erased. Tick the box that says you understand it cannot be undone, and send again.
donor-delete = Delete this donor
donor-delete-warning = For a donor registered by mistake. The donor leaves the list, and this cannot be undone.
donor-delete-confirm = Delete the donor
donor-error-name = A donor needs a name. If the donor is a patron, type the card number instead.
donor-error-too-long = { $field }: at most { $limit } characters. Shorten it and save again.
donor-error-email = The e-mail address is not valid. Correct it, or leave it blank.
donor-error-institution-card = An institution has no patron card. Choose "Person", or leave the card number blank.
donor-error-besides-card = With a card number, the name, address and contacts come from the patron's record. Clear those fields, or clear the card number.
donor-error-no-cardholder = No patron has this card number. Check the number, or leave it blank and type the name.
donor-error-already = This patron is already donor number { $number }.
donor-error-same-name = Donor number { $number } already has this name. If this is another one, choose "Register anyway".
donor-error-stale = The donor was changed by someone else while this page was open. Open the donor again and redo the change.
donor-error-erased = This donor's data was erased, so it cannot be changed.
donor-error-unknown = This donor was deleted.
donor-error-has-entries = { $count ->
    [one] One gift or exchange names this donor
   *[other] { $count } gifts or exchanges name this donor
}, so it stays. To remove the person's data, use "Erase the data".
gifts-title = Gifts and exchanges
gifts-add = New gift or exchange
gifts-hint = What came to the library without a purchase: each gift or exchange, with its titles and what became of them. Who gives is among the
gifts-empty = Nothing is registered yet. When someone brings books, register the gift, write its titles down, and decide each one: what stays becomes Items of the library, and what does not stay says where it went.
gifts-of = Only what came from
gifts-of-anyone = See everyone's
gifts-views = Which gifts and exchanges
gifts-waiting = With a title waiting
gifts-all = All
gifts-count = { $total ->
    [0] None found.
    [one] 1 gift or exchange.
   *[other] { $pages ->
        [one] { $total } gifts and exchanges.
       *[other] { $total } gifts and exchanges. Page { $page } of { $pages }.
    }
}
gifts-pages = Pages of gifts and exchanges
gifts-back = All gifts and exchanges
gifts-new = New gift or exchange
gifts-deleted = Gift or exchange number { $number } was deleted.
gift-entry = Gift or exchange
gift-title = Title of a gift or exchange
gift-called = Gift { $number }
gift-called-exchange = Exchange { $number }
gift-anonymous = Not named
gift-entry-part = About this gift or exchange
gift-kind = How it came
gift-kind-gift = Gift
gift-kind-exchange = Exchange with another library or institution
gift-donor = Donor
gift-donor-hint = Type the name or the number of the donor. Leave it blank when the person prefers not to be named. For someone not registered yet:
gift-donor-which = Which donor is it?
gift-donor-choice = { $name } ({ $kind }, number { $number })
gift-branch = Branch that received it
gift-received-on = Received on
gift-note = Notes for staff
gift-note-hint = This note is erased with the donor's data. Do not write the number of an identity document here.
gift-saved = The gift or exchange was saved.
gift-delete = Delete this gift or exchange
gift-delete-warning = For one registered by mistake. It goes with its titles, and this cannot be undone. One with an accepted title is not deleted.
gift-delete-confirm = Delete
gift-copies-waiting = Copies waiting
gift-copies-accepted = Accepted
gift-copies-refused = Refused
gift-titles = Titles
gift-titles-none = No title written down yet.
gift-titles-summary = Copies: { $waiting } waiting, { $accepted } accepted, { $refused } refused.
gift-title-add = Write down a title
gift-title-add-hint = Read the ISBN with the scanner. When the catalog already has it, the title comes from there. Otherwise, type the title.
gift-title-add-button = Add title
gift-title-isbn = ISBN
gift-title-title = Title
gift-title-author = Author
gift-title-year = Year
gift-title-copies = Copies
gift-title-added = Added: { $title }
gift-title-decided = { $title }: { $decision }
gift-title-removed = The title was taken out.
gift-title-edit = Correct what was written down
gift-title-items = See the Items
gift-title-remove = Take this title out
gift-title-remove-warning = For a title written down by mistake. A title the library does not keep is refused, so that where it went stays on record.
gift-title-remove-confirm = Take the title out
gift-decision = Decision
gift-decision-waiting = Waiting
gift-decision-accepted = Accepted on { $day }, { $items }
gift-decision-items = { $count ->
    [0] with no Item left in the catalog
    [one] 1 Item
   *[other] { $count } Items
}
gift-decision-refused = Refused on { $day }: { $destination }
gift-papers = Papers for the donor
gift-papers-hint = Each opens in a new tab, ready to print. They say what became of the titles until now, so print them again after deciding the others.
gift-papers-agreement = Agreement
gift-papers-thanks = Letter of thanks
gift-papers-anonymous = There is no agreement and no letter of thanks, since nobody was named. To print them, fill in the donor below.
gift-papers-erased = There is no agreement and no letter of thanks, since the donor's data was erased.
gift-papers-nothing = There will be an agreement and a letter of thanks once a title is written down that does not go back to who brought it.
gift-papers-withheld = The donor is a patron of the library, and your account may not see patrons. Someone who works at the circulation desk can print the agreement and the letter of thanks.
gift-agreement-title = Gift agreement { $number }
gift-agreement-title-exchange = Exchange agreement { $number }
gift-agreement-received = Received on { $day }
gift-agreement-opening = { $donor } gives the material listed below, freely and without payment, and declares that it is theirs to give. Received by: { $branch }.
gift-agreement-opening-exchange = { $donor } hands over the material listed below in exchange, and declares that it is theirs to give. Received by: { $branch }.
gift-agreement-rows = Material received
gift-agreement-terms = The material that stays belongs to the library, which decides what joins its collection. What does not join it may be returned, passed on to another library, school or person, or discarded.
gift-paper-refused = Material the library did not keep
gift-paper-document = Identity document:
gift-paper-signed-on = Place and date:
gift-thanks-title = Thank you
gift-thanks-opening = { $copies ->
    [one] On { $day } we received your gift of one book or other material. Thank you for thinking of the library and of everyone who uses it.
   *[other] On { $day } we received your gift of { $copies } books and other materials. Thank you for thinking of the library and of everyone who uses it.
}
gift-thanks-opening-exchange = { $copies ->
    [one] On { $day } we received the book or other material that you sent in exchange. Thank you for sharing your collection with our library.
   *[other] On { $day } we received the { $copies } books and other materials that you sent in exchange. Thank you for sharing your collection with our library.
}
gift-thanks-rows = Now in our collection
gift-thanks-closing = You are always welcome here.
gift-accept = Accept this title
gift-accept-search-hint = The books that stay need a record in the catalog. Choose one the library has, bring one from a source, or type a new one.
gift-accept-record = Record in the catalog
gift-accept-other = Use another record
gift-accept-new-hint = The record is created when the title is accepted. The cataloger reviews it later.
gift-accept-copies = Copies that stay
gift-accept-copies-hint = When fewer stay than came, the others keep waiting for a decision.
gift-accept-items = Items
gift-accept-items-hint = One Item for each copy that stays, available at once, with these fields. The place of the last title accepted comes filled in.
gift-accept-confirm = Accept the title
gift-refuse = Refuse this title
gift-refuse-hint = No Item is made. You can change your mind later.
gift-refuse-confirm = Refuse the title
gift-destination = Where it goes
gift-destination-returned = Back to who brought it
gift-destination-passed-on = On to another library, school or person
gift-destination-discarded = To recycling
gift-reopen = Put it back to wait
gift-reopen-hint = The title waits for a decision again, and can be accepted or refused.
gift-accepted-hint = The title is part of the collection. To decide it again, first delete the Items made from it.
gift-error-too-long = { $field }: at most { $limit } characters. Shorten it and save again.
gift-error-not-yet = The day it came is after today. Correct the date.
gift-error-day = Say the day it came.
gift-error-branch = Choose the branch that received it.
gift-error-exchange = An exchange needs to say who it was made with. Type the donor, or choose "Gift".
gift-error-title = Type the title of the book.
gift-error-copies = Copies are a number from 1 to 1,000, and no more than came.
gift-error-isbn = This is not a valid ISBN. Type the title of the book, and correct the ISBN or leave it as it is printed.
gift-error-isbn-new = The catalog does not have this ISBN yet. Type the title of the book.
gift-error-destination = Choose where the title goes.
gift-error-entry-gone = This gift or exchange was deleted.
gift-error-title-gone = This title was taken out.
gift-error-stale = This was changed by someone else while the page was open. Open the page again and redo the change.
gift-error-donor-unknown = No donor has this name or number. Check it, register the donor, or leave the field blank when the person prefers not to be named.
gift-error-donor-several = More than one donor has this in the name. Choose one below.
gift-error-donor-erased = This donor's data was erased, so it cannot be named in another gift. Leave the field blank, or register the donor again.
gift-error-full = This gift already has 2,000 titles. Register another one for the rest.
gift-error-accepted = This title was already accepted.
gift-error-waiting = This title already waits for a decision.
gift-error-has-accepted = { $count ->
    [one] A title was accepted
   *[other] { $count } titles were accepted
}, so this gift or exchange is not deleted: the Items say they came in it.
gift-error-has-items = { $count ->
    [one] An Item made from this title is still in the catalog
   *[other] { $count } Items made from this title are still in the catalog
}. Delete them first.
gift-error-record-gone = This record is no longer in the catalog. Search for another.

vendors-title = Vendors
vendors-add = New vendor
vendors-hint = The agencies, bookshops and publishers the library subscribes through or buys from. Claims for late serial issues go by e-mail to the contacts marked to receive them.
vendors-empty = No vendors yet. Add the agencies and publishers the library subscribes through, with the contacts that receive claims.
vendors-filter = Find by name or other name
vendors-show-inactive = Show inactive vendors
vendors-filter-apply = Filter
vendors-count = { $total ->
    [one] { $shown } of { $total } vendor
   *[other] { $shown } of { $total } vendors
}
vendors-range = Vendors { $first } to { $last } of { $total }, by name
vendors-name = Name
vendors-state = State
vendors-contacts = Contacts
vendors-invoices = Invoices
vendors-other-names = Also { $names }
vendors-active = Active
vendors-inactive = Inactive
vendors-contact-count = { $count ->
    [0] None
    [one] { $count } contact
   *[other] { $count } contacts
}
vendors-back = All vendors
vendors-new = New vendor
vendors-record = Vendor
vendors-saved = The vendor was saved.
vendors-deleted = The vendor { $name } was deleted.
vendor-details = Vendor
vendor-subscriptions = { $count ->
    [0] No subscription names this vendor.
    [one] See the subscription that names this vendor
   *[other] See the { $count } subscriptions that name this vendor
}
vendor-active = Active
vendor-active-hint = An inactive vendor stays on the subscriptions that name it, but is not offered for new ones.
vendor-notes = Notes for staff
vendor-address-group = Address and phone
vendor-postal-address = Postal address
vendor-physical-address = Physical address
vendor-phone = Phone
vendor-fax = Fax
vendor-website = Website
vendor-website-open = Open the website
vendor-account-number = Library's account number
vendor-kind = Type
vendor-kind-example = such as bookshop or publisher
vendor-ordering-group = Ordering
vendor-list-currency = Currency of list prices
vendor-invoice-currency = Currency of invoices
vendor-library-currency = The library's currency
vendor-currency-active = (the library's)
vendor-currency-archived = (archived)
vendor-list-includes-tax = List prices include tax
vendor-invoice-includes-tax = Invoice prices include tax
vendor-tax-rate = Tax rate (%)
vendor-discount = Discount (%)
vendor-delivery-days = Delivery time (days)
vendor-payment-methods = Payment methods
vendor-payment-methods-none = The library's list of payment methods is empty. Add them on its page:
vendor-other-names = Other names
vendor-other-names-hint = Names the vendor is also known by, such as a former name or a trade name.
vendor-other-name = Other name
vendor-add-other-name = Add other name
vendor-remove-other-name = Remove
vendor-contacts = Contacts
vendor-contacts-hint = A contact that receives serial claims, orders or acquisitions claims needs an e-mail address. Mark one contact as the primary contact for serials and one for acquisitions.
vendor-contact = Contact
vendor-contact-name = Name
vendor-contact-position = Position
vendor-contact-email = E-mail
vendor-contact-phone = Phone
vendor-contact-other-phone = Other phone
vendor-contact-notes = Notes
vendor-contact-claims = Receives serial claims
vendor-contact-primary = Primary contact for serials
vendor-contact-orders = Receives orders
vendor-contact-acquisitions-claims = Receives acquisitions claims
vendor-contact-acquisitions-primary = Primary contact for acquisitions
vendor-add-contact = Add contact
vendor-remove-contact = Remove contact
vendor-cancel = Cancel
vendor-delete = Delete this vendor
vendor-delete-warning = The vendor and its contacts will be deleted. To keep it on record without offering it, untick "Active" instead.
vendor-delete-confirm = Delete the vendor
contracts-title = Contracts
contracts-of = Contracts of { $vendor }
contracts-hint = The agreements with this vendor and the days they are in force. A basket can name a contract that has not ended.
contracts-empty = No contracts yet.
contracts-name = Name
contracts-description = Description
contracts-start = Start
contracts-end = End
contracts-ended = ended
contracts-manage = Change the contracts
contracts-back = Back to the vendor
contracts-edit-link = Change
contracts-new = New contract
contracts-edit = Change the contract
contracts-saved = The contract was saved.
contracts-deleted = The contract was deleted.
contracts-delete = Delete this contract
contracts-delete-warning = The contract will be deleted.
contracts-delete-confirm = Delete the contract
contract-error-name-missing = The contract needs a name.
contract-error-name-too-long = The contract's name takes at most 50 characters.
contract-error-description-too-long = The description takes at most 2,000 characters.
contract-error-start-missing = The contract needs a start day.
contract-error-end-missing = The contract needs an end day.
contract-error-end-before-start = The contract ends before it starts.
contract-error-unknown = This contract is no longer on the list.
contract-error-in-use = { $count ->
    [one] One basket names this contract, so it cannot be deleted.
   *[other] { $count } baskets name this contract, so it cannot be deleted.
}
baskets-title = Baskets
baskets-hint = Orders start here: choose the vendor, then open one of its baskets or start a new one. A basket gathers the lines sent to the vendor together.
baskets-no-vendors = No vendors yet. Add one on the vendors page first.
baskets-count = { $open ->
    [0] no open baskets
    [one] one open basket
   *[other] { $open } open baskets
}, { $closed ->
    [0] none closed
    [one] one closed
   *[other] { $closed } closed
}
baskets-of = Baskets of { $vendor }
vendor-baskets = This vendor's baskets
vendor-receive-shipment = Receive a shipment
vendor-invoices = { $count ->
    [0] No invoices
    [one] One invoice
   *[other] { $count } invoices
}
baskets-back = All vendors
baskets-new = New basket
basket-record = Basket
baskets-vendor-inactive = This vendor is inactive, so it takes no new basket.
baskets-empty = No baskets yet.
basket-new = New basket for { $vendor }
basket-default-name = { $vendor } { $day }
basket-back = Back to the baskets of { $vendor }
basket-name = Name
basket-created = Created on
basket-state-open = open
basket-state-standing = standing
basket-state-closed = closed on { $day }
basket-header = Basket details
basket-billing-branch = Billing branch
basket-delivery-branch = Delivery branch
basket-managing-branch = Managing branch
basket-no-branch = None
basket-items-made = Items are made
basket-items-made-default = { $moment } (the library's default)
basket-items-made-ordering = When ordering
basket-items-made-receiving = When receiving
basket-items-made-cataloguing = When cataloging
basket-contract = Contract
basket-no-contract = No contract
basket-standing = Standing basket
basket-standing-hint = A standing basket stays open for titles bought again and again, one copy per line, and is never closed.
basket-note = Note for staff
basket-vendor-note = Note for the vendor
basket-users = Who else manages this basket
basket-users-hint = Besides whoever created it, these staff members may change the basket. Staff with permission for every basket always may.
basket-users-none = No other staff accounts are active.
basket-users-save = Save the managers
basket-saved = The basket was saved.
basket-users-saved = The basket's managers were saved.
basket-vendor = Vendor
basket-creator = Created by
basket-creator-gone = an account that no longer exists
basket-closed = Closed on
basket-managed-by = Only { $creator }, the basket's managers and staff with permission for every basket may change this basket.
basket-error-name-missing = The basket needs a name.
basket-error-name-too-long = The basket's name takes at most 50 characters.
basket-error-note-too-long = The note for staff takes at most 2,000 characters.
basket-error-vendor-note-too-long = The note for the vendor takes at most 2,000 characters.
basket-error-unknown = This basket no longer exists.
basket-error-stale = Someone changed this basket while you were editing it. Open it again to see the changes.
basket-error-not-yours = Only the basket's creator, its managers and staff with permission for every basket may change it.
basket-error-unknown-vendor = This vendor is no longer on the list.
basket-error-inactive-vendor = This vendor is inactive, so it takes no new basket.
basket-error-unknown-contract = This contract is not one of the vendor's.
basket-error-contract-ended = This contract has ended. Choose one in force, or none.
basket-error-unknown-branch = This branch is no longer on the list.
basket-error-unknown-staff = A staff account chosen no longer exists.
basket-error-already-closed = This basket is closed already.
basket-error-not-closed = This basket is open, so there is nothing to reopen.
basket-error-standing = A standing basket stays open and is never closed.
basket-error-no-lines = A basket without lines cannot be closed.
basket-error-uncertain-price = A line's price is marked uncertain. Confirm the price before closing the basket.
basket-error-nothing-to-order = No line is new or ordered, so there is nothing to order.
basket-error-no-orders-contact = The vendor has no contact marked to receive orders.
basket-error-mail-address = The address the order went to does not read as an e-mail address.
basket-error-has-documents = A basket with documents is not deleted. Delete its documents first, on the Documents page of the basket.
invoice-error-number-missing = The invoice needs a number.
invoice-error-number-too-long = The invoice's number takes 1 to 100 characters.
invoice-error-already-closed = This invoice is closed already.
invoice-error-not-closed = This invoice is open, so there is nothing to reopen.
invoice-error-unknown = This invoice no longer exists.
invoice-error-stale = Someone changed this invoice meanwhile. Read it again and repeat the change.
invoice-error-unknown-vendor = This vendor is no longer on the list.
invoice-error-unknown-fund = This fund no longer exists.
invoice-error-fund-closed = The fund's budget is inactive or locked.
invoice-error-fund-not-yours = You may not use this fund.
invoice-error-day = Type a day, or leave it empty.
invoice-error-shipping = Type the shipping cost as an amount, such as 12.50, or leave it empty.
invoice-error-vendor-missing = Choose the vendor.
invoice-error-merge-alone = Choose at least two invoices to merge.
invoice-error-merge-too-many = Merge at most 100 invoices into one at a time.
invoice-error-merge-vendors = The invoices to merge must all be from the same vendor.
invoice-error-merge-states = The invoices to merge must be all open or all closed.
invoice-error-has-lines = An invoice with received lines is not deleted.
invoice-error-has-documents = An invoice with documents is not deleted. Delete its documents first, on the Documents page of the invoice.
invoice-error-fields-differ = These invoices have different values in a field of the library that takes only one, or more values than it takes. Open the page Fields of the library of each invoice, leave there the value that is right, and merge again.
invoice-merge-title = Merge invoices
invoice-merge-kept = Kept
invoice-merge-keep = Keep this one
invoice-merge-this = This one stays
invoice-merge-header = The invoice that stays
invoice-merge-hint = The invoice that stays takes the details below. The adjustments of the others move to it, and the others are deleted.
invoice-merge = Merge
invoice-merge-choose = Choose
invoice-merge-choose-one = Choose { $number }
invoice-merge-pick-hint = Choose two or more invoices of the same vendor, all open or all closed.
invoice-merge-selected = Merge the chosen invoices
invoice-merged = Invoices merged.
invoices-title = Invoices
invoices-new = New invoice
invoice-record = Invoice
invoices-filter = Filter
invoices-any-vendor = Any vendor
invoices-words = Search
invoices-words-hint = Words of the number, the vendor, or the title, author or publisher of a record received; or an ISBN.
invoices-shipped-from = Shipped from
invoices-shipped-to = Shipped until
invoices-billed-from = Billed from
invoices-billed-to = Billed until
invoices-any-state = Open or closed
invoices-open = Open
invoices-closed = Closed
invoices-count = { $count ->
    [0] No invoice found.
    [one] One invoice found.
   *[other] { $count } invoices found.
}
invoices-pages = Pages of the list
invoices-previous = Previous page
invoices-next = Next page
invoices-back = All invoices
invoice-vendor = Vendor
invoice-number = Number
invoice-shipped = Shipment date
invoice-billed = Billing date
invoice-shipping = Shipping cost
invoice-shipping-fund = Fund of the shipping cost
invoice-no-fund = No fund
invoice-no-day = None
invoice-state = State
invoice-open = Open
invoice-closed-on = Closed on { $day }
invoice-received = Received
invoice-received-count = { $records ->
    [one] One record
   *[other] { $records } records
}, { $copies ->
    [one] one copy
   *[other] { $copies } copies
}
invoice-lines-title = Lines received
invoice-lines-none = No line was received on this invoice.
invoice-receive-lines = Receive lines into this invoice
invoice-line-basket = Basket
invoice-line-received-on = Received on
invoice-line-actual = Actual cost of one copy
invoice-line-invoice-price = { $amount } { $currency } on the invoice
invoice-grand-total = Lines, adjustments and shipping
invoice-grand-total-no-lines = Adjustments and shipping: { $amount }
shipments-heading = Receive a shipment from { $vendor }
shipments-back = Back to the vendor
shipments-title = Receive a shipment
shipments-open = Open invoices
shipments-all = All invoices
shipments-show-closed = Show the closed invoices too
shipments-hide-closed = Show only the open invoices
shipments-none = This vendor has no invoice to list.
shipments-new = New invoice
shipments-create = Create the invoice
receiving-heading = Receive into invoice { $number }
receiving-back = Back to the vendor's shipments
receiving-title = Receive into an invoice
receiving-invoice = The invoice
receiving-closed = This invoice is closed, so it receives nothing more.
receiving-closed-link = Open the invoice to reopen it
receiving-read = Book code
receiving-read-hint = Read the ISBN on the back cover, or the barcode of an Item already labelled. The line that waits for it opens with the copies filled in.
receiving-read-find = Find the line
receiving-read-answer = What the code is for
receiving-read-several = { $count } lines of this vendor wait for this book. Choose the one to receive.
receiving-read-not-a-book = “{ $code }” is not an ISBN nor the barcode of an Item. Read the code on the back cover again, or look for the line by its title.
receiving-read-not-awaited = No line of this vendor waits for the book { $code }.
receiving-read-title-not-awaited = No line of this vendor waits for “{ $title }” ({ $code }).
receiving-read-here = Copies already received on this invoice
receiving-read-close = Close the basket { $name }, which has it and is still open
receiving-read-order = Order it in the basket { $name }
receiving-read-new-basket = Order it in a new basket
receiving-read-add-copies = Add copies in the catalog, without an order
receiving-read-catalog = Catalog it, without an order
receiving-read-ways-hint = A line is received after its basket is closed, except in a standing basket. Then read the book again.
receiving-labels = Put the Items of this invoice in a label batch
receiving-awaiting = Lines waiting to be received
receiving-awaiting-none = No line of this vendor waits to be received.
receiving-filter-title = Title
receiving-filter-isbn = ISBN
receiving-filter-basket = Basket
receiving-filter = Filter
receiving-copies = Copies received
receiving-copies-of = { $received } of { $quantity }
receiving-copies-standing = Standing order
receiving-receive = Receive
receiving-by-fund = Received by fund
receipt-saved = Copies received.
receipt-saved-title = “{ $title }”: { $copies ->
    [1] 1 copy received.
   *[other] { $copies } copies received.
}
receipt-undone = Receipt undone: the copies await receiving again.
receipt-already-saved = This receipt was already recorded. Nothing was received twice.
receipt-already-undone = This receipt was already undone. Nothing else changed.
receiving-undo = Undo receipt
receiving-undo-column = Undo
receipt-heading = Receive { $title }
receipt-back = Back to the invoice's receiving page
receipt-form-title = Receipt
receipt-copies = Copies received
receipt-day = Day received
receipt-price = Actual cost of one copy
receipt-currency = Currency of the cost
receipt-currency-active = { $code } (the library's)
receipt-tax-rate = Tax rate on receiving (%)
receipt-replacement = Replacement price
receipt-note = Internal note
receipt-items = Items that came
receipt-items-hint = Tick as many Items as the copies received. They leave the order with this receipt.
receipt-item = { $barcode } ({ $library })
receipt-item-no-barcode = Item { $id }, no barcode ({ $library })
receipt-made-title = Items made now
receipt-made-hint = This basket makes its Items on receiving: one Item for each copy received, available, with these fields.
receipt-items-missing = This basket makes its Items on receiving: choose at least their library and circulation policy.
receipt-items-not-now = This basket does not make Items on receiving, so the receipt takes no Item fields.
receipt-suggestion-title = Purchase suggestion
receipt-suggestion-reader = { $name } (card { $card })
receipt-suggestion-hint = Receiving makes this suggestion available and sends the patron the "available" notice, with the reason chosen.
receipt-suggestion-available = This suggestion is available already: receiving sends no other notice.
receipt-suggestion-reason = Reason for the patron
receipt-save = Receive
receipt-fact-basket = Basket
receipt-fact-fund = Fund
receipt-fact-copies = Copies
receipt-fact-estimated = Estimated cost of one copy
receipt-fact-unit = Unit price on ordering
receipt-error-copies = Type the number of copies received, a whole number.
receipt-error-day = Type the day received as a date.
receipt-error-price = Type the cost as an amount, such as 12.50.
receipt-error-tax-rate = Type the tax rate as a percentage from 0 to 99.99.
receipt-error-replacement = Type the replacement price as an amount.
receipt-error-fund = Choose a fund.
invoice-heading = Invoice { $number }
invoice-new-heading = New invoice
invoice-choose-vendor = Choose the vendor
invoice-header = Invoice details
invoice-saved = Invoice saved.
invoice-deleted = Invoice { $number } deleted.
invoice-close = Close invoice
invoice-close-hint = A closed invoice receives no more orders. Its details can still be changed.
invoice-reopen = Reopen invoice
invoice-reopen-hint = Reopening lets the invoice receive orders again.
invoice-delete = Delete invoice
invoice-delete-warning = The invoice is deleted for good.
invoice-delete-confirm = Delete this invoice
invoice-duplicate-warning = { $count ->
    [one] This vendor already has an invoice with this number:
   *[other] This vendor already has { $count } invoices with this number:
}
invoice-duplicate-shipped = { $number }, shipped on { $day }
invoice-duplicate-confirm = Check the number. Saving again keeps it anyway.
invoice-save-anyway = Save anyway
adjustment-error-empty = Give the adjustment an amount or a reason.
adjustment-error-amount = Type the amount as a number, such as 12.50 or -3.00 for a credit.
adjustment-error-reason = The reason takes up to 100 characters.
adjustment-error-note = The note takes up to 2,000 characters.
adjustment-error-unknown = This adjustment no longer exists. Reload the page.
adjustment-reasons-error-name = Give the reason a name of 1 to 100 characters.
adjustment-reasons-error-taken = Another reason already has this name.
adjustment-reasons-error-unknown = This reason no longer exists. Reload the page.
adjustments-title = Adjustments
adjustments-hint = Charges and credits beside the lines, such as a discount or a handling fee. An adjustment that encumbers counts as ordered on its fund while the invoice is open; every adjustment counts as spent once it closes.
adjustments-none = No adjustments.
adjustments-total = Adjustments in all: { $amount }
adjustment-new = New adjustment
adjustment-amount = Amount
adjustment-reason = Reason
adjustment-no-reason = No reason
adjustment-fund = Fund
adjustment-note = Note
adjustment-encumber = Encumber while the invoice is open
adjustment-yes = Yes
adjustment-no = No
adjustment-add = Add adjustment
adjustment-delete = Delete adjustment
adjustment-saved = Adjustments saved.
adjustment-reasons-title = Reasons for adjustments
adjustment-reasons-hint = Why an invoice is adjusted, such as a discount or a handling fee. The list starts empty. An adjustment keeps the reason it was given, so renaming or removing a reason here changes no adjustment.
basket-lines = Lines
basket-add-line = Add a line
basket-lines-none = No lines yet.
basket-line-removed = The line was removed.
basket-close = Close the basket
basket-close-hint = Closing marks the lines as ordered. No line can be added or changed until the basket is reopened.
basket-reopen = Reopen the basket
basket-reopen-hint = Reopening turns the lines that are not complete or cancelled back into new lines that can be changed.
basket-delete-title = Delete the basket
basket-delete-hint = Deleting cancels each line that is not cancelled, as cancelling a line does, then deletes the basket and its lines. It cannot be undone.
basket-delete-records = Delete the lines' records too, when no other line, subscription or Item uses them
basket-delete = Delete the basket
basket-deleted = The basket was deleted.
basket-deleted-line = { $title }: { $text }
basket-close-into-group = Put the basket in a new closed basket group with the same name
basket-reopen-grouped = This basket is in a basket group, so it cannot be reopened. Take it out of the group first.
basket-in-group = Basket group
basket-in-group-is = { $name } ({ $state })
basket-error-grouped = The basket is in a basket group, so it cannot be reopened.
basket-groups-link = Basket groups
basket-groups-of = Basket groups of { $vendor }
basket-groups-back = Back to the baskets
basket-groups-new = New group
basket-group-record = Basket group
basket-groups-hint = A group gathers closed baskets of this vendor to be sent together, with where the library is billed and where the Items are delivered.
basket-groups-empty = No basket groups yet.
basket-group-new-title = New basket group of { $vendor }
basket-group-back = Back to the groups of { $vendor }
basket-group-name = Group name
basket-group-baskets = Baskets
basket-group-count = { $count ->
    [one] 1 basket
   *[other] { $count } baskets
}
basket-group-delivery = Delivery
basket-group-delivery-unsaid = Not said
basket-group-delivery-place = Delivery place, when it is not a branch
basket-group-delivery-comment = Delivery comment
basket-group-delivery-hint = Choose a delivery branch or type a place, not both.
basket-group-no-baskets = This vendor has no closed basket outside other groups.
basket-group-baskets-hint = Only closed baskets that are in no other group are offered. Saving makes the ticked baskets the group's whole list.
basket-group-close-on-save = Close the group when saving
basket-group-state-open = Open
basket-group-state-closed = Closed
basket-group-close = Close the group
basket-group-close-hint = A closed group is ready to be sent; reopen it to change it.
basket-group-reopen = Reopen the group
basket-group-reopen-hint = Reopening lets the group's fields and baskets change again.
basket-group-delete = Delete the group
basket-group-delete-hint = Deleting the group keeps its baskets, which leave it.
basket-group-print = Print the order (PDF)
basket-group-close-and-print = Close and print
basket-group-order-title = Order · { $name }
basket-group-order-vendor = Vendor
basket-group-order-isbn = ISBN
basket-group-order-total = Order total
basket-group-saved = The group was saved.
basket-group-closed = The group was closed.
basket-group-reopened = The group was reopened.
basket-group-deleted = The group was deleted. Its baskets were kept.
basket-group-error-delivery-both = Choose a delivery branch or type a place, not both.
basket-group-error-name-missing = Give the group a name.
basket-group-error-name-too-long = The group's name takes at most 50 characters.
basket-group-error-place-too-long = The delivery place takes at most 1,000 characters.
basket-group-error-comment-too-long = The delivery comment takes at most 255 characters.
basket-group-error-unknown = This basket group no longer exists.
basket-group-error-unknown-vendor = This vendor no longer exists.
basket-group-error-unknown-branch = This branch no longer exists.
basket-group-error-unknown-basket = One of the baskets no longer exists.
basket-group-error-other-vendor = One of the baskets belongs to another vendor.
basket-group-error-basket-open = Only closed baskets go into a group.
basket-group-error-too-many = A group holds at most 500 baskets.
basket-group-error-closed = The group is closed. Reopen it to change it.
basket-group-error-not-closed = The group is already open.
basket-group-error-stale = Someone changed this group since you opened it. Check it and try again.
basket-closed-now = The basket was closed.
basket-reopened = The basket was reopened.
basket-send-order = Send the order
basket-send-order-hint = Sends the lines that are new or ordered by e-mail to the vendor's contacts for orders, the primary one first.
basket-order-mail-sent = The order was sent to the vendor.
basket-order-mail-failed = The order could not be sent; nothing was recorded. Check the mail server and try again.
basket-order-mail-unrecorded = The order was sent, but the basket could not record it. Do not send it again.
basket-order-mailed = Order sent
basket-order-mailed-to = { $day } to { $address }
basket-line-total = Total with tax
basket-totals = Totals
basket-totals-in = Totals in { $currency }
basket-totals-group = Lines
basket-totals-excluded = Without tax
basket-totals-tax = Tax
basket-totals-included = With tax
basket-totals-all = All lines
basket-totals-rate = Tax rate { $rate }%
order-line-new = New line
order-line-name = Order line
order-line-back = Back to the basket { $basket }
order-line-pick-intro = Find the record to order with the catalog search, then choose it. The line's fund, quantity and prices come next.
order-line-pick-search = Title, author, ISBN or other words
order-line-pick-find = Search
order-line-pick-none = No record matches “{ $search }”.
order-line-header = Line details
order-line-record = Record
order-line-fund = Fund
order-line-choose-fund = Choose a fund
order-line-no-funds = No fund you may order from is in an active budget that is not locked.
order-line-quantity = Copies
order-line-currency = Currency of the list price
order-line-list-price = List price of one copy
order-line-discount = Discount (%)
order-line-tax-rate = Tax rate (%)
order-line-replacement = Replacement price
order-line-unit = Actual unit price
order-line-delivery = Expected on
order-line-uncertain = The price is uncertain
order-line-note = Note for staff
order-line-vendor-note = Note for the vendor
order-line-prices-hint = The retail price is the list price at the currency's rate, and the estimated cost takes the discount off it. Leave the replacement and actual unit prices empty to use those. A standing basket orders one copy a line.
order-line-remove = Remove this line
order-line-saved = The line was saved.
order-line-read-only = Only staff who manage the basket change its lines, and only while the basket is open.
order-line-status = Status
order-line-relations = What this order is related to
relation-column-origin = Where it comes from
relation-column-result = What came of it
relation-kind-suggestion = Suggestion
relation-line-number = Line { $number }
relation-line-copies = { $received } of { $quantity } received
relation-order-of = order of
relation-ordered-as = ordered in
relation-in-basket = in the basket
relation-has-line = has the line
relation-paid-by = paid by
relation-pays-for = pays for
relation-part-of = part of
relation-received-in-part = received in part
relation-received-on = received on
relation-received = brought
relation-buys = buys
relation-bought-by = bought by
relation-from-line = made from
relation-broken-cancelled = cancelled
relation-part-copies = { $count ->
    [one] { $count } copy
   *[other] { $count } copies
}
relation-part-invoice = on invoice { $number }
relation-more-parts = { $count ->
    [one] { $count } other part received
   *[other] { $count } other parts received
}
order-line-status-new = new
order-line-status-ordered = ordered
order-line-status-partial = partly received
order-line-status-complete = complete
order-line-status-cancelled = cancelled
order-line-created = Created on
order-line-currency-rate = { $code } at { $rate }
order-line-retail = Retail price
order-line-replacement-price = Replacement price
order-line-estimated = Estimated cost of one copy
order-line-unit-included = Unit price with tax
order-line-unit-excluded = Unit price without tax
order-line-tax-value = Tax on the line
order-line-uncertain-fact = Price
order-line-uncertain-yes = uncertain
order-line-error-fund-missing = Choose the fund that pays for the line.
order-line-error-quantity = A line orders 1 to 1,000 copies.
order-line-error-price = Type the price as a number, such as 12.50.
order-line-error-discount = Type the discount as a percentage below 100, such as 10 or 12.5.
order-line-error-tax-rate = Type the tax rate as a percentage from 0 to 99.99, such as 5 or 7.5.
order-line-error-delivery = Type the expected day as a date.
order-line-error-note-too-long = The note for staff takes at most 2,000 characters.
order-line-error-vendor-note-too-long = The note for the vendor takes at most 2,000 characters.
receipt-error-not-awaited = This line does not wait to be received.
receipt-error-no-copies = Receive at least one copy.
receipt-error-too-many = More copies than the line still awaits.
receipt-error-unknown-line = There is no such order line.
receipt-error-line-stale = Someone changed this line since you opened it. Open it again.
receipt-error-other-vendor = This line belongs to another vendor's basket.
receipt-error-invoice-closed = The invoice is closed, so it receives no more lines.
receipt-error-note-too-long = The note takes at most 2,000 characters.
receipt-error-not-foreign = Choose another currency of the registry, with a rate other than 1.
receipt-error-items-ticked = Tick as many Items as the copies received, or every Item the line still has on order when it has fewer.
receipt-error-item-not-on-line = An Item ticked is no longer on order on this line. Open the line again.
receipt-error-suggestion-reason = The reason takes at most 100 characters.
receipt-undo-error-not-received = This line is not received, so there is no receipt to undo.
receipt-undo-error-parent-received = The line this one was split from was received since. Undo that line's receipt first.
receipt-undo-error-parent-gone = The line this one was split from no longer exists, so its receipt stays.
receipt-undo-error-invoice-closed = The receipt is on a closed invoice. Reopen the invoice to undo it.
receipt-undo-error-item-kept = An Item made on receiving cannot be deleted (it is on loan, asked for by a hold, linked or in transit), so the receipt stays.
order-line-error-unknown = This line no longer exists.
order-line-error-stale = Someone changed this line while you were editing it. Open it again to see the changes.
order-line-error-unknown-basket = This basket no longer exists.
order-line-error-not-yours = Only the basket's creator, its managers and staff with permission for every basket may change its lines.
order-line-error-basket-closed = The basket is closed, so its lines are not changed here.
order-line-error-not-new = This line is no longer new, so it is not changed or removed here.
order-line-error-unknown-record = This record no longer exists.
order-line-error-unknown-fund = This fund no longer exists.
order-line-error-fund-not-yours = You may not order from this fund.
order-line-error-fund-closed = This fund's budget is not active or is locked, so it takes no new orders.
order-line-error-unknown-currency = This currency is not offered. Choose another.
order-line-error-record-refused = The catalog refused this record. Check its fields and try again.
order-line-error-unknown-suggestion = This suggestion no longer exists.
order-line-error-suggestion-not-accepted = This suggestion is no longer accepted, so no line is ordered for it.
order-line-error-unknown-subscription = This subscription no longer exists.
order-line-error-subscription-record = This subscription is of another record than the line's.
order-line-error-subscription-on-order = This subscription already has a line on order that has not been received.
order-line-error-subscription-vendor = This subscription is bought through another vendor.
order-line-error-fund-warned = This line takes its fund past its limits. Read the fund's warnings below, then save anyway or change the line.
order-line-error-already-cancelled = This line is already cancelled.
order-line-error-received = Copies of this line were received, so it stays with its vendor.
order-line-error-same-basket = The line is already in that basket.
order-line-error-no-lines = Choose at least one line.
order-line-error-too-many-lines = Choose at most 500 lines at once.
order-line-error-record-deleted = A chosen line's record was deleted, so it cannot be copied.
order-line-transfer-link = Move to another vendor
order-line-transfer-title = Move the line to another vendor
order-line-transfer-back = Back to the line { $title }
order-line-transfer-hint = The line is cancelled here, and a copy with the same record, fund and prices goes to the open basket you choose, with its Items and the suggestion it was ordered for.
order-line-transfer-vendor = Vendor
order-line-transfer-show-baskets = Show its open baskets
order-line-transfer-no-vendor = No vendor has an open basket.
order-line-transfer-basket = Open basket
order-line-transfer-no-basket = This vendor has no other open basket.
order-line-transfer = Move the line
order-line-transferred = The line was moved here; the old line is cancelled.
order-line-moved-from = Moved from
order-line-moved-to = Moved to
order-line-moved-text = { $vendor } · { $basket }, { $day }
order-line-cancel-title = Cancel the line
order-line-cancel-hint = Cancelling deletes the line's Items, unless something such as a loan or a hold keeps one, and sets the suggestion it was ordered for back to accepted. The line stays in the basket, cancelled.
order-line-cancel-reason = Reason for cancelling
order-line-cancel-no-reason = No reason given
order-line-cancel-reasons-link = Add reasons for cancelling
order-line-cancel-delete-record = Delete the record too, when no other line, subscription or Item uses it
order-line-cancel = Cancel the line
order-line-cancelled = The line is cancelled.
order-line-cancelled-on = Cancelled on
order-line-cancel-item-kept = The Item { $item } stays: { $reason }.
order-line-cancel-record-deleted = The record was deleted.
order-line-cancel-record-kept = The record stays: { $reason }.
order-line-cancel-keep-items = It still has Items
cancel-reasons-title = Reasons for cancelling orders
cancel-reasons-back = Back to the baskets
cancel-reasons-hint = Why the library cancels an order line, such as out of stock or out of print. The list starts empty. A cancelled line keeps the reason it was cancelled with, so renaming or removing a reason here changes no line.
cancel-reasons-list = Reasons
cancel-reasons-empty = No reasons yet.
cancel-reasons-name = Name of the reason
cancel-reasons-new = New reason
cancel-reasons-saved = Saved.
cancel-reasons-link = Reasons for cancelling orders
order-sheet-title = Spreadsheet of the lines
order-sheet-hint = Every line that is not cancelled, one a row. Cancelled lines stay out.
order-sheet-model = Columns
order-sheet-standard = Standard columns
order-sheet-format = Kind of file
order-sheet-format-model = The one of the columns chosen
order-sheet-format-xlsx = Excel (.xlsx)
order-sheet-format-ods = OpenDocument (.ods)
order-sheet-format-semicolon = Text separated by semicolons (.csv)
order-sheet-format-comma = Text separated by commas (.csv)
order-sheet-format-tab = Text separated by tabs (.tsv)
order-sheet-download = Download the spreadsheet
order-sheet-yes = Yes
order-sheet-no = No
purchase-files-link = { $count ->
    [0] Documents
   *[other] Documents ({ $count })
}
purchase-files-title = Documents of the purchase
purchase-files-back-invoice = Back to invoice { $number }
purchase-files-none = No document yet.
purchase-files-name = Document
purchase-files-what = What it is
purchase-files-size = Size
purchase-files-added = Attached
purchase-files-new = Attach a document
purchase-files-hint = Up to 20 MB: PDF, image (PNG, JPEG, TIFF), text document or spreadsheet (Word, Excel, OpenDocument), CSV, plain text, XML or digital signature (P7S). Only staff who open this page can download it; it never shows on the OPAC.
purchase-files-file = File
purchase-files-description = What it is (optional)
purchase-files-attach = Attach
purchase-files-attached = Document attached.
purchase-files-detached = Document deleted.
purchase-files-delete = Delete
purchase-files-delete-one = Delete { $name }
purchase-files-delete-warning = The document leaves this page for good. Its record in the History stays, without the file's name.
purchase-files-delete-confirm = Delete this document
purchase-files-error-owner = This basket or invoice no longer exists.
purchase-files-error-unknown = This document is no longer here. Someone may have deleted it already.
purchase-files-error-empty = No file was sent, or the file is empty. Choose the file and send it again.
purchase-files-error-too-large = The file is over 20 MB. Save it in a smaller size, or split it, and send it again.
purchase-files-error-type = This type of file is not accepted. Send a PDF, an image, a text document, a spreadsheet, an XML or a digital signature.
purchase-files-error-content = The content of the file is not what its name says. Open it in the program it came from, save it again and send it.
purchase-files-error-description = The description takes up to 255 characters, in one line.
purchase-files-error-too-many = There are 100 documents here, which is the limit. Delete one before attaching another.
purchase-files-error-already-here = This very file is already on the list.
purchase-fields-title = Fields of the library on purchases
purchase-fields-hint = Create the fields your purchases need, such as the number of the process or of the commitment. They are filled on the page of each basket or invoice.
purchase-fields-back = Back to the fields
purchase-fields-of-baskets = Fields of baskets
purchase-fields-of-invoices = Fields of invoices
purchase-fields-none = No fields yet.
purchase-fields-unsaved = What you typed on this form is not saved. Leave anyway?
purchase-field-new = New field
purchase-field-record = Field of purchases
purchase-field-name = Field name
purchase-field-kind = What it holds
purchase-field-kind-text = Text
purchase-field-kind-date = Date
purchase-field-kind-list = Choice from a list
purchase-field-repeatable = Several values
purchase-field-repeatable-hint = Takes several values
purchase-field-searchable = Found in the search
purchase-field-searchable-hint = Purchases are found by it in the search
purchase-field-used = Purchases that fill it
purchase-field-options = Options of the list
purchase-field-options-hint = Only for a choice from a list. A new label changes the option on every purchase that has it. Empty an option to delete it.
purchase-field-option = Option
purchase-field-new-options = New options, one a line
purchase-field-saved = The field was saved.
purchase-field-deleted = The field was deleted.
purchase-field-delete = Delete the field
purchase-field-delete-hint = No purchase fills this field. Deleting it cannot be undone.
purchase-field-delete-confirm = Delete the field
purchase-field-error-stale = Someone changed this while you were typing. Open the page again to see how it is now, and then make your change.
purchase-field-error-unknown = This field no longer exists. Look at the list of fields again.
purchase-field-error-name = A field name has 1 to 256 characters, in one line.
purchase-field-error-name-taken = Another field of the same list already has this name. Type another one.
purchase-field-error-too-many = There are already 50 fields, the most this list takes. Delete one that no purchase fills.
purchase-field-error-options = A list has from 1 to 200 options, all different, each with up to 256 characters.
purchase-field-error-kind-in-use = Purchases already fill this field, so what it holds does not change. Create another field.
purchase-field-error-has-repeats = Some purchase has more than one value in this field. Leave one value there before asking for a single one.
purchase-field-error-option-in-use = Some purchase has the option you deleted. Change that purchase first, or give the option a new label.
purchase-field-error-in-use = { $count ->
    [one] One purchase fills this field, so it is not deleted. Empty the field there first.
   *[other] { $count } purchases fill this field, so it is not deleted. Empty the field there first.
}
purchase-field-error-value = The marked field does not take what was typed. A text has up to 255 characters, a date needs day, month and year, and a list takes only its options.
purchase-field-error-one-value = The marked field takes only one value.
purchase-field-error-too-many-values = The marked field takes at most 20 values.
purchase-filling-title = Fields of the library
purchase-filling-hint = Leave empty what does not apply. In a field that takes several values, an empty box appears after you save.
purchase-filling-none = The library has no fields here yet.
purchase-filling-choose = No choice
purchase-filling-link = { $filled ->
    [0] Fill the fields of the library
   *[other] Fields of the library ({ $filled } of { $count } filled)
}
purchase-files-error-no-room = The server's disk has no room for the file. Tell whoever takes care of the server.
purchase-files-error-damaged = The file kept on the server is missing or damaged. Tell whoever takes care of the server: it can come back from a backup.
order-sheet-back-title = Bring the spreadsheet back
order-sheet-back-file-title = Choose the file
order-sheet-back-other = Bring another file
order-sheet-back-hint = A spreadsheet downloaded from this basket and changed, in Excel, OpenDocument or text separated by semicolons, commas or tabs, with up to 2 MB and 1,000 rows. Nothing changes until you confirm the next step.
order-sheet-back-file = File
order-sheet-back-model = Headings of the file
order-sheet-back-model-any = Recognize by themselves
order-sheet-back-read = See what would change
order-sheet-back-no-file = No file was sent. Choose the spreadsheet and send it again.
order-sheet-back-too-large = The file is over the limit of 2 MB, 1,000 rows and 100 columns. Split it and bring one part at a time.
order-sheet-back-not-a-sheet = This file is not a spreadsheet that can be read. Save it as Excel (.xlsx), OpenDocument (.ods) or text (.csv) and send it again.
order-sheet-back-no-headings = No row at the top of the file has the headings of the columns. It needs at least the order line number, the title or the ISBN. Put the headings back as they were downloaded, or choose the model they come from.
order-sheet-back-repeated-column = The column { $column } is in the file twice. Delete one of them and send the file again.
order-sheet-back-two-models = Two column models read the headings of this file in different ways. Choose the model it comes from and send it again.
order-sheet-back-preview = What the file changes
order-sheet-back-preview-hint = Nothing is written yet. Untick what should not change, then confirm.
order-sheet-back-same = { $count ->
    [one] One row changes nothing.
   *[other] { $count } rows change nothing.
}
order-sheet-back-unread = Columns not recognized, which are not read: { $headings }.
order-sheet-back-unnumbered = The file has no column with the order line number, so every row is a new line. To change lines the basket already has, download the spreadsheet with that column.
order-sheet-back-row = Row { $row }
order-sheet-back-changes = Changes the line
order-sheet-back-unchanged = Changes nothing
order-sheet-back-change = { $column }: { $before } → { $after }
order-sheet-back-empty = (empty)
order-sheet-back-not-written = Different in the file, but not changed from here: { $columns }.
order-sheet-back-already-ordered = This basket, or a row above, already orders this title.
order-sheet-back-alike = The catalog has a title like this one. To order that one, add the line on the page of the basket.
order-sheet-back-unknown-isbn = No record has the ISBN { $isbn }, and the row has no title. Give it a title.
order-sheet-back-many-records = More than one record has the ISBN { $isbn }. Add this line on the page of the basket, where you can choose the record.
order-sheet-back-missing = Lines the file no longer has
order-sheet-back-missing-hint = They stay in the basket unless you tick them.
order-sheet-back-remove = Take out of the basket:
order-sheet-back-fund = Fund of the new lines
order-sheet-back-fund-hint = For the rows that do not name a fund.
order-sheet-back-items-hint = For every new copy these rows order. Barcodes are given as the library numbers them.
order-sheet-back-past-limits = Write even the lines that take a fund past its limits
order-sheet-back-write = Write what is ticked
order-sheet-back-nothing = There is nothing to write.
order-sheet-back-done = Lines changed: { $changed }. Lines added: { $added }. Lines taken out: { $removed }.
order-sheet-back-left = Row { $row }, { $title }: { $reason }
order-sheet-back-basket-changed = The basket got new lines after this preview, so no other line was added. Send the file again to see how it is now.
order-sheet-row-other-line = The order line number is not of a line of this basket, or the line is cancelled.
order-sheet-row-repeated-line = Another row has the same order line number. Keep only one of them.
order-sheet-row-nothing = The row has no order line number, title or ISBN.
order-sheet-row-cell = { $column }: “{ $value }” cannot be read.
order-sheet-row-two-ways = { $column }: “{ $value }” can be read in two ways. Write it with two decimal places.
order-sheet-row-lost-isbn = The spreadsheet shortened the ISBN to “{ $value }” and its digits are lost. Format the column as text and type it again.
order-sheet-row-unknown-fund = No fund you may order from has the code { $value }.
order-sheet-row-two-budgets = Funds of two budgets have the code { $value }. Add the column with the budget to say which one.
order-sheet-models-title = Column models for spreadsheets
order-sheet-models-hint = Which columns the spreadsheet of a basket has, in which order and under which headings, such as those your purchasing office asks for. Everyone who works with baskets can choose a model.
order-sheet-models-empty = No models yet. The standard columns are always offered.
order-sheet-models-back = Back to the models
order-sheet-model-new = New column model
order-sheet-model-record = Column model
order-sheet-model-name = Name of the model
order-sheet-model-saved = The model is saved.
order-sheet-model-deleted = The model is deleted.
order-sheet-model-delete = Delete the model
order-sheet-model-delete-hint = Files already downloaded stay as they are.
order-sheet-column = Column
order-sheet-columns = Columns in the file
order-sheet-position = Position
order-sheet-heading = Heading of your own
order-sheet-position-of = Position of the column { $column }
order-sheet-heading-of = Heading of your own for the column { $column }
order-sheet-columns-hint = Give a number to each column the file has: 1 comes first. A column without a number stays out, and its heading is not kept. Leave the heading empty to use the name of the column.
order-sheet-error-name = The name of the model takes 1 to 100 characters.
order-sheet-error-name-taken = Another model already has this name. Choose another one.
order-sheet-error-no-columns = The model has no column. Give a position to at least one.
order-sheet-error-repeated-column = The column { $column } is there twice.
order-sheet-error-position = The position of the column { $column } is not a whole number from 1 on.
order-sheet-error-heading = The heading of the column { $column } takes at most 100 characters.
order-sheet-error-repeated-heading = The heading of the column { $column } is already the heading of another column. Give it one of its own.
order-sheet-error-unknown = This model was deleted.
order-sheet-error-stale = Someone changed this model after you opened it. Open it again to see how it is now, then make your change.
order-sheet-column-line = Order line number
order-sheet-column-status = Status
order-sheet-column-created = Created on
order-sheet-column-title = Title
order-sheet-column-author = Author
order-sheet-column-publisher = Publisher
order-sheet-column-published = Date of publication
order-sheet-column-edition = Edition
order-sheet-column-series = Series
order-sheet-column-isbn = ISBN
order-sheet-column-quantity = Copies
order-sheet-column-received = Copies received
order-sheet-column-fund = Fund code
order-sheet-column-fund-name = Fund name
order-sheet-column-budget = Budget
order-sheet-column-currency = Currency
order-sheet-column-list-price = List price
order-sheet-column-discount = Discount (%)
order-sheet-column-tax-rate = Tax rate (%)
order-sheet-column-replacement = Replacement price
order-sheet-column-unit = Unit price
order-sheet-column-retail-included = Retail price with tax
order-sheet-column-retail-excluded = Retail price without tax
order-sheet-column-estimated-included = Estimated cost with tax
order-sheet-column-estimated-excluded = Estimated cost without tax
order-sheet-column-tax-value = Tax on the line
order-sheet-column-total = Total with tax
order-sheet-column-uncertain = Uncertain price
order-sheet-column-expected = Expected on
order-sheet-column-note = Note for staff
order-sheet-column-vendor-note = Note for the vendor
order-sheet-column-basket = Basket number
order-sheet-column-basket-name = Basket name
order-sheet-column-contract = Contract
order-sheet-column-contract-number = Contract number
order-sheet-column-billing = Billing branch
order-sheet-column-delivery = Delivery branch
order-sheet-column-group = Basket group
order-sheet-column-group-billing = Billing branch of the group
order-sheet-column-group-delivery = Delivery place of the group
order-sheet-column-vendor = Vendor
order-sheet-column-vendor-account = Account number at the vendor
order-sheet-column-vendor-address = Address of the vendor
order-search-link = Search order lines
order-search-title = Order lines
order-search-hint = Find the lines of every basket by title, ISBN, vendor, basket, fund, status or the day ordered. Every criterion given must hold; cancelled lines show only when the status asks for them.
order-search-field-title = Title
order-search-field-isbn = ISBN
order-search-field-vendor = Vendor
order-search-field-basket = Basket name or number
order-search-field-own = Fields of the library, such as the process number
order-search-field-from = Ordered from
order-search-field-to = Ordered until
order-search-any-fund = Any fund
order-search-not-cancelled = Any but cancelled
order-search-any-status = Any status
order-search-submit = Search
order-search-column-title = Title
order-search-column-basket = Basket
order-search-column-copies = Received
order-search-column-ordered = Ordered on
order-search-copies = { $received } of { $quantity }
order-search-count = { $count ->
    [0] No line found.
    [one] One line found.
   *[other] { $count } lines found.
}
order-search-capped = Only the newest { $count } lines are shown; narrow the search to see the others.
order-search-unavailable = The search index is not available, so lines cannot be searched now.
order-search-bad-day = A day was not understood; write it as year, month and day.
order-copy-chosen = Copy the chosen lines…
order-copy-choose = Choose
order-copy-choose-line = Choose { $title }
order-copy-title = Copy order lines
order-copy-back = Back to the search
order-copy-hint = Each copy is a new line in the basket you choose, with the same record, terms and prices, nothing received, and its Items without barcodes. Leave the fund or a note empty to keep each line's own.
order-copy-basket = Copy into the basket
order-copy-keep-fund = Each line's own fund
order-copy-note = Note for every copy
order-copy-vendor-note = Note for the vendor for every copy
order-copy-submit = Copy the lines
order-copy-no-basket = Choose the basket the copies go to.
basket-lines-copied = { $count ->
    [one] One line was copied into this basket.
   *[other] { $count } lines were copied into this basket.
}
cancel-reason-error-name = A reason needs a name of 1 to 100 characters.
cancel-reason-error-taken = Another reason already has this name.
cancel-reason-error-unknown = This reason is no longer on the list.
order-line-fund-warnings-title = The fund's warnings
order-line-warning-over-available = This line costs more than the fund has left ({ $available }).
order-line-warning-over-percent = With this line, the fund passes { $percent }% of what it was given.
order-line-warning-over-amount = With this line, the fund passes its warning amount of { $amount }.
order-line-save-anyway = Save anyway
order-line-items-title = Items made with the line
order-line-items-hint = The basket makes its Items when ordering: one per copy, on order until received, each with these fields.
order-line-items-made = { $count ->
    [one] This line made 1 Item.
   *[other] This line made { $count } Items.
}
order-line-items-missing = This basket makes its Items when ordering: fill in the Items' fields.
order-line-items-not-now = This basket does not make Items when ordering, so the line takes no Items' fields.
order-line-items-below = The line already made more Items than that: it cannot order fewer copies.
order-line-items-barcode-taken = Another Item has this barcode.
order-line-items-unknown-branch = A copy from the file names a branch code the library does not have.
order-line-items-unknown-policy = A copy from the file names a circulation policy code the library does not have.
order-line-items-kept = An Item of this line cannot be deleted, so the line stays.
order-line-suggestions = Accepted suggestions
order-line-suggestion-copies = { $count ->
    [one] { $count } copy
   *[other] { $count } copies
}
order-line-from-suggestion = This line orders the suggestion “{ $title }”. Saving it marks the suggestion as ordered and tells the patron.
order-line-subscriptions = Serial subscriptions
order-line-subscription-number = subscription { $number }
order-line-subscription-ends = ends on { $day }
order-line-subscription-on-order = Already on order
order-line-subscription-other-vendor = Bought through another vendor
order-line-from-subscription = This line pays for subscription { $number }. It starts from the last line received for it, and makes no Items: the issues make them when they arrive.
order-line-subscription = Subscription
order-source-title = Sources of other libraries
order-source-intro = The description comes whole from the source, and the record is created with the line. Nothing is typed twice.
order-source-search = Search { $source }
order-source-again = Search again
order-source-use = Use this description
order-source-from = Record described by { $source }
order-source-hint = The record is created with the line, as the source describes it. The cataloger reviews it later.
order-source-suggestion = Search the catalog and the sources for this suggestion
order-line-held-items = Items in the library
order-line-held-holds = Holds waiting
order-line-held-ordered = Copies already on order
order-line-held-none = None
order-record-not-found = Not in the catalog?
order-record-type = Type a new record
order-record-heading = New line with a new record
order-record-legend = Record
order-record-hint = The record is created with the line.
order-record-full-form = Or catalog it in full in a new tab, then find it here.
order-record-ean = EAN
order-record-edition = Edition
order-record-use = Use this record
order-record-duplicates-hint = Use a record listed here, or create the new one anyway.
order-record-error-long = Each field of the record takes at most 255 characters.
order-file-title = Lines from a MARC file
order-file-link = Make lines from a MARC file
order-file-intro = Stage the vendor's file on the import page, with the matching rule that finds records already in the catalog, and review it there. Then choose it here: each record makes a line, or one line per fund its Items name.
order-file-none = You have no staged batch.
order-file-stage = Stage a file on the import page
order-file-batch = Batch { $id } · { $format }
order-file-needs-review = review it on the import page first
order-file-not-marc = only MARC files make lines
order-file-count = { $count ->
    [one] The batch has 1 record.
   *[other] The batch has { $count } records.
}
order-file-ordered = { $count ->
    [one] 1 of them was ordered already and is not listed.
   *[other] { $count } of them were ordered already and are not listed.
}
order-file-review = Review the batch
order-file-other = Choose another batch
order-file-records = Records
order-file-pages = Pages of records
order-file-previous = Previous records
order-file-next = Next records
order-file-fund = Fund for records whose file names none
order-file-fund-hint = A fund code in the file wins; a code you may not order from leaves its record out.
order-file-make = Make the lines of the chosen records
order-file-target-stored = uses the record already in the catalog
order-file-target-new = creates the record with its line
order-file-target-skipped = makes no line: the batch stores no record its rule does not find
order-file-unreadable = The import could not read this record.
order-file-line = { $fund } · { $copies } · { $price }
order-file-page-fund = the fund chosen below
order-file-no-price = uncertain price
order-file-problem-uneven = Field { $tag } does not occur as many times as the other mapped fields.
order-file-problem-item-quantity = The Item quantity “{ $value }” is not a whole number from 1.
order-file-problem-too-many = The Items ask for { $copies } copies, more than a line orders.
order-file-problem-fund = No fund you may order from has the code “{ $code }”.
order-file-problem-quantity = The quantity “{ $value }” is not a whole number.
order-file-problem-price = The price “{ $value }” is not a number.
order-file-problem-discount = The discount “{ $value }” is not a percentage.
order-file-problem-places = An Item has no home branch or circulation policy code, and the basket makes its Items when ordering.
order-file-typed-items = its Items take the fields below
order-file-items-hint = Records whose file gives no Items make one Item per copy with these fields; the barcodes count on from the one typed.
order-file-made = { $count ->
    [one] 1 line was made.
   *[other] { $count } lines were made.
}
order-file-left = { $title }: { $reason }
order-file-fund-missing = Choose the fund for records whose file names none.
order-file-stale = The batch changed since this page was read. Choose it again.
tool-budgets = Budgets
budgets-title = Budgets
budgets-hint = A budget is the money of one period, usually a year, split into funds. Funds of active budgets are offered for new orders; a locked budget's funds cannot be changed.
budgets-empty = No budget yet. Add the first one below.
budgets-description = Description
budgets-period = Period
budgets-days = { $first } to { $last }
budgets-total = Total
budgets-no-total = No total
budgets-state = State
budgets-actions = Actions
budgets-funds-count = { $count ->
    [0] no funds
    [one] { $count } fund
   *[other] { $count } funds
}
budgets-active = Active
budgets-inactive = Inactive
budgets-locked = Locked
budgets-edit = Edit
budgets-copy = Copy
budgets-move = Move lines
budgets-lock = Lock
budgets-unlock = Unlock
budgets-delete = Delete
budgets-add = Add a budget
budgets-editing = Edit
budgets-first-day = First day
budgets-last-day = Last day
budgets-total-hint = The money of the whole budget in the library's currency, such as { $example }. Left empty, the budget has no total and its funds may add up to any amount.
budgets-active-box = Active
budgets-active-hint = Its funds are offered for new orders.
budgets-locked-box = Locked
budgets-locked-hint = Its funds and their amounts cannot be changed.
budgets-cancel = Cancel
budgets-saved = Saved.
budgets-deleted = Budget deleted.
budgets-error-day = Choose the first and the last day.
budgets-error-total = Type the total as an amount, such as 1234.50.
budgets-error-total-large = The total is too large.
budgets-error-description = The description takes 1 to 200 characters.
budgets-error-days = The last day cannot come before the first.
budgets-error-below-funds = The total cannot be below the { $given } already given to its funds.
budgets-error-has-funds = A budget with funds cannot be deleted. Delete its funds first.
budgets-error-unknown = This budget is no longer on the list.
budget-copy-title = Copy budget
budget-copy-back = Back to budgets
budget-copy-hint = The copy brings every fund of this budget in the same tree, with its branch, owner, managers, warnings and notes. It starts active, and locked only when this budget is locked.
budget-copy-new = The new budget
budget-copy-amounts = Amounts
budget-copy-percent = Change amounts by (%)
budget-copy-percent-hint = Optional. A percentage from -100 to 1000, such as 10 or -12.5, applied to the total and to every fund.
budget-copy-step = Cut down to a multiple of
budget-copy-step-hint = Optional, only with a percentage: each changed amount is cut down to a multiple of this amount, such as { $example }.
budget-copy-zero = Set every fund to zero
budget-copy-zero-hint = The funds come with no money; the total still changes by the percentage.
budget-copy-retire = Make this budget inactive
budget-copy-retire-hint = Its funds are no longer offered for new orders.
budget-copy-submit = Copy
budget-copy-error-percent = Type the percentage as a number from -100 to 1000 with up to two decimal places.
budget-copy-error-step = Type the step as an amount above zero, such as 50.
budget-copy-error-step-alone = A step needs a percentage to change the amounts by.
budget-copy-error-too-large = A changed amount would be too large.
budget-move-title = Move awaited lines
budget-move-hint = Each order line of this budget that is not cancelled and not fully received goes to the fund with the same code in the budget chosen. A fund with no such code keeps its lines.
budget-move-form = Where the lines go
budget-move-to = Budget that takes the lines
budget-move-unspent = Add what each fund left unspent to its match
budget-move-unspent-hint = What is left: the fund's amount less what it and the funds under it spent. What is ordered and not received is not subtracted.
budget-move-submit = Move lines
budget-move-none = No other budget is active and unlocked to take the lines.
budget-move-done = The lines were moved.
budget-move-report = What moved
budget-move-fund = Fund
budget-move-lines = Lines moved
budget-move-added = Amount added
budget-move-no-match = No fund with this code: its lines stayed.
budget-move-error-same = The lines are already in this budget.
budget-move-error-inactive = Lines go only to an active budget.
budget-move-error-locked = That budget is locked.
funds-title = Funds
funds-given = Given to its funds
funds-free = Still free
funds-locked-hint = This budget is locked: its funds and their amounts cannot be changed. Unlock it on the budgets page first.
funds-empty = No fund yet. Add the first one below.
funds-fund = Fund
funds-branch = Branch
funds-allocated = Amount
funds-free-below = Free for its funds
funds-any-branch = Any branch
funds-add-under = Add under it
funds-add = Add a fund
funds-code = Code
funds-name = Name
funds-parent = Under
funds-no-parent = No fund (top of the budget)
funds-warn-percent = Warn at (%)
funds-warn-amount = Warn at amount
funds-notes = Notes
funds-amount-hint = Amounts in the library's currency, such as { $example }. A fund cannot be given more than is free in its budget or under its parent fund.
funds-warn-hint = Orders warn when what was spent and ordered from the fund passes either threshold. Left empty, there is no warning.
funds-deleted = Fund deleted.
funds-error-unknown = This fund is no longer on the list.
funds-error-code = The code takes 1 to 30 characters.
funds-error-name = The name takes 1 to 80 characters.
funds-error-notes = The notes take at most 10,000 characters.
funds-error-amount = Type the amount as a number, such as 1234.50.
funds-error-percent = Type the percentage as a number above zero and up to 1000, with up to 2 decimal places.
funds-error-parent = A fund cannot go under itself or one of its own funds.
funds-error-over-free = Only { $free } is free there.
funds-error-below-children = The amount cannot be below the { $given } already given to the funds under it.
funds-error-has-children = A fund with funds under it cannot be deleted. Delete or move them first.
funds-error-has-lines = { $count ->
    [one] One order line names this fund, so it cannot be deleted.
   *[other] { $count } order lines name this fund, so it cannot be deleted.
}
funds-error-has-invoices = { $count ->
    [one] One invoice charges its shipping to this fund, so it cannot be deleted.
   *[other] { $count } invoices charge their shipping to this fund, so it cannot be deleted.
}
funds-error-code-taken = The code { $code } is already used in this budget.
funds-error-not-yours = You may not change this fund.
funds-error-branch = This branch is no longer on the list.
funds-who = Who may use it
funds-rule = Rule
funds-owner = Owner
funds-no-owner = No owner
funds-owner-named = owner: { $login }
funds-users = Managers
funds-users-count = { $count ->
    [one] { $count } manager
   *[other] { $count } managers
}
funds-people-hint = Who may order from the fund and change it. Staff with the permission "Every fund, whoever it names" always may.
funds-access-anyone = Anyone who orders
funds-access-owner = Only its owner (anyone while it has none)
funds-access-owner_users_branch = Its owner, its managers and staff at its branch
funds-access-owner_users = Only its owner and its managers
funds-access-anyone-short = Anyone
funds-access-owner-short = Owner only
funds-access-owner_users_branch-short = Owner, managers and branch
funds-access-owner_users-short = Owner and managers
funds-desk = I work at
funds-desk-none = Not chosen
funds-desk-apply = Apply
funds-desk-hint = Funds open to the staff of their branch take the branch you work at.
funds-error-staff = This staff member is no longer on the list.
funds-use-title = Use of the funds
funds-use-with-tax = Ordered lines count their estimated cost and received lines their unit price, with tax, times their copies. An invoice's shipping cost counts as spent; its adjustments count as spent once it is closed and, while it is open, as ordered when they say so. Available is what was given less both.
funds-use-without-tax = Ordered lines count their estimated cost and received lines their unit price, without tax, times their copies. An invoice's shipping cost counts as spent; its adjustments count as spent once it is closed and, while it is open, as ordered when they say so. Available is what was given less both.
funds-ordered = Ordered
funds-spent = Spent
funds-available = Available
funds-with-below = { $amount } with the funds under it
funds-lines-behind = { $count ->
    [one] { $count } entry
   *[other] { $count } entries
}
funds-use-shipping = Shipping of invoice { $number }
funds-use-adjustment = Adjustment of invoice { $number }
funds-warning-overdrawn = Uses more than it was given.
funds-warning-over-percent = Past { $percent }% of what it was given.
funds-warning-over-amount = Past the warning amount of { $amount }.

## Parts and host (docs/specs/catalog/parts-and-host.md, items 19 and 20)
staff-field-in = In
staff-host-parts = Parts ({ $count })
staff-host-parts-label = See the parts of this record
parts-dialog-title = Parts of the record
parts-dialog-total = { $count ->
    [0] no parts
    [one] one part
   *[other] { $count } parts
}
parts-dialog-none = No record is part of this one any more. Reload the page.
parts-dialog-more = { $count ->
    [one] One more part is not listed: the first 300 by title are shown.
   *[other] { $count } more parts are not listed: the first 300 by title are shown.
}
parts-dialog-search = Search every part of this record
parts-dialog-close = Close
staff-instance-orders = { $count ->
    [one] Order line (1)
   *[other] Order lines ({ $count })
}
staff-instance-orders-label = See the order lines that buy this record
instance-orders-title = Order lines of the record
instance-orders-total = { $count ->
    [0] no order lines
    [one] one order line
   *[other] { $count } order lines
}
instance-orders-none = No order line buys this record.
instance-orders-line = Line
staff-instance-loans = { $count ->
    [one] 1 on loan
   *[other] { $count } on loan
}
staff-instance-holds = { $count ->
    [one] 1 hold
   *[other] { $count } holds
}
staff-instance-holds-label = See the hold queue of this title
staff-instance-subscriptions = { $count ->
    [one] Subscription (1)
   *[other] Subscriptions ({ $count })
}
staff-instance-subscriptions-label = See the subscriptions of this record
instance-subscriptions-title = Subscriptions of the record
instance-subscriptions-total = { $count ->
    [0] no subscriptions
    [one] one subscription
   *[other] { $count } subscriptions
}
instance-subscriptions-none = This record has no subscription any more. Reload the page.
instance-subscriptions-heading = Subscription { $number }
instance-subscriptions-latest = Latest issues
instance-subscriptions-no-issues = No issue has arrived or gone missing yet.
staff-fields-hosts = Contained in
hosts-column-host = Host
hosts-column-title = Title
hosts-column-author = Author
hosts-column-publication = Publication
hosts-column-issn = ISSN
hosts-column-isbn = ISBN
hosts-column-place = Place in it (v. 2, p. 10-19)
hosts-choose = Choose a record…
hosts-unchoose = Describe instead
hosts-row-up = Move up
host-dialog-title = Choose the host record
host-dialog-chosen = Contained in
host-dialog-none = No record chosen yet.
host-dialog-find = Find the record by title, author, ISBN, barcode or record number
host-dialog-confirm = Choose
edit-error-host-row = Row { $row }:
tool-item-batches = Item batches
tool-labels-cards = Labels and cards
item-batches-title = Item batches
item-batches-intro = Paste or scan barcodes, or send a text file, then read the list. Nothing changes until you apply a change.
item-batches-list-title = The list
item-batches-kind = The list holds
item-batches-kind-barcodes = Barcodes (separated by spaces or lines)
item-batches-kind-numbers = Item numbers (one per line)
item-batches-list = Barcodes or Item numbers
item-batches-file = Or a text file (UTF-8, up to 1 MiB), which takes the place of the box
item-batches-read = Read list
item-batches-report = Items in the list
item-batches-summary = { $found ->
    [one] 1 Item found
   *[other] { $found } Items found
}, { $missing } not found, { $repeated ->
    [one] 1 repeated line left out
   *[other] { $repeated } repeated lines left out
}
item-batches-barcode = Barcode
item-batches-item-title = Title
item-batches-call-number = Call number
item-batches-branch = Home branch
item-batches-status = Status
item-batches-on-loan = On loan
item-batches-not-found = Not found
item-batches-error-empty = The list names no barcode or Item number.
item-batches-error-too-many = The list has { $count } distinct entries; one list takes at most { $max }.
item-batches-error-too-big = The list is larger than 1 MiB.
item-batches-error-encoding = The file is not UTF-8 text.
call-audit-title = Check call numbers
call-audit-intro = Compares the call number each item has with the one its profile would give. Nothing changes. A different number may be a choice of the library, so check the book before you change it.
call-audit-back = Back to item batches
call-audit-with = Compare with
call-audit-compare = Compare
call-audit-results = Results
call-audit-all = All items
call-audit-missing = No call number
call-audit-unreadable = No classification to read
call-audit-other-class = Another classification
call-audit-other-ending = Same classification, another ending
call-audit-longer = The number of the profile with more after it
call-audit-written = Same number, written differently
call-audit-same = Same number
call-audit-unchecked = Not compared
call-audit-shared = Shared with another book
call-audit-shared-with = Other books with this number: { $count }. For example, “{ $title }”.
call-audit-no-profile = No profile covers this item.
call-audit-saved = On the book
call-audit-proposed = By the profile
call-audit-result = Result
call-audit-reason = Reason
call-audit-empty = No item has this result.
call-audit-download = Download these items (CSV)
call-audit-file = call-numbers.csv
call-audit-pin = Mark of the profiles and author tables used: { $mark }. It changes when one of them changes.
call-audit-back-list = Back to the list of items
call-audit-scheme = Classification of the record
call-audit-scheme-any = Any
call-audit-scheme-ddc = Dewey (DDC)
call-audit-scheme-udc = Universal Decimal (UDC)
call-audit-scheme-lcc = Library of Congress (LCC)
call-audit-scheme-other = Another scheme, or none named
call-audit-scheme-none = No classification
call-audit-read = Items read: {"{"}read{"}"}. Still to read: {"{"}left{"}"}.
call-audit-next = Read the next part
call-audit-part = These numbers are of this part only.
call-audit-go = Read all the rest
call-audit-stop = Stop
call-audit-done = All the items were read.
call-audit-stopped = Stopped. “Read all the rest” goes on from here.
call-audit-failed = The reading did not answer. “Read all the rest” goes on from here.
call-audit-changed = A profile or an author table changed during the reading, so these numbers mix two rules. Choose “Compare” to start again.
call-audit-more = The page shows the first {"{"}max{"}"} items. The file has all of them.
call-audit-download-whole = Download every item with this result (CSV)
call-audit-kept = Kept by the library
call-kept-keep = Keep these numbers
call-kept-release = Stop keeping them
call-kept-hint = Pick the items whose number the library chose, even if the profile gives another. A change of many items leaves a kept number as it is. The mark ends when somebody gives the item another number.
call-kept-pick-all = Pick every item shown
call-kept-open = Open the picked items as a list
call-kept-open-hint = On the list you can mark the numbers the library keeps.
call-kept-done = Numbers kept from now on: { $count }.
call-kept-undone = Numbers no longer kept: { $count }.
call-kept-already = Already so: { $count }.
call-kept-other = Changed or deleted since the page was opened, and left alone: { $count }.
call-kept-empty = Without a call number to keep: { $count }.
call-kept-none = Pick at least one item with a call number.
call-kept-failed = The numbers could not be marked. Nothing changed. Try again.
call-review-use = Use the numbers of the profile…
call-review-use-hint = Pick the items that should get the number of the profile. The next page shows each change, and nothing is written before you confirm.
call-review-title = Change call numbers
call-review-intro = What each picked item would get from its profile. Nothing was changed yet. After the change, the labels of these books have to be printed again.
call-review-back = Back to the comparison
call-review-none = Pick at least one item.
call-review-changes = { $count ->
    [0] No item would change
    [one] 1 item changes
   *[other] { $count } items change
}
call-review-left = { $count ->
    [one] 1 item stays as it is
   *[other] { $count } items stay as they are
}
call-review-gone = { $count ->
    [one] 1 picked item was deleted and is not here.
   *[other] { $count } picked items were deleted and are not here.
}
call-review-hint = The change gets a number and can be undone as a whole. An item somebody edits meanwhile is left as it is.
call-review-do = { $count ->
    [one] Change 1 number
   *[other] Change { $count } numbers
}
call-review-same = It already has this number.
call-review-unwritable = The number of the profile is too long to be written. Look at the record and at the profile.
call-review-twice = Another book of this list would get the same number. Change one of them by hand first.
call-review-taken = Another book already has this number: “{ $title }”.
call-review-moved = Nothing was changed. An item, a record, a profile or an author table changed after you saw the review. Look at the new review and confirm again.
call-review-failed = Nothing was changed: the catalog did not answer. Try again.
call-batches-title = Changes to call numbers
call-batches-hint = Each change of many call numbers has a number. Open one to see each item, or to undo it as a whole.
call-batches-found = { $count ->
    [0] No change of many call numbers yet
    [one] 1 batch
   *[other] { $count } batches
}
call-batch-title = Batch { $batch } of call numbers
call-batch-state-done = { $changed } of { $asked } items changed
call-batch-state-stopped = Not finished: { $changed } of { $asked } items changed
call-batch-state-undone = Undone; { $changed } of { $asked } items had changed
call-batch-done = Done. The labels of the changed items have to be printed again.
call-batch-undone-now = The batch was undone.
call-batch-stopped = The change stopped before its end. The items below keep the new number. To go on, check the same list again; to go back, undo this batch.
call-batch-already-undone = Somebody had already undone this batch.
call-batch-undo-failed = The undoing stopped before its end. Choose “Undo” again to go on from there.
call-batch-undone = Undone on { $about }
call-batch-left = { $count ->
    [one] 1 item was left as it was; it is first in the list, with the reason.
   *[other] { $count } items were left as they were; they are first in the list, with the reason.
}
call-batch-stay = { $count ->
    [one] 1 changed item does not get the old number back: somebody gave it another number, kept this one or deleted the item.
   *[other] { $count } changed items do not get the old number back: somebody gave them another number, kept this one or deleted the items.
}
call-batch-undo-hint = { $count ->
    [one] 1 item gets back the number it had before the batch.
   *[other] { $count } items get back the number they had before the batch.
}
call-batch-undo-do = { $count ->
    [one] Undo for 1 item
   *[other] Undo for { $count } items
}
call-batch-nothing = This batch has no item to show: each one already had its number, or was deleted for good.
call-batch-deleted = Deleted item
call-fate-changed = Changed
call-fate-kept-since = Changed, and kept by the library since
call-fate-changed-since = Has another number now: { $number }
call-fate-emptied-since = Has no number now
call-fate-deleted-since = Changed, and deleted since
call-fate-given-back = Got its old number back
call-fate-left-at-undoing = Not undone: somebody changed, kept or deleted it since
call-fate-gone = Left: it was deleted
call-fate-kept = Left: the library keeps its number
call-fate-changed-meanwhile = Left: the item or its record was edited after the review
call-fate-taken = Left: another book has this number
call-batch-labels = { $count ->
    [one] { $count } label to replace
   *[other] { $count } labels to replace
}
spine-labels-title = Labels to replace
spine-labels-hint = The call number of these items changed, and the book still has the old label. They are in the order of the old number, which is where the books are on the shelf. Print the new labels, put them on the books and then say so here.
spine-labels-of-batch = Only the labels of batch { $batch } of call numbers.
spine-labels-open-batch = Open the batch
spine-labels-every-batch = See all the labels
spine-labels-every-branch = All branches
spine-labels-views = How the labels stand
spine-labels-waiting = To replace
spine-labels-set-aside = Left for later
spine-labels-replaced = Replaced
spine-labels-came-back = No need to replace
spine-labels-came-back-hint = The number changed and came back before the label was replaced. The label on the book is right.
spine-labels-empty = No label here.
spine-labels-on-book = On the book
spine-labels-number = New label
spine-labels-batch = Batch
spine-labels-told = Said on
spine-labels-no-label = No label
spine-labels-take-off = Take the label off: the item has no number now
spine-labels-do-print = Print the labels…
spine-labels-do-replaced = The new label is on the book
spine-labels-do-set-aside = Leave for later
spine-labels-do-again = Put back among the ones to replace
spine-labels-done-hint = Say it only with the label already on the book. If the print failed, just print again: nothing changes here.
spine-labels-again-hint = For a label that was not on the book after all, or has to be printed once more.
spine-labels-none-to-print = Pick at least one item that has a call number.
spine-labels-none-picked = Pick at least one item.
spine-labels-failed = It was not possible to record it now. Try again.
spine-labels-back = Back to the labels to replace
spine-labels-done-replaced = { $count ->
    [one] { $count } label replaced.
   *[other] { $count } labels replaced.
}
spine-labels-done-set-aside = { $count ->
    [one] { $count } label left for later.
   *[other] { $count } labels left for later.
}
spine-labels-done-waits = { $count ->
    [one] { $count } label is among the ones to replace.
   *[other] { $count } labels are among the ones to replace.
}
spine-labels-done-other = { $count ->
    [one] { $count } item was left as it was: its number changed since this page was opened, or it was deleted. Look at the label before you put it on the book.
   *[other] { $count } items were left as they were: their numbers changed since this page was opened, or they were deleted. Look at the labels before you put them on the books.
}
item-batches-change = Change these Items
item-batches-change-hint = Each field starts at "No change". Choose a value, or Clear to empty it. Each Item is checked on its own: one that fails is reported and the others change.
item-batches-keep = No change
item-batches-clear = Clear
item-batches-apply = Apply to the Items found
item-batches-field-home_branch = Home branch
item-batches-field-holding_branch = Current branch
item-batches-field-policy = Circulation policy
item-batches-field-location = Shelving location
item-batches-field-collection = Collection
item-batches-field-call_number = Call number
item-batches-field-copy_number = Copy number
item-batches-field-inventory_number = Accession number
item-batches-field-price = Price
item-batches-field-replacement_price = Replacement price
item-batches-field-acquired_on = Acquisition date
item-batches-field-lost = Lost
item-batches-field-damaged = Damaged
item-batches-field-withdrawn = Withdrawn
item-batches-field-not_for_loan = Not for loan
item-batches-field-restricted = Restricted
item-batches-field-public_note = Public note
item-batches-field-staff_note = Staff note
item-batches-notes = Notes
item-batches-notes-hint = The public note shows in the catalog; the staff note only here. Add to the end puts the text after a space and leaves a note that is empty as it is.
item-batches-note-set = Replace with the text
item-batches-note-append = Add to the end
item-batches-note-text = Text for { $field }
item-batches-statuses = Statuses and loans
item-batches-statuses-hint = These follow the desk's rules. An Item on loan marked lost charges its patron and its loan ends; a lost Item set back to None is found and its charges are refunded.
item-batches-mark-returned = Mark the Items on loan as returned, with no fine calculated and no hold filled
item-batches-returned = The loan was marked returned.
item-batches-error-field = Check the field "{ $field }": the value is not one it takes.
item-batches-error-both = The field "{ $field }" has a value and Clear at once; choose one.
item-batches-error-nothing = Choose at least one field to change.
item-batches-error-no-mode = The field "{ $field }" has a text; choose Replace with the text or Add to the end.
item-batches-error-no-text = The field "{ $field }" needs a text to replace or add.
item-batches-error-no-moment = The change came without its moment. Send it again from the form.
item-batches-error-not-for-account = Your account changes only the fields the library chose, and "{ $field }" is not one of them. Nothing was changed. Ask who catalogs, or ask for the choice to change in Administration, Policy choices.
item-batches-limited = Your account changes only these fields of the Items, chosen by the library.
item-batches-limited-none = The library left no field for your account in this form. The fields are chosen in Administration, Policy choices.
item-batches-result = Result
item-batches-result-summary = { $changed } changed, { $unchanged } unchanged, { $refused } refused, { $missing } not found
item-batches-outcome = Result
item-batches-detail = Fields or reason
item-batches-changed = Changed
item-batches-unchanged = Unchanged
item-batches-refused = Refused
item-batches-gone = Not found
item-batches-gone-detail = The Item was deleted after the list was read.
item-batches-delete = Delete these Items
item-batches-delete-hint = Each Item is checked on its own, as in Koha. An Item on loan, set aside for a hold, asked for by a hold, linked from another description, the last Item of a record with holds, or in transit is kept, and the result says why. A deleted Item goes to the bin and can be brought back from it.
item-batches-delete-ask = { $count ->
    [one] Delete 1 Item…
   *[other] Delete { $count } Items…
}
item-batches-delete-question = { $count ->
    [one] Delete 1 Item? It goes to the bin.
   *[other] Delete { $count } Items? They go to the bin.
}
item-batches-delete-confirm = { $count ->
    [one] Yes, delete 1 Item
   *[other] Yes, delete { $count } Items
}
item-batches-delete-cancel = Cancel
item-batches-deleted = Deleted
item-batches-deleted-detail = Kept among the deleted Items, with its history.
item-batches-deleted-count = { $count } deleted
item-batches-refused-count = { $count } refused
item-batches-refused-reasons = { $refused } ({ $reasons })
item-batches-not-found-count = { $count } not found
item-batches-deleted-summary = { $deleted }, { $refused }, { $missing }
item-batches-refusal-on-loan = On loan
item-batches-refusal-fills-hold = Set aside for a hold
item-batches-refusal-has-holds = A hold asks for this Item
item-batches-refusal-linked = Another description links to this Item
item-batches-refusal-last-item-for-hold = Last Item of a record with holds
item-batches-refusal-in-transit = In transit between branches
item-batches-refusals-on-loan = { $count } on loan
item-batches-refusals-fills-hold = { $count } set aside for a hold
item-batches-refusals-has-holds = { $count ->
    [one] 1 asked for by a hold
   *[other] { $count } asked for by holds
}
item-batches-refusals-linked = { $count } linked from another description
item-batches-refusals-last-item-for-hold = { $count ->
    [one] 1 last Item of a record with holds
   *[other] { $count } last Items of records with holds
}
item-batches-refusals-in-transit = { $count } in transit
item-batches-delete-empty = Also delete records left without Items
item-batches-delete-empty-hint = A record whose last Item this list deletes goes too, with its Work when nothing else is left of it. A record with a subscription, a host or part link, a deposit in the repository, or that another description links to is kept, and the result says why.
item-batches-records = Records left without Items
item-batches-record = Record
item-batches-record-detail = What happened
item-batches-records-deleted-count = { $count ->
    [one] 1 record deleted
   *[other] { $count } records deleted
}
item-batches-records-kept-count = { $count ->
    [one] 1 record kept
   *[other] { $count } records kept
}
item-batches-records-summary = { $deleted }, { $kept }
item-batches-record-deleted = Deleted
item-batches-record-deleted-detail = Kept among the deleted records, with its MARC.
item-batches-record-work-deleted = Kept among the deleted records, with its MARC. Its Work went too, as nothing else was left of it.
item-batches-record-kept = Kept
item-batches-keep-subscription = It has a subscription
item-batches-keep-host-or-part = It hosts parts or is a part of another record
item-batches-keep-deposit = It has a deposit in the digital repository
item-batches-keep-linked = Another description links to this record
item-batches-keep-order = An order line that is not cancelled buys it

capture-photos-open = Read photographs
capture-photos-privacy = Choose the title page or cataloging-in-publication page of one publication. Sending shares the images with the library’s AI provider. Keep personal information out of the frame.
capture-photos-files = Select 1–3 JPEG photographs
capture-photos-size = Large photographs, such as those of a phone, are made smaller in this browser before they are sent.
capture-photos-limits = This browser has scripts turned off, so choose images of up to 2 MiB each and 4 MiB in total.
capture-photos-read = Send for transcription
capture-photos-wait = Opening the transcription…
capture-photos-result = Transcription from photographs
capture-photos-invalid = Check that the images are legible JPEGs within the size limits.
capture-photos-failed = Could not retrieve the transcription. Reopen this panel to check for a result before sending again.
capture-limit-institution = The library reached its daily limit of AI requests ({ $limit }), set in the AI settings under Administration. New requests resume at midnight. You can continue cataloging manually.
capture-limit-operator = You reached your daily limit of AI requests ({ $limit }), set for each person in the AI settings under Administration. New requests resume at midnight. You can continue cataloging manually.
capture-photos-busy = Another reading is in progress. Try again in a moment.
capture-photos-discard = Discard transcription
capture-isbn-check = Check ISBN
capture-isbn-notice = Check one ISBN at a time. The library’s configured sources receive only the selected ISBN.
capture-isbn-more = More local editions match this ISBN. Only the first page is shown.
capture-isbn-exact = Matching ISBN
capture-isbn-different = Different ISBN
capture-isbn-unverified = Unverified ISBN
capture-source-refused = The source refused this search.
capture-isbn-failed = Could not check this ISBN. Try again.
capture-compare = Compare
capture-comparing = Comparing editions…
capture-comparison = Compare with the photograph
capture-comparison-status = Result
capture-agrees = Match
capture-needs-review = Needs review
capture-photo-only = Photograph only
capture-edition-only = Edition only
capture-both-missing = Missing from both
capture-edition-stale = This edition is no longer available for comparison. Check the ISBN again.
capture-edition-failed = Could not compare this edition. Try again.
capture-editions-back = Back to editions
capture-gaps-notice = For fields missing from both descriptions, the library’s AI provider receives only the field names and this ISBN
capture-gaps-ask = Request suggestions
capture-gaps-wait = Requesting suggestions…
capture-gaps-review = Check each suggestion against the publication before selecting it.
capture-gaps-empty = The model offered no suggestions. You can enter the missing values.
capture-gaps-failed = Suggestions are unavailable. You can continue manually.
capture-choose = Choose a value
capture-replace = Enter a replacement
capture-omit = Omit this list
capture-leave-out = Leave out
capture-take-agreeing = Use what does not differ
capture-remaining = Choose the value of each property still open.
capture-all-chosen = Every property has a choice. Check them and prepare the preview.
capture-prepare = Prepare preview
capture-fields-invalid = Check the title, contributor names and ISBNs. Each list needs a value or an explicit omission.
capture-prepare-failed = Could not retrieve the preview. Reopen the photo station before trying again.
capture-prepare-distinct = Review as a distinct edition
capture-open-preview = Open preview for approval in a new tab
capture-review-title = Review bibliographic capture
capture-matches = Catalog editions with matching ISBNs
capture-distinct = I reviewed these matches and want to create a distinct edition.
capture-confirm = Create Work and Instance
capture-photo = Photograph
capture-operator = Entered by staff
capture-suggestion = Suggested by the model
capture-local = Local Instance
capture-omitted = Omitted
capture-stale = This review has expired or changed. Open a fresh preview.
capture-retry = This revision has been submitted. Retrying retrieves its outcome without creating another record.
capture-repeat = Retry confirmation
photo-subjects-menu = Subjects from a photograph
photo-subjects-title = Subjects from a photograph
photo-subjects-now = Subjects it has now: { $subjects }
photo-subjects-read = Read the table of contents or the back cover
photo-subjects-notice = Sending shares the images with the library’s AI provider, and nothing else of the record. Keep personal information out of the frame. The answer can take up to a minute.
photo-subjects-send = Send and suggest subjects
photo-subjects-found = Subjects the library already has
photo-subjects-found-about = The model suggested the words, and Elzevir looked for them in the library’s subjects. Mark the ones that fit this book.
photo-subjects-term = Suggested by the model: { $heading }
photo-subjects-already = this work already has it
photo-subjects-works = { $count ->
    [one] { $count } work
   *[other] { $count } works
}
photo-subjects-editions = { $count ->
    [one] { $count } edition of this work shows them.
   *[other] The { $count } editions of this work will show them.
}
photo-subjects-add = Add the marked subjects
photo-subjects-unknown = Words the library has no subject for
photo-subjects-unknown-about = These are only words to check. Nothing here creates a subject: search for another form, or create it in the form of the record.
photo-subjects-search = Search the authorities
photo-subjects-added = { $count ->
    [one] { $count } subject was added.
   *[other] { $count } subjects were added.
}
photo-subjects-none = The model found no subject in these photographs. Try the table of contents or the back cover, with the text legible.
photo-subjects-choose = No subject was marked, so nothing was added. Send the photographs again and mark at least one.
photo-subjects-present = The work already has these subjects, so nothing was added.
photo-subjects-gone = One of the subjects is no longer in the library, so nothing was added. Send the photographs again.
photo-subjects-changed = The record changed at the same moment, so nothing was added. Send the photographs again.
photo-subjects-invalid = Choose from 1 to 3 legible JPEG photographs, up to 2 MiB each and 4 MiB in all. Nothing was sent to the provider.
photo-subjects-denied = Your account no longer has the cataloging permission. Nothing was sent to the provider.
photo-subjects-failed = No suggestion came back. You can try again, or choose the subjects in the form of the record.
photo-subjects-unsure = It did not end as expected. See the subjects below before trying again.

inspect-title = Inspect author tables
inspect-help = Counts show the entries generation uses now: the selected saved version where one exists, otherwise the startup file. Search by filing text to see the original number without profile adjustments or a title mark.
inspect-heading = Filing entry
inspect-search = Look up
inspect-profiles = Profiles using this table
inspect-lines = Source lines to check (first 30 per issue)
inspect-unread = Unrecognized entry
inspect-repeated = Duplicate key, first entry kept
inspect-order = Number out of sequence
inspect-key = Normalized key
inspect-letter = Start with a letter from A to Z.
inspect-absent = No entries for this initial.
inspect-exact = Exact key
inspect-previous = Preceding entry
inspect-first = Before the first entry for this initial, using the first
inspect-line = Line
inspect-page = Page
inspect-back = Previous page
inspect-next = Next page
inspect-failure = Could not load the table. Try again or check your session.
inspect-origin-file = Source: startup file. Line numbers refer to that file.
inspect-origin-managed = Source: saved version { $version } (revision { $revision }), { $source }, edition { $edition }. Line numbers refer to the saved version.
inspect-origin-system = Notation system: { $system }, declared by the library.
inspect-origin-no-system = The library did not declare a notation system for this version.
inspect-origin-shadow = This saved version replaces the section with the same name in the startup file, which generation no longer reads.
inspect-unverified = The selected saved version failed verification. Generation refuses profiles that use this section. Ask an administrator to check the author table history.
author-table-default-section = the default section
author-table-refused-stale = Nothing was published: the author table section “{ $section }” or a call number profile that uses it changed after the comparison (revision or saved profiles). Compare the file again and review the new result.
author-table-refused-expired = Nothing was published: this comparison expired or was already used (comparisons last 15 minutes and publish once). Compare the file again.
author-table-refused-invalid = Nothing was published: the file, the section “{ $section }” or the source and edition cannot be saved as a version (each entry must be accepted, and source and edition filled in, up to 256 characters). Correct the file or the details and compare again.
author-table-refused-target = Nothing was published: the chosen version does not fit the section “{ $section }” (it is already selected, belongs to another section or does not exist). Choose another version from the section's history.
author-table-refused-unverified = Nothing was published: the saved version selected for “{ $section }” failed verification. Roll the section back to a verified version first.
author-table-refused-corrupt = Nothing changed: the saved version chosen for “{ $section }” failed verification and cannot be selected. Choose another version from the section's history.
tp-title = Check an author table file
tp-help = Preview only. One section, up to 8 MiB and 100,000 lines. The file is sent to this library for checking and is not installed.
tp-file = Local file
tp-sheet = Sheet position (first is 1)
tp-msg-formula = The workbook contains formulas. Save a copy with values only and retry.
tp-msg-sheet = Sheet not found. Check its position in workbook order, including hidden sheets.
tp-msg-workbook = Cannot read this workbook. Check the saved cells and save a valid XLSX file.
tp-msg-numeric = Numeric cells may have lost leading zeroes. Check these rows and save the numbers as text.
tp-msg-sheet-name = Sheet
tp-format = Format
tp-comma = CSV with commas
tp-semicolon = CSV with semicolons
tp-text = TXT in printed order
tp-encoding = Encoding
tp-compare = Compare with
tp-standalone = Check independently
tp-columns = Column numbers starting at 1
tp-paired = Second heading (optional)
tp-header = Skip header
tp-run = Preview file
tp-sample = First 10 accepted entries
tp-limit-note = Counts use the first occurrence of each key. Review errors before interpreting differences. The report lists up to 1,000 issues, the first 20 below.
tp-export = Download JSON report
tp-msg-accepted = Accepted
tp-msg-rejected = Rejected
tp-msg-repeated = Repeated
tp-msg-conflicts = Conflicts
tp-msg-added = New keys
tp-msg-changed = Different numbers
tp-msg-removed = Absent keys
tp-msg-invalid = Invalid row or entry
tp-msg-repeat = Repeated key and number
tp-msg-conflict = Same key with another number
tp-msg-first = first line
tp-msg-encoding = Invalid text for this encoding
tp-msg-mapping = Choose distinct columns from 1 to 64.
tp-msg-section = Check one section at a time without table headers.
tp-msg-limit = Check file size, encoding, row and column limits.
tp-msg-quotes = Malformed quotes in record
tp-msg-busy = Another check is running. Try again shortly.
tp-msg-empty = No entries accepted. Check format and columns.
tp-profiles = Profiles using this section:
tp-unused = No saved profile uses this section.
tp-msg-ready = Preview complete. No changes saved.
tp-msg-missing = The selected table is unavailable.
tp-msg-error = Check failed. Verify your session and file.
tp-msg-reading = Checking file…
tp-new-section = A new named section
tp-new-name = Name of the new section
tp-new-hint = Letters, digits, hyphen or underscore, up to 48 characters. Profiles choose the section by this name.
tp-publication = Publish as a version
tp-publication-help = Publishing saves the file as a new version of the chosen section, which generation reads from then on. Earlier versions stay saved and can be selected again. Saved Items keep their call numbers.
tp-source = Source of the table
tp-edition = Edition or local revision
table-system-none = Not declared
table-system-pha = PHA (Heloísa de Almeida Prado)
table-system-cutter-sanborn = Cutter-Sanborn
table-system-misfit = This version is declared as { $system }, and these profiles use a number option made for PHA: { $profiles }. Check the author table number in each profile. No profile is changed.
tp-system = Notation system
tp-system-hint = Say which system your copy follows. Elzevir records what you declare and does not check the table against the printed edition.
tp-review = Review for publication
tp-publish = Publish this version
tp-publish-confirm = Publish the reviewed file to the section shown? Generation reads it at once, previews made before are refused on apply, and saved Items keep their call numbers.
tp-msg-reviewed = Review ready. Check the counts and the profiles that use this section, then publish within 15 minutes.
tp-msg-publishing = Publishing…
versions-title = Saved versions
versions-revision = revision
versions-version = Version
versions-source = Source
versions-edition = Edition
versions-system = Notation system
versions-digest = Fingerprint
versions-state = In use
versions-baseline = startup file before takeover
versions-selected = Generation reads this version
versions-select = Select this version again
versions-confirm = Generation will read the chosen version from now on. Saved Items keep their call numbers, and previews made before are refused on apply. The change is recorded in the History.
versions-go = Confirm the change of version
versions-working = Changing the version…
author-table-changed = The author table section changed. Generation reads the new selection now, and saved Items keep their call numbers.
