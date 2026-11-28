# Stream Deck support: a proposal (step 1, no code)

Status: **chosen by the owner on 2026-11-27** (answers below). Nothing is built yet.

## The owner's choices (2026-11-27)

1. **Order: the app side, then the Companion module (a), then the Elgato plugin (b).** Not c.
2. **What a paired device may do: chosen at pairing.** "Run the show only" (the Buttons role) is the default, and a switch at pairing also allows editing (Control, as the phone remote has).
3. **Pairing: a one-time code shown in the app**, never the Remote Control password.
4. **Repositories: under the owner's GitHub (esraell), MIT.** The owner signs in to Bitfocus's Developer Portal and Elgato's Maker Console. Everything is prepared for him, and he approves before anything is posted.

## Why

- The owner, 2026-11-26: "should be able to do everything via streamdeck too".
- He gave the reason: "they have streamdeck and their volunteers rely on that, well they wont need to get rid of it cuz we support it, thats the whole idea".
- The roadmap: "Stream Deck and Bitfocus Companion. Buttons that run the show, ideally through modules that already exist. Needs the network API."

## Already decided, and not reopened here

- **The owner's approach A (2026-11-26).** One engine (triggers → macros → steps). Every action goes through the one command handler and its policy. For Stream Deck, that means "our own Stream Deck plugin (Elgato SDK) and Bitfocus Companion module talking to the Remote Control API".
- **Buttons are set up in the Stream Deck app or Companion,** picking from our actions and macros.
- **Settings › Integrations only connects.** It has one card, "Stream Deck & Companion", among the Devices.

This proposal compares the brief's three options against that decision and recommends an order. Option c is included because the brief asks for it. Choosing it would change approach A for Stream Deck.

## What the app gives a button device today

Remote Control (`docs/remote-api.md`, step 1) already has nearly everything a button device needs:
- HTTPS on one port, local networks only.
- A password sign-in that gives a remembered-device token.
- **One WebSocket:**
  - a snapshot, then whole-part changes with versions;
  - the same commands as `sp`, with the same replies;
  - refusals in the app's own words.
- **Slide pictures** at `/thumb/…` addresses, 480 × 270 JPEG.
- **A live preview** as 640 × 360 JPEGs.
- **Limits,** close codes and heartbeats.
- **The state names everything:**
  - what's on screen: the song, slide, words, `next_slide`, thumb, and each layer on or off;
  - the playlist's items with stable `uid`s;
  - macros, messages, props, timers, media, audio, screens and notices.

**The commands a deck needs are all open to a signed-in device:**
- `next`, `previous`, `first`, `last`;
- `go`, `playlist go ITEM [SLIDE]`, `group chorus`, `hotkey KEY`;
- `clear slide|media|props|messages|audio|announcements|all`;
- `bible REFERENCE --show`;
- `media show|next|previous`, `video play|pause|restart|seek|loop|mute`, `audio …`;
- `message show|hide`, `prop show|hide`, `timer start|stop|reset`, `macro run NAME`;
- `audience on|off`, `stage on|off`, `stage message`, `test …`, `continuous on|off`.

**What it lacks for a button device:**
1. **A sign-in for a program, not a browser.** Today a program would post the Remote Control password and come out named "A browser" (`auth.rs::device_name` reads a browser's user agent). It would also have to keep the password to sign in again.
2. **A role narrower than Control.** `policy.rs` has one role, which can also delete songs (to the Trash), change screens and edit everything a page can. The enum was made for more arms (step 2, item 10).
3. **A way to be found.** Nothing advertises Remote Control on the network (Bonjour), so the address has to be typed.
4. **Group colours and keys** for colouring buttons as the app does (step 2, item 11, the `settings` part).
5. **Pictures beyond slides,** such as props and media posters (step 2, item 4b; the bin has posters already).

## The three options

### a) A Bitfocus Companion module

A JavaScript or TypeScript module (`@companion-module/base`) in its own repository. It signs in to Remote Control and keeps the WebSocket open.

- **What it can do:**
  - **Actions:** every command above. Dropdowns fill from the state: macros, playlist items, messages, props, timers, media, groups.
  - **Feedbacks:**
    - a key lit when its layer, message, prop or macro is on;
    - the live slide's or the next slide's picture on a key. Companion takes a `data:image/jpeg;base64,…` image, so we fetch the thumb and pass it on.
  - **Variables:** `$(softpresenter:song)`, `slide`, `of`, `words`, `next_words`, a timer's time left (worked out from `started_at` and `now`, never polled), and more.
  - **Presets:** ready-made buttons (Next, Previous, Clear All, one per macro, one per playlist item).
- **Surfaces:** Companion drives every Stream Deck model, and other surfaces such as Loupedeck and X-keys, plus its own web buttons, from one module. Many churches already run it.
- **What it needs from the app:** items 1 and 2 above, and 3 to be easy to set up. Items 4 and 5 make it nicer.
- **Install and pairing (for a volunteer):**
  1. In Companion, add a connection and search for SoftPresenter. Since Companion 4.0, modules install on demand from Bitfocus, with no Companion update needed.
  2. Type the computer's name, or pick it from the list once item 3 exists.
  3. In SoftPresenter, open Settings › Integrations › Stream Deck & Companion › Pair a Device. It shows a code and the key fingerprint.
  4. Type the code into Companion and check the fingerprint matches.
  5. Pick presets.
- **Platforms:** Companion runs on Windows, Mac and Linux (and a Raspberry Pi). The deck may sit on another computer, so a church can keep its Companion box as it is.
- **Maintenance:**
  - One module covers every surface.
  - Each release is reviewed by Bitfocus volunteers through their Developer Portal. The repository is requested there and named `manufacturer-product`.
  - Its runtime follows Companion's Node versions (`node22`/`node26` in the manifest).
  - New app commands appear when we add them to the module.
- **Costs:**
  - A new public repository, which needs the owner's yes, and a Bitfocus Developer Portal sign-in.
  - People must install Companion, and close Elgato's own app (both can't drive the same deck).

### b) An Elgato Stream Deck plugin

A Node.js plugin (`@elgato/streamdeck` v2, SDK version 3), packed as a `.streamDeckPlugin` and listed on Elgato's Marketplace through the Maker Console.

- **What it can do:**
  - **Actions:** the same commands, with a settings panel per key (a Chromium page) to pick the macro, item or layer.
  - **On the key:** `setImage` shows the live slide's picture, and titles show the song and slide.
  - **Dials on the Stream Deck +:** seeking a video and the volume.
- **What it needs from the app:** items 1 and 2 above. A plugin usually runs on the same computer as SoftPresenter, so it could connect to `localhost`. That still needs Remote Control listening, today on every network. See "This computer only" in the security model.
- **Install and pairing:** install from Marketplace, or double-click the `.streamDeckPlugin` file. Drag a SoftPresenter key onto the deck and pair it once, in the plugin's settings, the same way as a.
- **Platforms:** **Windows and Mac only.** Elgato has no Stream Deck app for Linux.
- **Maintenance:**
  - Elgato's review for each listing.
  - From 2026 Marketplace asks new plugins for DRM, Stream Deck 6.9 or later and SDK version 3.
  - Node versions are chosen by the Stream Deck app.
  - It only covers Elgato decks.
- **Costs:** an Elgato Maker Console account and a new public repository.

### c) Native support in the app

The app opens the deck over USB (HID) and draws the keys itself, set up in Settings › Keys and triggers, like keys and MIDI.

- **What it can do:**
  - Everything, with no network at all: the command handler is called directly.
  - Pictures straight from the painter, and no pairing.
- **What it needs:**
  - **A new crate,** which needs the owner's yes: `hidapi`, or `elgato-streamdeck` on it.
  - **A key-layout editor in the app.** That's design work for spDesign, and a large one: pages, folders, icons.
- **Platforms:**
  - All three.
  - On Linux the `.deb` must install a udev rule so a normal user can open the deck.
  - On Windows and Mac, Elgato's app or Companion, if running, holds the deck. It's one or the other, and churches that already have buttons set up there would lose them.
- **Maintenance:**
  - We follow each new Elgato model's HID details ourselves.
  - We'd rebuild in Rust a button editor that Elgato and Companion already have, which goes against "ideally through modules that already exist".
- **Security:** the smallest surface. The keys are as trusted as the keyboard, and nothing listens on the network.

### Side by side

| | a) Companion module | b) Elgato plugin | c) Native in the app |
|---|---|---|---|
| Fits what churches already run | Yes: their Companion setup stays | Yes: their Elgato app stays | No: replaces both for that deck |
| Devices | Every Stream Deck, plus Loupedeck, X-keys, web buttons | Elgato decks only | The decks we write support for |
| Deck on another computer | Yes | No (same computer as the Elgato app; it may reach SoftPresenter on another) | No |
| Windows / Mac / Linux | ✔ / ✔ / ✔ | ✔ / ✔ / ✘ | ✔ / ✔ / ✔ (with a udev rule) |
| Network exposure | Remote Control on the LAN | `localhost` (or the LAN) | None |
| New in the app | Pairing, a role, a name; Bonjour | The same | A crate, a USB driver, a key editor |
| Outside our repo | A module repo; Bitfocus review | A plugin repo; Elgato review, DRM | Nothing |
| Size | Medium | Medium | Large |

## The security model (all three)

Principals, most trusted first:
1. **The operator at the computer.** Trusted with everything.
2. **A paired button device:** the Companion host, or the plugin on the operator's computer. It runs the show.
3. **Anyone who can press its keys,** or who can open Companion's own web page. Companion's admin page is on the LAN, and has a password only if the church sets one. Such a person gets exactly the paired device's power, whatever our password says.
4. **Anyone else on the network.**
5. **Web pages in any browser.**

The harm that matters most is **the wrong thing on the screens in a service**, then losing the library or settings. After that come the computer's files and the keys kept in it.

| Threat | Design answer |
|---|---|
| The Remote Control password kept in third-party software. Companion's database and exports; the Elgato app's settings files | **Pair, don't store the password.** The operator opens a pairing window at the computer, and the app shows a one-time code. The device trades the code for its own **device token**, and keeps only that: in Companion's `secret-text` secrets (left out of exports), and in the plugin's global settings. The token is revocable in Settings like any device, and named for what it is ("Companion on studio-pc", "Stream Deck plugin on Windows"), not "A browser" |
| A paired device, or anyone at its keys, can do more than run the show | **A narrower role, "Buttons".** A new `Role` arm in `policy.rs`, built the way `OPEN` is built: an allowlist, where everything new is closed until it is listed. It can read the state, run the show (the commands listed above), run macros, and show or hide messages, props and timers. It **can't** delete, make or change songs, slides, playlists, themes, screens or settings, and it can't use anything Control can't. The window's own show-running switches stay open, though they are remembered: Continuous, a stage screen's layout, and the audio player's shuffle, play-through, loop and crossfade. They are flipped during a service, change no content, and the same key flips them back (ruling, 2026-11-28). The owner decides whether pairing offers Control as well (see questions) |
| Someone on the network posing as the app to catch the code or token (the certificate signs itself) | **Pin the key.** At pairing, the device shows the key fingerprint it connected to, and the app's pairing window shows its own; the person checks they match. The device keeps that pin and refuses a connection whose key differs, saying so. The check is a pin compare, never "accept any certificate". This trusts the first connection, as step 1 already does for browsers |
| Guessing a pairing code | A code works only while the pairing window is open at the computer, for 2 minutes, once. Five wrong codes from anywhere close the window. The wrong-password waits apply too |
| Companion's own page open to the whole network | Outside our control, and said plainly on the card and in the setup steps: **set Companion's admin password; keep Companion on the staff network.** The Buttons role limits what that can cost |
| Text from the app in the device's own UI (song titles, slide words, names, notices: somebody's typing) | Passed as plain values. A Companion variable value is never built into an expression. In the plugin's Chromium settings page, `textContent` only, never `innerHTML`, as the remote page does |
| Remote Control listening on every network only so a plugin on the same computer can connect | A **"This computer only"** choice for Remote Control (127.0.0.1, as a quiet test copy already does), for churches whose only remote is a deck plugged into this computer |
| A stuck key or a looping trigger flooding the show | The existing limits: 20 messages a second per connection, 4 commands waiting, and 15 s for an answer. The device draws from changes, so it never polls |
| A device that's lost or a person who's left | Forget it in Settings: its connection closes at once. A new password forgets every device, paired ones included |
| c only: a USB device that isn't a deck | The same boundary as a keyboard (physical access); reports are fixed-size and bounded; the Linux rule covers only Elgato's vendor id |

Not checked yet:
- **The plugin and the local socket.** The plugin could use the local control socket (`ctl.sock`, same user, no network) instead of Remote Control. On Windows the app's socket is an AF_UNIX file, and it's not known whether Node in the Stream Deck app can open one. That socket also has no pushed changes.
- **Companion's variables with app text.** Whether a value containing `$(…)` stays plain text everywhere in Companion still needs a check in Companion itself.

## Recommendation

**First a, then b, both on one small shared JavaScript client** for sign-in and pairing, the key pin, reconnect and resume, and the state. **Not c, for now.**

1. **App side first, in this repository:**
   - pairing codes, which give a named device token;
   - the **Buttons** role;
   - the name a program gets;
   - "This computer only";
   - a Bonjour advertisement (`_softpresenter._tcp`, with the port and key fingerprint);
   - `docs/remote-api.md` updated.

   Each is tested server-side like step 1. These help a, b and any later remote.
2. **The Companion module (a).** It reaches every deck a church already owns, on any system, including a Companion box elsewhere in the building. A church that already runs Companion can use it at once, without changing its hardware.
3. **The Elgato plugin (b).** For the many small churches with one Stream Deck plugged into the presentation computer and Elgato's app. It reuses the client from 2.
4. **c** only if churches ask to drop the extra software. It would come with a key editor from spDesign and a crate the owner approves.

**UI** (the Stream Deck & Companion card in Settings › Integrations and the pairing window) goes to spDesign with the owner's words before it's built.

## Questions for the owner

1. **Which option, in which order?** Recommended: a, then b, not c.
2. **Two new public repositories** (the Companion module, then the Elgato plugin). Under your GitHub account, and with which licence? Companion's modules are mostly MIT; the app is GPL-3.0-or-later, and either works over the network. Who signs in to Bitfocus's Developer Portal and Elgato's Maker Console?
3. **What a paired device may do.** Only "run the show" (recommended), or a choice at pairing that also allows editing?
4. **Pairing with a code shown in the app,** rather than typing the Remote Control password into Companion. Recommended.
