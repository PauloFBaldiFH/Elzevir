# Publishing through the library's own tunnel

The decision is in [ADR 0030](../../adr/0030-library-tunnel.md). What this shares with
publishing without another company is in [publishing.md](publishing.md): the explicit
request, the choice kept in `publication.toml`, what is published and the local addresses
that stay as they are. The panel's rules are in [panel-screens.md](panel-screens.md).

## 1. Behavior

1. A library that cannot receive visits, because its provider shares one address among
   customers or because nobody can change the router, publishes through a tunnel: a program
   of this computer connects **out** to Cloudflare, and the visits come back through that
   connection. No port is opened, on the router or on the firewall.
2. **The tunnel belongs to the library.** The account at Cloudflare, the domain and the
   tunnel are the library's. The project has no account in the middle, and Elzevir carries no
   credential of its own.
3. The operator creates the tunnel at Cloudflare (Networking, Tunnels, Create Tunnel) and
   pastes in the panel the command that Cloudflare shows. Elzevir finds the code of the tunnel
   in it. At Cloudflare, under Routes, the library's name must lead to
   `http://localhost:7480`, or to the other port chosen. The panel shows this address, because
   only the owner of the account can write it there.
4. The program is Cloudflare's own, `cloudflared`. Elzevir downloads it once, after the
   confirmation, from the official release, checks it against the published SHA-256 and runs
   it only while the file is still the one that was checked ([tools.md](tools.md)). An
   operator with administrator rights installs it for the computer; in a personal
   installation it stays in `tools/`, in the data folder.
5. **The review states what Cloudflare is**: it stands in the middle, decrypts the visits and
   can see what passes, typed passwords included. This is how the service works, and the
   difference from publishing directly, where the encryption ends in the library.
6. The code is a key: whoever has it can answer in the library's name. It is kept in
   `tunnel/token`, in the data folder, readable only by the account that runs the server. It
   never appears on the screen, in a log, in a backup, in a support file or in the arguments
   of a command, and it is erased when the library stops publishing or goes to the direct way.
7. "Published" means more than a connected tunnel. The server visits its own public address
   and asks a question that only it can answer. It does this when the tunnel connects and
   every half hour, and sends nothing but the name and the question.
8. The program starts and ends with the publication. When it fails, it comes back after 5
   seconds, 15 seconds, 1 minute, 5 minutes and then every 15 minutes. A server that was
   killed by force leaves no second program behind on Linux: the next start ends it.
9. **Updates are the operator's.** Cloudflare supports each version for one year. The
   program does not replace itself; in Versions, "Tunnel" does it, and the address stops for
   some moments. If the update fails, the version in use goes on.

## 2. What the server accepts through the tunnel

1. The listener accepts only connections of this computer (`127.0.0.1`), up to 512 visits at a
   time. Names other than the published ones get 421, and `/equipe` gets 404 unless the staff
   area was published too, as in the direct way.
2. The visitor's address is the one Cloudflare states in `CF-Connecting-IP`, so that the
   limits of sign-in attempts count each visitor and not the tunnel. The header is believed
   only here. Another program of this same computer could write a false one; it could also use
   the local address, and the limit by account goes on in both.
3. A visit that reached Cloudflare without encryption is sent to the `https` address. Cookies
   leave with `Secure`.
4. The program runs with an environment and a configuration written by Elzevir, so that
   neither variables nor files of the computer change what is published. The remote
   diagnostics of Cloudflare's panel are turned off.

## 3. What the operator sees

| State | Meaning |
| --- | --- |
| Starting the tunnel | The program is connecting, or the address was not checked yet |
| Published | The public address answered from this library |
| Waiting | It could not publish; shows the reason and the step to take |
| Port in use | Another program uses the port of the tunnel; tried again every minute |

The reasons, each with its next step: the program is missing or was changed; Cloudflare does
not recognize the code; Cloudflare cannot be reached (it needs the port 7844 outwards); the
name does not lead to this library (no DNS record, no route, a route to another port or a
tunnel that is not running); the tunnel works but the address showed something else, such as
a page of Cloudflare asking for a password.

`elzevir publish start --tunnel --name NAME` does the same as the panel and reads the code
from the standard input. `elzevir publish update-tunnel` replaces the program.

## 4. Koha origins

There is no Koha behavior to port.

## 5. Edge cases

- An address that had worked is only in doubt after three visits in a row that failed.
- Without a new code, a change keeps the one in use. Without any code, nothing is published.
- If the program cannot be downloaded, nothing is published and the previous choice goes on.
- Restoring a backup elsewhere brings no tunnel. Restoring it here keeps the one in force.
- An update frees the program for at most five minutes; if nobody finishes it, the server
  publishes again with the version it has.
- Cloudflare's free certificate covers `library.example.org`, but not a name with one more
  level, such as `catalog.library.example.org`. The visit then fails and the panel says that
  the address could not be checked.
- On Windows for ARM64 the program is the one for x86-64, the only one that is published.

## 6. Proof

- `crates/elzevir/src/publishing/tunnel.rs` and `visitor.rs`: the code inside the command, its
  privacy, the refusal that arrives in pieces, the waits, the visitor's address, the redirect
  and what each answer of the public address means.
- `crates/elzevir-panel/tests/publication.rs`: the choice of the way, the masked code, the
  review and every problem in both languages.
- `e2e/publish-tunnel.py` and `tools/panel/capture_tunnel.py`: the real binary, from the
  command line and from the panel, with a program that stands for `cloudflared` and a server
  that stands for Cloudflare, in a network with no way out.

Not proven: the real `cloudflared`, a real account and domain, and native Windows. They need
an account of a library and Paulo's word.

## 7. Out of scope

Creating the tunnel, the route or the DNS record in the account, which would need a much more
powerful credential of the library; tunnels of other companies; names under `elzevir.app`;
Cloudflare Access; and tunnels for SIP2 and Z39.50.
