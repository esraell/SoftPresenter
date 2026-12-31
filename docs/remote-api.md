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

A program that only reads (an overlay, a dashboard, a confidence screen) can skip the WebSocket:
pair it to read, then ask `GET /api/v1/now`, or follow `GET /api/v1/events` as Server-Sent Events
([reading the show from a program](#reading-the-show-from-a-program)).

- [Connecting](#connecting) ([this computer only](#this-computer-only),
  [finding the computer](#finding-the-computer)) ·
  [signing in](#signing-in-and-remembered-devices) ·
  [programs: pairing and the Buttons role](#programs-pairing-and-the-buttons-role) ·
  [the rules every request goes through](#the-rules-every-request-goes-through) ·
  [endpoints](#endpoints)
- [The WebSocket](#the-websocket): [hello](#hello), [snapshot](#snapshot),
  [changes and versions](#changes-and-versions), [reconnecting](#reconnecting),
  [choosing parts and events](#choosing-parts-and-events), [events](#events),
  [commands and replies](#commands-and-replies), [the live preview](#the-live-preview),
  [heartbeats](#heartbeats), [close codes](#close-codes)
- [Reading the show from a program](#reading-the-show-from-a-program): [the Read role](#the-read-role),
  [the state over HTTP](#the-state-over-http), [Server-Sent Events](#server-sent-events)
- [Overlay pages](#overlay-pages): [the pages](#the-pages-and-their-choices),
  [on this computer](#on-this-computer-the-listener), [from another computer](#from-another-computer-pairing-a-browser-source),
  [make your own](#make-your-own-overlay)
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

The code in the pane's first card is for a phone's camera. It holds the address as figures, with
the port, and nothing more: no path, no password, no pairing or room code. It opens the same page
as typing the address does, which asks for the password. There is none while Remote Control is
off, listens on this computer only, or the computer has no address on a network (one it gave
itself, 169.254/16, counts as none).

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

1. Open the address Settings shows (`https://church-mac.local:4316`), or scan its code with a
   phone (the same page, by figures: the browser's warning is then also about the name).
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

`GET /` without a signed-in device answers `303` to `/login`, the sign-in page. When the browser says
that a link on another site led there (`Sec-Fetch-Site: cross-site`), it kept the SameSite=Strict cookie
back, so the answer is a page that opens `/` anew at once: from this server's own page the cookie goes
along, and a remembered device is let in. The sign-in page posts:

    POST /api/login
    Origin: https://192.168.1.20:4316
    Content-Type: application/json

    {"password": "…"}

| Status | When |
|---|---|
| `200` | Signed in with `{"ok": true, "device": "Safari on an iPad"}` and a cookie |
| `400` | Body read failed or the body lacked valid JSON with a string `password` |
| `401` | Wrong password, with JSON `{"ok": false, "text": "That password isn't right."}` |
| `403` | Missing or wrong `Origin` |
| `405` | Wrong method, with `Allow: POST` |
| `409` | No password is set, with JSON text pointing to Settings › Phone remote |
| `413` | Body over 4 KB |
| `415` | Missing or wrong JSON content type |
| `421` | Wrong `Host` |
| `429` | Too many wrong tries, with `Retry-After` and JSON `{"ok": false, "text": "Too many wrong passwords. Try again in 4 s.", "wait": 4}` |
| `503` | Password hashing is busy (`Retry-After: 2`), or the device could not be remembered (JSON with the reason) |

The cookie is
`Set-Cookie: __Host-sp_device=<token>; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000`.
The token is 256 random bits from the system's random source. The computer keeps its SHA-256
with the device's name (from the user agent's browser and system), when it was first and last
seen, and its address. The browser sends the cookie with the page's own requests and keeps it
out of reach of the page's scripts (HttpOnly).

After three wrong passwords in a row from one address, further wrong tries bring waits of 1 s,
2 s, 4 s and so on up to a minute. Ten in a row shut the address out for 15 minutes. Past 30
wrong passwords in a minute from everywhere together, everyone waits out the minute. While an
address must wait, its password isn't checked. A right password clears its address.

Show the JSON `text` as it comes ([the app's language](#the-apps-language)). A page that counts
down can use `wait`, the seconds as a number.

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
  for: **Buttons** (`sp remote pair`, runs the show; [below](#what-buttons-may-send)),
  **Control** (`sp remote pair --editing`, all a page signed in with the password may do but what
  is the admin's; at a SoftPresenter Room box, less
  [what a room phone may not send](#what-room-may-send)), or
  **Read** (`sp remote pair --read`, reads and sends only the commands that read;
  [below](#the-read-role)).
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
is JSON, `{"ok": false, "code": "…", "text": "…"}` ([codes](#codes)), whose `text` is either
**in English** (marked "text" below: for the program's author) or **in the app's language**
([below](#the-apps-language)), for the person:

| Answer | Body | When |
|---|---|---|
| `421` | text: "This address isn't one SoftPresenter serves." | The `Host` isn't this server's ([rule 1](#the-rules-every-request-goes-through)) |
| `405` | text: "Pair with POST." | Any other method, with `Allow: POST` |
| `403` | text: "Not from this page." | An `Origin` that isn't `https://` + the Host: another page's, `null`, or unreadable |
| `415` | text: "Send JSON." | No `Content-Type: application/json` |
| `429` | JSON, "Too many wrong tries. Try again in 4 s.", with `"wait": 4` and `Retry-After: 4` | This address must wait, after wrong codes or wrong passwords (the guard counts them together); the code isn't even looked at |
| `413` | text: "Too long." | A body over 4 KB |
| `400` | text: `Send {"code": "…", "name": "…"}.` | The body could not be read or has the wrong shape. The code is a string of its six figures, and `name` may be left out |
| `409` | JSON, "No pairing is open: choose Pair a Device in SoftPresenter first." | None is open, or it was closed (above) |
| `401` | JSON, "That code isn't right." | A wrong code, counted; from the fourth in a row, while the address must wait, a `429` instead |
| `401` | JSON, "Too many wrong codes: the pairing has closed. Open it again in SoftPresenter." | The fifth wrong code, which closes the pairing (the next is `409`) |
| `410` | JSON, "That code has run out: open Pair a Device again." | The two minutes are over, or the code was used (of two programs sending it at once, one pairs) |
| `409` | JSON, "Devices were forgotten or the password changed while pairing: open Pair a Device again." | A new password or Forget All came between the code and the device being kept, so the pairing closes |
| `409` | JSON, "50 devices are remembered already. Forget one in Settings › Phone remote first.", or why the settings couldn't be written | The device could not be kept. The code works again for the time it has left |
| `503` | JSON, "Busy." | It can't be told whether the device was kept: the code stays spent, and the operator opens another |
| `200` | JSON, `{"ok": true, "token": "…", "device": {"id": "Hk3aB9xQzT4w", "name": "Companion on studio-pc", "role": "buttons"}}` | Paired |

"Pair a Device" names the window Settings will have; until then a pairing is opened with
`sp remote pair`. The token is 256 random bits (43 characters), **in the body only: no cookie is
set**. The computer keeps only its SHA-256, as for a page.

### Connecting with the token

Send the token back on every request as **`Authorization: Bearer <token>`**. A request with that
header is read by it alone, never by a cookie beside it, and one that isn't a single bearer token
lets nobody in (`401`). With it, the WebSocket (`wss://HOST/api/ws`) needs no `Origin`: no other
site's page can send that header here.

A program may instead send the token as the cookie a page carries,
`Cookie: __Host-sp_device=<token>`. Then it opens the WebSocket with
**`Origin: https://<host>`** too, `<host>` being the `Host` it connects to, port and all
(`https://church-mac.local:4316`): with a cookie, the WebSocket refuses any other with `403`.

Everything else is as for a page: `hello`, the snapshot, changes, events, commands and their
replies, slide pictures. The snapshot's `you.role` says the role, `"buttons"`, `"control"` or
`"read"`.

A paired program is forgotten as any device is: Forget in Settings, `sp remote forget ID`, Forget
All, or a **new password**, which forgets every device. Its WebSockets then close with `4401`:
it can't sign in at `/login` (it has no password), so it says it must be paired again, and the
operator opens a new pairing. Settings › Phone remote lists it among the devices remembered;
`sp remote` does too, its name followed by "(runs the show)", "(may edit)" or "(only reads)", and
`sp remote --json` gives each device's `role` and whether it `paired`.

### What Buttons may send

Each command's row in the app's command list says whether Buttons may send it
(`crates/sp-app/src/commands/policy.rs` decides; [commands.md](commands.md) lists them). The rule: of
what Control may send, only what **reads**, or changes only **what is on the screens, what plays
or whether something is shown**. No command open to Buttons makes, deletes, renames, moves, edits
or sets anything kept itself, but `macro run` runs the steps the operator gave the macro, which
may include a Canva sync (a new announcements video). Buttons can never do more than Control
(Control's refusal is asked first).

- **Open:** what is going on (`status`, `help`, the lists, `slides`, a playlist's or a library's
  items by number, a song's info, arrangements and text, a Bible passage looked up or put on
  screen (`bible REFERENCE`, with `--show` and then `--expect MARK`, which can only refuse), `search`,
  `catalog search`); running the show (`next`, `previous`, `first`, `last`, `go`, `select`, the
  words hidden and shown again (`words hide|show`), all of the slide on screen (`show-all`), the slide picked for Enter and Enter itself
  (`pick`, `pick N`, `pick next|previous`, `show-picked`), the
  clears, `audience`, `identify`, `stage on|off|message`, `view service|show|edit|bible|themes`
  (a view switched to keeps what the operator has typed in Edit Words; it is refused,
  `editing_at_computer`, while the Edit view is open or a name or reference is being typed there), showing and hiding a
  message or a prop, a timer's start, stop and reset, `macro run` (the macro's own steps,
  whatever they are), `announce`, the media and audio players and the video's controls, `group`,
  `hotkey`, the test patterns, a theme version used or put off).
- **The video's controls, but not what is kept with its item:** `video play`, `pause`,
  `restart`, `seek` and `mute` (a video's sound is its own while it plays and is never saved),
  each also with `--layer announcements` for the Announcements layer's video, and every video's
  level (`video level`, `video level N`, a show-running switch as the audio's volume is).
  `video loop on|off` is refused, as `video end` and `media set … loop=` are: it sets the end kept
  with the media item. With an NDI item on screen, `video mute on|off` is refused too, its sound
  being kept with the item (not with `--layer announcements`, whose video is never the NDI item);
  this one is told apart by what is on screen, so the app refuses it
  (`policy::refusal_on_screen`), not the server.
- **The sound desk's mutes:** `mixer mute N…`, `mixer unmute N…`, and `mixer` or `mixer status`
  ([the `mixer` part](#the-state-part-by-part) says how they stand). A channel is its number on
  the desk (`1`), and one command takes several: `["mixer", "mute", "1", "2", "3"]` is sent to
  the desk together or not at all. Only channels (inputs, the stereo, USB and Bluetooth returns,
  FX returns): Main LR, an output, a mute group or a DCA is refused. Send several channels in one command, not one command each:
  a socket holds only a few commands waiting. Everything else of `mixer` (connecting, what may
  be sent, the follow rule, levels, scenes, soft keys, `toggle`) and all of `atem` are done at
  the computer, for every role.
- **A Stream Deck's page:** `deck page next|previous|NUMBER|NAME` turns the page of the decks
  plugged into the computer, and `deck` or `deck list` reads them and their keys. Setting a key,
  emptying one and the brightness (`deck set`, `deck clear`, `deck brightness`) are kept, so
  they need Control; a key's picture (`--picture`, a file on the computer) and which decks are
  used or left alone (`deck on`, `deck off`) are done at the computer, for every role.
- **The video inputs, read:** `inputs` lists the NDI sources, cameras and capture cards there
  are, and looks for them a while, as the window that adds one does. A tile made for one, given
  another input, renamed or muted (`media input …`) is kept in the media bin, so it needs
  Control. `media show` shows an input tile as any other item. Its
  reply for a camera or capture card names what came of it in `data.camera`: `showing`,
  `no_picture_yet` (after 5 seconds), `not_opened` (nothing shows the media layer now), or, with
  `ok` false, `not_connected`, `in_use`, `access_denied`, `access_restricted` (whoever manages
  the computer doesn't allow cameras), `access_asking` (the computer is asking the person now),
  `unsupported_format`, `not_supported`, `failed` or `taken_off`. `inputs`, `media input add` and
  `media input set` (for a camera) say in `data.camera_access` whether SoftPresenter may use the
  computer's cameras: `allowed`, `not_asked`, `asking`, `denied`, `restricted` or `unknown` (not
  looked at yet, or a system that doesn't say); where it may not, the text says so too, and that
  it is changed at the computer.
- **The show keys, read:** `keys` lists what each key that runs the show does, the key layout
  and the click. Setting them (`keys set`, `add`, `remove`, `reset`, `layout`, `click`) is kept
  with the settings, so it needs Control.
- **Outputs:** `outputs` and `output list` read them (each output's id, kind and state, never
  where it sends). Adding, changing, testing, pausing and removing one (OSC and webhooks) needs a
  page signed in with the password: Control alone isn't enough, so a program paired with editing
  allowed, and a key of a Stream Deck at the computer in a Control layout, are refused ("A paired
  device or a Stream Deck key can't use “output add”: outputs are set up at the computer, or
  from a page signed in with the password.", `refused_role`). A files output is the computer's,
  for every role, and so is an output to this computer itself (`refused_here`). An id that isn't
  there is `not_found` (`data.param` `"output"`), words written wrong (a bad address among them)
  `usage`, and a test of an output already being tested `busy`.
- **The window's own show-running switches**, open by name though they are remembered:
  `continuous on|off`, which layout a stage screen shows (`stage layout`), and the audio
  player's `shuffle`, `through`, `loop` and `crossfade`. They are flipped during a service,
  change no content, and the same key flips them back.
- **Live values:** `values` and `value list` read them. `value set`, `value set-many` and
  `value clear` change what a value the operator has set up holds, a picture's web address
  (`http` or `https`) among it; `value next`, `value prev` and `value current` choose a list's
  item. A picture is fetched the same whoever set it: never from this computer or its local
  network, in 10 seconds and 10 MB at most. Making, changing and removing live values is done
  at the computer.
- **Refused**, with "A device paired to run the show can't use “WORDS”; pair it again with
  editing allowed." (in the app's language): everything else, such as `screen …`, `undo`,
  `redo`, making, renaming or deleting songs, playlists, themes and their versions, `settings
  set`, `message show --text`, `bible … --add`, `song info SONG key=value`, `song loop`, `song steps`, `view words` and
  `view reflow` (Edit Words opened again puts the song's words in place of what the operator has
  typed there and not finished with Done), and everything Control is refused. Words that are no
  command's row are refused to every page, so a command or sub-command added later stays closed
  until its row says who may send it.
- **Send the lists bare:** `["songs"]`, `["timers"]`, `["macros"]`, never `["songs",
  "--json"]`. Every page is refused a word after a command that takes none, `--json` too, and the
  reply's `data` is there either way.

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
   asks), sends the code at once, with no tap (but see below for a page inside another app):

       POST /api/join
       Origin: https://192.168.1.20:4316
       Content-Type: application/json

       {"code": "K7M2-Q9XW"}

   With scripts off, the page's **Join** button sends the same as a form
   (`application/x-www-form-urlencoded`, `code=…`).

   **Inside another app on an iPhone or iPad** (a code scanner that shows the page itself) the
   sign-in would stay in that app, and Safari would find the code used. There the page sends
   nothing by itself: it says "Open this page in Safari. Then this phone stays signed in.", and
   its **Join here anyway** button sends the code, with scripts on or off. The server tells by the
   `User-Agent`: one that names an iPhone or iPad and no browser it knows (Safari, Chrome, Firefox,
   Edge, Opera). It is a help, not a check: `POST /api/join` answers every browser alike. An app
   that calls itself Safari, and an iPad that calls itself a Mac, join at once.
3. Let in, the script opens `/` with the cookie it was given: the request comes from this
   server's own page, so the browser sends the SameSite=Strict cookie with it (a redirect from a
   camera app's cross-site open might not).

`POST /api/join` answers:

| Answer | When |
|---|---|
| `200 {"ok": true}` and `Set-Cookie: __Host-sp_device=<token>; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000` (a form: `303` to `/` with the cookie) | The code is right, and nothing is on the audience screens. The phone is remembered as the **room phone**, in the Room role, and the code is spent: a new one is drawn in its place, so the address scanned works no more. The room phone before it is forgotten, and its pages close with [`4409`](#close-codes): the last phone to scan runs the room |
| `200 {"ok": true}`, no cookie (a form: `303` to `/`) | The request carries a signed-in device's cookie already: nothing is spent and its cookie stays as it is (a Control page stays Control) |
| `403 {"ok": false, "text": "This code doesn't work. Each code lets in one phone, once. If this phone joined already, open the page where you joined. Otherwise ask for a new code."}` | A wrong code, one used already, or none drawn: one answer for all. It counts toward the address's waits as a wrong password does |
| `409 {"ok": false, "text": "The main computer is in control of this room."}` | At a SoftPresenter Room box while its main computer is connected: first of all, so whatever was sent gets this answer, untried and uncounted, and no phone holds the room the moment the main's link drops |
| `409 {"ok": false, "text": "Someone is running this room now. Its code comes back on the screen when they leave."}` | On a box that runs its screens only, while its room phone holds the room (a page of it is connected, or it was here less than 10 minutes ago). No code is drawn then, so whatever was sent gets this answer: it isn't tried and isn't counted |
| `409 {"ok": false, "text": "The screens are in use; ask whoever is running them."}` | The code is right, but a slide, media, props, a message or an announcement is on the audience screens (asked of the app at that moment, as its layer keys show it). The code isn't spent, and it isn't counted as wrong. On a box whose room phone has been gone 10 minutes or more, a right code is let in over whatever is showing: the phone before isn't coming back to clear it. A code drawn over the last picture of a [main computer that has gone](cli.md#rooms) is let in too. Otherwise, with no room phone remembered, the screens must be clear. On a box with no code drawn and the room not held (a moment after a start or a hold's end), any code gets this answer, untried and uncounted |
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

Each command's row in the app's command list says whether a room phone may send it
(`crates/sp-app/src/commands/policy.rs` decides, for every role; [commands.md](commands.md) lists
each command with who may send it). Control's refusal comes first, so Room never does more than
Control (what no page may send is refused in Control's words). A room phone runs the whole
presentation and edits what is shown, as the owner decided (15 and 20 December 2026), but changes
no setting and deletes nothing kept. Room edits, which Buttons doesn't; Buttons reads a few things
Room isn't sent (each screen's output, the displays).

- **Open:** everything people need for the presentation: songs, the Bible and playlists, shown
  and stepped through; media, the sound and video; messages and notices typed onto the screens;
  props, timers, stage messages; looks (versions), layers, `clear` of any one layer or all;
  `audience on|off`, `stage on|off` and the stage layouts; Continuous; and making and editing what
  is shown: songs and their slides, playlists (an item taken out too), messages
  (their look too), props (renamed, copied, moved, given a picture or a time to clear), timers,
  macros, themes' templates (added, copied, renamed, moved) and versions, the stage layouts
  (made, copied, renamed, moved), the objects of a slide, a prop, a template or a stage layout
  (`object add|set|duplicate|order|rename|hide|lock` and builds), media playlists, a song taken
  out of a library. A web page box (`slide web`, `object add … web`, `object set … url=`) is made
  at the computer only, as for every page. The media bin too: pictures and videos sent from the
  phone, the network's video inputs listed (`inputs`) and added, set, renamed and muted
  (`media input …`), and items deleted (`media delete`; a file sent from a page goes with its
  item, so the box's disk is freed). A camera or capture card on the box itself is neither listed
  to a room phone nor added by one.
- **Open at a Room box only** (the owner, 24 December 2026). A phone that has joined an ordinary
  computer is refused these with "A phone joined to the room can use “WORDS” at a room's own box
  only…":
  - `words hide|show`, `pick` (reading it too), `video level`, and any `video … --layer`;
  - `song new … --theme|--template|--playlist|--blank`, `slide add … --blank|--media`,
    `song loop`, `song steps`, a transition's direction (`song transition SONG push from-left 0.6`, and a
    slide's), `audio playlist use|rename` and `audio track move|rename`;
  - `media delete`.
- **Refused**, with "A phone joined to the room can't use “WORDS”; sign in with the password for
  that." (in the app's language), the words up to the one that makes it the admin's:
  - **settings:** `settings set` (the language is refused to every page;
    the main theme's end of song look, `end_look_…=`, and the church's languages,
    `church_languages=`, are settings keys too, so they are the admin's alike),
    `bible language`, `theme main`, `macro startup`, `voxlive look … key=value` (saved to
    VoxLive), `canva divider`; and the screens' setup, every `screen` command (adding, setting a
    display, NDI, DeckLink, format, layers or look, the short `screen SCREEN voxlive on|off`,
    deleting), and `theme box`, `theme template` and `version add|remove|rename` on a theme an
    audience screen draws with as its own (`screen SCREEN theme=…`), as that is the screen's
    setup. Connecting and disconnecting a service, and Remote Control itself (`remote …`, the
    room's code among it), are refused to every page;
    So are the Bible page's settings, kept for the box (`bible rows …`, `options …=…`, `view
    page|slides`, `books keypad|lists`; reading them is open, and a passage is shown in any
    installed translation by naming it), and `media-playlist follow … off`;
  - **deleting what is kept on the box:** `playlist delete`, `media-playlist delete`, `audio
    playlist delete`, `slide delete`, `song arrangement … delete`, `version remove`, `song delete`, `bible remove`, `theme
    delete`, `library delete`, `prop delete`, `message delete`, `timer delete`, `macro delete`,
    `object delete`, `theme template delete`, `stage layout delete` (`library tidy`, `songbook
    remove` and `catalog remove` are refused to every page). A `redo` that would delete such a
    thing again, put back by `undo`, is refused in the words of the command that deletes it;
  - **the sound desk:** every `mixer` command, its mutes too. The room's code is on its screen,
    so the mutes go only to a device paired to run the show and to a sign-in with the password;
  - **live values:** every `value` command (`value set`, `set-many`, `clear`, `next`, `prev`,
    `current`). What they hold goes on air, and the room's code is on its screen, so they go only
    to a device paired to run the show and to a sign-in with the password. `values`, `sources`
    and `source list` stay open. For the same reason `prop link` and `theme link` (an object made
    to follow a value) are refused too; `slide link` is open, as editing a slide is;
  - **a Stream Deck plugged into the box:** every `deck` command, which the admin sets up;
  - **the window's Enter:** `show-picked`. A page puts a slide on by naming it (`go SONG N`);
  - **the show keys:** every `keys` command, reading them too: the keys are the operator's, kept
    with the settings, and became commands after room phones were given what they have;
  - **all of a song's words at once:** `song words`, which says why: the phone page has no Undo
    yet to bring the old words back. Changing them slide by slide (`slide text`) is open;
  - `audio track remove` and `canva stop`;
  - **how each screen goes out:** `screens`, `displays` and `decklink`;
  - **the outputs:** `output add`, `set`, `remove`, `pause`, `resume` and `test`, which send song
    words and notices off the box. `outputs` and `output list` stay open;
  - **quitting, restarting or updating the app:** the menu bar's items and `update`, refused to
    every page.
  - **the box's main computer:** `room main` and the admin's `room main disconnect|connect`;
  - **AirPlay's switch:** `mirror` and the admin's `mirror on|off`.
- **A program paired with the box** (`buttons`, or `control` with editing allowed), and a Stream
  Deck's key, is not the admin either: what a room phone may not send and that sets the box up,
  deletes, or connects is refused to it too, with "Only the room's admin can use …" (one with
  editing allowed could otherwise switch the room's screen off while the main was away).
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
- **What it sees:** a room phone is sent the [snapshot](#snapshot) as any page is, less two
  parts: [`outputs`](#the-state-part-by-part) (each screen's output, its target and its health,
  for a program watching them) and [`integrations`](#the-state-part-by-part) (the services the
  computer connects to). For a room phone they don't exist: they are in no snapshot, change or
  resume, a subscribe naming them gets the other parts it named, `/api/v1/state/outputs` answers
  `404` as for a part there isn't, and an `expect` naming one is refused as one naming an unknown
  part. Every other role (Control, Buttons, Read) is sent them. The `screens` part, which its page
  runs the screens from, comes to a room phone with each screen's `name`, `kind` and `shown` only,
  and `audience_on`, `stage_on` and `identify`: never what a screen is doing or what is wrong with
  it. A `screen.health` event never reaches a room phone, even subscribed to.

## The rules every request goes through

1. **Host.** The `Host` header must be the address the connection came in on, as figures with
   the port (`192.168.1.20:4316`; IPv6 in brackets), the computer's own name on the network
   with the port (`church-mac.local:4316`), or `localhost:PORT` on the computer itself. (The
   certificate names the computer's own name, `localhost` and 127.0.0.1, never the figures of
   its address on the network, so a browser warns about those once more each time the address
   changes.)
   Anything else is `421`. So a web page elsewhere that gets its own name pointed at the
   computer (DNS rebinding) is refused.
2. **A signed-in device** (a page's cookie, or a paired program's token sent as
   `Authorization: Bearer` or as that cookie), for everything except `/login`, `/login.js`,
   `/style.css`, the interface fonts and their licences, the `/next/` redirects, `/favicon.ico`,
   `POST /api/login`, `POST /api/pair`, and the room's `/join/{code}`, `/join.js`, `/join.css` and
   `POST /api/join`. Without a device, protected endpoints answer `401` (or `303` to `/login`
   for `/`).
3. **Origin** must be `https://` + that Host on `POST /api/login`, `POST /api/logout`,
   `POST /api/join`, `POST /api/media/upload` and the WebSocket upgrade (unless its token came as `Authorization: Bearer`);
   otherwise `403`. On `/api/v1/…`, a request with a page's cookie is refused (`403`) when its
   `Origin` is another's, or its `Sec-Fetch-Site` says anything but `same-origin` or `none`; one
   with a bearer token isn't asked. No answer carries an `Access-Control-*` header, so no other
   site's page can read one. `POST /api/pair` also takes none, as a program sends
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

6. **Refusals are JSON.** Every answer that refuses, whatever its status, is
   `{"ok": false, "code": "…", "text": "…"}`: `code` is a word from one closed set
   ([codes](#codes)) a program can match whatever language `text` is in, and an answer that asks
   the program to wait also has `retry_after_ms` (and `Retry-After`, in seconds).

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
| `GET /fonts/InterVariable.woff2`, `/fonts/JetBrainsMono-{Regular,Medium,Bold,ExtraBold}.woff2`, `/fonts/Inter-LICENSE.txt`, `/fonts/JetBrainsMono-OFL.txt` | no | The interface fonts and their licences, served before sign-in |
| `GET /next/`, `/next/app.js`, `/next/style.css`, `/next/fonts/…` (the font and licence names above) | no | `307` to the matching address at `/` for older bookmarks. Other names under `/next/` are `404` |
| `GET /favicon.ico` | no | 204 |
| `POST /api/login` | no | Sign in (above) |
| `POST /api/pair` | no | A program pairs with the code opened at the computer ([above](#post-apipair)) |
| `GET /join/{code}`, `/join.js`, `/join.css` | no (signed in: 303 to /) | The room's join page, its script and its few styles; they spend nothing ([above](#rooms-the-qr-join-and-the-room-role)) |
| `POST /api/join` | no | A phone joins the room with the code drawn at the computer ([above](#rooms-the-qr-join-and-the-room-role)) |
| `POST /api/logout` | yes | Forget this device |
| `GET /api/ws` | yes | The WebSocket (Origin checked, unless the token came as `Authorization: Bearer`) |
| `GET /api/v1/state`, `/api/v1/state/{part}`, `/api/v1/now` | yes | The state, one part, the `now` part ([below](#the-state-over-http)) |
| `GET /api/v1/events` | yes | The changes and the events as Server-Sent Events ([below](#server-sent-events)) |
| `POST /api/media/upload` | yes (Control or Room) | A picture or video into the media bin ([below](#pictures-and-videos-from-a-page)) |
| `GET /thumb/{slide}/{version}/{look}.jpg` | yes | A slide's picture ([below](#slide-pictures)) |
| `GET /overlay/`, `/overlay/{words,song,next,message,bug,all}`, `/overlay/timer/{name}`, `/overlay/value/{name}` | yes (else `401` with the page to pair) | The overlay pages and their list ([below](#overlay-pages)) |
| `GET /overlay/overlay.css`, `/overlay/overlay.js`, `/overlay/pair.js`, `/overlay/index.js`, `/overlay/fonts/…` | no | The overlay pages' files; these names only |
| `GET /overlay/logo` | yes | The corner mark chosen at the computer (`404` with none) |
| `POST /api/overlay/pair` | no | A browser source pairs with a code opened to read, and is given the cookie ([below](#from-another-computer-pairing-a-browser-source)) |

The page's files are in `crates/sp-app/src/remote/page/` (`index.html`, `app.js`, `style.css`,
`fonts/`, and the sign-in page `login.html` with `login.js`), compiled in and served from a fixed
table of exact names (`page_file` in `server.rs`); nothing is looked up by a path from a
request. Every file carries an `ETag` from its bytes and `Cache-Control: no-cache`, so a browser
asks once whether it changed (304), and fetches the fonts once. The text files (HTML, script, style
sheet, licences) are sent packed with gzip to a browser that accepts it (`Accept-Encoding`), with an
`ETag` of their own; no other answer is packed. The page names its script and
style by relative address, and its fonts from the style sheet by `fonts/…`. The sign-in
page's script posts to `/api/login` as above (the Sign In button stays disabled until the script
runs), and its form is `method="post"`, so a Return pressed early can't send the password in the
address.

**The language, before anything else comes.** The app writes the language its words are in
(`en`, `es`, `ru`, `uk` or `de`, as [`app.language`](#the-apps-language)) into four files as it sends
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

| Upgrade status | When |
|---|---|
| `101` | Switched to the WebSocket protocol |
| `400` | Required WebSocket headers are missing or invalid |
| `401` | Missing or unrecognised device token |
| `403` | Missing or wrong `Origin` |
| `405` | Wrong method, with `Allow: GET` |
| `421` | Wrong `Host` |
| `426` | The connection cannot be upgraded |
| `429` | This device has connected too often. `Retry-After` gives the seconds until it can try again |
| `503` | The server or this device has too many pages open, with `Retry-After: 5` |

### hello

The first thing to send, within 10 seconds:

    {"type": "hello", "preview": true, "page": "1kq9x0c7f", "parts": ["now", "timers"],
     "events": ["slide.*"], "resume": {"epoch": "Hk3…", "version": 41, "seq": 120}}

`preview` (optional) starts the live preview. `parts` and `events` (optional) choose what it is
sent ([below](#choosing-parts-and-events)). `resume` (optional) is the epoch and version the page
last had, and `seq`, the last event it had, to be sent the events it missed. `page` (optional) is a
name the page makes up, at most 64 characters: the same each time it connects again by itself, a
new one when a person loads it again or asks to connect. A page disconnected at the computer while
its network was silent never heard so; with the same `page` it is closed with 4000 when it comes
back, for up to an hour. An older connection of the same device with the same `page` is closed with
4009, and its place is free at once: give each page or program connected at the same time a name of
its own. The answer is a snapshot, or (resuming) a change with exactly what was
missed.
Commands can run and receive replies as soon as the WebSocket opens. The 10-second deadline
for `hello` still applies, and state updates begin after it.

### snapshot

    {"type": "snapshot", "api": 1, "epoch": "Hk3…", "version": 41, "seq": 120, "now": 1795370000123,
     "you": {"client": 3, "device": "Safari on an iPad", "role": "control", "room": "Youth Room", "room_box": false},
     "takes": ["cmd", "dry_run"],
     "parts": {"app": {…}, "live": {…}, "playlist": {…}, "passages": {…}, "playlists": […], "library": {…}, "bin": {…},
               "inputs": {…}, "media": {…}, "audio": {…}, "timers": […], "values": […], "messages": […], "props": […],
               "macros": […], "screens": {…}, "notices": […], "undo": {…}, "mixer": {…}, "atem": {…},
               "versions": {…}}}

`api` is the API's version, `1`; within it, fields are only ever added. `seq` is the number of the
last [event](#events) so far (`0` before any); those after it come as they happen. `now` is the
server's clock in milliseconds since 1970 when it was sent ([times](#times)).
`you` is who this page is ([roles](#roles-and-who-you-are)). Its `room` is the room's name as
the room's screen shows it (`sp settings set room_name=…`, or the computer's name until one is
set): a room phone's page shows whose screens it runs. Its `room_box` is true at a Room
box, where a room phone may [send more](#what-room-may-send) than at an ordinary computer. `takes` lists what a
[command](#commands-and-replies) may carry that a server from before didn't take: `cmd` (the
structured form) and `dry_run`. A server from before ignored `dry_run` and carried the command
out, so send it only to a server whose snapshot lists it.

### Changes and versions

    {"type": "change", "version": 42, "now": 1795370000456, "parts": {"live": {…}}}

Each change carries **whole parts** (replace the part, don't merge into it), only the parts
that changed, and the version they changed at. Versions go up by one per change, counting from
1 each time the app starts, under a new **epoch** (a random word); switching Remote Control off
and on keeps both. Changes are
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
- another epoch (the app restarted) or a version ahead of the server's: a fresh `snapshot`.

With `seq` too, the events it asked for that came after that one follow the change, in order,
as long as every one of them is still kept (the last 1,024); otherwise it is sent a snapshot,
and the events from then on.

Reconnect after a growing pause (half a second, doubling, up to eight seconds), except after the
close codes that say not to.

### Choosing parts and events

A page that asks for nothing is sent every part and no events, as the app's own page is. To
choose, say `parts` and `events` in `hello`, or send at any time:

    {"type": "subscribe", "parts": ["now", "timers"], "events": ["slide.*", "timer.*"]}

- `parts`: up to 32 part names, each at most 32 bytes. Only those are in its snapshots and
  changes (`[]` for none).
- `events`: up to 32 patterns, each a name (`slide.changed`), the start of names and `.*`
  (`timer.*`), or `*` for every event: small letters, dots and `_`, at most 64 characters
  (`[]` for none).
- One it leaves out stays as it was. The answer is a snapshot of the parts chosen. One that
  can't be read is answered `{"type": "error", "code": "bad_request", "text": …}`, and what was
  chosen before stays.

### Events

Something that happened, said once, as it happens:

    {"type": "event", "seq": 121, "at": 1795370000123, "event": "slide.changed",
     "data": {"song": "Amazing Grace", "item": 3, "slide": 2, "slides": 6, "group": "Verse 1", "label": null},
     "by": {"kind": "page", "device": "Safari on an iPad"}}

`seq` counts every event since the app started, from 1, whether this page asked for it or not.
`at` is when, in milliseconds since 1970. `by` says who did it: `computer` (the operator at the
window), `page` (with its device's name), `program` (`sp`), `assistant`, or `clock` (what follows
by itself: a timer reaching zero, a video ending, the next track or announcement). The parts say
how things stand; an event says that something happened, and who did it, which a part can't
(the same slide shown again; a message put up and taken off between two changes).

| Event | `data` |
|---|---|
| `slide.changed` | `song`, `item` (its number in the playlist, or `null`), `slide` (from 1; `null` when none is on screen), `slides`, `group`, `label` |
| `item.changed` | `song`, `playlist`, `item`: another song or passage went on screen (said before its `slide.changed`) |
| `layer.cleared` | `layer`: `all`, `slides`, `media`, `audio`, `announcements`, `props`, `messages` or `masks` |
| `media.started` | `id`, `name`, `kind` (`video`, `picture` or `source`) |
| `media.paused`, `media.resumed`, `media.ended` | `name` |
| `audio.track.started` | `id`, `name`, `followed` (it came next by itself) |
| `audio.track.ended` | `id`, `name` |
| `message.shown`, `message.hidden`, `prop.shown`, `prop.hidden` | `id`, `name` |
| `stage.message` | `shown`, `text` |
| `timer.started`, `timer.stopped`, `timer.reset` | `id`, `name`. One with days of the week says `timer.started` by itself on each of them, at midnight or as the app opens, `timer.zero` at its time and `timer.stopped` as the day ends, on a screen or not |
| `timer.zero`, `timer.overrun` | `id`, `name`: a running timer reached its end, or went past it while it may run over (a countdown to a time of day started after that time says neither until the time comes again) |
| `audience.switched` | `on` |
| `screen.health` | `id`, `name`, `state`, `reason`: a screen's health changed, as [the `outputs` part](#the-state-part-by-part) has it (said as the app learns it; not for a screen just added) |
| `announcements.step` | `title` |
| `notice.added` | `id`, `kind`, `text` |
| `value.changed` | `names`: the live values whose words on screen changed |
| `command.done` | `args_word` (the command's first word), `ok`, `code` (the reply's [code](#codes), `null` when it was done): a command that may change something was carried out |

Words are somebody's typing, as in the parts, and no event carries a file's path. The last
1,024 events are kept for a reader that comes back.

### Commands and replies

    {"type": "command", "id": 7, "args": ["next", "--aim", "3", "--rev", "9f1c…"]}

`args` are the words typed after `sp` ([cli.md](cli.md) lists every command, its words and its
reply), at most 64 of them; `id` is a number or a word of at most 64 characters, echoed in the
reply. In place of `args` a command may come in the structured form, `cmd` (its id, as
`sp help --json` gives it) with `params` (its params by key), which the server turns into the
command's words before anything else reads it, so it is allowed, refused and carried out exactly
as those words are:

    {"type": "command", "id": 8, "cmd": "playlist.go", "params": {"item": 2, "in": "Sunday"}}

A `cmd` that is no command is refused `unknown_command`; a param missing, one the command hasn't,
a value of the wrong kind, or params that make another command's words, `usage`, naming the param
in `data.param`; `args` and `cmd` together, `bad_request`. A param that is a file or a secret is
never a page's: refused `refused_here` before it is put in any words. An option is put in the
words only when given (`"--yes": true`): `--yes` left out is asked for, as typed words without
it are. With `"dry_run": true` (when the snapshot's `takes` lists it) the command is only checked, and nothing is done: the role's policy as for any command, then its
`if_rev`, and then, for a playlist, song, library, slide, object, theme, prop, stage, live value or settings change, or most media, timer, message, macro, screen,
Bible page, updater and Remote Control changes, its plan, made as when it is sent, or for any other command that the things it acts on are there. Its reply says which command it is, what it
changes and whether undo takes it back; such a change also says what it would do, in words
(`data.plan`, with the thing changed) and in `data.changed`, as the real call's reply would name it
but for what only the real call knows, such as a new item's id ([cli.md](cli.md#the-basics)),
with `data.dry_run: "plan"`. Any other reply, and a refusal by the role's policy, has
`data.dry_run: "policy"`. A refusal is the one the command would get. A command the window asks about first says so
(`data.asks_first`); a dry run never asks, and spends or makes no `ask` token. `expect` isn't
looked at in a dry run.

A reply:

    {"type": "reply", "id": 7, "reply": {"ok": true, "text": "On screen: River Song, slide 1 of 6 (Verse 1).", "data": …}}

`reply` usually follows the form of `sp --json`. Any absolute path in it
(a picture's file, a folder) is cut to its file name, so the computer's folders and the user's
name in them stay on the computer (the state is sent the same way). The words available in the
app's language follow that language ([below](#the-apps-language)). Commands are carried out on the
app's main thread by the same handler as `sp` and the window's own buttons. `ok: false` is a **refusal**; `text` is the
app's own words for why (show it as the cue chip), such as "River Song has 6 slides; there is no
slide 9.", and `code` says what kind of refusal it is ([codes](#codes)): a program acts on
`code`, never on the words. A reply may carry `warnings`, each `{code, text}`, for what went
through but needs attention: `not_saved` is a change made but not on the disk (its song's file
changed outside the app, or the settings of the mixer, the switcher, the sources or the outputs
couldn't be saved; `ok: true`, `data.applied: true`; show its `text`), and `airplay_off` an AirPlay tile made while
AirPlay stays off, its `text` saying who switches it on (at a Room box its admin alone, with `mirror on`: a tile never does there). Next or Previous at an end is not a refusal: `ok: true`, with `data` `{"at_end": true}`,
and the window shows nothing for it, so a page shouldn't either. Every command gets exactly one reply, within 15
seconds ("SoftPresenter did not answer in time." otherwise). A command the app gets to only after
that is not carried out any more.

**A picture still being read.** A page isn't kept waiting for it: a command that shows one
(`["media", "show", "<item id>"]`, or Next onto a picture) is answered at once, with `ok: true`
and `data` `{"media": "being_read"}`. The picture goes on the screens as soon as it has been read;
until then it is `coming` in the `media` part. If it can't be read, the notices say so.

**Jobs.** What takes long goes on in the background, and its reply gives a `job` number;
`["job", "3"]` asks how it went. Only a job that a page or a signed-in device started says more than
`done` and whether it went well (`ok`): the words of one started at the computer, or by an AI
assistant, may name the computer's files and folders.

**Say when it was pressed.** A phone whose Wi-Fi goes silent keeps what is pressed meanwhile, and
delivers all of it once the Wi-Fi is back, up to a minute later. So a command that changes
something should carry `sent`, the time of the press on **the computer's** clock, in whole
milliseconds since 1970:

    {"type": "command", "id": 7, "args": ["next"], "sent": 1795584702287}

One that reaches the computer more than 3 seconds after its `sent` is not carried out. Its reply
is `ok: false` with `data` `{"late": true}`, and has a `now` beside it:

    {"type": "reply", "id": 7, "now": 1795584719120, "reply": {"ok": false, "text": "That came too late, so nothing changed.", "data": {"late": true}}}

- The two clocks needn't agree. Every `snapshot`, `change`, `beat` and late reply carries the
  computer's `now`: keep the highest `now` minus your own clock of all that came on this
  connection (one held up on its way gives a lower number), and add it to your own clock at the
  press. Begin again on each new connection, and when a `now` is lower than the one before (the
  computer's clock was set back).
- Take the time at the press, not when you send, if your program keeps presses back.
- Leave `sent` out of commands that only read. Without it, or with something that isn't a whole
  number, a command is carried out whenever it comes.
- It only ever refuses: nothing is let by because of it.
- With no answer for longer than those 3 seconds, take no more presses until there is one, but
  always send a Clear. The served page waits 6 seconds (the app may take 5 to show a video
  input or play a track), then says that it waits for SoftPresenter. The press may have been
  carried out with only its answer lost, so don't say that it wasn't.

A command that changed something is answered once its change has been published, and its
reply says the state it is in: `data.state` is `{"version": V, "seq": S}`, where `version` is the
[version](#changes-and-versions) of the parts with the change in (the `version` a snapshot or
change message carries), and `seq` the last [event's](#events). A page that has applied version
V or later shows the change; one that hasn't yet waits for the change message that brings it,
which may come before or after the reply. A change to a song, playlist, theme, screen or stage
layout sends every part, the playlists and the library too, before its reply. A read, a refusal
and a live value set leave `state` out. (On the command line `data.state.version` is the event's
number, as [cli.md](cli.md#replies-as-json) says.)

A change's reply also names what it made, changed or removed of the songs, playlists, themes,
screens and stage layouts in `data.changed`, each with its revision
([cli.md](cli.md#revisions-and-if-rev)).

**Show the passage that was looked up.** A page that lets somebody read a passage before it goes on
screen looks it up with `bible text`, and sends the reply's `mark` back with Show:

    {"type": "command", "id": 11, "args": ["bible", "text", "Псалом 22"]}
    {"type": "reply", "id": 11, "reply": {"ok": true, "text": "…", "data": {"passage": "Псалтирь 22:1-6", "bibles": ["syn", "ukr"], "slides": […], "mark": "PSA.22.1-22.6/syn:synodal,ukr:english/breaks,verse"}}}
    {"type": "command", "id": 12, "args": ["bible", "Псалом 22", "--show", "--expect", "PSA.22.1-22.6/syn:synodal,ukr:english/breaks,verse"], "sent": 1795584702287}

The app reads the words again at the Show, by the language last typed at the computer and the
translations and options chosen there, so without the mark it may show another psalm than the
page lists. With it, when the words are read any other way by then, nothing goes on screen, and the reply is
`ok: false` with the `code` `changed`: look the passage up again, and let the person see
what it now is before they show it. Tell it by the code, not by the words. A page that looks a passage
up and shows it in one press compares the words that came with the ones the person pressed first: a mark
just asked for is always the passage's own, so it can't tell them that it reads differently now. The mark is only for sending back as it
came; what is in it may change with any version.

`["undo"]` and `["redo"]` use the same history as the computer. A successful reply says what
happened and who made the original change. For example:

    {"type": "reply", "id": 8, "reply": {"ok": true, "text": "Undid a change to Amazing Grace, made from Safari on an iPad.", "data": {"song": "Amazing Grace", "number": 4, "by": "from Safari on an iPad"}}}

`data.by` is the same wording as in the `undo` part. A page or a program paired with editing
allowed gets `ok: false` while a song is open in the computer's Edit view. The app leaves the
history alone and says "A song is being edited at the computer; Undo there, or once the Edit view
is closed." The command line still uses the Edit view's own Undo and Redo there. Changes to the
backdrop or a prop's design, adding the sample backgrounds, file imports and live value removals can only be undone
or redone at the computer. A page's refusal leaves that step next in the shared history.

A phone joined to the room undoes only a change made from such a phone, and only while it is the
last one; it redoes only such a change that such a phone undid. Otherwise the phone gets `ok: false`
with the code `refused_role`, and the words say who made the change, or undid it, and what to do:
"The last change was made at the computer. Undo it at the computer first: a phone joined to the room
undoes only changes made from such a phone." A dry run of a page's `undo` or `redo` is refused as the
command itself would be.

Refused before they reach the app, with words saying so (read as the app would read them:
`song --library NAME import FILE` is an import):

- commands that reach the **computer's files or folders**: `song import`, `song export`,
  `media add`, `audio add`, `media-playlist follow FOLDER`, `bible install FILE` (a Bible
  `bibles` offers, by name, is fine), and `song new`, `song text`, `prop new` with more than one
  word after them (send the title as **one** word, spaces and all: `["song", "new", "Morning
  Hymn"]`, never read as a file; `song new`'s options, `--words TEXT`, `--blank`, `--theme`,
  `--template` and `--playlist P [at N]`, are taken out first, as the command reads them); the
  app refuses them again where each would open a file;
- **keys, sign-ins and links**: `voxlive connect|disconnect|retry`, `canva
  connect|import|disconnect|retry`, `canva presentation`, and the notices' Try Again on saved
  sign-ins (`notices answer N keychain:try-again`): reading a kept sign-in again may have macOS
  ask the person at the computer; and the notice's keys about the camera (`notices answer N
  camera:…`), which open the computer's settings or restart the app (`canva stop` is open to a
  page signed in with the password and to a room phone);
- **downloads and removals of the song catalog**: `catalog download|check|remove|sizes` (each
  fetches from the internet or takes songs off the computer); `catalog search`, `list`, `add`,
  `newer`, `use-newer` and `keep-mine` are open;
- the **menu bar**: `menu ITEM` (`menu` alone lists it);
- **an NDI source on a slide** can't be added from a page: there is no command for it (a
  box already on a slide is drawn in the slide's pictures as the screens draw it; `slide SONG N
  --json` lists it with `"kind": "ndi"`, `source`, `scaling`, `quality` and `sound`);
- **a web page on a slide** (`slide web … URL`): a page runs its own scripts in the computer's
  web view, on the screens, so it is put up at the computer; `slide web SONG N off` is open;
- **NDI**: `screen add … on ndi NAME`, `screen set … output=ndi:…`, and `screen set … on=on` for
  an NDI screen switched off (NDI sends to anyone on the network who asks, with no password);
  switching one off, or one already on, is open; `ndi` (`ndi status`) is the computer's only;
- `song reload` without a song (reads every song again), and `status --wait`;
- **Remote Control itself**: `remote …` (a new certificate among it); **TimelyChurch**:
  `timelychurch …`; **updates**: `update …` (checking, putting a version in and restarting, the
  yes to update at quit, Cancel, the daily check: the computer's own);
- **a files output**: `output add files FOLDER`, and `output set|remove|pause|resume|test` of a
  files output (its id starts `files-`), which name a folder on the computer. A page signed in
  with the password sets up OSC and webhooks (`output add osc|webhook …`), though never to
  this computer itself: an address written so (`localhost`, a loopback address), or a name
  that resolves to a loopback address or one of this computer's own addresses, checked before
  the command is carried out and again as each message is sent. That is set up at the computer; every device paired (whatever its role) and a Stream
  Deck's key, a room phone and an AI assistant only list them (`outputs`, `output list`), and
  their list never says where an output sends;
- **AirPlay**: `mirror …` (switching it on or off, its name, whether each device is asked about).
  At a Room box alone, a page signed in with the password may send `mirror on`, `mirror off` and
  `mirror` (which reads how it stands); a room phone, a paired program and a Stream Deck's key are
  refused them there (`refused_role`), and a tile added or deleted there switches nothing.
  The answer to "may this device show its screen?" (`notices answer N mirror:allow|mirror:deny`)
  is open at a Room box only, to a page with Control and to a room phone; at any other computer
  it is decided there (`refused_here`). `inputs.airplay.let_in` says which;
- **the app's language**: `settings set language=…`;
- **starting with the computer**: `settings set start_at_login=…` (Settings › About › Start when
  this computer starts, the computer's own sign-in items);
- **waiting on the app**: `until` (the command line's; a page is sent each change as it happens);
- anything the server doesn't know: a command, **or a sub-command** of `voxlive`, `canva`,
  `settings`, `screen`, `song`, `catalog` or `media`, added to the app later is closed to pages until it is
  looked at and listed (`crates/sp-app/src/remote/policy.rs`).

And to keep the app responsive: every message a page sends counts, whatever it is: twenty a
second (forty in a burst) from one page, past which a command is refused with its id and
anything else is not answered; at most four commands from a page waiting for the app at once
(and four more that take something off the screens: `clear`, `message hide`, `prop hide`,
`words hide` and `stage message clear`);
forty commands a second (eighty in a burst) from every page together. What takes something off
the screens (the same five) counts against neither, only against a limit of its own for each page,
as large as the page's other one, so it is let in whatever else is sent. A device connects at most
twelve pages a minute (ten at once). Each page may send up to ten commands with `expect` in
any one-second period. Further commands with `expect` get the usual “Too many commands at once;
slow down.” reply.

A message the server can't read gets `{"type": "error", "code": "bad_request", "text": "…"}` (in
the app's language: `"Eso no es JSON."`); one of an unknown type also gives back its `id`, when it
had one shaped as a command's. A device signed out meanwhile gets `"code": "signed_out"`.

### Codes

A refusal's `code` comes from one closed set, the same on the WebSocket, over HTTP, from `sp`
and for AI assistants; [cli.md](cli.md#codes-and-exit-codes) gives each one's meaning and `sp`'s
exit code, and `sp help --json` gives the table as `codes`. Over HTTP each has its status:

| HTTP | Codes |
|---|---|
| 400 | `usage`, `bad_request` |
| 401 | `signed_out` |
| 403 | `refused_role`, `refused_here`, `refused_assistant`, `held` |
| 404 | `unknown_command`, `not_found` |
| 409 | `ambiguous`, `changed`, `editing_at_computer`, `nothing_done` |
| 428 | `needs_confirmation` |
| 429 | `rate_limited` |
| 500 | `failed` |
| 503 | `not_running`, `not_ready`, `busy` |
| 504 | `timeout` |

A page that sends a command is told the codes the same way, inside `reply`. The ones a page meets:
`refused_role` (its role can't), `refused_here` (done at the computer only), `changed` (its
`expect` no longer holds, or a playlist order it sent with `--rev` moved since; `data.moved` names
the parts to read again), `needs_confirmation` (the `ask` reply), `rate_limited` and `busy`
(send it again in a moment), `timeout`, `signed_out`, and any of a command's own (`not_found`,
`ambiguous` with `data.candidates`, `usage`, `failed`). An HTTP refusal whose place gave no code
of its own carries its status's: `400`, `405`, `413`, `415` and `421` are `bad_request`; `401`
`signed_out` (a wrong password or code too, and a pairing closed after too many); `403`
`refused_role` (not from this page, or a wrong room code, too); `404` `not_found`; `409` and `410`
`nothing_done` (no password set, no pairing open, a code run out, the room held or its screens in
use); `429` `rate_limited`; `503` `busy`. A code's status in the table is its usual one: a few
answers keep a more exact status (`410` for a code run out, `403` for a wrong room code).

### Commands that ask before making a change

For a command that needs confirmation, a page or program with the Control role gets an
`ask` reply in the app's language. So does a room phone, for what it may send of these:
`media delete`, `song reload SONG --now` and `song keep`. Nothing changes. The text and the question are the same.
Show `question` with a Cancel button and a button labelled `yes` from the reply.

    {"type":"command","id":8,"args":["theme","delete","Evening"]}
    {"type":"reply","id":8,"reply":{"ok":false,"text":"Delete the theme \"Evening\"? This can’t be undone.","data":{"ask":{"question":"Delete the theme \"Evening\"? This can’t be undone.","yes":"Delete","token":"example-token"}}}}

When the person confirms, send the same command with a new id and the value of `data.ask.token`
as the top-level `ask` field, beside `expect` if there was one:

    {"type":"command","id":9,"args":["theme","delete","Evening"],"ask":"example-token"}

The token belongs to the device that got the question, the command's words, and the item those
words named. A token is valid for less than two minutes and is spent when the app handles a
command carrying it, including when the command is refused. The app keeps up to 64 tokens per
device, dropping the oldest first. If the token is missing or fails to match, the app sends a
fresh question and token. Show that question again before retrying. A page may include an
optional `--yes` in the command's words. The app ignores that flag when matching the token.
The app checks policy and `expect` on every request.

These commands ask from a Control page today:

| Command | Where the window asks | `sp` needs `--yes` |
|---|---|---|
| `song delete SONG` | Delete Song from Library in the song menu. A song made in SoftPresenter goes to the Trash | Yes |
| `media delete ITEM` | Delete in the media bin | Yes |
| `media-playlist delete NAME` | The media playlist menu deletes immediately | Yes |
| `screen delete SCREEN` | Settings › Screens, the minus button | Yes |
| `theme delete THEME` | Delete in Themes | Yes |
| `bible remove NAME` | Remove in the Bibles window acts immediately | Yes |
| `song reload SONG --now` | Reload under a song changed outside SoftPresenter, or in Notices | No |
| `song keep SONG` | Keep mine under a song changed outside SoftPresenter, or in Notices | No |

The question of `media delete` says first where the items are still used ("Still used: 2 songs,
1 playlist."); so does its refusal without `--yes`. A room phone may delete media at a Room box
only, and never what is on the screens then.

The asks for `catalog remove`, `songbook remove`, and `voxlive`, `canva` and
`timelychurch disconnect` will apply once their commands open to pages. Today those commands
are done at the computer.

### Commands that say what they relied on

Pages and programs with the Control role may add `expect` to a command.

    {"type": "command", "id": 7, "args": ["playlist", "rename", "Sunday", "to", "Morning Service"],
     "expect": {"version": 41, "epoch": "snapshot-epoch", "parts": ["playlist"]}}

Use the epoch from the snapshot and the version the page had applied when it showed the
state the operator acted on. The version is an unsigned 64-bit integer. Name the [state parts](#the-state-part-by-part) the command
relies on, up to 16 names of at most 32 bytes each.

| Command | Parts to name |
|---|---|
| Rename the playlist in front or edit its items | `playlist` |
| Rename another playlist, reorder playlists or choose one by number | `playlists` |
| Step from the slide on screen or from an item in the playlist in front | `live` for the slide on screen, `playlist` for the playlist item |
| Show a slide of a Bible passage in the playlist by its number (`go --aim ITEM SLIDE`) | `passages` |
| Edit a song from the library or add it to the playlist in front | `library`, plus `playlist` for the add |
| Move or remove a picture or video from the bin | `bin` |
| Change a timer, message, prop, macro or screen | `timers`, `messages`, `props`, `macros` or `screens`, respectively |

SoftPresenter publishes the current state on the app's main thread before checking the named
parts, so changes at the computer count even if they were still waiting to be sent. Changes
to other parts leave the command free to run. Keep sending any command-specific revisions
such as `--rev` where the command calls for them.

If a named part changed after that version, the reply has `ok: false`, the text “That changed
since this page last showed it. Look again, then try.” and `data` such as
`{"moved": ["playlist"]}` naming the parts that changed. A version ahead of the app gets the
same refusal with all the named parts in `moved`, as does a missing or different epoch.
Show the refreshed state before the operator tries again.

An unknown part gets `ok: false`, `bad_request` and “This page asked about a part SoftPresenter
doesn't have: {part}.” with the part's name; so does, from a room phone, `outputs` or
`integrations`, which it is never sent. A malformed `expect` is refused with the command's id before the
app sees it. The Buttons role is refused if it sends `expect`. Omit the field for the usual
command behaviour. Refusal text follows the app's language.

A command may also name the things it relies on by their revisions, with `if_rev`: an object of
up to 32 keys `KIND:ID` (`song`, `playlist`, `theme`, `screen` or `layout`, and its id; a
playlist's is its name) to the revision the page read (`rev` in `songs`, `playlists --rev`,
`themes --rev`, `screens`, `stage layouts`, `song info`, and in a change's `data.changed`):

    {"type": "command", "id": 9, "args": ["slide", "text", "River Song", "1", "New words"],
     "if_rev": {"song:829a…": "5c1e…"}}

If one has moved on, nothing is done: `ok: false`, `code` `changed`, and `data` with `moved`
(the keys that moved) and `current` (each one's revision now, null for one that is gone). An
`if_rev` that isn't such an object, or a revision that isn't 1 to 64 characters of text, is
refused as `bad_request` before the app sees it. The app checks it after the role's policy and
`expect`. A page may name only the kinds of thing its role may read, by the list that gives their
revisions: a room phone can't name a `screen`, nor a program paired to read a `layout`. A
command or dry run that names one is refused as `refused_role` whatever the revision, and
whether or not the thing is there, with nothing of the thing in its reply.

### The live preview

With `"preview": true` in the hello (or `{"type": "preview", "on": true}` later; `false` stops
it), the page is sent what the audience sees as **binary messages**: one byte saying what it is,
then the picture. Byte `1` is the live preview: a 640 × 360 JPEG (a screen of another shape
keeps its own, with black beside it). It is the picture the
operator's own Program preview shows of the audience screens, read back on the server's own
thread, so it costs the screens nothing. It stays the audience's while the operator's preview
looks at the stage, and while the audience screens are switched off it is what they would
show (a video plays on in it). It is sent when it changes, at most ten a second (a playing
video, a fade), only the newest, and nothing while nobody watches.

One picture is on its way at a time. The server's one WebSocket ping (always empty) follows each
picture, and the next picture goes when the page has answered it (a browser does so by itself), or
after 5 seconds without an answer.
So a slow line gets fewer pictures, about one for each round trip, and replies and changes don't
wait behind a queue of them. Ask for the picture only while the page shows it: a phone's page
that hides it sends `"preview": false`.

    socket.binaryType = "blob";
    // on a Blob message: first byte 1 → URL.createObjectURL(blob.slice(1, blob.size, "image/jpeg"))

### Heartbeats

Every 15 seconds the server sends `{"type": "beat", "now": …}` and a WebSocket ping (use `now`
to keep the clock offset fresh, and to notice a dead connection: no beat for 30 seconds, close
and reconnect). The server closes a page it has heard nothing from (no message, no pong; a
browser answers pings by itself) for 45 seconds.

To know at once whether the connection still lives (a phone back from its lock), send
`{"type": "beat", "id": 7}`. The server answers `{"type": "beat", "now": …, "id": 7}` itself, however
busy the app is. `id` is a number of your own, or left out.

### Close codes

| Code | Why | The page should |
|---|---|---|
| 4401 | Signed out: the device was forgotten, or the password changed | go to `/login` (a paired program: say it must be paired again; the room phone: say it isn't running the room any more, or that it left, if it just asked to) |
| 4000 | Disconnected at the computer (Settings › Phone remote › Disconnect) | stay disconnected until the person asks to connect again |
| 1001 | Remote Control was switched off | reconnect with the usual pauses |
| 1009 | A message exceeded 64 KB | reduce the message size before retrying |
| 4008 | Too slow to take what it was sent, silent too long, or no hello in time | reconnect and resume |
| 4009 | The same page connected again (its `hello` had the same `page`): this is its old connection | nothing: the new one goes on |
| 1013 | Too many pages connected | try again later |
| 4409 | Another phone joined the room: this room phone is forgotten | say so, and offer nothing to reconnect; the person scans the room's code to join again |
| 4410 | The room was let go at the computer (`sp remote room release`): this room phone is forgotten | say so, and offer nothing to reconnect; the room's code is on its screen again |

An event stream ([below](#server-sent-events)) ends with a `closed` event carrying the same
`code` and `reason`.

## Reading the show from a program

An overlay, a dashboard or a confidence screen only reads. It can use the WebSocket as a page
does, or plain HTTP: the state when it asks, or the changes and the events as they come, as
Server-Sent Events. Either way its token goes as `Authorization: Bearer`
([connecting with the token](#connecting-with-the-token)), on a connection whose key it has
pinned ([pin the key first](#pin-the-key-first)).

### The Read role

Pair it at the computer with **`sp remote pair --read`** (the window has no control for it
yet). It is kept in the role **Read** (`you.role` `"read"`; `sp remote` lists it as
"(only reads)"), and forgotten as any device is. It reads the state, the events, the slide
pictures and the live preview, and sends only the commands that read:

- `help` and `status`;
- the lists: `songs`, `playlists`, `playlist [NAME]`, `libraries`, `library list`, `media`,
  `media-playlist [items NAME]`, `themes`, `screens`, `timers`, `values`, `value list`,
  `sources`, `source [list]`, `outputs`, `output [list]` (each output's id, kind and state,
  never where it sends), `messages`, `props`, `macros`, `groups`, `bibles`, `version [list]`,
  `audio [playlists]` and `notices`;
- a song's slides: `slides …`, `slide SONG N [--json]`, `slide item N SLIDE`;
- `bible text …` and `bible search …`.

Anything else, and `expect`, is refused in words before the app sees it ("A device paired to
read can't use “next”: it only reads.").

### The state over HTTP

The key's fingerprint, made into the form curl pins (`sp remote pair` prints the fingerprint):

    PIN=$(printf %s "$FINGERPRINT" | tr -d : | xxd -r -p | base64)
    curl -k --pinnedpubkey "sha256//$PIN" -H "Authorization: Bearer $TOKEN" \
      https://church-mac.local:4316/api/v1/now

(`-k` only because nobody vouches for the certificate; the pin is the check.)

- `GET /api/v1/state`: every part,
  `{"api": 1, "epoch": "Hk3…", "version": 41, "now": 1795370000123, "parts": {…}}`.
- `GET /api/v1/state/{part}`: one part,
  `{"api": 1, "epoch": "Hk3…", "version": 41, "now": …, "part": "timers", "value": […]}`; `404`
  for a part there isn't, and for a part the reader's role isn't sent (`outputs` and
  `integrations` to a room phone; `/api/v1/state` leaves them out for it too).
- `GET /api/v1/now`: the same for the [`now` part](#the-state-part-by-part).
- Each answer has `ETag: "<epoch>.<version>"` and `Cache-Control: no-store`. Send the tag back
  as `If-None-Match` and, while nothing has changed, the answer is `304 Not Modified` with no
  body, so a program asking every second costs almost nothing.
- `HEAD` gives the headers alone; any other method is `405`.
- While nothing else reads the state, the app publishes it for the request first (at most five
  times a second, for every request together), so an answer is at most a moment old.

### Server-Sent Events

    curl -kN --pinnedpubkey "sha256//$PIN" -H "Authorization: Bearer $TOKEN" \
      "https://church-mac.local:4316/api/v1/events?parts=now&events=slide.*,timer.*"

    event: snapshot
    id: Hk3….41.120
    data: {"type":"snapshot","api":1,"epoch":"Hk3…","version":41,"seq":120,"now":…,"you":{…},"parts":{"now":{…}}}

    event: change
    id: Hk3….42.120
    data: {"type":"change","version":42,"now":…,"parts":{"now":{…}}}

    event: event
    id: Hk3….42.121
    data: {"type":"event","seq":121,"at":…,"event":"slide.changed","data":{…},"by":{…}}

    : beat

- `parts` and `events` in the query are as in [subscribe](#choosing-parts-and-events), separated
  by commas (`%2C` and `%2A` are read as `,` and `*`). Left out, it is every part and no events.
  A list that can't be read is `400`.
- Each message is one line of JSON, the same as the WebSocket's, under `event: snapshot`,
  `change` or `event`. Its `id` is `<epoch>.<version>.<seq>`: what this stream has sent so far.
  Reconnecting with it as `Last-Event-ID` (a browser's `EventSource` does that by itself)
  starts with what was missed: a `change`, then the events, while the epoch is the same and
  every one of them is still kept; otherwise a snapshot.
- A `: beat` comment comes every 15 seconds. None for 30 seconds means the connection is gone.
- The stream ends with `event: closed`, `{"type": "closed", "code": 4401, "reason": "Signed out."}`,
  when the device is forgotten (4401), the stream is disconnected at the computer (4000) or
  Remote Control is switched off (1001), as the [close codes](#close-codes) say.
- A stream counts as a page connected (Settings lists it, with Disconnect), within the pages'
  [limits](#limits). A reader that stops taking what it is sent is let go once 8 messages wait
  and 10 seconds more have passed.
- In a browser, a page of this address can open `new EventSource("/api/v1/events?parts=now")`
  with its cookie. No other site's page can read the stream, or any `/api/v1/` answer: none
  carries an `Access-Control-*` header.

## Overlay pages

Web pages SoftPresenter serves for a streaming program's browser source: what is on screen,
drawn over a transparent background at any size (1920 × 1080 is one hundredth of the width to
the `rem`). They read the [`now` part](#the-state-part-by-part) as Server-Sent Events from the
address they came from, fade as it changes, and show nothing while they can't reach the app:
never an error. The pages are built into the app (`crates/sp-app/src/remote/overlay/`), with the
app's own bundled faces; nothing comes from anywhere else.

### The pages and their choices

| Address | What |
|---|---|
| `/overlay/` | The list of pages, each with its address to copy, in the app's language |
| `/overlay/words` | The slide's lines as a lower third (`style=full`: the whole picture, no plate) |
| `/overlay/song` | The song's title and its credits (`hold=8`: it leaves after 8 seconds; `credits=0`) |
| `/overlay/next` | What Next would show (`label=`: its heading, `0` for none) |
| `/overlay/timer/NAME` | A timer by its name: its figures, and a line that fills as it runs (`bar=0`, `label=`). The name exactly as written wins, then the first that differs in capitals or spaces. Without a name, `/overlay/timer`: the first timer in the list |
| `/overlay/value/NAME` | A live value by its name: a number, a bar toward `goal=`, or a line of words (`style=number`, `bar` or `text`; `label=`) |
| `/overlay/message` | The message on the screens, its `{Clock}` and `{Timer: NAME}` filled in, in any case and with or without spaces; nothing for a timer that isn't there |
| `/overlay/bug` | A corner mark: the picture chosen with `sp remote overlays logo FILE`, or `text=LIVE` |
| `/overlay/all?show=words,song,timer:NAME` | Several layers in one page, for one browser source |

Every page takes, after a `?`: `pos` (`top-left`, `top`, `top-right`, `left`, `center`, `right`,
`bottom-left`, `bottom`, `bottom-right`), `size` (percent, 30 to 300), `color`, `bg` and `accent`
(hex, 3, 4, 6 or 8 figures, no `#` needed), `font` (`sans`, `inter`, `mono`: the bundled faces),
`fade` (milliseconds, 0 to 5000), `margin` (the safe margin in percent, 0 to 20; 5 unless said),
`plate=0`, `upper=1`, `align`, `opacity`. In `/overlay/all` a choice for one layer is written
with its name before it (`song.pos=top-left`). `sample=1` shows sample words and reads nothing,
and `backdrop=1` puts a picture behind, both for lining a page up. A choice that can't be read is
passed over: it becomes a class or a custom property only after it is checked, and every word
the pages show is put in as text, never as markup.

Several sources in one program share one stream: the pages of one address in one browser elect
one of them to read (a lock and a channel of the browser's own) and it tells the rest, so a
scene of many overlays holds one connection (`own=1` makes a page read by itself). A stream
that is lost keeps the last picture for 4 seconds, then the page shows nothing, and tries again
every 6 seconds.

`now` carries for them, beside what it had: `song_credits`, `message_text`, `value_numbers`,
`value_data`, and each timer's `number`, `kind`, `days`, `overrun`, `by_itself`, `on_screen`, `held_seconds` and `local_offset_seconds`.

### On this computer: the listener

For a streaming program on the same computer, whose browser won't take the certificate made
here: **Settings › Phone remote › Overlays › On this computer**, or `sp remote overlays on`
([cli.md](cli.md#remote-control)). Off until then, and independent of Remote Control: it needs
no password, and works while Remote Control is off.

- It listens for **plain HTTP on 127.0.0.1 only**, at port 4317 unless changed
  (`sp remote overlays port N`, 1024 up; kept in `remote/overlays.json`). It is never bound to
  any other address, so no other device can connect. The address to open is
  `http://127.0.0.1:4317/overlay/` (the figures: `localhost` may be looked up as `::1`, where
  it doesn't listen).
- It answers `GET` and `HEAD` for the overlay pages, their files, the corner mark,
  **`GET /overlay/events`**, `GET /overlay/now` (the same, once, as JSON) and
  [your own pages](#make-your-own-overlay) under `/overlay/custom/`, and nothing else: no command, no sign-in, no pairing, no
  `/api/…`, no WebSocket, no slide picture. Any other path is `404`, any other method `405`.
- `/overlay/events` is a stream of `snapshot` events, each
  `{"type":"snapshot","api":1,"now":<ms>,"parts":{"now":{…}}}`, sent when what the pages draw
  changes, with a `: beat` every 15 seconds. It carries **only the keys of `now` the pages
  draw**: not `stage_message`, `stage_on`, the ids, or the sound. Whatever its query says, it
  gives no other part and no events. At most 16 streams and 48 connections at once.
- **`Host` must be `127.0.0.1:PORT` or `localhost:PORT`**, said once, else `421`: a page
  elsewhere that got its name pointed at this computer (DNS rebinding) reads nothing. A request
  with another page's `Origin`, or a `Sec-Fetch-Site` other than `same-origin` or `none`, is
  `403`. No answer carries an `Access-Control-*` header, and each says
  `Cross-Origin-Resource-Policy: same-origin`, `X-Content-Type-Options: nosniff` and a policy
  that lets a page load and connect to nothing but this listener.
- **What it doesn't keep out:** any program running on this computer, under any account, can
  read what the pages show (the words on screen, the timers, the live values). That is what it
  is for; it is why it is off until switched on, and why it gives nothing the screens don't show.

### From another computer: pairing a browser source

Over HTTPS, the overlay pages are Remote Control's (`https://church-mac.local:4316/overlay/`),
for a device remembered, and read `/api/v1/events?parts=now` with the browser's cookie. A
browser source has no way to send an `Authorization` header, and an address that carried a key
would be saved in scene files, shown in the streaming program's window and sent to anyone the
scene is shared with. So no address carries a secret: the browser source is **paired once, in
its own window**.

1. At the computer: **Settings › Phone remote › Overlays › Pair an Overlay**, or
   `sp remote overlays pair`. It opens a pairing to read (as `sp remote pair --read`) and shows
   its six figures.
2. In the streaming program, the browser source is given an overlay's address. Not yet
   remembered, it is answered `401` with a small page asking for the code (the card leaves by
   itself after three minutes, so it is never left on air). The code is typed there, in the
   program's window for interacting with the source.
3. The page sends `POST /api/overlay/pair` `{"code": "…"}`. It is `POST /api/pair` with three
   differences: the `Origin` must be there and this server's; **only a pairing opened to read is
   taken** (for any other the answer is `409`, and that pairing stays open, unspent and not
   counted wrong); and the token comes back **only as the cookie** a page carries
   (`__Host-sp_device`, `Secure; HttpOnly; SameSite=Strict`), never in the body.
4. The page loads again as the overlay. The browser keeps the cookie; the device is listed
   under Devices remembered as one that only reads, and Forget, Forget All or a new password
   lets it in no more (its stream ends, and the page shows nothing).

The browser source's browser must accept the certificate, as any browser must
([how a new device trusts it](#how-a-new-device-trusts-it)): one that refuses a certificate
nobody vouches for shows nothing at all, and no key in an address would change that. A
streaming program on the same computer uses [the listener](#on-this-computer-the-listener)
instead.

### Make your own overlay

A page of your own gets the same live data as the built-in ones. Put a folder with an
`index.html` into **`overlays` in SoftPresenter's data folder** (`sp remote overlays custom` says
where it is and lists the pages; `sp remote overlays custom example` writes the page below as
`overlays/example/`, never unasked and never over one that is there). With the listener on, the
folder `fundraiser` is served at `http://127.0.0.1:4317/overlay/custom/fundraiser/`, and the list
at `/overlay/` gives its address to copy.

- **On this computer only.** Your pages are served by [the listener](#on-this-computer-the-listener)
  and never over Remote Control (`https://…/overlay/custom/…` is `404`): a script of yours must
  not share the origin where a signed-in browser's cookie is.
- **Static files only**, of these kinds: `.html`, `.css`, `.js`, `.mjs`, `.json`, `.txt`,
  `.png`, `.jpg`, `.jpeg`, `.webp`, `.gif`, `.svg`, `.woff2`, `.woff`, `.ttf`, `.otf`; 16 MB a
  file at most. Names of folders and files are letters, figures, `-`, `_` and `.` (no spaces,
  none beginning with a `.`), at most five folders deep. There is no listing of a folder; a
  link that leads out of the `overlays` folder is not followed.
- **The page may hold its own script and style** (inline too), and loads and connects to
  nothing but the listener: fonts, pictures and data from the internet are blocked, so the
  page works with the network down. The bundled faces are at `/overlay/fonts/…` (as
  `/overlay/overlay.css` names them). Put only pages you trust there: a page reads what the
  screens show.
- **The data.** `new EventSource("/overlay/events")` gives a `snapshot` event when what is on
  screen changes, and reconnects by itself; `fetch("/overlay/now")` gives the same once:

      {"type": "snapshot", "api": 1, "now": 1797721491027,
       "parts": {"now": {"song": "Amazing Grace", "song_credits": "John Newton", "group": "Verse 1",
                         "words": "…", "lines": ["…"], "slide": 2, "slides": 8,
                         "next_kind": "slide", "next_group": "Verse 2", "next_words": "…",
                         "message": "…", "message_text": "…", "audience_on": true,
                         "timers": {"<id>": {"name": "Sermon", "started_at": 1797721489935, "counted_ms": 0,
                                             "total_ms": 1800000, "kind": {"type": "countdown", "seconds": 1800}}},
                         "values": {"Fundraiser": "$32,480"},
                         "value_numbers": {"Offering": 1250},
                         "value_data": {"Fundraiser": {"raised": 32480, "goal": 50000}}}}}

  The outer `now` is the computer's clock in milliseconds, for timers (a running timer has
  counted `counted_ms + (clock - started_at)`). `values` has, by name, the words the screens
  show for each [live value](cli.md#live-values); `value_numbers` the number itself where the
  value is one; **`value_data` what the value holds as JSON: a record's fields, a list's
  current item**. So a fundraiser kept as a record is `now.value_data.Fundraiser.raised` and
  `.goal`.

The example page, whole (`crates/sp-app/src/remote/overlay/example.html`): it shows one live
value and fades when it changes.

```html
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<title>My overlay</title>
<style>
  html, body { margin: 0; background: transparent; }
  #box { position: fixed; left: 5vw; bottom: 8vh; padding: 1.2vw 2vw; border-radius: 0.8vw;
         background: rgba(11, 13, 17, 0.82); color: #fff; font: 700 3.4vw system-ui, sans-serif;
         opacity: 0; transition: opacity 400ms ease; }
  #box.on { opacity: 1; }
  #label { display: block; font-size: 1.1vw; letter-spacing: 0.12em; text-transform: uppercase; color: #ffc400; }
</style>
<div id="box"><span id="label"></span><span id="words"></span></div>
<script>
  // Shows one live value by its name: /overlay/custom/example/?value=Building%20fund
  // (without ?value=, the first there is). Change anything: this file is yours.
  const name = new URLSearchParams(location.search).get("value");
  const box = document.getElementById("box");
  let shown = null;
  function show(now) {
    const values = now.values || {};            // by name: the words the screens show
    const key = name || Object.keys(values)[0]; // now.value_numbers[key]: the number itself
    const text = key && values[key] != null ? String(values[key]) : ""; // now.value_data[key]: a record's fields
    if (text === shown) return;
    shown = text;
    box.classList.remove("on");                 // fade out, change the words, fade in
    setTimeout(() => {
      document.getElementById("label").textContent = key || "";
      document.getElementById("words").textContent = text;
      box.classList.toggle("on", text !== "");
    }, 400);
  }
  const stream = new EventSource("/overlay/events"); // it reconnects by itself
  stream.addEventListener("snapshot", (event) => show(JSON.parse(event.data).parts.now));
  stream.onerror = () => { shown = null; box.classList.remove("on"); }; // nothing while the app is away
</script>
```

## The state, part by part

Each part is what the app already keeps, mostly the same JSON `sp` gives for the matching
command. Numbers are counted from 1, as `sp` counts them.

**`app`** — the app itself: the language its words are in, how that language writes numbers
and quotation marks (its `locales/<language>/format.json`), and what puts a slide on screen with
the pointer:

    {"app": {"language": "es", "slide_click": "one",
             "format": {"decimal": ",", "group": ".", "group_from": 5, "quote_open": "“", "quote_close": "”"}}}

`language` is `en`, `es`, `ru`, `uk` or `de`: the one chosen in Settings › Language, or, with
the setting on Automatic, the computer's (English when the computer's isn't one of these); never
`auto`. `group_from` is how many figures a whole number needs before it is grouped (Spanish writes
1234 but 13.613; English 1,234). It is sent again, in the same change as every part whose words
change with it, whenever the language changes ([above](#changes-and-versions)).

`slide_click` is Settings › Keys' Show a slide with: `one`, a click on any slide, or `double`, a
double-click (one click within the item on screen). It follows the key layout until somebody
chooses, and every role is sent it. SoftPresenter's own page follows it for the verses of its Bible
at a computer's width; its slides and a phone's page go by one tap either way. A page that doesn't
find it lets one click only pick. It is only read here: `keys click` sets it, for whoever may.

**`undo`** — the next step in each direction in the app's shared history, and whether a song is
open in the Edit view at the computer:

    {"undo": {"undo": {"can": true, "what": "a change to Amazing Grace", "by": "from Safari on an iPad"},
              "redo": {"can": false, "what": null, "by": null}, "editing": false}}

`can` says whether there is a step in that direction. With no step, `what` and `by` are both
`null`. Otherwise they describe the original change and who made it, in the app's language.
The device name is kept as it was when the change was made, so it is still there after the device
disconnects or is forgotten. `editing` is true for a song in the Edit view. A prop or stage layout
there leaves it false. While it is true, both commands are refused from a page. A step with
`"at_computer": true` is available only at the computer. Dim that direction's key on the page
even when its `can` is true.

**`live`** — what is on screen, and the switches beside it: `sp status --json`'s `data` less what
ticks (`timers`, `audio`, `token`), plus:

    {"live": {"song": "River Song", "slide": 2, "slides": 6, "click": 0, "clicks": 0, "words": "…", "kind": "song|passage|voxlive|catalog",
              "id": "<song id>", "number": 4, "playlist": "Sunday", "item": 3},
     "next_slide": 3, "words_hidden": false,
     "picked": {"song": "River Song", "slide": 4, "slides": 6, "kind": "song", "id": "<song id>"},
     "media": "Waves.mp4", "media_coming": "Harbour.png", "media_ndi_source": null,
     "backdrop": {"name": "Backdrop", "missing": false},
     "video": {"end_action": "stop", "starts_at": 0, "ends_at": 30, "volume": 100},
     "message": "Welcome", "props": ["Logo"],
     "audience_on": true, "stage_on": true, "selected_song": "…", "announcements": "…",
     "display_kept_awake": {"kept": true, "how": "…"},
     "media_playlist": "…", "playlist": {"name": "Sunday", "item": 3, "item_last_opened": "…", "listed": true},
     "continuous": false, "identify": false, "main_theme": "Built-in",
     "main_theme_built_in": true, "main_theme_label": "Incluido",
     "version": {"name": "Offering", "kept": false, "waiting": false},
     "build": 0, "builds": 0, "slide_id": "<uuid>", "thumb": "/thumb/<uuid>/usual/<look>.jpg",
     "live_item": 3, "last_item": 3, "next_item": 3, "advance_at": 1795370004000,
     "next": {"kind": "slide", "title": "River Song", "group": "Chorus", "words": "…"},
     "layers": {"slides": true, "media": true, "props": true, "messages": true, "audio": false, "announcements": false},
     "test_pattern": "ColorBars", "wall_test": null, "stage_message": {"text": "…", "on": false}, "captions": false,
     "version_id": "<uuid>"}

`wall_test` is null while the wall test picture is off, `{"screen": null}` while it is on every
screen, and `{"screen": "<uuid>"}` while it is on one.

`live.item`/`live.playlist` say which item of the playlist in front it was opened from (as the
window would), `live_item` which item the slide on screen is from (also when a page started it
with `--aim`; of a song or passage the playlist has twice, the copy it went on screen from, as
the window marks it; null with no slide on screen, and for a passage put there by
`bible REFERENCE --show`, unless the window's open item is that same passage). `last_item` is the
same for the slide last on screen: it stays once the screen is cleared, so a page that was away
meanwhile knows where the show is. With no slide on screen and an opened picture, video or media
playlist up, it is that item, which Next at the computer goes on from (also in a song whose words
were cleared over it, even once it has come off by itself): aim there, not at the song. A picture
taken off with no words cleared over it is `next_item` still, and Next at the computer puts it on
again, while an aim at `last_item` goes on in the song before it. It is null when the slide was from no item of
the playlist in front, and before anything has been shown. `next_item` is the item of the playlist
in front that Next at the computer acts on: the one open there, on screen or only lined up, or one a
command put up since; null when there is none (a library listed there, or a header open).
`build` is the click build step and `builds` how many the slide has (the same as `live.click` and `live.clicks`, but also there, as 0, with nothing on screen):
`show-all` shows them all, for whoever may send `next`. A step may show nothing: the presentation did
something there that isn't shown here; `advance_at` when the slide goes on by itself (null
if it doesn't, has already, or its Go to Next was cancelled under a main computer's picture at a Room box); `captions` whether VoxLive's captions are on screen; `version_id` the theme
version the screens draw in. A Bible passage on screen is `kind: "passage"`, and a song of the
song catalog shown from the find box and not in the library `kind: "catalog"` (with no `id` or
`number`), each with its title in `song`. `selected_song` is the song shown in the window, null
when none is (as after the one open was deleted once a slide had been shown). `main_theme` is the
main theme's name as kept; the built-in theme under the name the app gave it has `main_theme_built_in: true` and, when the
window calls it otherwise, `main_theme_label` ([built-in names](#built-in-names)).
`live.playlist` (the playlist in front) carries the same `name`, `built_in` and `label` as the
`playlist` part.

- `media_coming` is the name of what has been asked for on the media layer and isn't on the screens
  yet: a picture still being read, or a video that hasn't given its first picture. It is there only
  while there is one. The `media` part has its `id` too, in `coming`.
- `next` is what Next does now, for a page's Next key. It is for a page with nothing lined up:
  `next --aim` the item on screen (`live_item`), or a bare `next` when `live_item` is null. The
  same for every page; for a page with another item opened, that item is what its Next starts.
  With no slide on screen it answers the bare `next` only, which acts on the item open at the
  computer (`next_item`): an aim at that item does the same, and an aim at any other, `last_item`
  too, may do something else.
  A bare `next` with an item on screen is not it: that one starts from the item open at the
  computer, which may be another. So a button panel that sends a bare `next` must not show this
  as what its button does; one that sends `next --aim` with the `uid` of `live_item` may.
  Only in this part: `sp status --json` has no `next`. One of:

      {"kind": "slide", "title": "Harbour Lights", "group": "Chorus", "words": "Steady ground beneath us"}
      {"kind": "build"}
      {"kind": "end", "of": "item"}
      {"kind": "end", "of": "service"}
      null

  `slide`: this slide goes on screen, of what is on now or the first of the next item. `title` is
  its song's or passage's, `group` its group's name (null when it has none) and `words` the first
  line of its words (`""` on a slide with none). It is the slide Next puts on: that slide's own
  actions (a macro, or going on by itself) may move the show on straight after. `build`: the slide
  on screen goes on to its next click build; with its words hidden, Next brings them back too.
  `end`: nothing changes; `item` is the end of the song or passage on screen (with
  Continuous off, or from outside the playlist), or a picture, video or media playlist on screen
  with no slide on and Continuous off, `service` the end of the playlist. `null`: not
  known, or no slide: Next would be refused, would start a picture, a video or a media playlist,
  or would go into a passage whose Bible hasn't been read since the app started.
- `live.backdrop` is the configured backdrop's display name and whether its picture is missing,
  or `null` when no backdrop is set.
- `live.media_ndi_source` is the live media input's source name (a short name for a local
  capture input), or `null` without such an input.
- `live.display_kept_awake` gives the boolean `kept` and the app's description in `how`.
- `live.video` gives the video end action, playable range in seconds and volume (0–100), or
  `null` without a live video. The `media.video` part below also gives playback state and timing.

**`playlist`** — the playlist in front: `{"name", "number", "rev", "live_item", "items": […]}`
(and `built_in`, `label` for the untouched first playlist: [built-in names](#built-in-names));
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

**`passages`** — `{"split": 7}`: a number that goes up when the Bible passages of a playlist may be
other slides than before (another Bible template, once a change to it rests; a long passage split
only now; a Bible put in or taken out), and at no other time. Read a passage's slides again then,
and send a `go` for one of them by its number with
[`expect`](#commands-that-say-what-they-relied-on) naming `passages`: refused, the number would
have shown another verse. It comes in the same change as `playlist`, and another item going on
screen doesn't change it.

**`playlists`** — `[{"number", "name", "items", "rev", "order_rev", "front"}]` (and `built_in`, `label` for the
untouched first playlist). A playlist's items come on demand with `["playlist", "NAME"]`.
When using a number, send the list's `order_rev` as in `["playlist", "2", "--rev", REV]` or
`["playlist", "open", "2", "--rev", REV]`. This refuses requests made with an old playlist order.
With that revision, `playlist open` reads a number as a one-based place.
With editing allowed, `["playlist", "move", "2", "1", "--rev", REV]` moves the whole playlist and
`["library", "move", "Hymns", "up"]` moves a library. Places start at 1, and either takes `up` or `down`.

**`library`** — `{"songs": 214, "rev": "…", "libraries": […]}`. The songs come on demand:
`["songs"]` (all; fetch again when `rev` changes; each `{"number": 2, "title": "Harbour Lights", "id": "829a…", "changed_outside": false}`, where `id` is the song's stable id), `["library", "NAME"]`,
`["search", "WORDS"]` (what a page asks while somebody types: `["search", "--limit", "6", "WORDS"]`, the best six, found as the
find box finds them). A song's slides: `["slides", "<song id>"]` (`go` and `slide` take the id too); a playlist item's:
`["slides", "item", "3"]` (each slide with `id` and `thumb`).

**`bin`** — the media bin: `{"items": [{"number", "id", "name", "kind": "picture|video", "fit",
"loop", "poster": "/thumb/<id>/usual/<look>.jpg", "input": null, "sent": false, "refused": null}], "playlists": [{"id", "name", "items":
["<item id>"], "seconds", "off": ["<item id>"], "times": {"<item id>": 5}, "announce": false}], "by_id": true}`.
A media playlist's `items` array contains its bin item IDs in playlist order, including
switched-off items. An empty playlist has `items: []`. Its `seconds` is how
long it shows each picture when it plays, `off` the items switched off in it (passed over when
it plays, and still in it), and `times` the pictures and videos with a time of their own (a video's is the most it is shown:
the playlist goes on at the video's end if that comes first; a video not in `times` plays to its
end) (`sp media-playlist items|off|on|seconds|item-seconds` read and change them).
`announce` is true when it always plays on the Announcements layer. While a page shows that
playlist, a tap on a picture or video in it is then `["announce", "media-playlist", "<playlist id>",
"--from", "<item id>"]` (it starts there; what plays there already is left as it is). Its Play
is `media-playlist play` with its id, as for every other one: the app chooses the layer. A video input
goes behind the words as ever, and so does anything tapped outside that playlist. An app without
`announce` (an older one) doesn't know `--from` and refuses it; it takes `media show` and `media-playlist play`.
`by_id` says that the commands which name a bin item (`media show`, `media delete`, `media move`,
`media set` and the others) take the item's `id` in place of its number or name. A page should
send the `id` when `by_id` is there: an item's `number` changes whenever the bin is put in
another order, and a page's list can be a moment behind, so a number could name another picture
by the time it arrives. An app without `by_id` (an older one) takes only the number or the name.
An id of an item no longer in the bin is refused. The part is sent at once when the bin's order
changes or an item leaves it.
A video input in the bin (an NDI source, or a camera or capture card on the computer) has
`"poster": null` and `"input": {"id", "name", "computer", "kind"}`: `id` is the input's id as the `inputs`
part gives it, `name` its own name without the computer's, `computer` the computer it comes from
(`""` for one on this computer), `kind` is `network` (NDI), `device` (a camera or capture card on the
computer, which `inputs` never lists: missing there says nothing of it) or `airplay`. No picture of an input is sent.
`sent` is `true` for a picture or video sent from a page ([below](#pictures-and-videos-from-a-page)),
whose file is deleted with its item: a page says so before `media delete`.
`refused` says why a picture or video can't be shown now, in the app's language, as `media show`
would (its file is missing, can't be read or played here, or playing it failed); `null` when it can.
Asking for it all the same has a file that is there looked at again.

**`inputs`** — the video inputs on the network that a page may add to the bin:
`{"ndi": "found|looking|getting_ready|none|failed", "sources": [{"id": "in0f3a…", "source": "STREAM-PC (Camera 1)",
"name": "Camera 1", "computer": "STREAM-PC"}]}`. Only NDI sources on the network are listed; a
camera or capture card on the computer is added at the computer. `ndi` is `none` when NDI isn't
installed, `getting_ready` while the app fetches NDI by itself, `failed` when its finder couldn't start, `looking` for the first seconds of a search
(the list may still grow), `found` after. The computer looks for sources while a page has asked
in the last 15 seconds (`["inputs"]`), and while a page is connected and the bin has an NDI input in it, so a page's list and
its tiles stay current. Add one with `["media", "input", "add", "<id>"]` (or its full or short
name): the reply's `data` is `{"id", "number", "name", "source"}` of the new bin item. Names
only: a source's name never becomes a path, and no picture of it is sent.

**`media`** — what plays on the media layer:

    {"showing": {"id", "name"},
     "coming": {"id", "name"},
     "video": {"name", "playing", "loop", "mute", "duration_ms", "started_at", "position_ms",
               "end_action", "goes_on", "starts_at", "ends_at", "volume"},
     "input": {"id", "state": "waiting|showing|none", "since", "volume"},
     "ndi_muted": false,
     "media_playlist": {"id", "name", "step", "since", "advance_at"},
     "announcements": {"words", "step", "item", "since", "on_slide_screens"}}

`coming` is what has been asked for and isn't on the screens yet: a picture still being read, or a
video that hasn't given its first picture (`showing` names that video already). The screens keep
what they show until it comes. It is `null` when nothing is waited for.

`advance_at` is the app's time in Unix milliseconds when the playing media playlist expects
to advance. It is null while the current item has no countdown.

The video reports its playable range in seconds as `starts_at` and `ends_at`, and as `volume`
the level (0–100) every video plays at (Settings › Sound, VOLUME under the preview). `end_action` is `stop`, `clear`, `loop` or `next`. It is null
while a media playlist runs the video. `goes_on` is whether Next is pressed for it at its end: with
`next`, true, unless its own item is the one open at the computer or Next went on from it already,
when it is only taken off, as with `clear`. `ends_at` can be null while the file opens.
`media.ndi_muted` is the live NDI input's mute setting, or `null` without an NDI mute setting.

`input` says whether the video input on the media layer (`showing`) gives a picture: `waiting`
until its first one, for at most two seconds, and for up to three while the app connects it again; `showing` while it has one, whether the audience
screens are on or not; `none` when none came in that time, or when it was sending and stopped. A picture that comes later makes
it `showing` again. `since` is when its first picture came, on the app's clock in Unix milliseconds,
and `null` unless it is `showing`. `volume` is the level (0–100) it plays at, the one videos have. It is `null` with no
video input there, and for a camera or capture card that no screen or preview shows, which isn't
opened then. An app that doesn't send `input` knows nothing a page may say: show no lamp, no time
and no "Live" for it. An input not on the media layer has no state: a page is sent only its name.

**`audio`** — `{"track", "track_id", "playing", "paused", "length_ms", "started_at",
"position_ms", "volume" (0–100), "mute", "shuffle", "through", "loop", "crossfade" (seconds)}`.
`loop` is the Audio tab's Loop: after the last track the first plays again (with `through`
false, the track playing plays again). `audio loop on|off` and `audio seek TIME` are open to
the page like the rest of `audio`.

**`timers`** — `[{"id", "name", "kind", "words", "description", "days", "overrun", "clear_after_zero", "running",
"by_itself", "on_screen", "counted_ms", "started_at", "held_seconds", "local_offset_seconds"}]`.
`kind` is one of `{"type": "countdown", "seconds": 300}`, `{"type": "countdown_to", "hour": 10,
"minute": 30, "second": 0}` (a time of day, the computer's), `{"type": "elapsed", "start": 0,
"end": 600}` (`end` null for none); `words` is how `sp timers` says it ("counts down from 5:00").
A countdown to a time of day also has a localised `description` with the target in the
computer's 12- or 24-hour format. `days` are the days of the week it counts by itself on
(`["sun", "wed"]`, `[]` for none), and `by_itself` is true while it runs only because it is one
of them. It runs from the start of the day, stops when the day is over, and stands at zero from
its time until then: with `days`, the time left is worked out within the day ([Times](#times)). `on_screen` is
true while a screen shows the timer; one that is `by_itself` and not `on_screen` is best left out
where running timers are named, as the app's top bar does. `clear_after_zero` is true for a
countdown whose message, prop or slide box leaves the screens after it reaches zero.

**`values`**: the live values set up on the computer, as the `values` field of `sp status
--json` gives them. The part is the array itself, so a change carrying it is
`"parts": {"values": [{…}, {…}]}`, and the part is `[]` with no values set up:

    [{"name": "fundraiser", "kind": "record", "shown": null, "stale": false,
      "set_at": 1766059200000, "value": {"goal": 50000.0, "raised": 15200.0}},
     {"name": "needs", "kind": "list", "shown": null, "stale": false, "set_at": 1766059200000,
      "count": 2, "current": 1, "value": {"text": "Healing for Sam"}}]

`kind` is `text`, `number`, `picture`, `record` or `list`. `shown` is what a field naming only
the value shows, in the app's number format, or `null`. `set_at` is when it was set to
what it holds, in Unix milliseconds (its source saying the same again doesn't move it), or `null`
for a value never set. `value` is what it holds as JSON, or `null`
for a value never set; for a list, only its current item, with `count` and `current` (from 1)
beside it. A list never set has neither `count` nor `current`. An empty list has `count: 0`,
`current: null` and `value: null`. A stale value may still show its last data or a text of the
operator's. A path in a value's words (`shown`, a text, a picture's file, a record's field) that
starts in a home, volume or system folder (`/Users/`, `/home/`, `/Volumes/`, `/tmp/` and the
like, `file://`, a network share) or at a drive letter is cut to its file name, as everywhere in
the state: `/Users/sam/Pictures/goal.png` and `C:\Users\sam\goal.png` are sent as `goal.png`.
This part changes as the others do, including when a value goes stale or a list moves on its
timer. Treat an absent part on an older server as an empty list. The reply to `["values"]` or
`["value","list"]` is the same array with each value's `id` beside it and a list's every item
in `value`.

Both roles can send `["value","set","fundraiser.raised","15200"]`,
`["value","set-many","{\"fundraiser.raised\":15200,\"needs.current\":2}"]`,
`["value","clear","needs.2"]`, `["value","next","needs"]`, `["value","prev","needs"]`,
`["value","current","needs","2"]`, `["value","list"]` or `["values"]`. Send a path as one
argument and the words as one argument to keep their spaces and line breaks. `set-many` sets
all of its paths or none, and its reply's `data.changed` lists the paths that changed. The
screens show changes at most 30 times a second, the latest each time. The usual command limits
apply: a page sending more than 20 messages a second has the rest refused. A message is at most
64 KB. Paths, kinds and limits are in [the command line guide](cli.md#live-values).

**`messages`**, **`props`**, **`macros`** — as `sp messages|props|macros --json` give them
(which is on screen included). Each message has a Boolean `quick` field. It is `true` for the
message used by the typing field and `message show --text` and `false` for saved messages.

**`screens`** — `{"screens": [ … as sp screens --json (each with `"kind": "audience|stage"`), each with "tone": "good|trouble" ],
"audience_on", "stage_on", "identify"}`. `doing` is the screen's status in words.

**`outputs`** — each screen's output, by id, for a program that watches whether the screens
are going out (a dashboard, a stream's health light), read by its codes rather than words. Never
sent to a room phone ([the Room role](#rooms-the-qr-join-and-the-room-role)), nor is `integrations`:

    {"outputs": [{"id": "6f0c…", "name": "Lyrics stream", "kind": "audience",
                  "output": {"type": "ndi", "target": "Lyrics"}, "on": true,
                  "health": {"state": "trouble", "reason": "ndi_failed"}}]}

`output.type` is `automatic`, `display`, `window`, `ndi`, `decklink` or `none`; `target` is the
display's, NDI's or DeckLink output's name (`null` for the others). `on` is the screen's own
switch. `health.state` is `good` (showing or sending), `starting` (NDI or a DeckLink output on
its way), `off` (switched off, or going nowhere, as asked) or `trouble` (asked to show, and it
can't). `reason` is a code, the same in every language (`null` when good): `switched_off`,
`kind_off` (audience or stage switched off), `no_output`, `quiet_run`, `sending_black` (switched
off, NDI or DeckLink sends black), `display_disconnected`, `display_in_use` (the operator's
display, or another screen fills it), `ndi_unnamed`, `ndi_name_taken`, `ndi_not_installed`,
`ndi_failed`, `ndi_starting`, `decklink_taken`, `decklink_waiting`, `decklink_starting`. How many
watch an NDI output is never in it. A change is also said as a `screen.health` event.

**`integrations`** — the services SoftPresenter connects to, each `connected` and `syncing`:

    {"integrations": {"voxlive": {"connected": true, "syncing": false},
                      "timelychurch": {"connected": true, "syncing": false, "checked_at": 1795370000000},
                      "canva": {"connected": false, "syncing": false}}}

VoxLive is syncing while its captions are on screen; TimelyChurch while a check is under way
(`checked_at` is when it last answered one, milliseconds since 1970, or `null`); Canva while
designs are exported or brought in.

**`notices`** — the list under the app's status button, as the app keeps it (`notices.rs`):
`[{"id", "kind": "info|trouble|ask|keychain-denied", "text", "time" (seconds since 1970), "seen", "actions":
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

A `keychain-denied` entry is an amber warning in the app. Its `names` array lists the affected
sign-ins in order: `VoxLive`, `TimelyChurch`, `Canva Sync`. The entry keeps its id and time as
the list changes and disappears when the last sign-in is read. Try Again is available at the
computer, where macOS asks for permission.

**`mixer`** — the sound desk SoftPresenter holds the control connection of, if one is set up
(`sp mixer connect`):

    {"mixer": {"connected": true, "holder": "SoftPresenter", "status": "connected", "automations": false,
               "channels": [{"n": 1, "name": "Pastor", "muted": true, "level_db": -3.5}, …]}}

`connected` is true only once SoftPresenter holds the desk's connection **and** has read every
mute and level (a few seconds after connecting); until then, and whenever the connection is
lost, `channels` is empty, so nothing stale is ever shown as a mute. `holder` is
`"SoftPresenter"`, `"Another program"` when the desk refused, closed or never answered the
connection (it takes only one), or `null`. `status` is one word: `off`, `connecting`, `reading`,
`connected`, `refused`, `taken`, `silent`, `unreachable` or `lost`. `channels` are the desk's
inputs by number, each with the `name` given in SoftPresenter (`null` for none; the desk's own
names can't be read), `muted`, and `level_db`, its level in the main mix (`null` at −∞ or not
read). A channel the desk never answered for is left out, except the second of a pair set as
stereo-linked (`sp mixer link 7` for ch7+8), which is shown with its first's mute and level, as
the desk has them; a mute sent for it goes to the first. `automations` says whether rules may
mute and unmute by themselves. `["mixer", "status"]` replies with the same object as `data`,
with more beside it. A mute sent changes the part as soon as it is sent. The desk is then
asked for it again, a quarter of a second later and, while its answer differs, a few more
times over about seven seconds; if it still differs, the part shows what the desk answered. A
mute changed on the desk itself changes the part too.

**`atem`** — the video switcher, if one is set up (`sp atem connect`); it is only read:

    {"atem": {"connected": true, "status": "connected", "model": "ATEM Mini Extreme ISO",
              "program": {"input": 1, "name": "Host Cam"}, "preview": {"input": 2, "name": "Second Cam"},
              "in_transition": false, "tally": {"program": [1, 7, 8], "preview": [2]},
              "keyers": {"downstream": [{"n": 1, "on_air": true, "in_transition": false, "tie": false, "fill": 7, "key": 8}],
                         "upstream": [{"n": 1, "on_air": false, "fill": 3010, "key": 3011}]},
              "graphics_on_air": true, "stream": "streaming", "record": "idle"}}

`program` and `preview` are the first mix effect's own sources. `tally` is the switcher's own,
which also counts a keyer's fill and key while the keyer is on air, so use `program` for "which
camera". `graphics_on_air` says whether SoftPresenter's fill is on air. `stream` is `idle`,
`connecting`, `streaming` or `stopping`, and `record` `idle`, `recording` or `stopping` (`null`
on a model without). Not connected, it is `{"connected": false, "status": "off"}` (or
`connecting`, `reading`, `refused`). Neither part ever holds an address or the stream's key.

**`versions`** — `{"versions": [{"id", "name"}], "on": {"id", "keep", "waiting"}}`.

**`now`** — what is on screen and around it, flat, for an overlay or a button's label that reads
one field each. Every key is always there (`null` when it has nothing), and the values are plain
words and numbers. It is made from the other parts as they are published, so it never says
other than they do, and like them it never ticks: a time running says when it started
(milliseconds since 1970) and what it had counted before.

    {"now": {"song": "Amazing Grace", "song_id": "…", "song_credits": "John Newton", "item": 3, "item_uid": "…",
             "slide": 2, "slides": 6, "group": "Verse 1", "label": null,
             "words": "Through many dangers, toils and snares", "lines": ["Through many dangers,\ntoils and snares"],
             "words_hidden": false,
             "next_kind": "slide", "next_song": "Amazing Grace", "next_slide": 3, "next_group": "Verse 2",
             "next_words": "…",
             "media": null, "media_started_at": null, "media_duration_ms": null,
             "audio": null, "audio_started_at": null,
             "message": null, "message_text": null, "props": [], "stage_message": null,
             "audience_on": true, "stage_on": true,
             "timers": {"…": {"number": 1, "name": "Sermon", "started_at": 1795370000123, "counted_ms": 0, "total_ms": 1800000,
                              "kind": {"type": "countdown", "seconds": 1800}, "days": [], "overrun": false, "by_itself": false, "on_screen": true,
                              "held_seconds": null, "local_offset_seconds": null}},
             "values": {"speaker": "Pastor Lee", "offering": "$1,250"}, "value_numbers": {"offering": 1250}}}

- `song`, `song_id`, `slide`, `slides`: as `live` says them. `song_credits`: who wrote the song and
  who holds it, as one line ("John Newton · © 1779 A Publisher"), `null` when nothing is known. `item` is the item's number in the
  playlist in front, `item_uid` the item's own id there, while it is the one on screen.
- `group` and `label`: the slide's group and its label. `words`: the words as the screens show
  them; `lines`: each text box's words, its lines kept; `words_hidden`: the words are hidden. Of a
  slide that comes click by click, `words` and `lines` are those that have come so far.
- `next_kind` is what Next would do: `slide`, `step` (more of the slide on screen comes, or
  something on it leaves), `item`, `playlist_end` or `continuous_off` (`null` for nothing). `next_song`, `next_slide`, `next_group` and `next_words` say what it
  would show, as far as it is known. With `step`, `next_words` are only the words that come next: those of this step, or of the first after it
  that brings any, or the next slide's first ones.
- `media`, `message` and `props` as `live` has them; `message_text`, the message's own words
  with its tokens as written (`{Clock}`, `{Timer: NAME}`); `media_started_at` and `media_duration_ms`
  for a video; `audio` (the track) and `audio_started_at`; `stage_message`, the stage's message
  while it is up.
- `audience_on`, `stage_on`: whether those screens show anything.
- `timers`, by id: `number` (its place in the app's list, from 1), `name`, `started_at` (`null` while stopped), `counted_ms` before that, and
  `total_ms` for one with an end, and its `kind`, `days`, `overrun`, `by_itself`, `on_screen`, `held_seconds` and
  `local_offset_seconds` as the `timers` part has them. `values`, by name: the words the screens
  show for it; `value_numbers`, by name: the number itself, for a value that is one;
  `value_data`, by name: what it holds as JSON (a record's fields, a list's current item).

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

- the sign-in text for a wrong password, a missing password or too many attempts (`401`, `409`, `429`);
- refusals (`ok: false`) the app has words for: those the policy gives (what is done at the
  computer: "Elegir en la barra de menús se hace en el ordenador, no desde la página remota.",
  a command closed to pages), the server's own (too many commands, busy, no answer in time, a
  device signed out), a playlist changed since it was looked at, an item no longer there, a slide
  that isn't there ("River Song tiene 6 diapositivas; no hay diapositiva 9."). Other refusals that
  only the command line words (most usage lines, "No item called …") are still in English;
  show `text` whatever language it is in;
- `{"type": "error"}` texts;
- confirmation questions and their button labels in `data.ask`, and the notices and their
  answers' labels (as the window says them);
- the `undo` part's `what` and `by`, and Undo and Redo replies;
- a playlist item's `text`, in the `playlist` part and in `["playlist", NAME]` replies.

What stays as it is: names and words the church typed (songs, slides, playlists, headers),
words for the page to read (`kind`, `media_type`, `test_pattern`, `tone`, ids), and the
other `ok: true` replies' `text`, which is as the command made it. `sp` and the log are always in
English. A page can't change the app's language: `["settings", "set", "language=…"]` is refused.

## Times

Nothing that ticks is sent. Times are **milliseconds since 1970 on the server's clock**, and
every snapshot, change and beat carries the server's `now`. Keep
`offset = server_now - Date.now()` (fresh at each message) and compute:

- a **running timer**: `counted = counted_ms + (Date.now() + offset - started_at)`; then a
  countdown shows `seconds*1000 - counted` (below 0 only with `overrun`), a count up
  `start*1000 + counted` (stopping at `end`). A stopped timer has `started_at: null` and
  calculates its value using only `counted_ms`;
- a **countdown to a time of day** counts to the next time that time comes, over midnight too.
  While it runs, add `local_offset_seconds` to the server time in whole seconds and take it modulo
  86,400: the app's local seconds since midnight. `since` is those less the target (`hour * 3600 +
  minute * 60 + second`), modulo 86,400 so that it is never below 0: how long ago the time last
  came. For 12 hours after a target from 6:00 up to 18:00, and for 6 hours after any other, show 0
  (`-since` with `overrun`); from then on show `86400 - since`. (Up to 1.0.2 the app showed the
  target less the seconds since midnight, so a countdown to 0:00 stood at 0 all evening.)
  One whose `days` name any day never counts over midnight: while it runs, show the target less
  the local seconds since midnight, and 0 once that is below zero (as it is with `overrun`).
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
- `["go", "--aim", "<uid>", "#<slide id>"]`, `["go", "<song id>", "#<slide id>"]`: a song's slide
  by the `id` that `slides` gave, in place of its number. It goes up wherever it stands in the song
  by now; one that has been deleted is refused (`not_found`), and nothing goes up. A number shows
  whatever slide has it when the command comes, so a page always sends the id of the slide that was
  pressed. A passage's slides are made anew each time they are read, and their ids with them: send
  their number, with `passages` in `expect`.
- `["next", "--aim", "<uid>"]`, `["go", "--aim", "<uid>", "2"]`: the item named by its `uid` (the
  `uid` of the `playlist` part's item) in place of its number. It is found wherever it has been
  moved to, so `--rev` isn't needed (and is ignored); if the item is no longer in the playlist in
  front the command is refused: "That item is no longer in Sunday; look again and try once more."
- `["go", "<song id>", "2"]`: a song's slide from the library.
- `["next", "--going-on"]`, `["previous", "--going-on"]`, with or without an aim: Next or Previous
  only while a slide is on the audience's layer. With none there the app refuses it (`nothing_done`)
  and starts nothing, however late the page is told of a clear. The Bible page, on a phone and at a
  computer's width, always sends it, because the item a bare Next would start isn't seen there. An
  app that doesn't know the word refuses the command (`refused_here`); the page then says so, and
  never sends a bare Next in its place.

A press from a page that is a moment behind never throws the show back. When Next or Previous is
aimed at an item whose slide was on screen in the state the page has received, or has been since,
and the show has meanwhile gone on to another item, it goes on from the one on screen now: two quick
presses go two steps, and so do two phones pressing at once. The app learns what a page has
received from WebSocket pings, sent after a `snapshot`, a change of `live`, a picture of the live
preview and each heartbeat, one at a time: an answer says that what was sent before that ping has come. The pings are empty (older
Chrome writes a ping's bytes over the message before it). Browsers and WebSocket libraries answer
pings by themselves; a program that handles them itself must answer each with an empty pong. One
that never answers has its aim taken as it stands. With something from outside the playlist on screen by then (a reading, a
library's song), such a press is taken as the bare Next the page would have sent had it known.

Which item is open is still the page's to keep right: once it has been told of the item now on
screen, a Next aimed at the item before starts that one again. The rule is the window's (Next moves what the audience sees; opening an item only lines it
up), and the served page keeps it in one function, `remoteOpen` in `page/app.js`:

- The open item is the one on screen (`live_item`), whoever put it there: this page, another, the
  window, `sp`, or Next going on into the next song with Continuous on. So take it from every
  change, and from the snapshot on connecting, never the playlist's first song while something is
  on screen.
- On connecting with nothing on screen, `next_item` opens, so Next does what it does at the
  computer; without one `last_item`, and before anything has been shown the playlist's first song.
  With something from
  outside the playlist on screen, nothing opens: Next is sent with no `--aim`, also once the screen
  is cleared.
- With the screen clear, take `last_item` when it has changed since the last state you had and
  nothing is lined up: the show went on and was cleared while the page was away, and Next aimed at
  the item before would start that one again.
- When another playlist is put in front, with nothing of it on screen and nothing open, its first
  song opens. While something else is still on screen, Next goes on in that; once it is cleared,
  Next starts the first song. (Sent with no `--aim` it would go on in the last song shown, one of
  the playlist before.) Notice the switch by the `name` in `playlist`: `playlists` can come a
  second later.
- With no song in the playlist, its first picture, video or other item that can be started opens,
  never a header or a placeholder.
- An item opened on the page that isn't on screen is lined up: it stays the open one, whatever
  else the show does, until it goes on screen (a picture or video on the media layer or the
  Announcements layer: `media.showing`, `media.announcements.item`), is taken out of the
  playlist, or another is opened. A slide of an item put on screen from the page opens that item
  at once, before the reply. A connection lost and made again keeps it lined up only while the
  show is still on the item it was on: if the show has moved on, the lined-up item may have been
  up already.
- When the open item is taken out, the one on screen is open instead. With nothing of this
  playlist on screen none is, and Next is sent with no `--aim`: the computer's own Next, which
  goes by what is open in its window.
- While something from outside the playlist is on screen (a verse of the Bible page, a library's
  song) and nothing is lined up, the open item keeps its place in the list but Next is sent with
  no `--aim`: the computer's own Next. At the end of a library's song a command put up, and at the
  end of a verse, it starts the window's open item, from its first slide (after a verse, unless the
  window's Bible page is open). At the end of a library's song shown from the window, which has no
  item open then, that one stays there. With an item lined up, Next is aimed at it: the verse goes on,
  and that item comes after it. A slide the app refuses changes none of
  this: what was open before the tap is open again.
- A second Next waits until the first one's change has moved what is on screen (it comes right
  after the reply; half a second at most), so that it is aimed at what is on screen by then. Only
  one press waits, the last; the others are dropped, and a press of anything else drops it too.
- Following changes what Next is aimed at, not what the page shows: it never scrolls, changes the
  tab, or drops picks or the cue.

`first`, `last`, `group NAME` and `hotkey KEY` still act on the song the window shows (`first` and
`last` on what `go SONG`, `--aim`, `group NAME`, the song step of a macro a command started or `bible REFERENCE --show` put on
screen, until a song is chosen or a slide clicked in the window, whatever other item is opened there; a passage only while
it is on screen); from a page use `go --aim ITEM #SLIDE-ID` (or `go SONG #SLIDE-ID`), and `group NAME in SONG`.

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

The `live` part's picture shows what is on the screens: on a slide that clicks bring in step by
step it has only what has come by `build`, its look has four more digits for that, and the address
changes with each click. A slide's `thumb` in `slides` replies is always the whole slide.

- An address whose look is current: `Cache-Control: private, max-age=31536000, immutable`, an
  `ETag`, and `304` to `If-None-Match`.
- An address whose look isn't the current one (an old look, or one made up) draws nothing: the
  app compares first, and answers `307` to the address with the current look (`no-store`). So
  only the look a slide really has can make the app draw, and a stored picture is never served
  under another look.
- `503` when the picture can't be had now: the graphics had no time for it, a file on the slide is
  still being read, or more than 64 pictures are waiting. A request waits at most 5 seconds for its
  picture, and the app goes on with it for 20 more, so asking again after `Retry-After` finds it
  there. When the renderer failed at the slide, `Retry-After` is 60: the app tries it once a minute.
  In a browser, ask with a new `?…` at the end, which the app passes over: Safari keeps a picture
  once refused as refused until the page is loaded again.
- `422` when there is too much on the slide to draw it at all. It isn't tried again as long as the
  slide looks the same: stop asking, and show its words. The slide's `thumb` address changes when
  the slide does.
- `404` for a slide that isn't there (a Bible passage only listed, not opened, has no pictures
  yet; see step 2), and for a media bin item whose picture hasn't been read yet (the `bin` part
  gives it a new `poster` address once it has).

However many pages ask for the same picture, it is drawn once for all.

## Roles, and who you are

The snapshot's `you` says this page's client number, its device's name and its **role**, which
is its device's: `control` (everything above) for a page signed in with the password, and for a
program paired with editing allowed; `buttons` for a program paired to run the show only
([what Buttons may send](#what-buttons-may-send)); `room` for the room phone ([what Room may
send](#what-room-may-send)); `read` for a program paired to read ([the Read role](#the-read-role)).
The server refuses what a role doesn't allow before the app sees it, and the app asks again
before carrying it out (`crates/sp-app/src/remote/policy.rs`).
Settings › Phone remote lists the pages connected (device, address, since), with Disconnect.

## Limits

| What | Limit |
|---|---|
| Connections | 64 at once; 16 from one address |
| TLS handshake | 10 s |
| Request headers | 10 s, 16 KB, 64 headers; HTTP/1.1 only |
| A connection (not a WebSocket) | 2 minutes; one carrying an event stream, as long as its reader keeps taking what it is sent (25 s without taking anything, and it is let go); one a picture or video is being sent on, 4 hours, and it closes when the file is in |
| Sign-in and pairing body | 4 KB |
| Pages (WebSockets and event streams) | 16 at once; 4 from one device |
| Requests to `/api/v1/` | 10 a second per device (20 in a burst); past that `429` with `Retry-After: 1` |
| An event stream's reader | 8 messages waiting, then 10 s, then let go |
| A message from a page | 64 KB (more closes the socket) |
| Messages from a page (any kind) | 20 a second, 40 in a burst; past that a command is refused with its id, and every other message is left unanswered |
| Commands | 4 waiting per page, and 4 more that take something off the screens; 40 a second (80 in a burst) from all pages together; 15 s for an answer |
| Connecting | 12 pages a minute per device (10 at once) |
| Hello | within 10 s |
| Silence | 45 s, then closed |
| Writing to a slow page | 10 s, then closed (it reconnects and catches up) |
| Slide pictures | 2 drawn at once, 64 waiting (more are answered `503`); a request waits up to 5 s; 24 MB and 4,096 pictures kept; a version no theme has is drawn as the usual look |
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
window or `sp`) deletes its file too, unless another bin item, or a video
placed on a slide, a theme, a prop or a stage layout, still shows it. A file not
finished, refused or not added is taken away; what a stop leaves part way is taken away when
Remote Control next starts. The answer comes once the app has read the picture: one it can't
read is taken out of the bin and deleted, and the answer names it and says why. A file that takes
longer than 20 seconds to read is answered `200` with `"reading": true` in `data` ("was sent, and is
still being read"). While one is being read the device may send its next. A file sent never joins the media playlist open in the app's window. There is no largest file: one of any size is taken while 2 GB stay
free on the disk, counting the files under way. A picture may have 200 million pixels at most; a
larger one is added at the computer.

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
| `422` | The app couldn't add it, or couldn't read it (it is taken away); the text says why |
| `423` | The room's phone, or a program paired with the box, while the box's main computer is in control (asked again in the app once the file has come): "The main computer is in control of this room.", with `"main_in_control": true` in `data` |
| `429` | Two files are coming from other devices |
| `503` | No library folder on this computer |
| `507` | Less than 2 GB would be left free (or the free space can't be read), or it couldn't be written |

## The security model

Who is who: the operator at the computer (trusted with everything); a person on the network
with the password (trusted to run the show); a program paired at the computer, and anyone at
its buttons (trusted with its role: to read, to run the show, or with editing allowed as a page
signed in is); the room phone, the last phone to open the room's address (trusted to run the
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
| A program paired to read, or anyone with its token, changing anything | The Read role: Control's refusal first, then only commands on a short list in shapes that change nothing, and never `expect`; the role is chosen at the computer, never by the program |
| Another site's page using a signed-in browser (cross-site requests, cross-site WebSocket) | SameSite=Strict, HttpOnly cookie; `Origin` checked on the WebSocket (when the token is the cookie) and every POST; on `/api/v1/` a cookie request with another's `Origin` or a cross-site `Sec-Fetch-Site` is refused; no answer carries `Access-Control-*`, so none can be read from another site; sign-in needs JSON |
| A bearer token taken from a program | It is the program's: Forget, Forget All or a new password revokes it. It is kept only as SHA-256, compared in constant time, and never logged |
| DNS rebinding | `Host` must be the address the connection came in on |
| A secret in a browser source's address (saved in scene files, shown in the program's window, shared with a scene) | None is ever in one: a browser source is paired once with a code and keeps a cookie ([overlay pages](#from-another-computer-pairing-a-browser-source)) |
| A browser source's page given more than reading | `POST /api/overlay/pair` takes only a pairing opened to read, checked before the code is tried and again after; the cookie is a Read device, listed and forgotten at the computer |
| Another site's page, in a browser on this computer, reading the overlay listener | `Host` must be `127.0.0.1:PORT` or `localhost:PORT` (`421`); another `Origin` or a cross-site `Sec-Fetch-Site` is `403`; no `Access-Control-*`; `GET` and `HEAD` only; it serves only the overlay pages and the keys of `now` they draw |
| A person's own overlay page reaching files outside its folder, or the operator's cookie | Served by the listener on this computer only, never over HTTPS; every word of the path is letters, figures, `-`, `_`, `.` and never begins with `.`; the file must lie inside the `overlays` folder once links are followed; a short list of kinds, 16 MB at most, no listing; its policy lets it load and connect to the listener alone |
| Another program or account on this computer reading the overlay listener | Not kept out: it is off until switched on at the computer, and says only what the screens show |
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
| A page left open forever | Heartbeats, and closing after 45 s of silence; an event stream whose reader stops taking what it is sent is let go |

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
phone with `sp remote room release`); the room phone is sent the snapshot (the playlists,
the library's song titles, what is on screen, what each screen is doing, notices), as any page
is, less the `outputs` and `integrations` parts, and may type any words onto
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

**8. Extend Undo.** Add history steps for renames, screens, settings, macro steps, and the Edit
page's objects.

**10. Roles.** The Read role is built, for a program paired at the computer
([the Read role](#the-read-role)). Still to come: a page signing in to read with a second
password, and choosing a device's role in Settings.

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
4. Keep the open item, picks and cue in the page, the open item following what is on screen (see
   "The page's own state"); send `--aim UID` with Next and Previous, and `go --aim UID #SLIDE-ID`
   for Enter and clicks (a passage's slide by its number).
5. Send every action as a command with an id; show `reply.text` (always the app's words) when
   `ok` is false.
6. Compute times from `started_at` and `now` (never poll for them).
7. Load songs and slides on demand (`songs`, `slides item N`), pictures from `thumb` addresses.
8. Handle close codes 4401 (sign in again) and 4000 (stay disconnected).
