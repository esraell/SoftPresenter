# Remote Control: the API

Remote Control lets any computer, tablet or phone on the church's network run the show from a
web page the app serves. This page is for whoever writes that page (the design work's
prototype, wired to it) and for anyone checking how it is kept safe. What is built is marked
**step 1**; what is designed but not built yet is marked **step 2** at the end, so a page
written now won't need rewriting.

In short: sign in once with the password (a program [pairs with a code](#programs-pairing-and-the-buttons-role)
instead); open **one WebSocket**; say `hello`; you are sent the
whole state as a **snapshot**, then each **change** with a **version** number; you send the
**same commands as `sp`** ([cli.md](cli.md)) with a request id and get the **same replies**;
slide pictures come from plain URLs; the live preview comes over the WebSocket as JPEGs.

- [Connecting](#connecting) ([this computer only](#this-computer-only),
  [finding the computer](#finding-the-computer)) ·
  [signing in](#signing-in-and-remembered-devices) ·
  [programs: pairing and the Buttons role](#programs-pairing-and-the-buttons-role) ·
  [the rules every request goes through](#the-rules-every-request-goes-through) ·
  [endpoints](#endpoints)
- [The WebSocket](#the-websocket): [hello](#hello), [snapshot](#snapshot),
  [changes and versions](#changes-and-versions), [reconnecting](#reconnecting),
  [commands and replies](#commands-and-replies), [the live preview](#the-live-preview),
  [heartbeats](#heartbeats), [close codes](#close-codes)
- [The state, part by part](#the-state-part-by-part) · [built-in names](#built-in-names) ·
  [the app's language](#the-apps-language) · [times](#times)
- [The page's own state: open item, picks, cue](#the-pages-own-state-open-item-picks-cue)
- [Slide pictures](#slide-pictures) · [roles](#roles-and-who-you-are) · [limits](#limits) ·
  [the security model](#the-security-model) · [step 2](#step-2-designed-not-built-yet)

## Connecting

Switched on in **Settings › Phone remote** (or `sp remote on`), the app listens on one port
(4316 unless changed; 1024 up) on every network the computer is on (or on this computer only,
[when that is chosen](#this-computer-only)), **HTTPS only**, and
answers only devices on a local network (private and link-local addresses, and the shared
100.64/10 range some networks and VPNs use): a connection from the internet is closed at once. The pane
shows the address to open, by the computer's own name (`https://church-mac.local:4316`), and
under it the address as figures (`https://192.168.1.20:4316`), which works too but may warn
again whenever the network gives the computer another address. Nothing listens while it is
off, and switching it off closes every connection.

The certificate is made on the computer itself the first time Remote Control is switched on:
ECDSA P-256, for serving (the server-authentication purpose), for 396 days, naming only
`localhost`, 127.0.0.1 and the computer's own name on its network (`church-mac.local`, the
Bonjour name), **never its address**: a new lease, Wi-Fi instead of Ethernet or a VPN doesn't
touch it, and neither does being offline when it is looked at. (Opened by its address as
figures, the connection works, as the `Host` check accepts the address it came in on, but the
browser warns that the certificate is for another name.) It is made again a month before it
runs out and when the computer's own name changes (looked at when Remote Control is switched on,
and every ten minutes while no page is connected and no pairing is open), and **with the same
private key each time**. Nobody else vouches for it, so **the browser warns the first time**.

What the operator verifies is the **key's fingerprint**: the SHA-256 of the key's public half
(its DER `SubjectPublicKeyInfo`), shown in Settings › Phone remote and by `sp remote`, 32
pairs. It does not change when the certificate is made again, so a renewal asks nothing of
anyone. The key changes only on Make a New Certificate, or when the key kept can't be read and
a new one is made (every device then sees a new fingerprint and a warning again, and the
operator is told, when the app had read the old one).

### How a new device trusts it

1. Open the address Settings shows (`https://church-mac.local:4316`).
2. The browser warns that the certificate isn't trusted. Browsers show the certificate's own
   SHA-256 fingerprint, which changes at each renewal, not the key's; to check the key's, from
   a computer on the network (or the browser's own certificate export):

       openssl s_client -connect church-mac.local:4316 -servername church-mac.local </dev/null 2>/dev/null \
         | openssl x509 -pubkey -noout | openssl pkey -pubin -outform der | openssl dgst -sha256 -hex

   and compare with the one in Settings › Phone remote. On the computer itself, the same
   command with `-connect 127.0.0.1:4316 -servername localhost` reads the same key (not
   `-connect localhost:4316`, which may be looked up as `::1`, where another account's program
   could answer). A browser alone doesn't show the key's fingerprint; without a terminal the
   first visit rests on being on the computer's own network.
3. Go on (Chrome: Proceed; Safari: visit this website). Sign in. A certificate made again later
   with the same key (a month before it runs out) warns once more in some browsers; the key
   fingerprint is still the same, and nothing needs checking again.
4. A new key (Settings says so) means checking once more on each device.

**Needs checking on an iPad or iPhone (step 1 hasn't been tried there):** Safari may not let the
page's WebSocket connect to a certificate it only let through on a warning. The certificate is
made the way Apple asks of server certificates (at most 397 days, the server purpose, the
names it is opened at) so that, if need be, it can be installed and trusted on the
device instead (Settings › General › About › Certificate Trust Settings); whether that is
needed, and works for a certificate that signs itself, is still to be tried.

A test copy started with `SOFTPRESENTER_QUIET=1` listens on 127.0.0.1 only, whichever is chosen.

### This computer only

A church whose only remote runs on the computer itself (a button panel's plugin) can keep
Remote Control there: `sp remote listen this-computer`. It then listens on 127.0.0.1 alone, so
no other device can connect, whatever network it is on. The choice is kept (`this_computer_only`
in `remote/settings.json`, left out while false): switched off and on, and when the app opens
again, it listens here still. `sp remote listen network` goes back to every network.

- **The address, for a program or a browser here:** `https://127.0.0.1:PORT` (4316 unless
  changed), the figures it listens on. In this mode `sp remote` and its `--json` give that as
  `address`, with `address_by_ip` `null`, and Settings › Phone remote shows it; `listen` says
  where it listens (`this-computer` or `network`). The certificate names 127.0.0.1 as an
  address, so a browser finds the name right (it still warns the first time, as nobody vouches
  for the certificate), and the `Host` check lets it in. A program pins the key as any program
  does ([Pin the key first](#pin-the-key-first)).
- **Never `localhost`.** Remote Control listens on IPv4 only, in either mode, and here on
  127.0.0.1 alone. A browser or a program that looks `localhost` up as `::1` first would knock
  at `[::1]:PORT` instead, where another account on this computer could have a program of its
  own listening; one that doesn't go on to 127.0.0.1 can't connect at all. The figures reach
  this SoftPresenter only. (A page opened at `localhost` all the same still passes the `Host`
  check, and the certificate still names it.)
- **Changing it while Remote Control is on** starts the server again on the new address, as a
  new port does: every connection closes, a page's or a paired program's (`sp` says how many),
  and a pairing open closes.
- A SoftPresenter from before this choice reads past it, and listens on every network; when it
  saves Remote Control's settings, the choice is gone.

### Finding the computer

**Off for now.** Until it has been tried on real networks (the Mac's question about the local
network, the Windows firewall), the announcement runs only in a copy started with
`SOFTPRESENTER_REMOTE_ANNOUNCE=1`; without it, nothing is announced and a program is given the
address. What follows is what such a copy does.

While Remote Control is on and listens on the network, the app announces itself on the local
network with DNS-SD over multicast DNS (Bonjour), so a program can list the computer instead of
someone typing its address.

- **The service:** `_softpresenter._tcp.local.`. Its name is the computer's own name as the
  address shows it (`church-mac`, for `https://church-mac.local:4316`). Nothing is added to the
  computer's own name, which the computer already announces on the network.
- **Its fields (TXT):** `v=1`, the version of these fields; `fp=`, the key's fingerprint, the
  same 32 bytes as [Pin the key first](#pin-the-key-first) compares, as 64 small hex figures
  without colons; and `ws=/api/ws`, the WebSocket's path. Nothing else, and nothing secret.
- **Where to connect:** the port the record gives, at one of the IPv4 addresses it gives, as
  figures (`https://192.168.1.20:4316`), which the `Host` check accepts. The record gives no IPv6
  address: Remote Control listens on IPv4 only. Its host (`softpresenter-church-mac.local`) is
  the announcement's own, so that it never answers for the name the computer's own responder
  answers for; the `Host` check doesn't accept that host, so don't open the address by it.
- **`fp` is a hint for showing, never the check.** Anyone on the network can announce a record
  with any fields. Show `fp` beside the computer's name, or compare it with the fingerprint the
  person pastes in, but still pin the key the person confirmed, and check the key each
  connection presents ([Pin the key first](#pin-the-key-first)), never the record.
- **When it is announced:** only in a copy started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1`, and only
  while Remote Control is on and listens on the network. Never
  with [this computer only](#this-computer-only), never in a test copy started with
  `SOFTPRESENTER_QUIET=1`, and not when the computer has no name on the network (the log says
  so). Switching Remote Control off, or to this computer only, takes the record back at once,
  with a goodbye, so lists drop the computer. A new port, a new certificate or one made again
  when due starts the server again, and the record is replaced where it is, with the new port
  and key: lists keep the computer, though for about a second after a new port or key they may
  still give the old one.
  If it can't be announced (the port for announcing can't be opened, or the record is refused),
  Remote Control stays on, and the log says so once.
- **When the app quits** through its own Quit, the record is taken back too, waiting half a
  second at most for that. The way out the app takes when the system ends it without its Quit
  takes the record back the same way, but whether a log-out or a shut-down reaches it in time
  hasn't been checked, on a Mac or on Windows: lists may then keep the computer until the record
  runs out. After a crash, or the program killed, lists may keep the computer until the record
  runs out, up to 75 minutes later.
- **On a Mac,** the app's bundle lists `_softpresenter._tcp` among the Bonjour services it uses,
  as macOS asks: it blocks a service the list leaves out.

## Signing in, and remembered devices

`GET /` without a signed-in device answers `303` to `/login`, the sign-in page. It posts:

    POST /api/login
    Origin: https://192.168.1.20:4316
    Content-Type: application/json

    {"password": "…"}

- **Right:** `200 {"ok": true, "device": "Safari on an iPad"}` and a cookie:
  `Set-Cookie: __Host-sp_device=<token>; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000`.
  The token is 256 random bits from the system's random source; the computer keeps only its
  SHA-256, with the device's name (made from the browser's user agent: browser and system,
  nothing more), when it was first and last seen, and its address. The page can't read the
  cookie (HttpOnly); the browser sends it with the page's own requests only.
- **Wrong:** `401 {"ok": false, "text": "That password isn't right."}`.
- **Too many wrong:** after three wrong passwords in a row from one address, each must wait:
  1 s, 2 s, 4 s… up to a minute; ten in a row shut the address out for 15 minutes; past 30
  wrong passwords a minute from everywhere together, everyone waits out that minute. While an
  address must wait, its password isn't even checked:
  `429 {"ok": false, "text": "Too many wrong passwords. Try again in 4 s.", "wait": 4}` with
  `Retry-After: 4`. A right password clears its address.
- **No password set yet:** `503` with text saying to set one in Settings.

Each `text` is in the app's language ([below](#the-apps-language)): in Spanish, `"Esa contraseña
no es correcta."` and `"Demasiadas contraseñas incorrectas. Inténtalo de nuevo dentro de 4 s."`.
Show it as it comes; `wait` is the seconds as a number, for a page that counts down itself.

`POST /api/logout` (same Origin rule) forgets this device: its pages close, and the cookie is
cleared. From the room phone, this is Leave: the room is let go, and its screen draws the room's
code again within a second.

A sign-in from the room phone (its cookie sent with the right password) forgets the room phone
once the new device is remembered, as Leave does: the room is let go, and its other pages close
with `4401`.

A device stays signed in until it is **forgotten** (Settings › Phone remote › Forget, Forget
All, or `sp remote forget`), the **password changes** (which forgets every device), or it signs
out. Its open WebSockets close at once with code **4401**: go to `/login`. At most 50 devices
are remembered at once, pages and [programs](#programs-pairing-and-the-buttons-role) together.

## Programs: pairing and the Buttons role

A program that runs the show from buttons (a button panel's module or plugin) never asks for,
or keeps, the Remote Control password. The operator opens a **pairing** at the computer, today
with `sp remote pair` ([cli.md](cli.md#remote-control)); the app says a **one-time code** of
six figures and the **key fingerprint**. The program sends the code once and is given a
**device token** of its own, which it keeps as a secret (never in an export or a log) and which
works until the device is forgotten.

- The code works **once**, for **two minutes**. **Five wrong codes**, from anywhere, close the
  pairing; wrong codes count toward an address's waits as wrong passwords do (after three in a
  row it waits 1 s, 2 s, 4 s… up to a minute). A pairing opened again closes the one before, and
  `sp remote pair off`, switching Remote Control off, a new port, a change of where it listens, a
  new certificate, a new password and Forget All close it too.
- The program is kept in the **role chosen when the pairing was opened**, never one it asks
  for: **Buttons** (`sp remote pair`, runs the show; [below](#what-buttons-may-send))
  or **Control** (`sp remote pair --editing`, all a page signed in with the password may do; at
  a SoftPresenter Room box, less [what a room phone may not send](#what-room-may-send)).
- A SoftPresenter Room box also opens an attach for a **main computer** (`sp remote pair
  --main`, [cli.md](cli.md#rooms)). That role is for another SoftPresenter only: its token opens
  `/api/room`, the room link, and nothing else (no page, no `/api/ws`, every command refused); any
  other token there is upgraded, then closed with 4403. The main stays attached until it is
  forgotten at the box. When the room's admin disconnects the box from it (`sp room main
  disconnect`), its link is closed with 4423 and `/api/room` answers it `423` until the admin
  turns following back on (`sp room main connect`); the main tries again every 15 seconds. A
  main that lets go of the room (`sp room release` there) closes its own link with 4411.

### Pin the key first

The certificate signs itself: nobody vouches for it. So a program **pins the key**, and never
accepts any certificate.

1. **What to compare.** The SHA-256 of the server's public key, the DER `SubjectPublicKeyInfo`
   in the certificate it presents: 32 bytes, written as pairs of capital hex figures with colons
   between (`3F:A2:…:9C`, 95 characters). `sp remote pair` prints it with the code,
   `sp remote pair --json` gives it as `fingerprint`, and Settings › Phone remote shows it; the
   `openssl` line in [How a new device trusts it](#how-a-new-device-trusts-it) prints the same
   32 bytes in small letters without the colons. Compare the key's fingerprint, never the
   certificate's own, which changes at each renewal.
2. **Before pairing, get the person's fingerprint.** Best, let them paste in the one
   `sp remote pair` printed (or `--json`'s `fingerprint`), so the comparison is exact; else show
   the one the program found beside the code they type, for them to compare. The code is sent
   only on a connection whose key gives that fingerprint.
3. **Check the key on every connection:** the one that sends the code, each request that carries
   the token, the WebSocket, and each reconnect. Check it as soon as the TLS handshake ends,
   **before any request is written** on the connection.
4. **Close the connection at once,** with nothing sent on it, if the key isn't the one the person
   confirmed (before pairing) or the one kept (after), and say so: the person checks the
   fingerprint again and pairs again.
5. **Keep the fingerprint with the token** once paired, and compare against it from then on.
6. **Switching the TLS library's verification off.** A certificate that signs itself fails a TLS
   library's own verification (a chain to an authority it trusts, and the name), so the program
   switches that off. That is safe only with this check in its place: make sure the hook or
   callback that compares the key still runs, and can still stop the connection, when the
   library's own verification is off (libraries differ; read yours, and test that a wrong key is
   refused before anything is sent). Checking the name or the chain instead, or nothing at all,
   would let anyone on the network who answers in the computer's place take the code and the
   token.

A renewal keeps the key. The key changes only on Make a New Certificate, or when the key kept
can't be read and a new one is made (Settings › Phone remote and the notices say so, when the
app had read the old one); then the person checks the new fingerprint and pairs again.

### POST /api/pair

    POST /api/pair
    Host: church-mac.local:4316
    Content-Type: application/json

    {"code": "482913", "name": "Companion on studio-pc"}

No cookie, and **no `Origin`** (a program sends none; one that is there must be this server's,
as for sign-in). `name` is what the operator will see in the devices list: control characters,
characters that turn text around and invisible ones become spaces, it is cut to 60 characters,
and with nothing left it is "A paired device". The checks come in this order, and each answer
is either **plain text in English** (for the program's author) or **JSON in the app's language**
([below](#the-apps-language)), `{"ok": false, "text": "…"}`, whose `text` is for the person:

| Answer | Body | When |
|---|---|---|
| `421` | text: "This address isn't one SoftPresenter serves." | The `Host` isn't this server's ([rule 1](#the-rules-every-request-goes-through)) |
| `405` | text: "Pair with POST." | Any other method (a browser's `OPTIONS` too: no cross-origin access is given) |
| `403` | text: "Not from this page." | An `Origin` that isn't `https://` + the Host: another page's, `null`, or unreadable |
| `415` | text: "Send JSON." | No `Content-Type: application/json` |
| `429` | JSON, "Too many wrong tries. Try again in 4 s.", with `"wait": 4` and `Retry-After: 4` | This address must wait, after wrong codes or wrong passwords (the guard counts them together); the code isn't even read |
| `413` | text: "Too long." | A body over 4 KB |
| `400` | text: `Send {"code": "…", "name": "…"}.` | Not that shape: the code is a string of its six figures, and `name` may be left out |
| `409` | JSON, "No pairing is open: choose Pair a Device in SoftPresenter first." | None is open, or it was closed (above) |
| `401` | JSON, "That code isn't right." | A wrong code, counted; from the fourth in a row, while the address must wait, a `429` instead |
| `401` | JSON, "Too many wrong codes: the pairing has closed. Open it again in SoftPresenter." | The fifth wrong code, which closes the pairing (the next is `409`) |
| `410` | JSON, "That code has run out: open Pair a Device again." | The two minutes are over, or the code was used (of two programs sending it at once, one pairs) |
| `503` | JSON, "Devices were forgotten or the password changed while pairing: open Pair a Device again." | A new password or Forget All came between the code and the device being kept: nothing is kept, and the pairing closes |
| `503` | JSON, "50 devices are remembered already. Forget one in Settings › Phone remote first.", or why the settings couldn't be written | Nothing is kept; the code works again for the time it has left |
| `503` | JSON, "Busy." | It can't be told whether the device was kept: the code stays spent, and the operator opens another |
| `200` | JSON, `{"ok": true, "token": "…", "device": {"id": "Hk3aB9xQzT4w", "name": "Companion on studio-pc", "role": "buttons"}}` | Paired |

"Pair a Device" names the window Settings will have; until then a pairing is opened with
`sp remote pair`. The token is 256 random bits (43 characters), **in the body only: no cookie is
set**. The computer keeps only its SHA-256, as for a page.

### Connecting with the token

Send the token back as the cookie a page carries, `Cookie: __Host-sp_device=<token>`, on every
request, and open the WebSocket (`wss://HOST/api/ws`) with **`Origin: https://<host>`** too,
`<host>` being the `Host` it connects to, port and all (`https://church-mac.local:4316`): the
WebSocket refuses any other with `403`. Everything else is as for a page: `hello`, the snapshot,
changes, commands and their replies, slide pictures. The snapshot's `you.role` says the role,
`"buttons"` or `"control"`.

A paired program is forgotten as any device is: Forget in Settings, `sp remote forget ID`, Forget
All, or a **new password**, which forgets every device. Its WebSockets then close with `4401`:
it can't sign in at `/login` (it has no password), so it says it must be paired again, and the
operator opens a new pairing. Settings › Phone remote lists it among the devices remembered;
`sp remote` does too, its name followed by "(runs the show)" or "(may edit)", and
`sp remote --json` gives each device's `role` and whether it `paired`.

### What Buttons may send

`crates/sp-app/src/remote/policy.rs` decides, command by command (`BUTTONS_OPEN`). The rule: of
what Control may send, only what **reads**, or changes only **what is on the screens, what plays
or whether something is shown**. No command open to Buttons makes, deletes, renames, moves, edits
or sets anything kept itself, but `macro run` runs the steps the operator gave the macro, which
may include a Canva sync (a new announcements video). Buttons can never do more than Control
(Control's refusal is asked first).

- **Open:** what is going on (`status`, `help`, the lists, `slides`, a playlist's or a library's
  items by number, a song's info, arrangements and text, a Bible passage looked up, `search`,
  `catalog search`); running the show (`next`, `previous`, `first`, `last`, `go`, `select`, the
  clears, `audience`, `identify`, `stage on|off|message`, `view service|show|edit|bible|themes`
  (a view switched to keeps what the operator has typed in Edit Words), showing and hiding a
  message or a prop, a timer's start, stop and reset, `macro run` (the macro's own steps,
  whatever they are), `announce`, the media and audio players and the video's controls, `group`,
  `hotkey`, the test patterns, a theme version used or put off).
- **The video's controls, but not what is kept with its item:** `video play`, `pause`,
  `restart`, `seek` and `mute` (a video's sound is its own while it plays and is never saved).
  `video loop on|off` is refused, as `video end` and `media set … loop=` are: it sets the end kept
  with the media item. With an NDI item on screen, `video mute on|off` is refused too, its sound
  being kept with the item; this one is told apart by what is on screen, so the app refuses it
  (`policy::refusal_on_screen`), not the server.
- **The window's own show-running switches**, open by name though they are remembered:
  `continuous on|off`, which layout a stage screen shows (`stage layout`), and the audio
  player's `shuffle`, `through`, `loop` and `crossfade`. They are flipped during a service,
  change no content, and the same key flips them back.
- **Refused**, with "A device paired to run the show can't use “WORDS”; pair it again with
  editing allowed." (in the app's language): everything else, such as `screen …`, `undo`,
  `redo`, making, renaming or deleting songs, playlists, themes and their versions, `settings
  set`, `message show --text`, `bible … --add`, `song info SONG key=value`, `view words` and
  `view reflow` (Edit Words opened again puts the song's words in place of what the operator has
  typed there and not finished with Done), and everything Control is refused. A first word or
  second word not listed is refused, so a command or sub-command added later stays closed to
  Buttons until it is looked at.
- **Send the lists bare:** `["songs"]`, `["timers"]`, `["macros"]`, never `["songs",
  "--json"]`. Buttons refuses a word it doesn't list after a command, `--json` too, and the
  reply's `data` is there either way. The lists that take nothing after them for Buttons are
  `songs`, `playlists`, `libraries`, `songbooks`, `songbook`, `themes`, `screens`, `timers`,
  `messages`, `props`, `macros`, `bibles`, `settings`, `groups`, `displays`, `decklink`, `menu`
  (alone, it lists the menu bar) and `notices`; the rest list theirs in `BUTTONS_OPEN`.

## Rooms: the QR join and the Room role

A **room** is a box on the wall with SoftPresenter on it, in a room that has no operator: whoever
leads the meeting there scans a QR code with their phone and runs the presentation from it
(songs, the Bible, media, messages, props, timers, playlists), with no password typed. The app makes the address for the QR code; the QR code itself, and
any page that shows it, are made elsewhere.

**At the computer.** `sp remote room open` ([cli.md](cli.md#remote-control)) draws the room's
**code** (8 characters from the system's random source, out of `23456789ABCDEFGHJKMNPQRSTUVWXYZ`,
which has no two characters read as each other: about 40 bits, written `K7M2-Q9XW`) and says the
address a phone opens:

    https://192.168.1.20:4316/join/K7M2-Q9XW

The code is short so that it can be typed from a TV. It is taken in any case, with or without
its hyphen. What makes so short a code safe is the limit on wrong ones: after 10 wrong room
codes from everywhere together, a new code is drawn and every room join is refused for 30
seconds; an address that sends 10 wrong ones within a minute is refused for 5 minutes. Neither
a code nor a wrong guess is ever written to the log.

made in one place (`Remote::room_join_url` in `crates/sp-app/src/remote.rs`) from what the server
listens on: its scheme (`https`), the computer's address on the network as figures (the one it
listens on, if it listens on one), and its port. Asking for it again draws nothing: the same
code gives the same address until a phone joins with it. Remote Control must be on, for the
network (not [this computer only](#this-computer-only)), and so it has a password, though a room
phone never types it. `sp remote room` says whether a code is drawn (never the code) and which
phone is the room phone; `sp remote room release` forgets it.

**The join, in three requests.** A link preview, or a browser fetching ahead, must not use the
code up, so the address the QR code opens spends nothing:

1. `GET /join/{code}` answers a small page made by the server in the app's language (it uses the
   sign-in page's classes and `/style.css`; no file in `page/`), with the code in a hidden form
   field. A path that isn't shaped like a code (1 to 64 of `A–Z a–z 0–9 - _`) is `404`; any
   code so shaped gets the page, so the page tells nothing about whether the code is right. A
   device signed in already (with the password, paired, or the room phone) is sent on to `/`
   (`303`).
2. `GET /join.js`, the page's script (a file, as the [Content-Security-Policy](#the-rules-every-request-goes-through)
   asks), sends the code at once, with no tap:

       POST /api/join
       Origin: https://192.168.1.20:4316
       Content-Type: application/json

       {"code": "kP3x…"}

   With scripts off, the page's **Join** button sends the same as a form
   (`application/x-www-form-urlencoded`, `code=…`).
3. Let in, the script opens `/` with the cookie it was given: the request comes from this
   server's own page, so the browser sends the SameSite=Strict cookie with it (a redirect from a
   camera app's cross-site open might not).

`POST /api/join` answers:

| Answer | When |
|---|---|
| `200 {"ok": true}` and `Set-Cookie: __Host-sp_device=<token>; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000` (a form: `303` to `/` with the cookie) | The code is right, and nothing is on the audience screens. The phone is remembered as the **room phone**, in the Room role, and the code is spent: a new one is drawn in its place, so the address scanned works no more. The room phone before it is forgotten, and its pages close with [`4409`](#close-codes): the last phone to scan runs the room |
| `200 {"ok": true}`, no cookie (a form: `303` to `/`) | The request carries a signed-in device's cookie already: nothing is spent and its cookie stays as it is (a Control page stays Control) |
| `403 {"ok": false, "text": "This code doesn't work. Ask whoever is running the screens for the room's code."}` | A wrong code, one used already, or none drawn: one answer for all. It counts toward the address's waits as a wrong password does |
| `409 {"ok": false, "text": "The main computer is in control of this room."}` | At a SoftPresenter Room box while its main computer is connected: first of all, so whatever was sent gets this answer, untried and uncounted, and no phone holds the room the moment the main's link drops |
| `409 {"ok": false, "text": "Someone is running this room now. Its code comes back on the screen when they leave."}` | On a box that runs its screens only, while its room phone holds the room (a page of it is connected, or it was here less than 10 minutes ago). No code is drawn then, so whatever was sent gets this answer: it isn't tried and isn't counted |
| `409 {"ok": false, "text": "The screens are in use; ask whoever is running them."}` | The code is right, but a slide, media, props, a message or an announcement is on the audience screens (asked of the app at that moment, as its layer keys show it). The code isn't spent, and it isn't counted as wrong. On a box whose room phone has been gone 10 minutes or more, a right code is let in over whatever is showing: the phone before isn't coming back to clear it. With no room phone remembered, the screens must be clear. On a box with no code drawn and the room not held (a moment after a start or a hold's end), any code gets this answer, untried and uncounted |
| `429 {"ok": false, "text": "Too many wrong tries. Try again in 4 s.", "wait": 4}` and `Retry-After` | The address must wait (as for wrong passwords and pairing codes: the same guard); its code isn't even looked at |
| `403` text | No `Origin`, or another site's (`Origin: null` too) |
| `415`, `400`, `405`, `413` | Not JSON or a form; no `code`; not a POST; over 4 KB |
| `503` | The app didn't say within 5 s whether the screens are in use, or the device couldn't be kept (50 remembered already, or the file couldn't be written): the code works again |

A form is answered with the join page (HTML, the same status) saying the same, its sentence chosen
by the server from what came of the join, never taken from the request. Each `text` is in the
app's language. The log says when a
phone joined (its name and address) and each wrong code by address; never a code.

**The room phone.** One at a time, kept apart from the other devices (`room` in
`remote/settings.json`, so an older build that doesn't know the role drops it rather than reading
it as Control). It is listed with the other devices in Settings › Phone remote and in `sp remote` (there
followed by "(room phone)"), and Forget, Forget All, a new password and `sp remote room
release` forget it. One
**not seen for 12 hours** (no command sent and no request made) is let in no more, and is
forgotten when devices are next looked through (every ten minutes); it scans again to come back.
Its snapshot's `you.role` is `room`.

**The room's code closes** when Remote Control is switched off, when it listens on this
computer only, with a new password or Forget All, and when the app quits (it is kept in memory
only). A new certificate keeps it; a new port keeps it, with the address changed. An open code
never holds up a certificate made again.

### What Room may send

`crates/sp-app/src/remote/policy.rs` decides (`room_refuses`): Control's refusal first, so Room
never does more than Control (what no page may send is refused in Control's words), then a short
list of what stays with the admin, signed in with the password. Everything else Control may send,
Room may. Room is wider than Buttons (it edits), and isn't built on it.

- **Open:** everything people need for the presentation: songs, the Bible and playlists, shown
  and stepped through; media, the sound and video; messages and notices typed onto the screens;
  props, timers, stage messages; looks (versions), layers, `clear` of any one layer or all;
  `audience on|off`, `stage on|off` and the stage layouts; Continuous; and making and editing what
  is shown: songs and their slides, playlists (a playlist deleted, an item taken out), messages,
  props, timers, macros, themes' templates and versions, media playlists, a song taken out of a
  library; and the media bin as the full version has it: pictures and videos sent from the phone,
  NDI sources added, and items deleted (`media delete`; a file sent from a page goes with its
  item, so the box's disk is freed).
- **Refused**, with "A phone joined to the room can't use “WORDS”; sign in with the password for
  that." (in the app's language), the words up to the one that makes it the admin's:
  - **settings:** `settings set` (`settings reset` and the language are refused to every page),
    `bible language`, `theme main`, `macro startup`, `voxlive look … key=value` (saved to
    VoxLive), `canva divider`; and the screens' setup, every `screen` command (adding, setting a
    display, NDI, DeckLink, format, layers or look, the short `screen SCREEN voxlive on|off`,
    deleting), and `theme box`, `theme template` and `version add|remove|rename` on a theme an
    audience screen draws with as its own (`screen SCREEN theme=…`), as that is the screen's
    setup. Connecting and
    disconnecting a service, and Remote Control itself (`remote …`, the room's code among it),
    are refused to every page;
  - **deleting what is kept on the box:** `song delete`, `bible remove`, `theme
    delete`, `library delete`, `prop delete`, `message delete`, `timer delete`, `macro delete`
    (`library tidy`, `songbook remove` and `catalog remove` are refused to every page);
  - **quitting, restarting or updating the app:** the menu bar's items and `update`, refused to
    every page;
  - **the box's main computer:** `room main` and the admin's `room main disconnect|connect`.
    A program paired with the box is refused `room …` too, even with editing allowed; at a
    SoftPresenter Room box it is refused all of this list, in Control's words, as a room phone is
    (one with editing allowed could otherwise switch the room's screen off while the main was away).
- **While a main computer drives the box** (a SoftPresenter Room box attached to one, and its
  link connected), the main is in control: every command of a room phone's but reading is
  refused with "The main computer is in control of this room." (in the app's language),
  the screens' looks (`version use`, `version off`), `identify`, `stage`, themes and the
  operator's notices (`notices seen|clear|answer`) among them,
  with `"main_in_control": true` in the reply's `data`; reading stays open (`status`'s `room`
  part has `connected`), and its pictures and videos sent to the media bin are refused the same
  way ([below](#pictures-and-videos-from-a-page)). The room phone's page leaves the room then without clearing
  (`/api/logout`), and says the main computer keeps the screens. A page signed in with the password, `sp` at the box and an AI assistant set up there are the room's
  admin and always act: a command of theirs that changes what the box's own show puts on the
  screens, or one that puts something on them or takes it off (a slide, `clear`, media, a
  message, a prop, an announcement, the backdrop, the audience switch, a timer started, stopped
  or reset, the video played, paused, started again or moved, the main theme or a look chosen),
  puts the box's own show back on them until the main's next change (the main's link dropping and
  coming back, or the main letting go and taking control again, isn't a change: the same state
  sent again doesn't take the screens back, unless the box's own show was changed while the main
  was gone);
  preparing leaves the main's picture there, and `identify`, the stage screens and a screen's
  setup go on over it, and so does an admin's test pattern (`test bars|grid|white`). What the room phone left behind doesn't act under the main's picture, nor
  once the admin brings the box's own show back: as the main connects, the audio stops,
  `identify` goes off and the stage screens are switched on; behind its picture the slide's Go to
  Next is cancelled with the actions it had queued, the video paused (FFmpeg taking it over
  doesn't play it), the announcements gone, the box's own web pages on the audience side closed (its stage
  layouts' stay open) and its own test pattern switched off. Once the main has gone, has let go of the room or was
  disconnected by the admin, the room phone runs the room again. A program paired with the box
  (`buttons`, or `control` with editing allowed) counts as the room phone here: it only watches
  while the main is in control, its files included; once the main has gone, editing allowed
  still lets it prepare.
- **What it sees:** a room phone is sent the whole [snapshot](#snapshot), as any page is; the
  role limits what it may **send**, not what it is shown.

## The rules every request goes through

1. **Host.** The `Host` header must be the address the connection came in on, as figures with
   the port (`192.168.1.20:4316`; IPv6 in brackets), the computer's own name on the network
   with the port (`church-mac.local:4316`), or `localhost:PORT` on the computer itself. (The
   certificate names the computer's own name, `localhost` and 127.0.0.1, never the figures of
   its address on the network, so a browser warns about those once more each time the address
   changes.)
   Anything else is `421`. So a web page elsewhere that gets its own name pointed at the
   computer (DNS rebinding) is refused.
2. **A signed-in device** (a page's cookie, or a paired program's token sent as that cookie),
   for everything except `/login`, `/login.js`, `/style.css`, the `/next/` redirects,
   `/favicon.ico`, `POST /api/pair`, and the room's `/join/{code}`, `/join.js` and
   `POST /api/join`: otherwise `401` (or `303` to `/login` for `/`).
3. **Origin** must be `https://` + that Host on `POST /api/login`, `POST /api/logout`,
   `POST /api/join`, `POST /api/media/upload` and the WebSocket upgrade; otherwise `403`. `POST /api/pair` also takes none, as a program sends
   it, but refuses any other (it carries no cookie to misuse, only a code). Sign-in and pairing
   also need `Content-Type: application/json` (a plain form is `415`). Together with
   SameSite=Strict, no other site's page can use a signed-in browser.
4. **No file paths.** Nothing is served from a path in a request: the pages are compiled into
   the app, and pictures are found by a slide's id. Unknown paths are `404`.
5. **Headers on every answer:**
   `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; font-src 'self'; connect-src 'self' wss://HOST; base-uri 'none'; form-action 'self'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types 'none'`
   (so a page can't make a string into script or markup, even by a slip),
   `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`,
   `Cross-Origin-Opener-Policy` and `Cross-Origin-Resource-Policy: same-origin`, and
   `Cache-Control: no-store` unless a picture says otherwise.

**For the page:** scripts and styles must be files served by the app (no inline `<script>`,
no `onclick=` attributes, no `eval`); pictures may be from the app or `blob:` URLs. Every
word that comes from the app (song titles, slide words, names, notices) is somebody's typing:
put it in with `textContent`, never `innerHTML`.

## Endpoints

| Method and path | Signed in | What |
|---|---|---|
| `GET /` | yes (else 303 to /login) | The page |
| `GET /login`, `/login.js`, `/style.css` | no | The sign-in page, its script, the style sheet |
| `GET /app.js` | yes | The page's script |
| `GET /fonts/SoftPresenterSans-{Regular,Bold,Italic,BoldItalic}.woff2`, `/fonts/OFL.txt` | yes (else 401) | The slide face, SoftPresenter Sans, and its licence; these names only |
| `GET /next/`, `/next/app.js`, `/next/style.css`, `/next/fonts/…` (the same names as above) | no | `307` to the same file at `/` (the page used to be tried out under `/next/`; bookmarks still work). Any other name under `/next/` is `404`; the new address is never made from the request's text |
| `GET /favicon.ico` | no | 204 |
| `POST /api/login` | no | Sign in (above) |
| `POST /api/pair` | no | A program pairs with the code opened at the computer ([above](#post-apipair)) |
| `GET /join/{code}`, `/join.js` | no (signed in: 303 to /) | The room's join page and its script; they spend nothing ([above](#rooms-the-qr-join-and-the-room-role)) |
| `POST /api/join` | no | A phone joins the room with the code drawn at the computer ([above](#rooms-the-qr-join-and-the-room-role)) |
| `POST /api/logout` | yes | Forget this device |
| `GET /api/ws` | yes | The WebSocket (Origin checked) |
| `POST /api/media/upload` | yes (Control or Room) | A picture or video into the media bin ([below](#pictures-and-videos-from-a-page)) |
| `GET /thumb/{slide}/{version}/{look}.jpg` | yes | A slide's picture ([below](#slide-pictures)) |

The page's files are in `crates/sp-app/src/remote/page/` (`index.html`, `app.js`, `style.css`,
`fonts/`, and the sign-in page `login.html` with `login.js`), compiled in and served from a fixed
table of exact names (`page_file` in `server.rs`); nothing is looked up by a path from a
request. Every file carries an `ETag` from its bytes and `Cache-Control: no-cache`, so a browser
asks once whether it changed (304), and fetches the fonts once. The page names its script and
style by relative address, and its fonts from the style sheet by `fonts/…`. The sign-in
page's script posts to `/api/login` as above (the Sign In button stays disabled until the script
runs), and its form is `method="post"`, so a Return pressed early can't send the password in the
address. The sign-in page and the style sheet are open to anyone; the page, its script and the
fonts are for a signed-in device only.

**The language, before anything else comes.** The app writes the language its words are in
(`en`, `es`, `ru` or `uk`, as [`app.language`](#the-apps-language)) into four files as it sends
them: `<html lang="en"` becomes `<html lang="es"` in `index.html` and `login.html`, and a line
`window.SP_LANGUAGE = "es";` goes into `app.js` right after `window.SP_REMOTE = true;` and into
`login.js` right after its `"use strict";` (so the sign-in page can speak the language before
anyone signs in, and the page before its first snapshot). A bundle must keep those marks: a test
fails if one goes. Nothing else in the files changes, and each language has its own `ETag`, so a
browser that has the English page fetches the Spanish one afresh. After the first snapshot,
follow `app.language`, which changes while the page is open.

## The WebSocket

One socket per page: `wss://HOST/api/ws`, opened with the cookie and the page's Origin (a
browser does both by itself). Messages are JSON text, except the live preview's binary
pictures. The page sends at most 64 KB a message.

### hello

The first thing to send, within 10 seconds:

    {"type": "hello", "preview": true, "resume": {"epoch": "Hk3…", "version": 41}}

`preview` (optional) starts the live preview; `resume` (optional) is the epoch and version the
page last had. The answer is a snapshot, or (resuming) a change with exactly what was missed.

### snapshot

    {"type": "snapshot", "epoch": "Hk3…", "version": 41, "now": 1795370000123,
     "you": {"client": 3, "device": "Safari on an iPad", "role": "control", "room": "Youth Room"},
     "parts": {"app": {…}, "live": {…}, "playlist": {…}, "playlists": […], "library": {…}, "bin": {…},
               "inputs": {…}, "media": {…}, "audio": {…}, "timers": […], "messages": […], "props": […],
               "macros": […], "screens": {…}, "notices": […], "versions": {…}}}

`now` is the server's clock in milliseconds since 1970 when it was sent ([times](#times)).
`you` is who this page is ([roles](#roles-and-who-you-are)). Its `room` is the room's name as
the room's screen shows it (`sp settings set room_name=…`, or the computer's name until one is
set): a room phone's page shows whose screens it runs.

### Changes and versions

    {"type": "change", "version": 42, "now": 1795370000456, "parts": {"live": {…}}}

Each change carries **whole parts** (replace the part, don't merge into it), only the parts
that changed, and the version they changed at. Versions go up by one per change, counting from
1 each time Remote Control is switched on, under a new **epoch** (a random word). Changes are
coalesced: about twenty a second at most, and one more for each command, and none while
nothing changes. A command's change (the page's own, or one sent at the computer with `sp`) is
sent as soon as the command has been carried out, whatever was sent just before it, and it and
the command's reply may come in either order. Its seldom-changing parts (`playlists`,
`library`, `versions`, and `bin` unless the command put the bin in another order or took an
item out of it) go when they are next due, with a later change. What a key or a click at the
computer, a clock, or what follows from a command changes goes once the app has done what it
was doing, which takes a second or more on a computer that is slow to draw its window. The
state is taken from what the app already keeps, never by looking at its window.

**When the app's language changes** (Settings › Language, the setup's first step,
`sp settings set language=es` at the computer, or the computer's language answering while the
setting follows it; a page can't change it: `settings set language=…` from a page is refused),
one change carries `app` with the new language **and every part whose words changed with
it**: each part with a [built-in name](#built-in-names) (`live`, `playlist`, `playlists` today)
and the `playlist` part's item `text`s, all under one version. Apply the whole change before
drawing, and switch the page's own words by `app.language` at the same time, so the page never
shows two languages at once. A part whose words are the same in both languages (no label in
either) isn't sent: what the page has is already right. Notices keep the words they were said in.

### Reconnecting

Reconnect with `resume` set to the epoch and the last version applied:

- same epoch, version not ahead: a `change` with every part that changed since (possibly
  `"parts": {}` when nothing did), with the current version;
- another epoch (the app restarted, or Remote Control was switched off and on) or a version
  ahead of the server's: a fresh `snapshot`.

Reconnect after a growing pause (half a second, doubling, up to eight seconds), except after the
close codes that say not to.

### Commands and replies

    {"type": "command", "id": 7, "args": ["next", "--aim", "3", "--rev", "9f1c…"]}

`args` are the words typed after `sp` ([cli.md](cli.md) lists every command, its words and its
reply), at most 64 of them; `id` is a number or a word of at most 64 characters, echoed in the
reply:

    {"type": "reply", "id": 7, "reply": {"ok": true, "text": "On screen: River Song, slide 1 of 6 (Verse 1).", "data": …}}

`reply` is the reply `sp --json` gets, byte for byte, but for two things: any absolute path in it
(a picture's file, a folder) is cut to its file name, so the computer's folders and the user's
name in them stay on the computer (the state is sent the same way); and its words are in the
app's language where the app has them in it, where `sp` always gets English
([below](#the-apps-language)). It is carried out on the
app's main thread by the same handler as `sp` and the window's own buttons. `ok: false` is a **refusal**; `text` is the
app's own words for why (show it as the cue chip), such as "River Song has 6 slides; there is no
slide 9.". Next or Previous at an end is not a refusal: `ok: true`, with `data` `{"at_end": true}`,
and the window shows nothing for it, so a page shouldn't either. Every command gets exactly one reply, within 15
seconds ("SoftPresenter did not answer in time." otherwise).

Refused before they reach the app, with words saying so (read as the app would read them:
`song --library NAME import FILE` is an import):

- commands that reach the **computer's files or folders**: `song import`, `song export`,
  `media add`, `audio add`, `media-playlist follow FOLDER`, `bible install FILE` (a Bible
  `bibles` offers, by name, is fine), and `song new`, `song text`, `prop new` with more than one
  word after them (send the title as **one** word, spaces and all: `["song", "new", "Morning
  Hymn"]`, never read as a file); the app refuses them again where each would open a file;
- **keys, sign-ins and links**: `voxlive connect|disconnect`, `canva connect|import|disconnect`,
  `canva presentation`;
- **downloads and removals of the song catalog**: `catalog download|check|remove|sizes` (each
  fetches from the internet or takes songs off the computer); `catalog search`, `list`, `add`,
  `newer`, `use-newer` and `keep-mine` are open;
- the **menu bar**: `menu ITEM` (`menu` alone lists it);
- **an NDI source on a slide** can't be added from a page: there is no command for it (a
  box already on a slide is drawn in the slide's pictures as the screens draw it; `slide SONG N
  --json` lists it with `"kind": "ndi"`, `source`, `scaling`, `quality` and `sound`);
- **a web page on a slide** (`slide web … URL`): a page runs its own scripts in the computer's
  web view, on the screens, so it is put up at the computer; `slide web SONG N off` is open;
- **NDI**: `screen add … on ndi NAME`, `screen set … output=ndi:…` (NDI sends to anyone on the
  network who asks, with no password);
- `song reload` without a song (reads every song again), and `status --wait`;
- **Remote Control itself**: `remote …`; **TimelyChurch**: `timelychurch …`; **Check for
  Updates**: `update …` (it asks the internet from the computer);
- **AirPlay**: `mirror …`, and the answer to "may this device show its screen?"
  (`notices answer N mirror:allow|mirror:deny`): a device is let onto the screens at the computer;
- **the app's language**: `settings set language=…`;
- anything the server doesn't know: a command, **or a sub-command** of `voxlive`, `canva`,
  `settings`, `screen`, `song`, `catalog` or `media`, added to the app later is closed to pages until it is
  looked at and listed (`crates/sp-app/src/remote/policy.rs`).

And to keep the app responsive: every message a page sends counts, whatever it is: twenty a
second (forty in a burst) from one page, past which a command is refused with its id and
anything else is not answered; at most four commands from a page waiting for the app at once;
forty commands a second (eighty in a burst) from every page together; a device connects at most
twelve pages a minute (ten at once).

A message the server can't read gets `{"type": "error", "text": "…"}` (in the app's language:
`"Eso no es JSON."`).

### The live preview

With `"preview": true` in the hello (or `{"type": "preview", "on": true}` later; `false` stops
it), the page is sent what the audience sees as **binary messages**: one byte saying what it is,
then the picture. Byte `1` is the live preview: a 640 × 360 JPEG. It is the picture the
operator's own Program preview shows of the audience screens, read back on the server's own
thread, so it costs the screens nothing. It stays the audience's while the operator's preview
looks at the stage, and while the audience screens are switched off it is what they would
show (a video plays on in it). It is sent when it changes, at most ten a second (a playing
video, a fade), only the newest (a slow page skips pictures rather than falling behind), and
nothing while nobody watches.

    socket.binaryType = "blob";
    // on a Blob message: first byte 1 → URL.createObjectURL(blob.slice(1, blob.size, "image/jpeg"))

### Heartbeats

Every 15 seconds the server sends a WebSocket ping and `{"type": "beat", "now": …}` (use `now`
to keep the clock offset fresh, and to notice a dead connection: no beat for 30 seconds, close
and reconnect). The server closes a page it has heard nothing from (no message, no pong; a
browser answers pings by itself) for 45 seconds.

### Close codes

| Code | Why | The page should |
|---|---|---|
| 4401 | Signed out: the device was forgotten, or the password changed | go to `/login` (a paired program: say it must be paired again; the room phone: say it isn't running the room any more, or that it left, if it just asked to) |
| 4000 | Disconnected at the computer (Settings › Phone remote › Disconnect) | stay disconnected until the person asks to connect again |
| 1001 | Remote Control was switched off | reconnect with the usual pauses |
| 4008 | Too slow to take what it was sent, silent too long, or no hello in time | reconnect and resume |
| 1013 | Too many pages connected | try again later |
| 4409 | Another phone joined the room: this room phone is forgotten | say so, and offer nothing to reconnect; the person scans the room's code to join again |
| 4410 | The room was let go at the computer (`sp remote room release`): this room phone is forgotten | say so, and offer nothing to reconnect; the room's code is on its screen again |

## The state, part by part

Each part is what the app already keeps, mostly the same JSON `sp` gives for the matching
command. Numbers are counted from 1, as `sp` counts them.

**`app`** — the app itself: the language its words are in, and how that language writes numbers
and quotation marks (its `locales/<language>/format.json`):

    {"app": {"language": "es",
             "format": {"decimal": ",", "group": ".", "group_from": 5, "quote_open": "“", "quote_close": "”"}}}

`language` is `en`, `es`, `ru` or `uk`: the one chosen in Settings › Language, or, with
the setting on Automatic, the computer's (English when the computer's isn't one of these); never
`auto`. `group_from` is how many figures a whole number needs before it is grouped (Spanish writes
1234 but 13.613; English 1,234). It is sent again, in the same change as every part whose words
change with it, whenever the language changes ([above](#changes-and-versions)).

**`live`** — what is on screen, and the switches beside it: `sp status --json`'s `data` less what
ticks (`timers`, `audio`, `token`), plus:

    {"live": {"song": "River Song", "slide": 2, "slides": 6, "words": "…", "kind": "song|passage|voxlive|catalog",
              "id": "<song id>", "number": 4, "playlist": "Sunday", "item": 3},
     "next_slide": 3, "media": "Waves.mp4", "message": "Welcome", "props": ["Logo"],
     "audience_on": true, "stage_on": true, "selected_song": "…", "announcements": "…",
     "media_playlist": "…", "playlist": {"name": "Sunday", "item": 3, "item_last_opened": "…", "listed": true},
     "continuous": false, "identify": false, "main_theme": "Built-in",
     "main_theme_built_in": true, "main_theme_label": "Incluido",
     "version": {"name": "Offering", "kept": false, "waiting": false},
     "build": 0, "slide_id": "<uuid>", "thumb": "/thumb/<uuid>/usual/<look>.jpg",
     "live_item": 3, "advance_at": 1795370004000,
     "layers": {"slides": true, "media": true, "props": true, "messages": true, "audio": false, "announcements": false},
     "test_pattern": "ColorBars", "stage_message": {"text": "…", "on": false}, "captions": false,
     "version_id": "<uuid>"}

`live.item`/`live.playlist` say which item of the playlist in front it was opened from (as the
window would), `live_item` which item the slide on screen is from (also when a page started it
with `--aim`; of a song or passage the playlist has twice, the copy it went on screen from, as
the window marks it; null with no slide on screen). `build` is the click build step; `advance_at` when the slide goes on by itself (null
if it doesn't, has already, or its Go to Next was cancelled under a main computer's picture at a Room box); `captions` whether VoxLive's captions are on screen; `version_id` the theme
version the screens draw in. A Bible passage on screen is `kind: "passage"`, and a song of the
song catalog shown from the find box and not in the library `kind: "catalog"` (with no `id` or
`number`), each with its title in `song`. `main_theme` is the main theme's name as kept; the
built-in theme under the name the app gave it has `main_theme_built_in: true` and, when the
window calls it otherwise, `main_theme_label` ([built-in names](#built-in-names)).
`live.playlist` (the playlist in front) carries the same `name`, `built_in` and `label` as the
`playlist` part.

**`playlist`** — the playlist in front: `{"name", "number", "rev", "live_item", "items": […]}`
(and `built_in`, `label` for the untouched first playlist: [built-in names](#built-in-names)),
the items as `sp playlist --json` lists them. Each has `item` (its place in the playlist: the
number `--aim` takes), `uid` (the item's own id, [below](#the-pages-own-state-open-item-picks-cue)), `title`, `text` (as `sp` shows it), `kind`
(`song|passage|header|media|media_playlist|placeholder`) and `missing`; a song adds its `id` and
`number` (its place in the library, not the playlist), a picture or video its `media_type` and
`number` (in the media bin). For example:

    {"item": 1, "uid": "6148368d-7262-44cb-9cbf-389667f98e5b", "kind": "header", "title": "Worship", "text": "— Worship —", "missing": false}
    {"item": 2, "uid": "032fb9a3-4bc7-4f35-9cc6-23ca08c68153", "kind": "song", "id": "58a9…", "number": 2, "title": "Test One", "text": "Test One", "missing": false}
    {"item": 4, "uid": "9f75b90a-22d8-4c2a-907d-cab4589f9399", "kind": "media", "media_type": "picture", "number": 2, "title": "pic001.png", "text": "pic001.png (picture)", "missing": false}

`text` is in the app's language (`"pic001.png (imagen)"`, `"Sermón (hueco)"`, `"Bars.mp4
(falta la imagen o el vídeo)"`), here and in the reply to `["playlist", "NAME"]`, and sent again
when the language changes; `sp` has it in English. `title` is the item's own name, and `kind`
and `media_type` are words for the page to read, never translated.

`uid` belongs to the item in the playlist, not to the song or picture it shows (the same song in
two playlists is two items, and a song's `id` is its own). It stays with the item when the items
are moved about, when the playlist is saved and read again and when the app is opened again; an
item put in, or one that is taken out and put back, has a new one. An item changed in place (a
header renamed, a theme version set) keeps its uid. Two identical items (two headers of one
name) are told apart by their order only.

`rev` changes whenever the items do; send it with `--aim` ([below](#the-pages-own-state-open-item-picks-cue)).

**`playlists`** — `[{"number", "name", "items", "rev", "order_rev", "front"}]` (and `built_in`, `label` for the
untouched first playlist). A playlist's items come on demand with `["playlist", "NAME"]`.
When using a number, send the list's `order_rev` as in `["playlist", "2", "--rev", REV]` or
`["playlist", "open", "2", "--rev", REV]`. This refuses requests made with an old playlist order.
With that revision, `playlist open` reads a number as a one-based place.
With editing allowed, `["playlist", "move", "2", "1", "--rev", REV]` moves the whole playlist and
`["library", "move", "Hymns", "up"]` moves a library. Places start at 1, and either takes `up` or `down`.

**`library`** — `{"songs": 214, "rev": "…", "libraries": […]}`. The songs come on demand:
`["songs"]` (all; fetch again when `rev` changes; each `{"number": 2, "title": "Harbour Lights", "id": "829a…", "changed_outside": false}`, where `id` is the song's stable id), `["library", "NAME"]`,
`["search", "WORDS"]`. A song's slides: `["slides", "<song id>"]` (`go` and `slide` take the id too); a playlist item's:
`["slides", "item", "3"]` (each slide with `id` and `thumb`).

**`bin`** — the media bin: `{"items": [{"number", "id", "name", "kind": "picture|video", "fit",
"loop", "poster": "/thumb/<id>/usual/<look>.jpg", "input": null, "sent": false}], "playlists": [{"id", "name", "items":
["<item id>"], "seconds", "off": ["<item id>"], "times": {"<item id>": 5}}], "by_id": true}`.
A media playlist's `items` array contains its bin item IDs in playlist order, including
switched-off items. An empty playlist has `items: []`. Its `seconds` is how
long it shows each picture when it plays, `off` the items switched off in it (passed over when
it plays, and still in it), and `times` the pictures and videos with a time of their own (a video's is the most it is shown:
the playlist goes on at the video's end if that comes first; a video not in `times` plays to its
end) (`sp media-playlist items|off|on|seconds|item-seconds` read and change them).
`by_id` says that the commands which name a bin item (`media show`, `media delete`, `media move`,
`media set` and the others) take the item's `id` in place of its number or name. A page should
send the `id` when `by_id` is there: an item's `number` changes whenever the bin is put in
another order, and a page's list can be a moment behind, so a number could name another picture
by the time it arrives. An app without `by_id` (an older one) takes only the number or the name.
An id of an item no longer in the bin is refused. The part is sent at once when the bin's order
changes or an item leaves it.
A video input in the bin (an NDI source, or a camera or capture card on the computer) has
`"poster": null` and `"input": {"id", "name", "computer"}`: `id` is the input's id as `inputs`
gives it, `name` its own name without the computer's, `computer` the computer it comes from
(`""` for one on this computer). No picture of an input is sent.
`sent` is `true` for a picture or video sent from a page ([below](#pictures-and-videos-from-a-page)),
whose file is deleted with its item: a page says so before `media delete`.

**`inputs`** — the video inputs on the network that a page may add to the bin:
`{"ndi": "found|looking|none|failed", "sources": [{"id": "in0f3a…", "source": "STREAM-PC (Camera 1)",
"name": "Camera 1", "computer": "STREAM-PC"}]}`. Only NDI sources on the network are listed; a
camera or capture card on the computer is added at the computer. `ndi` is `none` when NDI isn't
installed, `failed` when its finder couldn't start, `looking` for the first seconds of a search
(the list may still grow), `found` after. The computer looks for sources while a page has asked
in the last 15 seconds (`["media", "input", "sources"]`, which also answers with the list in its
`data`), and while a page is connected and the bin has an NDI input in it, so a page's list and
its tiles stay current. Add one with `["media", "input", "add", "<id>"]` (or its full or short
name): the reply's `data` is `{"id", "number", "name", "source"}` of the new bin item. Names
only: a source's name never becomes a path, and no picture of it is sent.

**`media`** — what plays on the media layer:

    {"showing": {"id", "name"},
     "video": {"name", "playing", "loop", "mute", "duration_ms", "started_at", "position_ms",
               "end_action", "starts_at", "ends_at", "volume"},
     "media_playlist": {"id", "name", "step", "since", "advance_at"},
     "announcements": {"words", "step", "item", "since", "on_slide_screens"}}

`advance_at` is the app's time in Unix milliseconds when the playing media playlist expects
to advance. It is null while the current item has no countdown.

The video reports its playable range in seconds as `starts_at` and `ends_at`, and as `volume`
the level (0–100) every video plays at (Settings › Sound, VOLUME under the preview). `end_action` is `stop`, `clear`, `loop` or `next`. It is null
while a media playlist runs the video. `ends_at` can be null while the file opens.

**`audio`** — `{"track", "track_id", "playing", "paused", "length_ms", "started_at",
"position_ms", "volume" (0–100), "mute", "shuffle", "through", "loop", "crossfade" (seconds)}`.
`loop` is the Audio tab's Loop: after the last track the first plays again (with `through`
false, the track playing plays again). `audio loop on|off` and `audio seek TIME` are open to
the page like the rest of `audio`.

**`timers`** — `[{"id", "name", "kind", "words", "description", "overrun", "running",
"counted_ms", "started_at", "held_seconds", "local_offset_seconds"}]`.
`kind` is one of `{"type": "countdown", "seconds": 300}`, `{"type": "countdown_to", "hour": 10,
"minute": 30, "second": 0}` (a time of day, the computer's), `{"type": "elapsed", "start": 0,
"end": 600}` (`end` null for none); `words` is how `sp timers` says it ("counts down from 5:00").
A countdown to a time of day also has a localised `description` with the target in the
computer's 12- or 24-hour format.

**`messages`**, **`props`**, **`macros`** — as `sp messages|props|macros --json` give them
(which is on screen included). Each message has a Boolean `quick` field. It is `true` for the
message used by the typing field and `message show --text` and `false` for saved messages.

**`screens`** — `{"screens": [ … as sp screens --json (each with `"kind": "audience|stage"`), each with "tone": "good|trouble" ],
"audience_on", "stage_on", "identify"}`. `doing` is the screen's status in words.

**`notices`** — the list under the app's status button, as the app keeps it (`notices.rs`):
`[{"id", "kind": "info|trouble|ask", "text", "time" (seconds since 1970), "seen", "actions":
[{"id", "label"}]}]`, questions first, then newest first. `text` and each action's `label` are
the window's own words, in the language the app spoke when it said them (a notice said in
Spanish stays in Spanish, in the window too, after a switch to English). A page's own button mirrors it with
the same commands as `sp`: `["notices", "answer", "ID", "ACTION_ID"]` answers a question with one
of its own actions (`outside:reload`, `outside:keep`; any other is refused), `["notices",
"seen"]` marks every entry seen (as closing the list does), `["notices", "clear"]` is Clear All
(a question stays until answered). Entries about security (a new certificate key, wrong
passwords or pairing codes tried several times in the hour) are the page's to read but not to dismiss: from a
page, `seen` leaves them unseen and `clear` keeps them until the operator has seen them in the
app (closing the list there marks them seen).

**`versions`** — `{"versions": [{"id", "name"}], "on": {"id", "keep", "waiting"}}`.

## Built-in names

Some names are the app's, not the church's: the built-in theme ("Built-in"), and the first
playlist of a first start while nothing has changed it ("Service"). Their files keep the English,
and the window shows them in its language ("Incluido", "Culto"). Wherever such a name reaches the
page it comes with two more fields:

- `built_in: true` while it is the app's name. The first playlist is the app's only while it is
  the one playlist, empty and unchanged: making a second playlist, giving it an item, renaming it
  or writing it to its file makes it the church's for good, with neither field. A renamed theme
  is the church's too;
- `label`: the name as the window shows it now, **only when that differs** from the name (so
  never in English).

The name itself stays in `name` (the English the app gave it). **Show `label` when there is one,
else `name`.** Today's places:

    "live":      {"main_theme": "Built-in", "main_theme_built_in": true, "main_theme_label": "Incluido",
                  "playlist": {"name": "Service", "built_in": true, "label": "Culto", "item": null, …}, …}
    "playlist":  {"name": "Service", "built_in": true, "label": "Culto", "number": 1, "items": [], …}
    "playlists": [{"number": 1, "name": "Service", "built_in": true, "label": "Culto", "items": 0, "front": true, …}]

`main_theme` is a string, so its pair are siblings (`main_theme_built_in`, `main_theme_label`).
The untouched first playlist has no items, so nothing on screen comes from it (`live.live.playlist`
never names it). No template's or box role's name is in the state yet; when one comes (step 2),
it gets the same pair beside its `id`. Names made in a language and saved ("Arreglo 2",
"Mensaje rápido", "Texto 3") are the church's from then on and come as they are.

**In commands, name a built-in playlist by its `number`** (`["playlist", "open", "1"]`): the
app's name for it while the window speaks Spanish is "Culto", so `["playlist", "open",
"Service"]` is refused. A number always works for a playlist.

## The app's language

The page has its own words in its own tables; the app tells it which language to use (`app`, and
`window.SP_LANGUAGE` in the page's script before the first snapshot) and sends what it says
itself in that language, as the window says it:

- the sign-in answers (`401`, `429`, `503`);
- refusals (`ok: false`) the app has words for: those the policy gives (what is done at the
  computer: "Elegir en la barra de menús se hace en el ordenador, no desde la página remota.",
  a command closed to pages), the server's own (too many commands, busy, no answer in time, a
  device signed out), a playlist changed since it was looked at, an item no longer there, a slide
  that isn't there ("River Song tiene 6 diapositivas; no hay diapositiva 9."). Other refusals that
  only the command line words (most usage lines, "No item called …") are still in English;
  show `text` whatever language it is in;
- `{"type": "error"}` texts;
- the notices and their answers' labels (as the window said them);
- a playlist item's `text`, in the `playlist` part and in `["playlist", NAME]` replies.

What stays as it is: names and words the church typed (songs, slides, playlists, headers),
words for the page to read (`kind`, `media_type`, `test_pattern`, `tone`, ids), and an
`ok: true` reply's `text`, which is as the command made it. `sp` and the log are always in
English. A page can't change the app's language: `["settings", "set", "language=…"]` is refused.

## Times

Nothing that ticks is sent. Times are **milliseconds since 1970 on the server's clock**, and
every snapshot, change and beat carries the server's `now`. Keep
`offset = server_now - Date.now()` (fresh at each message) and compute:

- a **running timer**: `counted = counted_ms + (Date.now() + offset - started_at)`; then a
  countdown shows `seconds*1000 - counted` (below 0 only with `overrun`), a count up
  `start*1000 + counted` (stopping at `end`). A stopped timer has `started_at: null` and
  calculates its value using only `counted_ms`;
- a **countdown to a time of day** shows the target minus the app's local seconds since
  midnight while running (below zero only with `overrun`). Add `local_offset_seconds` to the
  server time in whole seconds and take it modulo 86,400 to get local seconds since midnight.
  While stopped, show the signed `held_seconds` sampled by the app at Stop or Reset;
- a **playing video or track**: position `= Date.now() + offset - started_at`; paused, it is
  `position_ms` (and `started_at` is null);
- the slide going on by itself at `advance_at`; a media playlist's step began at `since`.

A seek or a pause sends a new `started_at` or `position_ms`; while it plays on, nothing is
sent.

## The page's own state: open item, picks, cue

The open item, picks, the cue (the slide picked for Enter), find, the chooser and scrolling
are **the page's own**, per operator; the app holds only what is on screen. So commands that
act "on the open item" are told which item:

- `["next", "--aim", "3", "--rev", REV]`, `["previous", "--aim", "3", "--rev", REV]`: Next or
  Previous as if item 3 of the playlist in front were open and nothing picked (Continuous
  followed as the window follows it). An item it starts goes on screen (it becomes
  `live_item`) without becoming the window's open item.
- `["go", "--aim", "3", "2", "--rev", REV]`: slide 2 of item 3 on screen (its first slide
  without the number; a picture, video or media playlist with `1` or nothing). **Enter** is a
  `go` to the page's cue.
- `["next", "--aim", "<uid>"]`, `["go", "--aim", "<uid>", "2"]`: the item named by its `uid` (the
  `uid` of the `playlist` part's item) in place of its number. It is found wherever it has been
  moved to, so `--rev` isn't needed (and is ignored); if the item is no longer in the playlist in
  front the command is refused: "That item is no longer in Sunday; look again and try once more."
- `["go", "<song id>", "2"]`: a song's slide from the library.

`first`, `last`, `group NAME` and `hotkey KEY` still act on the song the window shows; from a
page use `go --aim ITEM SLIDE` (or `go SONG SLIDE`), and `group NAME in SONG`.

The window's open item, picks and chosen song stay as they are. A numeric aim with `--rev`
is a one-based place in the playlist in front. Use its `rev` from the `playlist` part. If the
playlist changed since the page saw it, the command is refused ("Sunday has changed since it
was last looked at; look again and try once more."). To run from another playlist, put it in
front first (`["playlist", "open", "NAME"]`, which the window shows too).

## Words styled inside a box

The snapshot carries each slide's words, not its objects; a page that wants a text object's
looks asks with `["slide", SONG, N, "--json"]`, and the reply's objects carry the box's own look
and, for a text object with styled words, `spans`:

    {"kind": "text", "text": "Eph 5:25 Husbands, love your wives", "spans":
      [{"start": 0, "end": 8, "weight": 700, "italic": false}, {"start": 9, "end": 17, "fill": {"r": 192, "g": 0, "b": 0, "a": 255}}]}

**Offsets count characters** (Unicode scalar values, from 0, `end` not included), not UTF-8
bytes and not UTF-16 units: in JavaScript, `Array.from(text)` makes the matching index, and a
letter with a separate combining mark is two steps. A span sets only what differs from the
box (`font_family`, `size` in slide units, `weight`, `italic`, `underline`, `strike`, `fill`);
a word's look is the theme's, then the box's own, then the span's. Spans are sorted, apart,
inside the text and at most 512; `slides` marks a slide that has some with `styled_words`
(each text object's number and spans). `["slide", "style", SONG, N, OBJECT, "weight=bold",
"--chars", "0-8"]` styles words (see [cli.md](cli.md)).

## Slide pictures

    GET /thumb/{slide id}/{version id | usual}/{look}.jpg

Every slide in `slides` replies and the `live` part comes with its `thumb` address; media bin
items come with a `poster`. The picture (480 × 270 JPEG) is drawn when first asked for, by the
same painter as the operator window's thumbnails (the slide's own theme, its media behind it,
in a theme version when the address names one: an item set to a version draws its tiles in
it), and kept. `look` is a hash of everything that makes the picture what it is (the slide's
objects, its theme, the version, the media behind it): when any of it changes, the slide's
`thumb` address changes, so a page fetches the new picture and keeps the old address's for good.

- An address whose look is current: `Cache-Control: private, max-age=31536000, immutable`, an
  `ETag`, and `304` to `If-None-Match`.
- An address whose look isn't the current one (an old look, or one made up) draws nothing: the
  app compares first, and answers `307` to the address with the current look (`no-store`). So
  only the look a slide really has can make the app draw, and a stored picture is never served
  under another look.
- `404` for a slide that isn't there (a Bible passage only listed, not opened, has no pictures
  yet; see step 2), and for a media bin item whose picture hasn't been read yet (the `bin` part
  gives it a new `poster` address once it has); `503` when the app is busy (try again).

## Roles, and who you are

The snapshot's `you` says this page's client number, its device's name and its **role**, which
is its device's: `control` (everything above) for a page signed in with the password, and for a
program paired with editing allowed; `buttons` for a program paired to run the show only
([what Buttons may send](#what-buttons-may-send)); `room` for the room phone ([what Room may
send](#what-room-may-send)). The server refuses what a role doesn't allow
before the app sees it, and the app asks again before carrying it out
(`crates/sp-app/src/remote/policy.rs`), so a view-only role (step 2) is one more arm there.
Settings › Phone remote lists the pages connected (device, address, since), with Disconnect.

## Limits

| What | Limit |
|---|---|
| Connections | 64 at once; 16 from one address |
| TLS handshake | 10 s |
| Request headers | 10 s, 16 KB, 64 headers; HTTP/1.1 only |
| A connection (not a WebSocket) | 2 minutes (one a picture or video is being sent on: 4 hours, and it closes when the file is in) |
| Sign-in and pairing body | 4 KB |
| Pages (WebSockets) | 16 at once; 4 from one device |
| A message from a page | 64 KB (more closes the socket) |
| Messages from a page (any kind) | 20 a second, 40 in a burst; past that a command is refused with its id, and every other message is left unanswered |
| Commands | 4 waiting per page; 40 a second (80 in a burst) from all pages together; 15 s for an answer |
| Connecting | 12 pages a minute per device (10 at once) |
| Hello | within 10 s |
| Silence | 45 s, then closed |
| Writing to a slow page | 10 s, then closed (it reconnects and catches up) |
| Slide pictures | 2 drawn at once (more wait up to 10 s); 24 MB and 4,096 pictures kept; a version no theme has is drawn as the usual look |
| Live preview | 10 a second at most, newest only |
| Pairing | one open at a time; its code works once, for 2 minutes; five wrong codes close it |
| Room | one code at a time; it works once, only while nothing is on the audience screens; one room phone, the last to join |
| Pictures and videos sent | One at a time from a device, two at once in all; any size, but refused when it would leave less than 2 GB free on the disk (or the free space can't be read); 30 s without a byte, then dropped; 4 hours in all |
| Devices remembered | 50, pages, programs and the room phone together; one not seen for 180 days (the room phone: 12 hours) is let in no more, and is forgotten (with its pages closed) when Remote Control is switched on, when anyone signs in and every ten minutes |

## Pictures and videos from a page

`POST /api/media/upload` puts one picture or video in the media bin, as a file dropped on the
window does. Any computer with Remote Control on takes them, a room's box as any other; only a
page signed in with the password (Control) or the room's phone (Room) may send one. While a
main computer is in control of a room's box, its phone and any program paired with it only watch, so their files are refused
(`423`) before any of it is kept, and asked again once a file has come; once the main has gone
or let go, they are taken as before.

    POST /api/media/upload
    Origin: https://<host>
    Cookie: <the device's cookie>
    Content-Type: application/octet-stream
    X-SP-Name: Sunday%20sky.jpg
    Content-Length: 2483011

    <the file's bytes>

The body is the file as it is (no form), and `X-SP-Name` its name, percent-encoded (the page's
`encodeURIComponent`). Only the name's last part is kept, with hidden characters and leading
dots taken out; it is never a path. The name must end in a picture's or a video's ending
(`jpg jpeg png gif webp bmp heic heif avif tif tiff`, `mp4 m4v mov webm mkv`), and the file's
first bytes must be that kind: a PNG named `.jpg`, or a video named as a picture, is refused.
The file is written to a folder of the app's own in the data folder, then moved into
`Media/Uploads` in the library under a name not taken (`Sky 2.jpg` beside `Sky.jpg`; the same
bytes already there are the file there), then added to the bin. Only files sent from pages are
kept in `Media/Uploads`, so they are the bin's alone: `media delete` of one (from a page, the
window or `sp`) deletes its file too, unless another bin item still shows it. A file not
finished, refused or not added is taken away; what a stop leaves part way is taken away when
Remote Control next starts. There is no largest file: one of any size is taken while 2 GB stay
free on the disk, counting the files under way.

`POST /api/media/upload?check` with `X-SP-Size: <bytes>` and the file's first 64 bytes as the
body asks everything but the sending: a page asks first, so a file that would be refused is
refused before it is sent.

Answers, each `{"ok", "text"}` in the app's language, as a command's reply:

| Status | When |
|---|---|
| `200` | Added (`data`: `{"id", "name"}` of the bin item), in the bin already, or (`?check`) it would be taken |
| `401` | No device signed in, or it was forgotten while the file came |
| `403` | Another Origin, or a device that may not (Buttons) |
| `405` | Not a POST |
| `408` | 30 seconds without a byte |
| `409` | This device is sending a file already |
| `411` | No size, or an empty file |
| `415` | Not `application/octet-stream`, not a picture's or video's name, or not what its name says |
| `422` | The app couldn't add it (it is taken away) |
| `423` | The room's phone, or a program paired with the box, while the box's main computer is in control (asked again in the app once the file has come): "The main computer is in control of this room.", with `"main_in_control": true` in `data` |
| `429` | Two files are coming from other devices |
| `503` | No library folder on this computer |
| `507` | Less than 2 GB would be left free (or the free space can't be read), or it couldn't be written |

## The security model

Who is who: the operator at the computer (trusted with everything); a person on the network
with the password (trusted to run the show); a program paired at the computer, and anyone at
its buttons (trusted with its role: to run the show, or with editing allowed as a page signed
in is); the room phone, the last phone to open the room's address (trusted to run the
presentation and edit what is shown, but not with settings, deleting what is kept, or quitting); anyone else on the network; and web pages in any browser on the network (trusted with
nothing).

| Threat | How it is met |
|---|---|
| Someone on the network reads or changes the traffic, or steals a session | HTTPS only (rustls, TLS 1.2 and 1.3), with a certificate made on the computer; the operator checks its key's fingerprint once per device (the key is kept when the certificate is made again). The cookie is `Secure` |
| Guessing the password | argon2id (19 MiB, two passes), checked one at a time off the server's thread; per-address waits that grow, a 15-minute shutout, and a cap for everyone together; an address that must wait isn't checked at all. Settings asks for at least 10 characters (a password saved before that was asked for, if one signs a device in, is noted as too short: Settings and `sp remote` say so and ask for a new one); and past ten wrong passwords lately from everywhere, every sign-in waits (1 s, doubling every five more, up to 2 minutes) |
| The password or tokens leaking from the computer | The password is kept only as an argon2id hash with a random salt, tokens only as SHA-256, in `remote/settings.json` in a folder only the user may enter (0700, files 0600); neither is ever logged (the log has sign-ins by device and address, wrong passwords by address, and the commands pages sent). The data folder may be in Documents, which a Mac can sync: the hashes and the certificate's key go with it (see residual risks) |
| A stolen or old device | Forget (or a new password) revokes at once, closing its open pages |
| The password kept in a button panel's software (its settings, its exports) | Programs don't take it: they pair with a one-time code the operator opens at the computer (`sp remote pair`), and keep only a device token of their own, which Forget, Forget All or a new password revokes |
| Someone on the network answering in the computer's place, to catch a pairing code or a token | The program pins the key: the person confirms the key fingerprint the app says (pasted in, or compared), and on every connection, before sending anything, the program checks the server's key against it (and, once paired, against the one it kept), closing the connection on any other. Never "accept any certificate" |
| Someone on the network announcing a record in the computer's place ([finding the computer](#finding-the-computer)) | The record only lists the computer: a program still pins the key the person confirmed, never the record's `fp`. The app's own record carries nothing secret, and is announced only while Remote Control listens on the network, in a copy started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1` |
| Guessing a pairing code | Six random figures, open only once the operator opens it, for 2 minutes, once; five wrong codes from anywhere close it; wrong codes count with wrong passwords in the guard's waits, and an address that must wait isn't checked; a code opened before a new password or Forget All lets nobody in after |
| A paired program, or anyone at its buttons, doing more than run the show | The Buttons role: of what Control may send, only what reads or changes what is on the screens, what plays or whether something is shown, by an allowlist where anything new is closed (a macro it runs does the steps the operator gave it); the role is chosen at the computer, never by the program |
| The room's code seen by people it isn't for: on a livestream (a camera may show the QR code on the wall), in a photo | The QR code is the room's only secret, and it lets in only a device that can reach the computer: only local-network addresses are answered, so a viewer of the stream can't use it. It works once (a new code is drawn as a phone joins), only while nothing is on the audience screens, for one room phone, which runs the presentation but can't change settings, delete what is kept or quit the app. A link preview or a browser fetching ahead can't spend it: only the join page's own POST does |
| Guessing the room's code | About 40 random bits, with at most 10 wrong codes for each code drawn: the tenth from everywhere together draws a new code and refuses every room join for 30 s, and 10 a minute from one address refuse it for 5 minutes. Wrong codes also count with wrong passwords in the guard's waits, an address that must wait isn't checked, and the codes are compared in constant time; a code drawn before a new password or Forget All lets nobody in after |
| A room phone changing settings, deleting what is kept on the box, or quitting the app | The Room role: Control's refusal first, then a list of those shapes, refused by their words; a test gives every command open to Control a decision for Room, so a new one is looked at for Room too. The role is the room list's, never chosen by the phone. Not seen for 12 hours, it is let in no more |
| Another site's page using a signed-in browser (cross-site requests, cross-site WebSocket) | SameSite=Strict, HttpOnly cookie; `Origin` checked on the WebSocket and every POST; sign-in needs JSON |
| DNS rebinding | `Host` must be the address the connection came in on |
| Someone on the internet, if the computer is reachable from it (a forwarded port) | Only local-network addresses are answered |
| Reading or writing the computer's files through the page | No path from a request is ever served; commands that name files or folders are refused for pages by their words, and again where each would open a file, whatever words got there (a title or name is then all words; the disk is never looked at for a page); pictures are found by id. The one file a page writes is a picture or video it sends ([above](#pictures-and-videos-from-a-page)): only into the library's Media folder, under the last part of its name made safe and numbered when taken (never a path, never written over), its ending one of a short list and its first bytes that kind |
| Filling the computer's disk, or a file that isn't what it says, sent from a page | Only Control and Room may send; one at a time per device and two in all, of any size, refused when less than 2 GB would stay free (files under way counted) or the free space can't be read; a file cut short, refused or not added is taken away, and what a stop left part way when Remote Control starts again; deleting a file's item from the bin deletes the file. A file whose first bytes match its ending can still be a damaged one: it is read by the same readers as a file dropped on the window |
| Reaching the computer's own web services | Pages can't put web pages on slides; and no web page on a slide (a page's, or a song pack's) can redirect, post or frame its way to plain http on this computer, only one opened at such an address itself (a test's) |
| Sending the screens to anyone on the network | Pages can't turn on NDI output |
| The computer's folders and user name | Absolute paths in replies and state are cut to file names; VoxLive's key is shown to pages only as `vxk_…`, and its screens without their ids (`voxlive screens`: a screen's live display address may be made of its id); Canva's switch-off steps (which name home folder places) aren't sent |
| Somebody guessing at the password | Wrong passwords in the last hour, counted with wrong pairing codes, are shown in Settings, and from three on in the status line, in red |
| The log | Readable by the user only (it names devices and addresses) |
| Keys, sign-ins, the menu bar (Quit, Install Command Line Tool), Remote Control's own settings | Closed to pages |
| Script injection into the page | Strict CSP (no inline script, no eval), `textContent` only, no framing |
| Flooding the app or the server | The limits above; commands are carried out on the main thread one at a time as `sp`'s are, never blocking the screens' thread; pictures drawn a few per turn of the event loop; the preview read back on the server's own thread from the window's own textures |
| A page left open forever | Heartbeats, and closing after 45 s of silence |

**Needs checking at each church (for the owner):** "only the local network is answered" looks at
the address a connection comes from. A router that forwards a port to the computer with its own
address in place of the sender's (source NAT, "hairpin" forwarding), a reverse proxy in front of
it, or a VPN that hands out addresses in 100.64/10 (Tailscale does) makes devices outside look
local, and then only the password stands in their way. **Don't forward Remote Control's port on
the church's router**; reach it from outside, if ever, through a VPN the church controls.

Residual risks, known and accepted for step 1: someone on the network can hold connection
slots open (up to the limits above) and keep a new device from signing in for a while
(remembered devices already connected carry on); the cap on wrong passwords from everywhere
together means a flood of wrong ones holds up everyone's sign-in for that minute; the first
visit trusts the certificate on the operator's word (the key fingerprint check is theirs to do);
anyone with the password runs the show
(as anyone at the computer can), including deleting songs (to the Trash) and changing screens;
anyone on the network can close a pairing with five wrong codes (the operator opens another);
anyone who can reach a paired program's buttons, or its own settings page, has that program's
role;
anyone on the network who sees the room's code (on the wall, or on a livestream) and opens it
first while the screens are clear becomes the room phone, and the room phone before is closed
(the last to scan wins; the operator draws a new code with `sp remote room open`, or forgets the
phone with `sp remote room release`); the room phone is sent the whole snapshot (the playlists,
the library's song titles, what is on screen, notices), as any page is, and may type any words onto
the screens, show any picture or video in the media bin, and change songs and playlists (not
delete songs, media, Bibles, themes or libraries);
while Remote Control is on for the network, its announcement tells anyone on the network that
SoftPresenter runs on this computer, its name, the port and the key's fingerprint (none of it
secret: a connection shows the same), and the app's own responder reads the multicast DNS
packets anyone there sends;
the data folder (and so the password's hash, the device hashes and the certificate's key) may
be synced by the Mac with the rest of Documents.

## Step 2 (designed, not built yet)

Planned so the page can be written against them now. Each keeps the rules above (one socket,
`sp`'s commands, whole parts, versions, refusals in words).

**4b. More pictures, and a choice of preview.** The same `/thumb/{id}/…` route for a theme's
templates (`id` = template id), props, stage layouts (as the stage screen draws them) and every
media bin picture. A page may choose its live preview: `{"type": "preview", "on": true, "of":
"audience" | "screen:<id>" | "stage:<layout id>"}`; byte `1` stays the audience picture, byte `2`
is a chosen screen, byte `3` a stage layout.

**5. The Bible, on the server.** Commands, each with a JSON reply:
`["bible", "parse", "WORDS", "--language", "ru"]` (a reference in the language typed, with the
book named in it); `["bible", "chapter", "John 3", "--in", "KJV,RST"]` (a chapter's text for the
chosen translations, each verse under each translation's own numbering); `["bible", "books",
"--language", "uk"]` (book names by language); passage slides as pictures (a passage looked up
is kept in a slot so its slides have ids and `thumb`s); `["bible", "search", "WORDS"]` exists
today.

**6. Find.** `["find", "WORDS"]`: songs, slides (the line found) and verses, ranked, each with a
kind tag (`song`, `slide`, `verse`) and what to send to open it, as the window's find box ranks
them.

**7. More uploads.** Pictures and videos are built ([above](#pictures-and-videos-from-a-page)).
Still to come, the same way: songs, bundles, Bibles and sound, each through the same importer,
with the same limits, as a file dropped on the window (Bible files as the Bible importer reads
untrusted files).

**8. Undo for everything the page changes.** Every edit a page makes goes through the app's own
Undo, app-wide (`["undo"]`, `["redo"]`, with what was undone in the reply): playlist items,
songs and slides, renames, screens, settings, macro steps, and lastly the Edit page's objects.
An `undo` part gives `{"can": true, "what": "…"}` and the same for redo.

**9. Reliability, further.** A command may carry `"expect": VERSION`: refused if the state moved
on since (for edits more than for Next).

**10. Roles.** A `view` role (state, pictures and the preview; only commands that read), signed
in with a second password. Each device already keeps its role (`sp remote --json`'s
`devices[].role`), chosen for a program when its pairing is opened; choosing one in Settings is
still to come.

**11. Settings the page draws from.** A `settings` part: key mappings (the Mac's
no-function-key rule included), groups with their colours and keys, transitions, Continuous,
the colours of each kind, the operator's reading language, and the hardware lists (displays,
NDI receivers, DeckLink devices with the formats each can key).

## Wiring the prototype: a checklist

1. Its files are served from `crates/sp-app/src/remote/page/` (scripts and styles as files).
2. On load: open the socket; send `hello` with `preview` and the `resume` from the last
   snapshot or change (keep epoch and version in memory, or in `sessionStorage`).
3. Replace parts whole on `snapshot` and `change`; draw from them. Speak `app.language`
   (`window.SP_LANGUAGE` until the first snapshot), switching with the change that brings a new
   one, and show `label || name` for a name with `built_in`.
4. Keep the open item, picks and cue in the page; send `--aim ITEM --rev REV` with Next and
   Previous, and `go --aim ITEM SLIDE` for Enter and clicks.
5. Send every action as a command with an id; show `reply.text` (always the app's words) when
   `ok` is false.
6. Compute times from `started_at` and `now` (never poll for them).
7. Load songs and slides on demand (`songs`, `slides item N`), pictures from `thumb` addresses.
8. Handle close codes 4401 (sign in again) and 4000 (stay disconnected).
