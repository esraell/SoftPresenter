# Stream Deck, the app side: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A program such as a Companion module or a Stream Deck plugin pairs with Remote Control using a one-time code shown in the app. It gets a named device token whose role is chosen at pairing: Buttons (run the show) or Control.

**Architecture:**
- **What's added:** pairing codes, roles per device, a Buttons arm in the command policy, a "This computer only" choice for where Remote Control listens, and a Bonjour announcement.
- **Where:** in `remote.rs` and `remote/`. Programs then use the WebSocket, the slide pictures and the commands exactly as pages do, with the token sent as the same cookie.
- **The UI** (pane and Integrations card) waits for spDesign's drawing.

**Tech Stack:** Rust: axum, rustls, ring (randomness and hashes), serde. `mdns-sd =0.22.0` is used in Task 6 only, per the ruling there.

**Spec:** `docs/superpowers/specs/2026-11-27-stream-deck.md`: "The owner's choices", "What it lacks for a button device" and "The security model". `docs/remote-api.md` is the API as it stands.

## Global Constraints

- **Where the changes go:** keep app changes in `crates/sp-app/src/remote.rs`, `crates/sp-app/src/remote/` and new files there. dev.29 is landing changes in `main.rs`, settings and the page bundle; leave those alone.
- **Roles:**
  - a device that signed in with the password stays **Control**;
  - a paired device's role is what the operator chose when opening the pairing: **Buttons** by default, Control only with "also allow editing" (`--editing`).
- **Pairing codes:**
  - **6 digits**, drawn uniformly from the system's random source;
  - valid **120 s**, **once**; **5 wrong codes** from anywhere close the pairing;
  - the per-address waits of `auth::Guard` apply before a code is looked at;
  - opening a new pairing replaces the open one.
- **Tokens and names:** a paired device keeps only its token's SHA-256, like every device. It counts toward `MOST_DEVICES` (50), and a new password forgets it.
- **The rule for Buttons:** a command shape that only **reads**, or that changes only **what is on the screens, what plays, or whether something is shown**, is open. A shape that **makes, deletes, renames, moves, edits or sets** anything kept is closed. Buttons is always a subset of Control.
  - **Exceptions, open by name:** the window's own show-running switches, though remembered: `continuous on|off`, `stage layout SCREEN LAYOUT`, `audio shuffle|through|loop|crossfade` (ruling, 2026-11-28).
  - **A row may allow any second word (`*`) only where that word is a free name or a flag.** A command with a fixed set of sub-commands lists them, so one added later stays closed.
- **Strings:** every new string goes through `t()`/`tf()`, with es, ru and uk in `crates/sp-app/locales/{es,ru,uk}/remote.json`, inserted as lines, never by re-serialising.
- **Commits:** in the repo's style, ending with only `Co-Authored-By: Claude <model> <noreply@anthropic.com>`. Never push. Never a bare `sp`.
- **Builds:** on the mini-server in `~/sp-build/streamdeck`, through `~/sp-build/bin/slot`, with `CARGO_INCREMENTAL=0` and `-j 2` until the session in charge says dev.29's gate is through. Stop below 40 GB free (it was 50 GB on 27 Nov).
- **Each task's check:**

  ```
  ~/sp-build/bin/slot env CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 SOFTPRESENTER_QUIET=1 cargo nextest run -p sp-app -E 'test(/remote/)'
  ```

  The full gate plus Windows and Intel Mac clippy run at the end (AGENT-RULES).
- **CHANGELOG:** lines under `## Unreleased`, in its required shape.
- **Security:** load `security-audit` for Tasks 2 and 3. The branch gets an independent security review before merging.

## Review Focus

1. **A pairing that's open when Remote Control is switched off** must close: switched on again, the old code is refused. Task 4 test.
2. **Two programs typing at once,** one right and one wrong, both in the same second. Exactly one device is made; the code is spent, and the other is refused. Task 3 test.
3. **A program's name with control or direction characters, or 10,000 characters long:** cleaned and cut to 60 before it's kept, logged or shown. Task 2 test.
4. **A paired Buttons device on an open WebSocket when a new password is set:** closed with 4401, like a page. Task 3 test.
5. **Pairing when 50 devices are already remembered:** refused in words, and the code isn't spent, so the operator can forget one and the same code still works within its 2 minutes. Task 3 test.

---

### Task 1: The Buttons role and what it may send

**Files:**
- Modify: `crates/sp-app/src/remote/policy.rs`: the `Role` enum (line ~20), `refusal` (~163), and tests.

**Interfaces:**
- **Produces:**
  - `pub enum Role { Control, Buttons }`, which derives `Serialize, Deserialize` with `#[serde(rename_all = "lowercase")]` and `Default` (= `Control`);
  - `Role::word()` gives `"control"` / `"buttons"`;
  - `refusal(Role::Buttons, args)` gives `control_refusal(args).or_else(|| buttons_refusal(args))`.
- **Produces:** `pub const BUTTONS_OPEN: &[(&str, &[&str])]`: a first word, then the second words open to Buttons. `&["*"]` means any second word, for commands that have no sub-commands that keep anything.

- [ ] **Step 1: Write the failing tests** in `policy.rs`'s tests module:
  - **`buttons_run_the_show`:** `refusal(Role::Buttons, …)` is `None` for each of:
    - `next`, `previous --aim 3 --rev r`, `go "River Song" 2`;
    - `playlist go 3 2`, `playlist open 1`, `group chorus`;
    - `clear all`, `clear media`;
    - `bible John 3:16 --show`;
    - `media show 2`, `media next`, `video pause`, `video seek 10`, `audio play`, `audio volume 50`;
    - `message show Parking`, `message hide`, `prop show Logo`, `prop hide Logo`;
    - `timer start Sermon`, `timer reset Sermon`, `macro run Opening`;
    - `audience off`, `stage on`, `stage message hello`;
    - `test bars`, `continuous on`, `announce stop`;
    - `version Offering`, `media-playlist play Walk-in`;
    - `status`, `songs`, `slides item 3`, `playlist 2`, `macros`, `timers`.
  - **`buttons_never_make_change_or_delete_what_is_kept`:** `refusal(Role::Buttons, …)` is `Some` for each of:
    - `song delete X --yes`, `song new X`, `song rename X Y`;
    - `slide style X 1 1 weight=bold`;
    - `playlist add X`, `playlist remove 2`, `playlist new Y`, `playlist delete Y --yes`;
    - `macro new M`, `macro add M clear all`, `macro delete M`;
    - `message new N`, `message set N text=hi`, `prop new P`, `timer new T countdown 5`, `timer delete T`;
    - `theme new Christmas`;
    - `screen set S output=window`, `settings set continuous=on`;
    - `media delete 2 --yes`, `media set 2 loop=on`;
    - `bible rows KJV`, `bible options verses=off`;
    - `stage frame L 1 x=1`, `stage picture L off`;
    - `undo`, `redo`, `notices clear`.

    Each refusal's text is `"A device paired to run the show can't use {command}; pair it again with editing allowed."` (key `remote.refused.buttons`).
  - **`buttons_is_never_more_than_control`:** for every line in both lists above, and every line the existing `running_the_show_is_open` and `files_keys_the_menu_and_waits_are_closed` tests use, if Control refuses it then Buttons refuses it.
  - **`every_open_command_is_open_or_closed_to_buttons`:** every word in `OPEN` appears as a first word in `BUTTONS_OPEN` or in a new `BUTTONS_CLOSED: &[&str]`, and none appears in both. This works like `every_command_the_app_knows_is_open_or_closed`.
- [ ] **Step 2: Run them, and see them fail** with the check command (filter `test(/policy/)`). Expected: they don't compile (no `Role::Buttons`).
- [ ] **Step 3: Implement** `Role::Buttons`, `BUTTONS_OPEN`, `BUTTONS_CLOSED` and `buttons_refusal(args: &[String]) -> Option<String>` by the rule in Global Constraints, reading each command's sub-commands in `docs/cli.md`.
  - `playlist` is open only bare, with `go`, with `open`, or with a second word made only of digits.
  - `bible` is open with a reference, and with `search`, `text` and `history`.
  - `status --wait` stays refused (by Control).
- [ ] **Step 4: Run them, and see them pass,** together with the whole existing `policy` module.
- [ ] **Step 5: Commit:** "Remote Control: a Buttons role that runs the show and keeps nothing".

### Task 2: Pairing codes, and devices that keep their role

**Files:**
- Modify: `crates/sp-app/src/remote/auth.rs`: `Device` (~59), `Store` (~82), new `Pairing`, new `program_name`, and tests.

**Interfaces:**
- **Consumes:** `policy::Role` (Task 1).
- **Produces:**
  - `Device` gains `#[serde(default)] pub role: Role`. Files from before load as Control.
  - Constants `pub const PAIRING_DIGITS: usize = 6;`, `pub const PAIRING_LASTS: Duration = Duration::from_secs(120);`, `pub const PAIRING_WRONG_CLOSES: u32 = 5;`.
  - `pub struct Pairing`, with these methods:
    - `open(role: Role, now: Instant) -> Result<Pairing, String>`;
    - `code(&self) -> &str`;
    - `role(&self) -> Role`;
    - `left(&self, now: Instant) -> Option<Duration>`, which is `None` once run out;
    - `try_code(&mut self, typed: &str, now: Instant) -> PairTry`, which marks the pairing spent on `Right`;
    - `unspend(&mut self)`, for when the device couldn't be remembered.
  - `pub enum PairTry { Right(Role), Wrong { closed: bool }, RunOut }`.
  - `Store::remember_paired(&mut self, name: &str, role: Role, ip: IpAddr) -> Result<(String, String), String>` returns (token, id). It applies `forget_unused` and `MOST_DEVICES` exactly as `remember` does. It needs no password check, because the code was the proof.
  - `pub fn program_name(asked: &str) -> String`.
  - **Ruling, 2026-11-28 (Task 2's review):**
    - **Paired devices are kept in their own list,** `Saved.paired: Vec<Device>`, with `#[serde(default)]`. `Saved.devices` holds only password sign-ins, which are always Control.
    - **Why:** an older build ignores and drops `paired`, so it refuses a paired device instead of letting it in as Control.
    - **Both lists** are searched by `device_of`, cleared by `forget`, `forget_all` and `set_password`, and pruned by `forget_unused`, and they count together toward `MOST_DEVICES`.
    - **`program_name`** also turns these invisible format characters into spaces: U+00AD, U+061C, U+180E, U+200B–U+200F, U+2060–U+2064, U+206A–U+206F, U+FEFF, U+FFF9–U+FFFB, U+E0001 and U+E0020–U+E007F.

- [ ] **Step 1: Write the failing tests:**
  - **`a_pairing_code_is_six_digits_and_works_once_within_two_minutes`:**
    - `open(Role::Buttons, t0)`: the code is 6 ASCII digits;
    - `try_code(code, t0 + 119 s)` gives `Right(Buttons)`;
    - a second `try_code` with the same code gives `RunOut`, because a used pairing is spent;
    - a fresh one at `t0 + 121 s` gives `RunOut`, and `left` is `None`.
  - **`five_wrong_codes_close_the_pairing`:** four wrong give `Wrong { closed: false }`; the fifth gives `Wrong { closed: true }`; then the right code gives `RunOut`.
  - **`codes_are_spread_over_every_six_digit_number`:** of 2000 codes, all are 6 digits, at least 1990 are distinct, and the first digits cover 0–9. This checks for rejection sampling with no modulo bias.
  - **`a_paired_device_is_kept_with_its_role_and_only_its_tokens_hash`:**
    - `remember_paired("Companion on studio-pc", Buttons, ip)`;
    - the device's `role` is `Buttons` and its `name` is as given;
    - its `token` field is not the token;
    - `device_of(&token)` finds it;
    - the store read again from disk still has `Buttons`.
  - **`a_device_saved_before_roles_is_control`:** a `settings.json` written without `role` loads with `Role::Control`.
  - **`a_new_password_forgets_paired_devices_too`.**
  - **`a_programs_name_is_cleaned_and_cut`:**
    - `program_name("Companion\u{202e}evil\n\t on  pc")` gives `"Companion evil on pc"`: the direction override is dropped, and control characters and runs of spaces become one space;
    - `program_name(&"x".repeat(10_000)).chars().count()` is `60`;
    - `program_name("  ")` gives `"A paired device"` (key `remote.paired.unnamed`).
- [ ] **Step 2: Run them, and see them fail** (filter `test(/remote::auth/)`).
- [ ] **Step 3: Implement.**
  - Compare codes with `same`.
  - Draw each code from `ring::rand::SystemRandom`, rejecting 4-byte values ≥ 4,294,000,000 before taking the remainder by 1,000,000, and zero-pad it.
  - `program_name` removes U+202A–U+202E and U+2066–U+2069, maps `char::is_control` to a space, collapses whitespace, trims, and cuts at 60 characters.
- [ ] **Step 4: Run them, and see them pass,** with the whole `auth` module.
- [ ] **Step 5: Commit:** "Remote Control: pairing codes, and devices that keep their role".

### Task 3: `POST /api/pair`, and each connection's role from its device

**Files:**
- Modify: `crates/sp-app/src/remote/server.rs`:
  - `Shared` (~340): add `pairing: Mutex<Option<auth::Pairing>>`;
  - `router` (~697): add `.route("/api/pair", any(pair))`;
  - `Gate` and `gate` (~718–770): the device carries its role;
  - `socket` (~1296): `role` comes from the device;
  - new `async fn pair`.
- Test: `crates/sp-app/src/remote/server/tests.rs`.

**Interfaces:**
- **Consumes:** Task 2's `Pairing`, `PairTry`, `remember_paired`, `program_name` and `Device.role`.
- **Produces:**
  - `Shared::open_pairing(&self, role: Role) -> Result<(String, Duration), String>` returns the code and the time left;
  - `Shared::close_pairing(&self)`;
  - `Shared::pairing_left(&self) -> Option<(Role, Duration)>`.
  - **The wire:** `POST /api/pair`, body `{"code": "123456", "name": "…"}`, at most `MOST_LOGIN_BYTES`.
  - **Answers:**

    | Status | When | Body or text |
    |---|---|---|
    | 200 | right | `{"ok": true, "token": "<token>", "device": {"id", "name", "role"}}`; no cookie is set (a program sends the token back as `Cookie: __Host-sp_device=<token>`) |
    | 401 | wrong | `"That code isn't right."` (`remote.pair.wrong`); once closed, `"Too many wrong codes: the pairing has closed. Open it again in SoftPresenter."` (`remote.pair.closed`) |
    | 409 | no pairing open | `"No pairing is open: choose Pair a Device in SoftPresenter first."` (`remote.pair.none`) |
    | 410 | run out | `"That code has run out: open Pair a Device again."` (`remote.pair.run_out`) |
    | 429 | Guard wait | as for sign-in |
    | 403 | an `Origin` header that isn't `https://` + Host | — |
    | 415 | not JSON | — |
    | 405 | not POST | — |

    No `Origin` header is fine (a program).

- [ ] **Step 1: Write the failing tests:**
  - **`a_program_pairs_with_the_code_and_connects_with_its_role`:**
    1. `test.shared.open_pairing(Role::Buttons)`;
    2. POST the code with no Origin, and name `"Companion on test"`: expect 200 and a token;
    3. open the WebSocket with `Cookie` and `Origin` as a page does: the snapshot's `you.role` is `"buttons"` and `you.device` is the name;
    4. send `{"type":"command","id":1,"args":["song","delete","X","--yes"]}`: the reply is `ok: false` with `remote.refused.buttons`'s words, and the fake backend never saw it;
    5. `["next"]` reaches the backend.
  - **`pairing_with_editing_gives_control`:** `open_pairing(Role::Control)`, pair, and `you.role` is `"control"`.
  - **`a_code_is_spent_once_even_when_two_come_together`:** two POSTs of the right code run concurrently on the test runtime (`tokio::join!`). Exactly one gets 200 and the other gets 410, and exactly one device is remembered.
  - **`wrong_codes_are_counted_by_the_guard`:** three wrong codes give 401; the fourth gets 429 with `Retry-After` (the same `Guard` as sign-in); no device is made. Closing after five wrong codes is `Pairing`'s own rule, tested in Task 2. Here, `Wrong { closed: true }` from `try_code` must make the next POST 409 and say `remote.pair.closed`, so drive it through a `Shared` test helper that calls the same function `pair` does, with five addresses' worth of tries (`127.0.0.1`–`127.0.0.5` as `ip`), with no network.
  - **`no_pairing_open_and_a_run_out_code_are_refused_in_words`:** before `open_pairing` the answer is 409. The run-out case is tested through `Pairing::try_code` (Task 2), so the 410 path here only needs the mapping: a pairing spent by one POST gives the next POST 410.
  - **`a_browser_page_elsewhere_cant_pair`:** `Origin: https://evil.example` gives 403; `Content-Type: text/plain` gives 415.
  - **`pairing_when_fifty_devices_are_remembered_is_refused_and_keeps_the_code`:** fill the store to `MOST_DEVICES` and POST the right code: the answer is 503 with the "devices are remembered already" words. Forget one, POST the same code again: 200.
  - **`a_new_password_closes_a_paired_devices_open_socket_with_4401`.**
  - **The existing tests** still pass: a password sign-in gives `"role": "control"`.
- [ ] **Step 2: Run them, and see them fail** (filter `test(/remote::server/)`).
- [ ] **Step 3: Implement `pair`,** in the same order of checks as `login`: `gate`, method, Origin rule, JSON, the Guard's wait, the body, the pairing.
  - Call `try_code` while holding the pairing's mutex. It marks the pairing spent on `Right`, so a second request at the same moment gets `RunOut` (410). `Wrong { closed: true }` sets the pairing to `None`. Put the code-handling in a function `fn try_pairing(&self, typed: &str, ip: IpAddr, now: Instant) -> PairTry` on `Shared`, which `pair` and the tests call.
  - On `Wrong`, call `guard.wrong(ip)` and log `"A wrong pairing code from {ip}."`.
  - On `Right`, call `remember_paired(program_name(name), role, ip)` off the runtime's thread (as `login` does), then log `"{name} ({id}) paired from {ip}: {role}."` and call `pages_changed()`.
  - If `remember_paired` fails, call `unspend()` and answer 503 with its words.
  - In `gate`, the device becomes `Option<(String, String, Role)>`; `socket` uses that role.
- [ ] **Step 4: Run them, and see them pass,** with the whole `remote::server` module.
- [ ] **Step 5: Commit:** "Remote Control: a program pairs with a one-time code and connects in the role chosen".

### Task 4: `sp remote pair`, roles in `sp remote`, and the docs

**Files:**
- Modify: `crates/sp-app/src/remote.rs`: `ctl_remote` (~628); closing the pairing where Remote Control is switched off; the status JSON (~688–700).
- Modify: `crates/sp-app/locales/{es,ru,uk}/remote.json`, `docs/cli.md` ("Remote Control"), `docs/remote-api.md` (a new section "Programs: pairing and the Buttons role"; `you.role`; the endpoint table), and `CHANGELOG.md` (Unreleased).

**Interfaces:**
- **Consumes:** Task 3's `open_pairing`, `close_pairing`, `pairing_left`.
- **Produces:** the commands, all closed to pages already (the `remote` word is closed in `policy.rs`):
  - **`remote pair`:** says `"Pairing is open for 2 minutes: type 123456 into Companion or the Stream Deck plugin. It runs the show only. Key fingerprint (SHA-256): 3F:A2:…"`.
  - **`remote pair --editing`:** the same, with `"It may also edit, as the phone remote does."`.
  - **`remote pair off`:** `"Pairing is closed."`.
  - **`--json`:** `{"code", "seconds_left", "role", "fingerprint"}`.
  - **Refused** while Remote Control is off: `"Switch Remote Control on first: sp remote on."`.
  - **`sp remote --json`'s devices** each gain `"role"`; the text lists `(runs the show)` or `(may edit)` after a paired device's name.

- [ ] **Step 1: Write the failing tests,** in `remote.rs`'s tests, in the style of the existing `ctl_remote` tests there:
  - **`remote_pair_opens_a_code_and_says_the_role_and_fingerprint`;**
  - **`remote_pair_is_refused_while_remote_control_is_off`;**
  - **`switching_remote_control_off_closes_the_pairing`:** after `remote off` then `remote on`, `pairing_left()` is `None`;
  - **`remote_lists_each_devices_role`.**
- [ ] **Step 2: Run them, and see them fail.**
- [ ] **Step 3: Implement.** Write the docs:
  - `remote-api.md`: the endpoint, the answers, the cookie a program sends back, the `Origin` header on the WebSocket, and pinning the key fingerprint, never accepting any certificate;
  - `cli.md`: the table rows;
  - `CHANGELOG.md`: one `### New` line, `- **Pair a button device.** sp remote pair shows a one-time code that a Companion module or Stream Deck plugin types in, to run the show without the password.`

  Add the es/ru/uk strings.
- [ ] **Step 4: Run them, and see them pass,** plus the whats_new/CHANGELOG test and the locale completeness tests (filter `test(/whats_new|i18n|remote/)`).
- [ ] **Step 5: Commit:** "sp remote pair: a one-time code for a button device".

### Task 5: "This computer only"

**Files:**
- Modify: `crates/sp-app/src/remote/auth.rs` (`Saved`: `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub this_computer_only: bool`), `crates/sp-app/src/remote.rs` (`bind_address`, `ctl_remote`), locales, `docs/cli.md`, `docs/remote-api.md` ("Connecting"), and `CHANGELOG.md`.

**Interfaces:**
- **Produces:**
  - `fn bind_address(this_computer_only: bool) -> IpAddr`, which gives 127.0.0.1 when that's true or when quiet, and 0.0.0.0 otherwise;
  - **`remote listen this-computer`:** `"Remote Control listens on this computer only: a Stream Deck plugin here can connect; other devices can't."`;
  - **`remote listen network`:** `"Remote Control listens on every network this computer is on."`.

  With Remote Control on, the server restarts on the new address at once, as `remote port` does. `sp remote` says which.

- [ ] **Step 1: Write the failing tests:**
  - **`this_computer_only_binds_to_loopback`:** `bind_address(true)` is 127.0.0.1; `bind_address(false)` is 0.0.0.0 with quiet unset, which needs a test that clears the variable under the test lock the module already uses, if any (see the existing quiet tests).
  - **`remote_listen_this_computer_is_kept_and_restarts_the_server`:** after `remote listen this-computer` the store has `this_computer_only == true`, and with Remote Control on the running server's local address is loopback.
- [ ] **Step 2: Run them, and see them fail.**
- [ ] **Step 3: Implement,** with the docs, the CHANGELOG line (`- **Remote Control on this computer only.** …`) and the strings.
- [ ] **Step 4: Run them, and see them pass.**
- [ ] **Step 5: Commit:** "Remote Control can listen on this computer only".

### Task 6: A Bonjour announcement (after a ruling)

**Ruling (the session in charge, 2026-11-28):** `mdns-sd =0.22.0` in sp-app is not a new crate. It may be used on these conditions:
- the same exact pin, `default-features = false`, with no new features;
- advertise only while Remote Control is on **and** listening on the network: never with "This computer only", and stop the moment it's switched off or switched to this computer only;
- the TXT carries nothing secret (`v`, `fp`, `ws`);
- the instance name is the computer's name as the app already shows it, nothing more;
- the hand-back notes the added link (it grows sp-app's binary).

**Files:**
- Create: `crates/sp-app/src/remote/announce.rs`.
- Modify: `crates/sp-app/Cargo.toml` (`mdns-sd = { version = "=0.22.0", default-features = false }`), `remote.rs` (start with the server, stop with it), and `docs/remote-api.md`.

**Interfaces:**
- **Produces:** `pub struct Announcer`, with:
  - `Announcer::start(instance: &str, port: u16, fingerprint_hex: &str) -> Result<Announcer, String>`;
  - `Drop` unregisters and shuts the daemon down.

  It announces `_softpresenter._tcp.local.` with TXT `v=1`, `fp=<64 hex>` and `ws=/api/ws`. The instance is the computer's own name. There is no announcement when quiet, when this computer only is on, or while Remote Control is off.
- [ ] **Step 1: Write the failing tests:**
  - **`the_announcement_carries_the_version_fingerprint_and_path`:** a pure `fn txt(fingerprint_hex) -> Vec<(&str, String)>`, whose result is asserted.
  - **`nothing_is_announced_when_quiet_or_this_computer_only`:** a pure `fn should_announce(quiet: bool, this_computer_only: bool) -> bool`.

  Tests don't touch the network.
- [ ] **Step 2: Run them, and see them fail.**
- [ ] **Step 3: Implement,** as `sp-mirror/src/discovery.rs` registers its services.
- [ ] **Step 4: Run them, and see them pass.**
- [ ] **Step 5: Commit:** "Remote Control announces itself on the network for Companion to find".

### Task 7: The UI (waits for spDesign)

**Waiting for** spDesign's hand-off (asked on 27 Nov):
- the Stream Deck & Companion card in Settings › Integrations › Devices;
- the pairing window (the code, the time left, the fingerprint, "Also allow editing" off by default, the Companion steps, "Paired: NAME", "closed after five wrong codes");
- each device's role in Settings › Phone remote;
- "This computer only".

The steps are written when the drawing arrives. The UI calls only Task 3's `open_pairing`, `close_pairing` and `pairing_left`, Task 5's setting and the store's devices.

### At the end

- **The full gate** on the mini-server through `slot`, plus Windows clippy (`--target x86_64-pc-windows-gnu -p sp-app`) and Intel Mac clippy (`--target x86_64-apple-darwin`).
- **r1:** the `remote` tests.
- **Send the session in charge** the branch range, the threat notes (the spec's security model, plus anything the tasks changed) and the request for an independent security review.
