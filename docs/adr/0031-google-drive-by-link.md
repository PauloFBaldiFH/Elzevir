# ADR 0031: Google Drive by a link, with a code of the person's own account

- Status: accepted (Paulo, 2026-12-22: a link that the person opens to allow the automatic
  backup to their own Google Drive, no account of his in it, and nothing else installed)
- Specification: [cloud.md, Google Drive](../specs/operations/cloud.md#google-drive)

## Context

Google only lets a program into a person's Drive with a client ID, a code that identifies the
program. It has to belong to some Google account. Looked at on 2026-12-22:

- **One code of the project for everybody.** One step less for the person, but it needs an account
  and a public registration kept by the author. Paulo refused it.
- **The code that `rclone` shares.** Also one step less. It needs `rclone`, and
  [its documentation](https://rclone.org/drive/) says that the shared code is being retired.
  Using it without `rclone` would be to pass as another program.
- **A code of the person's own account.** Until recently it took more than ten steps and a
  permission that expired in seven days or an app to publish. Google now has a
  [personal mode](https://support.google.com/cloud/answer/15549945): one page, no review, no
  such expiry, and only the account that created the code can use it.

## Decision

1. The person generates the code in their own account, in the personal mode, once. Elzevir shows
   the page and asks for the two parts. The binary has no code of its own.
2. The browser answers to an address on the library's own computer, with PKCE and a secret per
   link. There is no server of the project between the library and Google.
3. When the browser is on another computer, the person pastes the address of the page that did
   not open. Google no longer offers a code to copy.
4. The only permission is `drive.file`: the files that Elzevir creates. It is the one that Google
   does not treat as sensitive, and the one that can do the least harm.
5. OpenDAL does the transfers, as for WebDAV and S3, inside the executable. Elzevir adds the
   token to each request, to tell a full account from a refusal and to renew the token during a
   long copy.

## Consequences

- The person has one more page to go through, the first time only.
- Nobody else can end the authorization of a library, and no library depends on another.
- The pages belong to Google and can change. The panel names the buttons as they are today.
- Files belong to the code that created them. A person who erases the code needs a new folder,
  and recovers the old copies by the Drive page.
- A library that does not accept Google keeps WebDAV, S3 and `rclone`.
