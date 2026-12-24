# TimelyChurch

[TimelyChurch](https://timelychurch.com) is a church-management app. Its worship side holds a
church's songs, its setlists (the songs a team sings at a service, in order) and its service
plans (the whole running order). A church administrator pairs a presentation app with a code,
in Worship › Setlists › Devices.

SoftPresenter connects to a church's TimelyChurch as a device. The church's upcoming services
become playlists, and their songs become library songs, in named groups, in the order sung,
with the translation under each slide. SoftPresenter keeps them in step as the plans change
during the week, never overwrites a change the church made in SoftPresenter, and tells
TimelyChurch which songs were shown in each service, for the church's song use report (which
feeds its CCLI report).

**Where it stands (7 December 2026):** TimelyChurch's read-only **Worship API, version 1**, for
presentation apps, is at `https://app.timelychurch.com/api/v1/worship`, switched on on 4
December 2026 for churches on its plans that include it (Growth and Pro). Its behaviour is in
[issue #6](https://github.com/esraell/SoftPresenter/issues/6), with its OpenAPI 3.1 file (4
December), and this page follows them. SoftPresenter's side is checked against that file, field
by field and answer by answer ([the names](#the-names-in-timelychurchs-file)), and tested against
a stand-in of our own (`crates/sp-app/src/timelychurch/mock.rs`). TimelyChurch's own servers were
asked once, with no token: `GET /services` answered 401 `unauthenticated` with
`WWW-Authenticate: Bearer`, as the file says (7 December 2026). Pairing, the services, songs and
song uses haven't been tried with a real church yet. From 0.9.0-dev.34 it is **open to every
church**: the address is built in, Settings › Integrations › TimelyChurch is always there and
asks only for a pairing code, and `sp timelychurch connect` takes only the code. Until a church
pairs, nothing is asked of the network or the secure store. (0.9.0-dev.33 still offered it only
for trying, behind a testing switch.)

## What a church does

1. **Check the plan.** The Worship API comes with TimelyChurch's Growth and Pro plans. On
   another plan, connecting says so, in TimelyChurch's words.
2. **Make a pairing code in TimelyChurch.** An administrator opens Worship › Setlists ›
   Devices (the Devices button at the top right of Setlists) and makes a code in the
   Presentation apps card. It works once, within 15 minutes.
3. **Type it in SoftPresenter.** Settings › Integrations › TimelyChurch, the Pairing code
   field: the code's last character typed connects (or Connect, or `echo "$CODE" | sp
   timelychurch connect`). There is nothing else to set: TimelyChurch's address is built in.
4. **Wait a moment.** The services of the next four weeks come in as playlists, and their songs
   into a library named TimelyChurch; after that SoftPresenter keeps them in step by itself.
   Check Now asks at once.
5. **To stop:** Disconnect in SoftPresenter forgets the connection on this computer (the songs
   and playlists stay). Disconnect in TimelyChurch's Presentation apps card, or 90 days without
   use, disconnects it there, and SoftPresenter says so. A church can have five paired apps at
   once.

## Pairing, in TimelyChurch

A church administrator opens **Worship › Setlists › Devices** (the Devices button at the top
right of Setlists). The **Presentation apps** card, below the Stand Link and Song Sync tabs,
makes the pairing code:

- 8 characters, works once, and expires after 15 minutes; a new code retires the older unused one;
- up to 5 paired apps per church at once;
- each paired computer is listed with its name, its app and version, when it was last used, and
  "Disconnects on", 90 days after it was last used, with **Disconnect** and **Disconnect all**.

SoftPresenter pairs with the computer's name, `SoftPresenter` and the package's version
(`0.9.0`; a development build's own number isn't sent).

A code is two fours of letters and figures with a dash between (`7LQ3-KFN4`), and the card's
Pairing code field is drawn that way: eight cells in two fours, the dash between them. Typing
fills the cells from the left, in capitals; only letters and figures go in, the dash is never
typed, and Backspace steps back. Pasting takes the place of what is there, with or without the
dash, with spaces, in small letters (`7lq3-kfn4`, `7LQ3KFN4` and ` 7LQ3 KFN4 ` all fill the
cells). However it was typed, the code is sent as TimelyChurch writes it: `XXXX-XXXX`, in
capitals (`timelychurch::code_to_send`, which the card and `sp timelychurch connect` share).
Under the field's name the card says "It works once, within 15 minutes of being made", and
Connect is greyed until every cell is filled. Filling the last cell, typed or pasted, connects
by itself, as Connect does, but only once for a code: a code sent before (refused, then typed
or pasted again) waits for Connect, and so does one filled in while Connect is greyed (a wait
TimelyChurch asked for, or a code being tried), so no wrong code is tried twice without the
person asking. The card keeps only a fingerprint of each code it sent, never the code.

TimelyChurch's file allows a code of 8 to 12 characters (`minLength` and `maxLength`), with no
other rule. A longer code pasted, or one with other marks, isn't squeezed into the cells: the
field is then a plain one holding it as it is, with "8 to 12 characters. It works once, within
15 minutes of being made" under its name, and it is sent as it is, less the spaces round it.
What can't be a code (fewer than eight letters and figures, or more than 12 characters) is
never sent, so a slip of the keyboard doesn't use up one of the five wrong codes TimelyChurch
takes from an address in an hour; what was typed
stays in its field to be put right. `sp timelychurch connect` refuses such a code with "Type
the pairing code from TimelyChurch (Worship › Setlists › Devices).". Whatever the card has to
say about connecting (why a Connect wasn't started, else how the last one ended) is said in
one place, over the code.

## The Worship API

TimelyChurch's OpenAPI 3.1 file for it (`TimelyChurch Worship API` 1.0.0, December 2026) is
what SoftPresenter's side is checked against; [the names](#the-names-in-timelychurchs-file)
lists what it reads and sends.

| Request | What it does |
| --- | --- |
| `POST /devices/pair` | The pairing code an administrator made in TimelyChurch (Worship › Setlists › Devices), the computer's name, and the app's name and version. Gives back (201) the device token, once, the church (its id and name), and the token's scopes. |
| `GET /services?from=…&to=…&per_page=200` | The setlists and service plans between two dates (92 days and 200 services at most), each with its items in order (a song, a section heading, a reading, the sermon or another placeholder; song and arrangement ids; key; notes; when the song last changed, `song_updated_at`) and when it last changed. ETag and `If-None-Match`: a short 304 with no body when nothing changed. `Cache-Control: private, max-age=N, must-revalidate`. A removed service is gone from the list. The list comes in pages (100 unless asked); SoftPresenter asks for 200, the most the dates may hold, so it is one page. |
| `GET /songs/{id}?arrangement=…` | A song: title, authors, CCLI number, copyright, key, its sections (a name and lines, each section once), the order they are sung in as a list of section names (a repeat is the name again), each **published** translation by language code, lined up with the sections line for line (`null` for a line nobody translated), and when it last changed. A deleted song is a 404. |
| `POST /song-uses` | One song shown in a service (song, arrangement, date and time, service, key), with an `Idempotency-Key` header so a retry never counts twice. Needs the `song-use:write` scope. |

The paths are under `https://app.timelychurch.com/api/v1/worship`. TimelyChurch also has a
read for one service (`GET /services/{id}`), with the same `Cache-Control`. SoftPresenter
doesn't use it: every service in the list carries its items (issue #6, 4 December 2026).

The token goes only in the `Authorization: Bearer` header, never in an address (a token in an
address or a query is refused with 400). Song and arrangement ids may be sent as numbers or
digit strings.

**What TimelyChurch's answers mean** (its file and issue #6):

| Answer | Meaning | SoftPresenter |
|---|---|---|
| 401 `device_revoked` | The computer was disconnected in TimelyChurch (or idle for 90 days). The only answer the file says means pair again. | Forgets the token, says "This computer was disconnected from TimelyChurch", asks nothing more until paired again. |
| 401 `unauthenticated`, or a 401 with no body | No token, or one TimelyChurch doesn't know; or a passing fault, or something in front of TimelyChurch answering. | Paused, as for a 403 below: the token stays, the card says Paused in TimelyChurch's words (or "TimelyChurch didn't recognise this computer's connection just now. If it keeps saying so, disconnect here and connect again with a new pairing code."; under it the card names the church without "Connected to" and says, in place of its usual line about the keys, that the connection is kept and that SoftPresenter asks again by itself), said once, asked again on the slow clock, and the first answer ends it. A 401 to a pairing code is the code. |
| 403 `church_inactive`, `subscription_inactive`, `plan_feature_missing`, `device_limit` | Paused: the church, its subscription or its plan (or, to a pairing code, its five paired apps). The same token works again once it is back. | Keeps the token; the card says Paused, in TimelyChurch's words; asks again after the 403's `Retry-After` or `max-age`, else every 15 minutes, and resumes on the first answer (see [Keeping in step](#keeping-in-step)). |
| 403 `insufficient_scope` | To a song use: the device wasn't given `song-use:write`. | The use is let go (said in the log); nothing is paused. A device paired without the scope counts no song uses at all. |
| 404 `not_found` | An id that is missing, or another church's. | A song: noted as gone. The services list (which TimelyChurch's file doesn't list a 404 for; earlier, every request while the API is switched off for a church): shown, asked again with the backoff below, and song uses wait. A song use: kept until a 404 comes again after a list was answered. A pairing code: said as TimelyChurch's answer, not as the code. |
| 409 | To a song use: the same idempotency key with another body. | Taken as told: a use's key is made from its service and its song, so TimelyChurch has it. |
| 413 | A request body over 8 KB. | Never sent: the pairing request and a song use are a few hundred bytes. |
| 422 `invalid_pairing_code` | The pairing code was unknown, malformed, used or expired (the only answer that is the code). | "TimelyChurch didn't take that pairing code. Make a new one in TimelyChurch (Worship › Setlists › Devices) and type it here." |
| 422 `invalid_request`, `range_too_large` | A field it doesn't take; more than 92 days or 200 services asked for. | Never asked: SoftPresenter asks for 28 days, and leaves out a song use's key when it is longer than the 8 letters TimelyChurch takes. A song use refused so is let go (said in the log). |
| 429 `rate_limited` | Too many requests: wait `Retry-After`. | Waited out by the whole computer: until it is over, no check, no song use and no Check Now asks anything. `Retry-After` in seconds, else the body's `retry_after`, else 60 s; a second at least, an hour at most. |
| 5xx, no network | | Asked again after 30 s, then 60, 120, 240, 480, then every 10 minutes, back to the usual once TimelyChurch answers. |

**The live limits** (issue #6): 60 requests a minute per computer, every answer counted (304s
too); 300 a minute per network address; 500 song uses a day per computer; pairing, 10 tries a
minute and 5 wrong codes an hour per address. SoftPresenter makes one request at a time and
begins no more than 50 in any minute (`client::Pace`), waiting on its own thread when it has
more to ask, so a first check with many songs stays under the limit instead of meeting 429s. A
429 that comes anyway holds every request of the computer until its wait is over
(`sync::Connection::wait_until`).

TimelyChurch asked that songs be kept for that church's use only (never shared between
churches or sent anywhere else), the token be kept in the system's secure store (never in a
plain file or a log), and the church's own edits be kept with its newer version offered.
Stands following the screens come after version 1 is in use.

## How it maps

### A song

`timelychurch::make_song` (`song.rs`) turns a song, in one arrangement, into a SoftPresenter
song.

| TimelyChurch | SoftPresenter |
|---|---|
| The title (HTML escapes undone) | The title. A song sung in an arrangement that isn't its default is a library song of its own, "Title (Arrangement)". |
| Each section, once | A group, named as the church named it. |
| A blank line in a section | A new slide. A stretch longer than four lines (the app's usual for songs from text) is shared out evenly. |
| Chords in square brackets, repeat signs (`\|\|:` `:\|\|`), should a line carry any | Left out: they are for the musicians. A line left with no words is no line. |
| The order sung | An arrangement of the groups, chosen to play, named after TimelyChurch's arrangement (or "TimelyChurch" for one called "Default" or "Default Arrangement"). None when the order is simply the sections as sent, or there is no order. Names are matched whatever their case and spacing; two sections sent with one name are taken in turn. A name that names no section with words (an instrumental part) is no group, and is said in the log. |
| A published translation | Lined up by place: the translation's section at the song's section's place (or, if that one names another section, the one of this section's name), and its line *n* under the section's line *n*, counted as sent, before anything is left out. Each slide gets a translation box with the translated lines of its own lines, in order. A `null` line is left out and counted; a slide with none translated has no box; a translation with nothing translated puts nothing under the words. |
| Several translations | The first, in the order sent, with a line translated (`song::translation_for`, the one place to change if the church is to choose). |
| The translated title | Not used: a song has one title. |
| Authors, CCLI number, copyright line | Author (the names joined with commas), CCLI Song #, and the year and publisher read from the copyright line. |
| Key | Not on slides, not kept. The song use sends the key the service gave. |

### A playlist

`plan.rs` turns each service into what it asks for, and `to_service` into the playlist once its
songs are in the library.

- **A setlist** becomes a playlist with its name and its songs in order, with a heading wherever
  the songs' worship-spot label changes ("Opening", "Communion"), if the list carries labels.
- **A plan** becomes a playlist with its items in order: a `section` item is a heading (so is
  one typed `heading`); a `song` item is that song; a `scripture` item (or `reading`) is a
  placeholder named with its passage ("Reading: Psalm 23"); any other item (`prayer`, `sermon`,
  `offering`, `announcement`, or a type of the church's own) a placeholder with its title.
- **A setlist and a plan for the same calendar event**, if the list says which event each is for,
  make one playlist: the plan's order, the setlist's songs in its `worship` places (by label) or
  its empty song places; the setlist is then no playlist of its own.
- A song not in the library (not fetched yet, or deleted in TimelyChurch) keeps its place as a
  placeholder with its title. A song the service sings twice is in the playlist twice, each at
  its place, as in any playlist; checking the same service again changes nothing (the playlist is
  made again only when its fingerprint changes).
- Services with the same name get their date added: "Sunday Service (2026-12-06)".
- Names the app gives (a placeholder with no title: Song, Reading, Sermon…) are in the language
  set.

## Identity, and the church's own changes

**Songs** carry the song catalog's mark (`CatalogOrigin` in `sp-model`) with the source
`timelychurch`, so the catalog's update pass never touches them:

- **key:** `church-7/song/1201/arrangement/1305`: the church, by the id TimelyChurch gave it at
  pairing (every church's computers ask at one address, so the address can't tell churches
  apart), then TimelyChurch's song and arrangement ids, so two churches on one computer never
  collide. Asked at another address (the testing aid), that address's host comes first
  (`127.0.0.1:4320/church-7/song/…`), so a stand-in's church never shares a key with a real one
  (`timelychurch::church_part`). A pairing reply that names no church id doesn't connect ("TimelyChurch's answer didn't say which church this is.");
- **second:** the language of the translation under the words;
- **made_hash:** the fingerprint of the song as made; any change the church makes (words,
  title, details, theme, arrangements, a slide's look) gives another;
- **text_hash:** the fingerprint of the song as SoftPresenter makes it from what TimelyChurch
  sent, so a change there that changes nothing shown is no change;
- **newer** and **gone**, as for the catalog.

At each fetch the song is made again and the catalog's rules (`catalog::judge`) decide:
unchanged, nothing; changed and untouched, replaced (keeping its id, theme, transition and
looping, so playlists and macros still find it); changed and changed by the church, kept, with
the newer version offered (a notice, and `sp timelychurch newer`, `use-newer SONG`, which can
be undone, and `keep-mine SONG`); deleted (404), noted as gone and kept. New songs go into a
library named TimelyChurch.

**Playlists** carry a mark in the services file (`ServiceOrigin`: the key
`church-7/setlist/setlist-42` or `…/plan/plan-57`, the fingerprint of the playlist's name and
items as made, the service's date, a newer version's fingerprint, and whether TimelyChurch
removed it). Older builds drop the mark when they save. At each check:

| TimelyChurch's service | The playlist | What happens |
|---|---|---|
| Makes the playlist as it was made | Any | Nothing (an offer taken back is withdrawn). |
| Changed | Untouched | Made again. |
| Changed | Changed by the church | Kept; TimelyChurch's version offered, said once (`sp timelychurch use-newer PLAYLIST` takes it, one step Undo takes back). |
| New | — | A new playlist, at the end of the list. |
| Gone from a list answered now, its date still inside the dates asked for (and every service in the list could be read) | Any | Noted as removed in TimelyChurch (the card says so); never deleted. |
| Its date has passed | Any | It has only dropped out of the dates asked for: left as it is. |
| Any | Deleted by the church | Not made again. |

## Keeping in step

**When:** while connected, ten seconds after the start, then each time the last answer is
stale, and on Check Now, for the next 28 days. TimelyChurch's services list says how long its
answer stays fresh (`Cache-Control: private, max-age=N, must-revalidate`: N is 30 s when a
service in the answer is today or tomorrow in the church's time, else 300 s). The next check
comes after N and up to a tenth more (`sync::check_interval`), so computers don't ask together;
N is taken between 30 s and an hour whatever it says, and five minutes when it says none.
Requests run on threads of their own, never on the window's or the screens', one at a time for
the computer (a check and the song uses take turns, request by request), and no more than 50
begin in any minute. A disconnection, another pairing or a refusal stops a check part way:
nothing more is asked with the old token.

**What is asked:**

1. The services list, with the ETag of the list last applied. A 304 means the list kept on disk
   (`TimelyChurch/services.json`, with its ETag) stands. The ETag is kept only together with
   the list it belongs to, and only once what the list made has been applied; it is dropped on
   Disconnect, on pairing again and when the token is refused.
2. Each song that may have changed, once per check however many services it is in: one never
   fetched or not in the library any more, and one whose `song_updated_at` in the list moved
   from what the list said when it was last fetched (that value is kept with the song, not the
   song's own `updated_at`, so the two never have to be written alike). Only for an item that
   doesn't say when its song changed: every song of a service whose last-changed time changed,
   and each song about once a day. A song TimelyChurch deleted (404) is asked for again when
   its `song_updated_at` moves (or, without one, once a day). Each song's reply is kept as sent
   (`TimelyChurch/songs/`, a folder for each church), so a newer version offered can be taken
   later with no network, and never from another church's song with the same id. One check
   fetches 300 songs at most; any more wait for the next.

A song that couldn't be fetched (no network part way, a 5xx, an answer that wasn't a song)
leaves its services not taken as seen, so the next check asks for their songs again. No
network or a 5xx stops the check at that song (the songs left would only fail too), and the
next check waits on the backoff below instead of the list's `max-age`. A 429 part way keeps
the songs fetched so far; the rest wait for the next check, which comes no sooner than
`Retry-After`. With nothing changed, a check is one short request (a 304), and nothing is
applied, saved or drawn for it.

**Applying** happens on the window's thread. New songs and new playlists come at once. Changes
to songs wait while anything is on screen (as the catalog's updates do), a song open in the
editor waits until it is closed, and one with words waiting in Edit Words (open there, or left
there without Done) until they are done, cancelled, or put in the song at quit. Nothing moves under the operator: a playlist made again waits
while it holds the song on screen, wherever it is in the list (`app::must_wait`); only that
playlist waits, and the card's Upcoming services says so: its row reads Waiting for its song,
in the calm grey, in place of how it stood, and one line under the rows says what that means
("TimelyChurch changed a playlist whose song is on screen. It is brought up to date as soon as
that song is off screen."); `sp timelychurch` says "… waits until its song is off screen". An item chosen in
it with nothing on screen holds nothing: it is chosen again where it is in the playlist made
again (a song by its key, a heading or a place kept by its words, the nearest to where it
was). What waits is looked at again every 20 seconds, and checks go on meanwhile: what they
find joins what waits, the newest list and the newest of each song winning, and a song already
fetched and waiting isn't fetched again unless the list says it changed since. Each song keeps
the `song_updated_at` of the check that fetched it (`sync::Fetched::stamp`), and that is what is
recorded when it is applied: a song a later check wanted again but couldn't fetch (a 429, a
fault, the 300 a check) is fetched again by the next. Notices say
what came, what was brought up to date, what is offered and what was removed.

**Problems:** `device_revoked`, in a 401 or a 403, in any place a code may be (`error`,
`error.code` or `code`, whatever the others say), means the computer was
disconnected in TimelyChurch: the token is forgotten, the card and the notices say "This
computer was disconnected from TimelyChurch", and nothing more is asked until it is connected
again. Any other 401 (`unauthenticated`, or no body at all) and any other 403
(`subscription_inactive`, `plan_feature_missing`, a code not known yet, or no code at all) is a
refusal for now (`Status::Refused`): the token, the connection and the list
kept all stay; the card says Paused, with TimelyChurch's message ("TimelyChurch says: …") or,
when it gives none, a sentence of ours for its code; the notices and the log say it once, and
answers still to come from before are let go, so a check and a send refused together say it
once. TimelyChurch is asked again by itself on a slow clock (`sync::paused_interval`): after
the 403's `Retry-After` when it gives one, else its `max-age` (30 s at the least), else 15
minutes, at most a day, with up to a tenth more; and on Check Now and at the next start (ten
seconds in). Refused again in the same words, nothing new is said; a paused check that can't
reach TimelyChurch keeps the pause's words and waits for the next on the same clock. The first
answer ends the pause: the card's Paused goes, and asking and sending go on as before, with the
same token. Songs shown meanwhile are still counted and kept on disk, and sent once
TimelyChurch answers again. A 403 to a pairing code shows TimelyChurch's message the same way,
not "that pairing code".

TimelyChurch's message is shown as plain text: one line, control characters and the characters
that change how text around them reads (right-to-left overrides and isolates, zero-width and tag
letters) taken out (`wire::shown`, through the same cleaning as other programs' words in the AI
assistants' card), at most 200 letters with "…" at a cut, and never made a link. Only its first
4,000 letters are looked at. Its code is used only when it is letters, figures, `_`, `-` and `.`
(64 at most), in lower case. The church's name from pairing is cleaned the same way (100
letters at most), and so is every name and title TimelyChurch sends, after its HTML escapes are
undone (300 letters at most): an escape (`&#27;` or sent as it is) never reaches a terminal
through `sp timelychurch services` or `newer`, which clean what they print once more. The log
names no church, song or playlist (it goes into problem reports): keys and counts only, and of
TimelyChurch's answers only their status and code, never their words; the card's sentence for
an answer other than a 401 or a 403 says its status and code too ("TimelyChurch answered with a
problem (404: not_found)."). Only a 401's or a 403's own words are shown, in the card and the
notices. A 429 (or 503 with Retry-After) is waited
out, by checks, song uses and Check Now alike. No network, or a 5xx: the playlists and songs already made work as they are (they are ordinary
songs and playlists, saved as every other is), the card says TimelyChurch can't be reached (or
the problem it answered), and it asks again after 30 seconds, then 60, 120, 240, 480 and every
ten minutes after that (one count for checks and song uses, back to the start once TimelyChurch
answers). The notices say so only if a check two minutes or more after the first can't reach it
either, once until a check reaches it or the computer is disconnected (here or there; a pairing
code given meanwhile goes on with the same outage), and the entry then goes by itself; why goes
in the log only. A 404 to the services list (not in TimelyChurch's file; earlier, the Worship API
switched off for the church): said in the card the same way, asked again on the same clock, and
song uses wait until a list is answered.

## Song use

A TimelyChurch song **counts as shown** when it goes on screen (the slide on screen, whatever
the screens show) from the playlist in front, when that playlist was made from a TimelyChurch
service, on the service's date (the computer's date), and the song is of the church connected
now. It counts **once per song per service**: the sound check and the service on the day are
one use, and showing the song on another day (a rehearsal in the week) is none. The count is
remembered on disk (`TimelyChurch/song-uses.json`), so starting the app again doesn't count it
again. Pairing with another church lets go of the last one's uses not yet sent: its ids are its
own.

Each use is queued on disk with its own idempotency key, made once when it is queued from what
it is (the service and the song: the same use always has the same key), and sent while
connected; it leaves the queue only when TimelyChurch has it (a 201; a 200 for the same use
sent again; a 409, the same key with another body, so the same service and song), or when
TimelyChurch will never take it as it is (400, 410, 422, or a 403 `insufficient_scope`, said in
the log). A device whose pairing didn't give it the `song-use:write` scope counts none. A 404 is either a
song TimelyChurch doesn't know or the API switched off, so the use is kept (marked on disk),
sending waits, and a check is asked for at once: only a second 404, after a check that began
later had its list answered, lets it go. A network problem leaves it queued and it is tried
again on the backoff above; a retry never counts twice. A check and the song uses take turns,
request by request. The
use says the song and arrangement, when it was shown (RFC 3339 with the computer's offset), the
service (`setlist-18`, `plan-41`) and its type, and the key the service gave (left out when it
is longer than the 8 letters TimelyChurch takes).

## Connecting: Settings › Integrations › TimelyChurch

TimelyChurch has a card beside VoxLive and Canva Sync ("Service plans and set lists from your
church planner"), always there, with its logo. Its page:

- **Not connected:** CONNECT TO TIMELYCHURCH, with "In TimelyChurch, an administrator opens
  Worship › Setlists › Devices and makes a pairing code in the Presentation apps card. Type the
  code here. The connection is kept in this computer's secure store and used only with
  TimelyChurch.", the field Pairing code (eight cells in two fours with a dash between, see
  [Pairing](#pairing-in-timelychurch)), and **Connect** (Return in the field connects too).
  There is no address to type: TimelyChurch's is built in (`timelychurch::BUILT_IN`).
  SoftPresenter pairs as a device named after the computer (its name in Sharing on a Mac), as
  "SoftPresenter" with its version.
- **Connected:** "Connected to <church> · last checked <time>" (or "checking now", "not
  checked yet"), **Check Now** and **Disconnect**, how many songs shown are waiting to be told
  to TimelyChurch, and UPCOMING SERVICES: each playlist made, with its date, its songs, and Up
  to date, Changed here, Changed here; newer in TimelyChurch, or Removed in TimelyChurch. A test
  copy asking at a testing address shows that address in the Connection row; TimelyChurch's own
  isn't shown.
- **Disconnect** asks first ("Disconnect TimelyChurch? This computer stops following
  TimelyChurch and forgets its connection. The songs and playlists it made stay as they are.")
  and forgets the token on this computer.
- **Disconnected in TimelyChurch:** "This computer was disconnected from TimelyChurch." over the
  connect form, after a restart too, until it is connected again.
- **Paired at another address:** a connection is taken up again only at the address it was
  made at, with the church's id kept. A test copy paired with the stand-in before the address
  was built in (or before the church's id was kept), or started since without the testing aid,
  lets that connection go as another church's would be (its token is never sent anywhere) and
  says over the connect form "This computer's earlier connection to TimelyChurch can't be used
  any more. Connect again with a new pairing code."
- **Refused for now (a 403, or a 401 that isn't `device_revoked`):** the connected page as it is, its light saying Paused, and in the
  Connection card TimelyChurch's message (or ours for its code) in amber and "The connection is
  kept. SoftPresenter asks TimelyChurch again by itself, about every 15 minutes, and carries on
  as soon as it answers. Check Now asks at once." `sp timelychurch` says "refused for now" with
  the same words.

The token goes into the app's store for secrets (`secrets.rs`: the Mac's Keychain, Windows'
Credential Manager, or the Secret Service on Linux, where connecting is refused if there is
none rather than keeping the token in a plain file), under the address it was paired at (one
connection per address: pairing with another church takes the last one's place); a test copy
started with `SOFTPRESENTER_DATA` keeps its own in its own folder, and the unit tests keep
theirs in memory. The token is never written to a settings file, the log, a notice, a
command's reply or a song pack. Nothing reads the store before a church pairs: the token is
read at the start only when the settings say one was kept at this address.

A store that can't be read (a locked keyring, the Keychain's question answered Deny) is never
taken for "no token": the connection is kept, and the notices say "The connection kept on this
computer couldn't be read: … The connection is kept, and SoftPresenter tries again in a
while.", once. The card stands at Not read yet and shows a Connection card: why, then "The
connection is kept" with what reads it again, Check Now and Disconnect (the way out if the
store never gives it back). It is read again after 30 s, 60, 120… up to ten minutes, only
while nothing is on screen (the system may put its question over the window), or at once on
the card's Check Now or `sp timelychurch check`. When the person turned the system's question
down (on a Mac, Deny or Cancel), that is said plainly in place of the system's own words for
it ("macOS asked whether SoftPresenter may use the TimelyChurch connection kept in the
Keychain, and the answer was Deny. The connection is kept. SoftPresenter asks for it again
when you press Check Now, or at the next start."), it is never asked again by itself, and on
the card why is in amber and Check Now is the lit key, with "Check Now has macOS ask again:
choose Always Allow there" under it. Read again by itself, the card says it in the calm grey. On Linux, where `secret-tool` reports a dismissed unlock prompt
as it reports any failure, it is read again by itself once after the first failure, and after
that only on Check Now or at the next start. Before a
pairing code is sent, the store is shown to work (something is written beside the token and
taken away again): a code works once, so it is never spent on a token that couldn't then be
kept. A connection let go because it was made at another address forgets its token there. A
pairing that ends after Disconnect was pressed keeps its token nowhere: keeping the token and
forgetting it take turns (`token::keep_if`, `forget_if`), each checking in its turn that it is
still wanted.

A 429 to a pairing code (TimelyChurch's pairing limits are per address, per minute and per
hour) is held: no code is sent until it is over, and the card says until when ("TimelyChurch
asked SoftPresenter to wait before another pairing code is tried. Try again after 3:42 PM."),
calmly, over the code, with Connect greyed until then; a code typed meanwhile stays in its
field.

`sp timelychurch` does the same from the command line: `sp timelychurch` (how it stands),
`echo "$CODE" | sp timelychurch connect` (the code only on the standard input, never as an
argument; with or without its dash, in small letters or capitals), `check`, `services`, `newer`, `use-newer SONG|PLAYLIST`, `keep-mine SONG`,
`disconnect --yes` ([cli.md](cli.md#timelychurch)). A remote page can't use it.

**Testing aid:** `SOFTPRESENTER_TIMELYCHURCH_URL=<base address>` makes a test copy (only one
started with `SOFTPRESENTER_DATA`) ask there in place of TimelyChurch's address: the whole base,
as the built-in one is, https, or plain http to 127.0.0.1 or localhost only (`client::base`;
anything else is refused when Connect is pressed, in a sentence naming the switch, and a
connection kept for such an address is never taken up). It is for the stand-in and for
TimelyChurch's own test servers.

Every request goes over HTTPS (plain http only to a stand-in on this computer), with redirects
off. The certificate is checked against the list of public authorities built into SoftPresenter
(ureq's, from Mozilla), not the system's, so a network that answers with a certificate of its
own (a school's or an office's filter) is refused.

## The stand-in

`timelychurch/mock.rs` is a small HTTP server (std::net only) serving a demo church in the
shapes of TimelyChurch's file (string service ids, every item field, the pairing reply with a
44-letter `tcw_` token, the church and the scopes): a setlist today and a plan in a week, a
two-language song whose chorus is sung three times, a one-language song, and a deleted song
(404); it answers 304 to its ETag, sends `Cache-Control` as TimelyChurch does (30 s with a
service today or tomorrow, else 300 s), answers a wrong pairing code with 422
`invalid_pairing_code`, a token it never gave with 401 `unauthenticated`, a song use it
wouldn't take with 422 (as TimelyChurch's `SongUseRequest`), without the scope with 403
`insufficient_scope`, and for a song it doesn't have with 404, records each song use once by
its idempotency key (200 with `Idempotent-Replay` for the same body again, 409 for another),
counts the most requests it was answering at once, and can be changed while it runs
(`POST /_mock/next`: a song's words changed, the plan removed, a new setlist; and again: the
two-language song's bridge changed; `/_mock/disconnect`, every token given so far revoked, a
401 `device_revoked`; `/_mock/refuse`, every request refused for now with a 403, the token
still taken, its body the request's own or `subscription_inactive` with a message, until
`/_mock/allow`; `/_mock/wait`; `GET /_mock/uses`; and, for the tests, the API switched off
(every request a 404), one song asked to wait, the scopes and the church pairing gives, and
every answer slowed). The tests run against it; to try the app by hand,
`cargo test -p sp-app timelychurch::mock::serve -- --ignored --nocapture` serves it at
`http://127.0.0.1:4320/api/v1/worship` (pairing code `DEMO-2026`), and a test copy is started
with `SOFTPRESENTER_TIMELYCHURCH_URL=http://127.0.0.1:4320/api/v1/worship`.

## The names in TimelyChurch's file

Checked against TimelyChurch's OpenAPI file on 4 December 2026 (`wire.rs` reads and writes
exactly these). Where SoftPresenter's first guesses differed, they were changed to the file's:
the items' place is `order` (it guessed `position`), a song's order sung is `sequence`
(`order`) and its copyright line `copyright_info` (`copyright`), a heading item is `section`
and a reading `scripture` (`heading`, `reading`), and a service's id is a string such as
`setlist-18` (it guessed a number). The services list is one page asked for with
`per_page=200`.

| Where | Read or sent | In the file, not used |
|---|---|---|
| Pair request | `pairing_code` (8 to 12 letters), `device_name` (60 letters kept), `app_name`, `app_version` | — |
| Pair reply | `token`, `church.id`, `church.name`, `scopes` | `token_type`, `device`, `expires_after_idle_days` |
| Services query | `from`, `to` (`YYYY-MM-DD`), `per_page` | `type`, `cursor` |
| Services reply | `services`, `next_cursor` (not `null`: the list isn't whole, so nothing is taken for removed) | `from`, `to` |
| Service | `id`, `type` (`setlist` or `plan`), `name`, `date`, `time`, `event_id`, `updated_at`, `items` | — |
| Item | `order`, `type` (`song`, `worship`, `section`, `scripture`, `prayer`, `sermon`, `offering`, `announcement`, or another passed through), `title`, `song_id`, `arrangement_id`, `key`, `notes`, `worship_spot`, `reference`, `song_updated_at` | `arrangement`, `capo` |
| Song query | `arrangement` (left out for the default) | — |
| Song | `id`, `title`, `authors`, `ccli_number`, `copyright_info`, `key`, `arrangement` (`id`, `name`, `key`, `is_default`), `sections` (`name`, `lines`), `sequence`, `translations`, `updated_at` | `artist` and `composer` (both in `authors`), `default_key`, `bpm`, `arrangements` |
| Translation | `language`, `title`, `sections` (`name`, `lines` with `null`) | `status` (always `published`) |
| Song use | `song_id`, `arrangement_id` (JSON numbers when whole numbers up to 2^53 − 1; strings otherwise, which it takes too), `used_at`, `service_id`, `service_type`, `key` (8 letters at most); header `Idempotency-Key` | — |
| Errors | `error` (the code) and `message` (words for a person); `Retry-After` on a 429 or a 403; a 429's `retry_after` in its body when it has no `Retry-After` | — |
| Ids | songs, arrangements and churches as integers (figures only, 18 at most); services as `setlist-N` or `plan-N`, as the file's patterns say; any other id never goes into an address, a key or a file name, and a service with one is left out of the list | — |
| Sizes | 200 services in a list at most (the file's page), 200 items in a service, 5,000 items in all: any more are left out (and the list isn't taken as whole) | — |

## What waits on TimelyChurch

- **Questions on issue #6:** whether a 401 `unauthenticated` to a token TimelyChurch gave can
  pass by itself (SoftPresenter now pauses on it, as the file says only `device_revoked` means
  pair again, though the message TimelyChurch's servers send with `unauthenticated` says to
  pair again, as their answer to a request without a token showed on 7 December); whether a
  404 to
  the services list can still come (the Worship API switched off for a church) now that the
  file gives a 403 `plan_feature_missing`; and whether pairing's `church.id` is always sent
  (the file's schema doesn't mark it required; SoftPresenter refuses a pairing without it).
- **A test with a real church's account** and a development build: pairing, the services and
  their songs, a change seen at the next check, a song use, a 403, Disconnect there.
- **Lines:** whether section lines can carry chords (they are taken out if they do).
- **A choice of translation**, if churches publish more than one.
- **Later:** stands following the screens (which song and section is on screen).

## Build plan

| Step | What | Where it stands |
|---|---|---|
| 1 | The mapping: songs (sections, order sung, translation lined up, details, mark) and playlists | Done, checked against TimelyChurch's file |
| 2 | The client: pairing, the token in the system's store, the reads, errors, the stand-in | Done |
| 3 | Keeping in step: the background check, fetching only what changed, the update rules, the TimelyChurch library, the playlists' mark, notices | Done |
| 4 | Settings › Integrations › TimelyChurch and `sp timelychurch` | Done, open to every church from 0.9.0-dev.34 |
| 5 | Song use, queued offline | Done |
| 6 | Readings as Bible passages | Waits on how a passage is written |
| 7 | Stands following the screens | After version 1 is in use |
