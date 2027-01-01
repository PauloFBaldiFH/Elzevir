<p align="right"><strong>English</strong> · <a href="PRIVACY.pt-BR.md" lang="pt-BR">Português (Brasil)</a></p>

# Elzevir privacy policy

Version of 2026-12-25. It describes Elzevir as published in this repository.

Elzevir is a library system that each library installs on its own computer or server. This policy keeps two things apart:

- **What the author of Elzevir receives:** nothing about you, your library or its patrons. Elzevir has no usage statistics, no advertising, no automatic error reports and no account with the author.
- **What a library keeps about its patrons:** it stays in that library's installation, under that library's control. The library answers for it, not the author.

The exact connections Elzevir makes to the internet are listed below, including the ones that are on when you install it.

## Who is who

- **The author** is the person who publishes Elzevir, under the GitHub account [PauloFBaldiFH](https://github.com/PauloFBaldiFH). The author has no access to any installation or to its data.
- **The library** is whoever installs and runs Elzevir. It decides which patron data to keep, why and for how long. Under Brazil's data protection law (LGPD, Law 13.709/2018), the library is the controller of that data.
- **The patron** is the person who uses the library.

If you are a patron and want to see, correct or erase your data, ask your library. The author cannot do it for you, because the author does not have your data.

## What Elzevir stores in the library

Everything below is stored in the installation's data folder, on the computer where the library runs Elzevir.

| Data | What it holds |
| --- | --- |
| Patron record | Name, card number, ID number (CPF), date of birth, e-mail, phone, mobile number, address, guarantor, staff note and any additional fields the library creates. Most are optional. |
| Library use | Current loans and holds, fines and payments, suspensions, statements that the patron owed nothing, purchase suggestions, lists, alerts and routing lists. |
| Reading history | Returned loans and ended holds linked to the patron, **only if the patron chose to keep a reading history**. Otherwise they are kept without the patron's name. If the library turned it on, the desk is told that this patron already borrowed the title they are taking, without dates or other titles. |
| Donors | For who gave books to the library: name and, if the library fills them in, address, e-mail, phone and notes. A donor who is a patron is kept as a link to the patron record, with nothing copied. |
| Documents of purchases | The files staff attach to an order or an invoice, such as the invoice itself or a contract. They may name a vendor's people, with identity numbers and signatures. Elzevir does not read what is inside, and only staff of the acquisitions open them. |
| Messages | The language the patron asked for them in, if any, the notices sent to the patron, the address each one went to and, if the patron linked it, their Telegram chat. |
| Staff | Each staff member's login, permissions and the changes they made. |
| Change log | Who changed what and when. It includes each time staff opened a patron's record, and their loans and holds while they are open. Once a loan or hold ends, its lines lose the patron the next day, **unless the patron chose to keep a reading history**. It also keeps the network address of failed staff sign-ins. |
| Searches without a result | The words the public searched for in the online catalog and did not find, the day and how many times. **Nothing says who searched**, from where or at what hour. Words that look like a document, a phone or an e-mail address are not kept, and staff do not see words searched only once. |
| Passwords | Only a scrambled form (Argon2id hash) that does not reveal the password. |

The daily technical logs hold events and counts, never names, searches or addresses of pages, and are kept for at most seven files.

The library uses this data to lend items, manage holds and fines, send notices and keep its catalog. Elzevir does not use it for advertising or profiling and does not sell it.

**Cookies.** Elzevir uses only the cookies needed to sign in and to protect forms. The browser also remembers display choices, such as the light or dark theme and, for a year, the language chosen in the online catalog; the server does not keep that choice. There are no tracking cookies.

## What leaves the library's computer

"Library's choice" means the connection does not happen until the library sets it up or someone at the library asks for it.

### On when you install it

| Connection | What is sent | Who receives it | How to turn it off |
| --- | --- | --- | --- |
| **Update check**, when the panel opens, and 30 seconds after the desktop window opens and then once a day | A request for the list of versions. No library data. | GitHub, which sees the network address of the computer | There is no setting for this yet. If the network blocks `api.github.com`, Elzevir keeps working and only stops announcing updates. |
| **Cover search**, made by the server ten minutes after it starts and then every hour | The ISBN of catalog records without a cover. For records without an ISBN: title, author, publisher and year. If the library wrote a contact address for these searches, that address too. Never anything about a patron. | Open Library and Internet Archive, Google Books, Amazon | In the library's `elzevir.toml`, section `[covers]`, write `sources = []` and restart Elzevir |
| **Cover pictures from Google Books and Amazon**, loaded by the browser of whoever is viewing the catalog | The browser asks for the picture directly, so the company sees the viewer's network address and which cover was asked for. It does not receive the viewer's name, the search or the page. | Google and Amazon | In the same section, write `sources = ["open_library", "internet_archive"]`, whose covers the library's server keeps and delivers itself |

### Library's choice

| Connection | What is sent | Who receives it |
| --- | --- | --- |
| E-mail notices, password recovery and self-registration | The patron's name and e-mail address, titles and due dates, or the link to choose a password | The mail server the library chose |
| Copy of the e-mail notices for the library itself. **Off by default.** | The same notice, with the patron's name, e-mail address, titles and due dates | The mailbox the library chose, through its mail server |
| WhatsApp and SMS notices | The patron's mobile number and the text of the notice | The gateway or provider the library chose |
| Telegram notices | The patron's Telegram chat and the text of the notice, only after the patron shares their own contact with the library's bot | Telegram |
| Orders and claims to vendors | The order's or claim's details, sent by staff | The vendor, through the library's mail server |
| Copying records from other catalogs (Z39.50 and SRU) | The ISBN, title, author or other words that staff search for, and, for a catalog that asks for them, the login and password it gave the library | The catalogs the library listed |
| "Read the record at an address", in the search of other catalogs | The address that staff pasted, and those of the Work and the Instances of that record | The site of the address |
| "Look for a basic record", offered when no catalog has the book | The ISBN | For an ISBN of Brazil, the Câmara Brasileira do Livro, through BrasilAPI. When it has nothing, and for any other ISBN, Open Library and then Crossref |
| "Read the latest list" of public servers, which staff press on the screen of servers | A download request. No library data | GitHub |
| "Discover servers", which staff start on the screen of servers | Test words such as "atlas" and "history". Nothing about the library or its patrons | The directory Z-BRARY, and the catalogs it publishes |
| "Look for covers", on a record's covers page | The record's title and author. The staff member's browser also loads the pictures offered. | Open Library and Internet Archive |
| Questions to the AI assistant. **Off by default.** | What the staff member writes, and the catalog records, the names of their authors and other contributors, subjects and help texts found for it, with the values of the library's own rules that this person may see. For one item, its status, its due date and how many holds wait for the title, never who has it or who waits. For the work of the desk, only how many tasks wait. For the digital files of a record, how many there are and what is missing to publish them, never the files or their names. For a report, the names of the reports this person may open, as the staff wrote them, and of what each one shows and asks, with short lists to choose from, such as the branches, never a line of a report. For a new report, also the names of what a report can be made of. Also the open record, or the name of the open screen, which the person can leave out. Elzevir adds no patron data, and the screen asks staff not to write any. Only when staff send a question. **A separate choice, also off by default,** lets staff at the circulation desk ask about a patron they choose on the screen. Then only numbers and dates about that person go: how many loans, overdue loans, holds and unpaid charges, how many reasons stop a loan, how many loans a renewal would renew, and the due and enrolment dates. The name, documents, contact, titles, amounts and reasons never go. | The AI service the library contracted. When the library allows it, a staff member may use a key of their own, and that person's questions then go to the AI service they contracted |
| Reading photos of a book with AI. **Off by default.** | Photos of the book's pages or covers, without the file's hidden data (such as place and time). Optionally, the book's ISBN and the names of the missing fields. Only when staff press the button. | The AI service the library contracted |
| Backups to the cloud or WebDAV | The full backup, **including patron data** | The storage service the library chose |
| Backups to a Google Drive, by authorization of its owner. **Off by default.** | The full backup, **including patron data**, sent straight from the library's computer. Elzevir also asks Google for the account's e-mail address, to show which account is in use, and keeps the permission on the library's computer. Elzevir can only see the files that it created there. The author of Elzevir receives nothing. | Google, under the terms of the account of the person who authorized |
| Publishing the library on the internet with Elzevir's own HTTPS | The library's name on the internet, such as `library.example.org`. It enters public records of certificates and stays there. No patron data and no e-mail address. The connection starts when the library publishes and repeats to renew the certificate. | Let's Encrypt, or another certificate authority the library chose, which sees the network address of the server |
| Publishing the library through its own tunnel at Cloudflare | Every visit to the public address: pages, searches, sign-in names and passwords, and the visitor's network address. Cloudflare decrypts the visits to deliver them. It happens only if the library chose this way, with its own account, and the panel says so before the confirmation. Elzevir also downloads Cloudflare's program from GitHub and visits the library's own address every half hour to check it. | Cloudflare, under the contract of the library's account |
| Installing an update, or the optional rclone tool | A download request | GitHub |
| Reading names from an existing Koha | The Koha sign-in given by the library | The library's own Koha |

Each of these companies treats what it receives under its own privacy policy.

The Windows desktop window uses Microsoft Edge WebView2, a component of Windows. The installer downloads it from Microsoft if it is missing, and Microsoft's privacy statement applies to it.

### What others can read from the library

If the library publishes its catalog on the internet, anyone can read the public catalog through its pages, its API and the OAI-PMH, SRU and Z39.50 protocols. They carry records and items, not patron data. Patrons see their own data only after signing in. If the library connects self-check terminals (SIP2), those terminals receive the name and situation of the patron who uses them.

## How the data is protected

- A new personal installation answers only on the same computer until the library opens it to the network.
- Each staff member sees only what their permissions allow, and opening a patron's record is logged.
- The browser is told not to keep pages with patron data.
- Connections to update, cover and AI services use encryption (HTTPS) and check the other side's identity.

Some protection depends on the library:

- **The database and the backups are not encrypted by Elzevir.** Anyone who can copy those files can read them. Use disk encryption (such as BitLocker on Windows) and store backups in a private place.
- Elzevir answers over plain HTTP. To open it beyond the library's own trusted network, put it behind a server or tunnel that provides HTTPS.
- SIP2 is not encrypted, so keep self-check terminals on a trusted network.
- The library chooses whether its mail server and its WhatsApp and SMS gateways use encryption, and should choose ones that do.

## For how long

- **Loans:** when an item is returned, the patron's name is taken off the loan, unless the patron keeps a reading history. The change log loses the name the next day, when the library's server runs. A fine or a notice about the loan still says which item it was.
- **Reading history:** until the patron erases it, or for the number of days the library sets (`reading_history_days`). Both also apply to the change log: at once when the patron erases it.
- **Patron record:** until the library anonymizes it. The library can have that done a number of days after enrolment expires (`anonymize_expired_days`). Both periods are off when Elzevir is installed, so the library needs to set them.
- **Donors:** until the library erases their name and contact, which it can also have done a number of days after the donor was registered (`donor_days`, off when Elzevir is installed). The library keeps only the number the donor had.
- **Documents of purchases:** until staff delete them. Then nobody opens them in Elzevir, and the file leaves the disk when the library runs the repository maintenance.
- **Fines and payments:** kept as the library's financial record, without the name after anonymization.
- **Searches without a result:** 180 days.
- **Change log:** kept with the database, with no time limit. Staff with circulation permission can see a patron's lines in the record's History, and each viewing is logged. Loans and holds leave it as described above. Anonymizing the patron removes their personal details from the log and closes that History.
- **Deleted data:** it also leaves the database file, so later backups do not have it. In a library that comes from an older version, what had already been deleted leaves the file at the first start, or at the first quiet moment when the database is larger than 512 MB. **System health** shows while that waits.
- **Backups:** a backup made before data was erased still holds that data until the backup itself is deleted.

Uninstalling the program may leave the data folder in place. To erase everything, delete the data folder and the backups.

## What patrons can do

In the online catalog, after signing in, **My account → Privacy** shows what the library keeps, for how long and how many times staff opened the record. There the patron can:

- download a copy of their data (it lists how often staff opened the record, but not the other lines of the change log);
- erase their history of returned loans and ended holds, in the change log too;
- choose whether to keep a reading history.

In the account, patrons also choose which notices they receive and, if the library allows it, ask to correct their details. For anything else, including erasing the record, the patron asks the library. Staff can export and anonymize a patron's data. A patron with an open loan or hold has to settle it first.

## Children and sensitive data

Libraries serve children, and Elzevir can keep a child's record and guarantor. The library is responsible for having the authorization the law requires. Elzevir does not ask for health, religious or similar sensitive data, and libraries should not write it in notes or additional fields.

## Website, downloads and contact

The site [elzevir.app](https://elzevir.app) has no forms, advertising or usage-tracking scripts. GitHub hosts it, along with the downloads, and Cloudflare delivers it. Both see the network address of whoever visits, under their own policies.

Questions about this policy: [open an issue on GitHub](https://github.com/PauloFBaldiFH/Elzevir/issues). Issues are public, so never include patron data, passwords or backups. What you write there is the only information the author receives from you.

## Changes

This policy changes when Elzevir starts to store or send something different. The [history of this file](https://github.com/PauloFBaldiFH/Elzevir/commits/main/PRIVACY.md) shows every version.

This document describes the program. It does not replace the privacy notice each library owes its own patrons.
