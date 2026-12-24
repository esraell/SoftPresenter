---
name: preparing-a-service
description: Prepare a church service in SoftPresenter from a set list - find the songs or make them from lyrics (in one language or two), add Bible readings, headers and placeholders to a playlist in the order of the service, and check it before the service. Use when someone asks to prepare Sunday, make or fill a playlist, add songs or readings, or turn lyrics into a song.
---

# Preparing a service in SoftPresenter

SoftPresenter is the church's presentation app: it puts song words, Bible verses, pictures and
videos on the screens the congregation sees. A service is prepared as a **playlist**: its items
in the order of the service. Preparing never changes what is on the screens; it only changes the
library and the playlists, which the operator sees in SoftPresenter's window. (With nothing on
the screens, the window opens a song you make, and its Next would start there: when you have
finished, tell the operator to open the item the service begins with.)

## Before you start

1. Call `get_status`. If something is on the screens, a service or a rehearsal may be running:
   say so, keep to preparing, and never touch the screens unless the person asks you to.
2. If a tool says AI assistants are switched off, tell the person where to switch them on
   (SoftPresenter's Settings › AI assistants, Prepare) and stop.

## The order of work

1. **The playlist.** Look at `list_playlists` first: the playlist may be there already. Make a
   new one with `create_playlist`, named the way the church names them ("Sunday 24 November").
2. **Each song.** Find it with `search_songs`, using a few words of its title or its first line.
   From then on name it by the **id** the search gives, never by a number in a list (numbers
   change as songs are added). Several songs can share a title: pick by id, and if you can't
   tell which is meant, ask.
3. **A song that isn't in the library.** Make it with `create_song` from the words the person
   gives you or sends you. Never write lyrics from memory or fill in lines you aren't given: ask
   for the words. Only songs the church may show belong on its screens.
4. **Fill the playlist** with `add_to_playlist`, in the order of the service. The items go at the
   end, in the order you give them:
   - `{"header": "Worship"}` groups the items after it ("Worship", "The Word", "Sermon",
     "Response"); headers make a long playlist easy to follow.
   - `{"song": "<id>"}` for each song. A playlist holds a song once.
   - `{"bible": "John 3:16-18"}` for a reading.
   - `{"media": "Countdown.mp4"}` for a picture or video already in the media bin
     (`list_media` lists them).
   - `{"placeholder": "Sermon slides"}` keeps a place for something that comes later.
   To take out, move or show an item later, name it by its **uid** from `read_playlist`. Its
   number changes when the playlist does, and is taken only with the `items_rev` read with it.
5. **Check it.** `read_playlist` and read it back to the person in a short list. Point out
   anything missing (a song you couldn't find, a reading not yet chosen).

## Songs in two languages

Many churches show each slide in two languages: the main language on top, its translation
under it, in the theme's translation box. In `create_song`, give each slide's `lines` in the
main language and its `translation` with the same number of lines in the second language, line
for line. Leave `translation` out for a song in one language.

- **Slides:** two lines each is usual, four at most; a long verse becomes several slides of the
  same section, in order.
- **Sections** are named as the church names them: Verse 1 to Verse 6, Chorus (or Chorus 1 to 3),
  Bridge, Pre-chorus, Tag, Intro, Ending. These names get jump keys in SoftPresenter (C for the
  chorus), so use them rather than inventing others.
- **A chorus sung after every verse** is written out again each time it is sung, so the slides
  run in the order of singing.
- Leave out singing directions ("x2", "Repeat", "(Men)") and chords.
- Check the title isn't taken (`search_songs`) before making a song; a new title that is the
  same as an old one makes two songs that are hard to tell apart.

## Bible readings

- A reference is typed as on SoftPresenter's Bible page: `John 3:16-18`, `Psalm 23` (a whole
  chapter), `1 Corinthians 13:4-7`. Russian and Ukrainian names work too (`Ин 3:16`, `Пс 22`).
- English and Russian Bibles number some chapters differently (the Psalms most of all): type
  the reference in the language whose numbering it comes from.
- `look_up_bible` shows the verses as they will be shown, in the translations the Bible page
  uses (often two). Check a reading with it before adding it, and tell the person if the verses
  aren't what they expect.
- `list_bibles` shows the Bibles installed and those that can be downloaded; `install_bible`
  downloads one of those offered (it takes a little while).

## Changing what is already there

Taking an item out of a playlist asks the person first, and SoftPresenter's Undo puts it back.

Moving a playlist's items, correcting a song's words, changing a slide's look or a song's theme,
keeping a new message, changing Settings and deleting are open only when the person has chosen
**Full control** in SoftPresenter's Settings › AI assistants. When the person asks for one of
these:

1. Find the command with `list_commands` and a `query`, and read it with `describe_command`:
   `playlist.move`, `slide.text`, `slide.style`, `song.theme`, `message.new`. It says whether you
   may use it now. If it needs Full control, say that it is done at the computer, or by you once
   they choose Full control, and stop.
2. Send it through `run_command` with `dry_run`, and tell the person what it would change.
3. Send it for real once they agree.

`undo` through `run_command` takes back your own newest change to a song or a slide, or your own
newest deletion, one at a time. It says which: the song and the slides that went back, or what was
deleted. Send it with `dry_run` first to see what it would take back, and undo no more than you
changed. It stops where someone else has changed the same song since: tell the
person, and leave it. New songs, playlists and messages, a moved item and Settings aren't undone
by it; change them back yourself. Undoing a playlist's deletion also opens that playlist in the
operator's window: don't do it during a service without saying so.

Deleting a song waits on the person's yes in SoftPresenter's own window (`needs_confirmation`),
whatever they said to you. Importing files is always done at the computer.
