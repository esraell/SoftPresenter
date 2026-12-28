# A map of SoftPresenter

What the app looks like, what every part of it does, which command-line command does the same,
where it keeps its files, and how the code is laid out. Written for people and AI agents
finding their way around. For the command line itself see [cli.md](cli.md).

## The main window

One window: a bar along the top, and under it three round panels, the left column, the middle
and the right column, the same in the Service and Bible views (in the Edit view, the inspector alone). Three views are chosen in the bar (Service, Bible and Edit). The
operator's window never shows on the audience screens; the screens are separate windows (or NDI
sources) drawn by their own thread.

```
  ▬ SoftPresenter [Show|Bible|Edit] (Find a song or a line) (≡)     12:00:00 [● Audience ON] [● Stage ON] ? ⚙
╭──────────────────╮ ╭─────────────────────────────────────────╮ ╭────────────────────────────────╮
│ PLAYLIST       ⤓ │ │ ● Song title  (i) ≡ ∞ ▤ ⋯ ────────────── │ │ ● [AUDIENCE|STAGE]    ON SCREEN│
│ ≡ Sunday       ⌄ │ │ ┌──────┐ ┌──────┐ ┌──────┐                │ │ ┌────────────────────────────┐ │
│ 01 Countdown   ⋯ │ │ │slide │ │slide │ │slide │   slide grid   │ │ │  what the screens show     │ │
│ WORSHIP          │ │ └──────┘ └──────┘ └──────┘   (or words    │ │ └────────────────────────────┘ │
│ 02 Song one    ⋯ │ │ 01 ●VERSE 1  02 ●VERSE 1  03 ●CHORUS only,│ │ 03/08  CHORUS · SONG TITLE     │
│ 03 Song two  ● ⋯ │ │ Next item ──────────────────  or a table) │ │ (a row for what is playing)    │
│ THE WORD         │ │                                          │ │ [Slide]   [Media]  [Props]     │
│ 04 John 3:16   ⋯ │ ├─────────────────────────────────────────┤ │ [Messages][Audio]  [Announce]  │
│                  │ │                                          │ │ [          Clear All         ] │
│ [+ Add to        │ │ [All Media⌄][Hide]  ↶ ↷ [Transitions⌄]   │ │ Timers Messages Props Macros   │
│    playlist    ] │ │                              [View⌄]     │ │ Stage  Audio  (tabs)           │
│ (Filter)         │ │ [pic] [pic] [▶ video] [+ ADD]            │ │   …the open tab's list…        │
╰──────────────────╯ ╰─────────────────────────────────────────╯ ╰────────────────────────────────╯
```

### Top bar

| Part | Does | Command line |
|---|---|---|
| Service / Bible / Edit | Switches the view. Edit has four kinds, chosen at the top of its left column: Slides, Themes, Props and Stage | `view service\|edit\|bible` (`show` still works); `view themes` opens Edit on the themes |
| Find box | Finds as you type, listed under it: a Bible passage first when the words are a reference (`John 3:16`, `Ин 3:16-18`, `ps 23`), named and quoted in the language it was typed in; then songs, each once, that have every word typed, in any order and over a line's end, best match first (`song_search.rs`): by title with the song's first line under it, then by their words with the line found under it (tagged with its group, `SONG · CHORUS`; picking one brings the view to that slide and rings it in ink for a moment); rows never change under a press: an answer that comes in that moment waits; then verses that hold the words, from the Bibles in use written in their alphabet (each tagged with its Bible, `BIBLE · KJV`). Each result has a mark at its left, so songs and the Bible read apart: a note in the libraries' lilac for a song or a slide of one, its tag lilac too (`SONG_TINT`), an open book in ink for the Bible, its tag dim (`found_look` in `studio.rs`; slides the app makes, Bible passages and live captions, have an ink dot); the titles stay in ink, the words grey. Return or a click opens the one picked (a song in the Service view, a passage or verse in the Bible view; nothing goes on the screens) with its first slide or verse picked (a single verse is the passage, its slides its chapter's with a slide a verse), drawn with an ink ring, and the keyboard back with the show, so Enter puts it on screen; Command-Return (Ctrl on other computers) adds it to the playlist in front, Escape or a click elsewhere ends the search. A result can be dragged into what the left column shows (no chooser comes up for it): onto the open playlist's items, where the ink line shows (or onto a placeholder); onto a playlist in the chooser, if it is open, at its end (a notice says where it went); a song onto a library (row or song list); a passage or verse never into a library. A dropped result goes in without being opened and the search stays, with its words and results, for the next one, but the box gives the keyboard back, so Space, the arrows and a clicker run the show at once (`HomeState::search_resting`, `home::rest_search`; a click on the box, `/` or Command-F gives it the keyboard again with its words, `HomeState::open_find`; Escape ends the search, clearing nothing, unless a menu or sheet over it takes that Escape, `escape_taken_above_find`). At rest the box's words dim and its `/` shows again; the list keeps its place and size, its rows at 55% (full under the pointer and while dragged; they still drag), and its foot line says "The keys run the slides again." · "Drag another in" · "/ or a click in the box to search again" · "esc Close" in place of the box's keys (`resting_foot`; the foot is as tall as the taller of the two, so nothing moves); a click anywhere outside the list and the box ends the search; the open item, what is picked and the slides stay as they were (an item put in above the one at the top of the slides doesn't push them down: `slides::keep_top`, `HomeState::slides_hold`; every place that names an item moves with it, `HomeState::item_put_in`); the item's row flashes orange for 1.2 s, 30% with a 1-point line inside its edge, held 0.4 s then fading (`studio::drop_flash`) and is brought into view; one the playlist has already is refused with a cue; nothing goes on screen (`library_search` in `home.rs`; the drops in `studio.rs`, `Carried`, `found_dropped_in_playlist`). `/` goes to it, and so does Command-F. It does not search playlists or media (`find.rs`) | |
| Notices (≡) | The status button, 52 × 30 after the find box, always there and the same size: a quiet list icon, a grey dot for new information, amber with a count for trouble, "?" for a question waiting. A click opens the list under it (an egui pop-up): Clear All (a question stays), then questions first and the rest newest first, each with its mark, whole text, time and buttons (Reload and Keep mine on a question). Closing it marks all seen; Escape closes only it. It keeps the last 40, never opens by itself, and is plain data (`notices.rs`: kind, text, time, seen, actions) for a web page to take as it is. Everything the window tells the operator goes through `state.notices` (`info`, `trouble`, `ask`, and `refuse` for a refusal, which is no entry but a brief cue under what was clicked, or under the preview's readout for a key, `notices::paint_cue`) | `notices`, `notices answer N ANSWER`, `notices seen`, `notices clear`; the replies say the same in words |
| Running timer | Just before the clock while a timer runs: its name and time, in green. It takes only room nothing else uses, so nothing moves when it starts or stops. While several run, a small 2/3 before it says which it is, and a click shows the next one running, round to the first (`studio::top_bar_timer`, `HomeState::top_timer`) | `timers` |
| Canva Sync line | In the same room while no timer runs: what a sync is doing (exporting with the time so far, downloading with how far; a click opens Canva Sync's page). How it ended goes in the notices (the video put in place, or why it failed) | `canva` |
| Remote Control line | In the same room while no timer runs and Canva Sync has nothing to say, while Remote Control is on: REMOTE ON, and how many pages are connected (pointing at it shows the address to open; a click opens Settings › Remote Control) | `remote` |
| Clock | The time of day to the second, on a 12-hour or a 24-hour clock as the computer is set, figures only, no AM or PM (`clock.rs`) | |
| Audience ON/OFF | The audience screens on or off (Shift-Command-1; Ctrl+Shift+1 on other computers) | `audience on\|off` |
| Stage ON/OFF | The stage screens on or off (Shift-Command-2) | `stage on\|off` |
| ? | Quick Help on or off, lit while on (off on a new install, kept with the preferences): on, everything says what it does under the pointer; off, only greyed controls' reasons, cut-short names and this key's own hint show. Every hover goes through `quick_help.rs` (`Hint` on a `Response`). The list of every key is the `?` key on the keyboard (`keys.rs`) | |
| ⚙ | Settings, its pages in four groups (`home/settings.rs`): The room (Screens: a card for each screen, opening its editor in Settings, Identify and the test patterns, the audience and stage switches and Details; `home/settings/screens_page.rs`; AirPlay; Sound, a Routing card with the level every video plays at), On screen (Slides, Groups, Language), Connect (Integrations, AI assistants, Phone remote) and Advanced (Keys with Show keys on buttons, Command line, Song files with Find songs on this computer (`home/settings/find_card.rs`, `find_songs.rs`, `find_songs_cli.rs`) and Reload songs, About with the version, Updates (Check for updates, and a newer version's Open the download page; `updates.rs`), What's new (the What's new window over Settings, from the changelog built in; `whats_new.rs`), the guide, Report or Request… (the Report a Problem or Ask for Something window, `report_request.rs`), Set up SoftPresenter…, Licences…, and the Anonymous reports card: On/Off, Reset my anonymous id, Privacy…, See what's sent; `reports/ui.rs`, `sp reports`); each row ends in how its page stands; Report or Request… under the list (Command-comma) | `menu Settings`, `songs find` |

### Left column: a playlist or a library

| Part | Does | Command line |
|---|---|---|
| PLAYLIST or LIBRARY, with the import button | Says which kind of thing is listed; the Import files button opens the file chooser and brings in any kind of file where you are (in a playlist after the open item, or the listed library) | `song import FILE…` |
| The name of what is listed | A click opens the chooser, or puts it away | |
| The chooser | Only things to open: the playlists (with how many items), then the libraries under a line (All Presentations, then each library); the open one is ticked; + makes one; ⋯ or right-click to rename, export or delete; drop songs (or a picture or video, or a result of the find box) on a row to add them, from the window or the Finder; a row that can't take what is carried shows the no-drop pointer, and All Songs takes nothing from the window (it shows above the list while song files or presentations are dragged over the window; the row under the pointer gets an ink outline, `file_drop.rs`) | `playlists`, `playlist open NAME`, `libraries`, `library open NAME` (or `all`) |
| Song list (a library open) | Rows are as tall as their titles (`studio::list_row`, `row_shape`: up to two lines, 42 or 48 high, a version's pill adds 18; the song list keeps each row's height in `SongRowHeights` and lays out only the rows in view); Song files dropped from the Finder go into this library (outlined while they are over the window); click opens a song; Command-click adds or takes away one, Shift-click (or Shift-↑/↓) picks a run from the one last clicked, Command-A picks all, dragging picks several, with the song's name (or how many) beside the pointer from the first move; drag picked songs onto a playlist or library, in the list's order (the chooser shows once they leave the list); Delete asks (saying whether the song is on the screens or the Announcements layer, and which playlists it comes out of), then deletes: off the screens (`App::take_off_screens`, also used when an import is undone), out of every library and playlist, with no step for Undo, the list open staying open, on the song's neighbour in it when Next has no slide to go on from and on no song otherwise (`delete_songs` in `main.rs`, `HomeState::take_songs_away`, also used when an import is undone or a songbook removed); Command-D copies the song open, as its menu's Duplicate does (`home::duplicate_key`, `SongRequest::Duplicate`, the same as `song duplicate`), the copy then open and picked; ⋯ or right-click for Add to Playlist (every song picked with it), Duplicate (the copy beside it: next in the list, after it in its libraries, after its item in a playlist; `HomeState::copy_beside`), Theme, Transition, Edit Words, Play on Announcements Layer, Delete… | `songs`, `select SONG`, `song delete SONG --yes`, `announce SONG` |
| Show: All, Songs, Other; Order: As listed, A–Z, Longest; New Song, New Slides (a library open) | Which kind is listed (the row is there only when the library has songs and presentations that aren't songs: `kept::is_song`); the order they are listed in; one window (`home/new_sheet.rs`: a name, then Song, Blank slides or Files), opened at Song or at Blank slides and named after what the card chosen makes. With no presentation at all the middle has four keys (`home/slides.rs` `ways_to_begin`): New Song, Find songs on this computer, Free songbooks, Import files | `presentation new TITLE [--blank]` (`song new` too) |
| Playlist items (a playlist open) | A click opens an item (the slides scroll to it; the screens don't change); Command-click, Shift-click, Shift-↑/↓ and Command-A pick several as in the song list (`HomeState::item_picks`), lit in the chosen grey. Songs, Bible passages, pictures and videos, media playlists, placeholders and headers in running order, each with its number, a mark for its kind, its number in orange while it is on screen, and ⋯ for its menu (headers too); an item has one menu, the same from its row and from its title bar over the slides (`studio::item_menu`, the only one: Add Slide and Song ▸ for a song, Play on Announcements Layer for media, Fill with Song, Rename, the Version section, Move Up, Move Down, Remove from Playlist, Delete Song from Library…); drag to reorder (several picked move together, in their order); Delete or Backspace takes the items picked (or the one open) out at once, asking nothing and saying nothing, and Command-Z puts them back (`HomeState::take_out_items` in `removed.rs`, where every delete Undo covers is kept; the step goes in `ShowHistory` in `main.rs`); Command-D copies the open item's song as its Song ▸ Duplicate does: beside it in the library and as a new item just after it, in the item's version, open, or unopened when the item is on screen, so Next goes on in it (`home::duplicate_key`, `SongRequest::Duplicate` with the item's place, `duplicate_song`, `HomeState::copy_beside`); a picture or video dragged from the bin, or a result dragged from the find box, goes in where the line shows, or fills a placeholder (a result without being opened, its row flashing orange); song files, pictures and videos dropped from the Finder go after the item under the pointer (the playlist is outlined, with a line where they go); a placeholder's menu has Fill with Song; a picture's, video's or media playlist's has Play on Announcements Layer; a song's or passage's has a Version section once a theme has a version (the usual look or a version, Keep It After This Item; `studio::show_with_menu`). An item set to a version has the version's name in a small pill on a second line under its title, lit orange while it is on screen in it | `playlist [NAME]`, `slides item N [in PLAYLIST]`, `playlist fill PLACEHOLDER with SONG`, `playlist remove ITEM [from PLAYLIST]`, `playlist item N show-with NAME\|usual`, `undo` |
| Add to playlist (a playlist open) | Adds a song, a header, a placeholder, a picture or video, a media playlist or the VoxLive item after the open item; A Bible Passage… opens the Bible page. Every add in the window goes the same way (`studio::add_items`: this, a song's Add to the playlist in front, the find box's Command-Return, the Bible page's + Add): after the open item, which it becomes; an entry in the notices only when it went out of sight, a refusal's cue when it was there already. The song pickers mark "In this playlist"; a placeholder is never filled by moving a song the playlist has (`studio::fill_placeholder`) | `playlist add SONG to PLAYLIST`, `playlist header\|media\|media-playlist\|placeholder NAME`, `bible REF --add` |
| Filter | In a library, the same search as the find box's (`song_search.rs`): the songs found by number, then by title, then by their words, each in the order chosen; pointing at one found by its words says the line. The list is made on a thread of its own (`listed_songs`): the one shown stays until the newest comes, and never changes under a press. In a playlist, filters the items by their titles | |

### Middle: the slides

| Part | Does | Command line |
|---|---|---|
| The scroll | With a playlist listed on the left: every item of it, one after another, each under a bar with its name that stays at the top while its slides scroll under it; under the last there is room as tall as the view less that item, so any item can be scrolled to the top, starting with a faint line across (1 pt, the divider grey at 70%; `slides::scroll_height`, `tail_line`). With a library listed: the song chosen, the same way, with room under it to drop a picture or video on | `playlist go ITEM [SLIDE]`, `slides SONG [--full]` |
| An item's bar | (Under a song changed outside SoftPresenter, while it waits for an answer: an amber-tinted strip, "This song was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter's version?" with Reload and Keep mine, the same question as the notices' (`notices::ask_strip`).) A dot when it is the open item; the name (a song's renames on a double click); for a song its tools: details (writer, CCLI), Edit Words, arrangement (groups in another order: a row of pills under the bar, one per piece, ×2 for a group sung twice running, 2/3 while on screen; the slides then stand in the order sung, with what it leaves out under "Not in this arrangement"), the theme version button (once a theme has a version; for a passage too, after its tag: what the item shows in when it goes on screen, in the "on" grey while one is set, its icon orange while the item is on screen in it; the item's tiles are drawn in that version), notes, ⋯ (the song's menu, acting on this song alone, Add Slide, its place in the playlist, then Remove from Playlist and, last, Delete Song from Library…); for anything else a small label saying what it is | `song info`, `song text`, `song arrangement`, `playlist item N show-with NAME`, `song reload SONG`, `song keep SONG` |
| Slides | Tiles (the picture, and a strip with the number, the group's dot and name, tags, a pencil for the editor and ⋯), words only, or a table. Click puts a slide on screen (set to A Double-Click in Settings › Keys, a click on a slide of an item not on screen only picks it, and a double-click on that slide or Enter puts it on: `key_table::slide_click_does`, `HomeState::slide_click`); ⋯ or a right-click opens its menu, which acts on the slides of its song picked with it (`SlideRequest::Edit`, `Group`, `DeleteMany`: one step for Undo each) (Edit, Cut, Copy, Paste, Duplicate, Delete, Move Up, Move Down, Group, Media, Transition, Actions, Go to Next, Hot Key, Copy Style, Paste Style, Label, Disable, Template; nothing set is "None", and following what is set above it is "Usual (…)", naming it: "Usual (Dissolve, 0.4 s)", "Usual (the theme picks)"); slides the app makes (a Bible passage, VoxLive's captions) have no pencil, no ⋯ and no right-click menu, as nothing in it applies to them; Command/Shift-click and dragging a box pick several without going live; Delete deletes the picked slides of one song at once (`home::delete_slides`, `picks_of_one_song`), and Command-Z puts them back, picked; Command-D duplicates them as their menu's Duplicate does (`home::duplicate_key`, `duplicate_slides`); a macro's or a timer's card dragged from its tab onto a song's slide (`home::CardDrag`, `slides::card_on_slide`, egui's own drag and drop as the media bin's tiles) makes the slide run the macro (`Slide::macros`) or start the timer (a Start action) when it goes on screen (`macros::slide_does`, queued where a slide's actions are, in `App::apply`); the Actions menu lists and removes each, and has Run a Macro | `go SONG SLIDE`, `next`, `previous`, `first`, `last`, `slide macro SONG N MACRO\|none`, `slide timer SONG N TIMER\|none` |
| Other items | A Bible passage's slides, drawn by the Bible theme (click one to put it on screen); a picture or video's tile (click to show it); a media playlist's tile (click to play it), each on the Announcements layer when it is one of the announcements; a placeholder's box (Choose a song…, or drop a picture or video on it); a header as a small capital line | `playlist go ITEM [SLIDE]` |
| The media panel: its row of keys (`media_row.rs`) | One row over the media strip, which stays while the strip is hidden: the key that says which media the strip shows (All Media or a media playlist's name; as wide as the longest name, `media_row::places`), Hide / Show, Undo, Redo, Transitions ⌄ (Slides go on with: Cut, Dissolve, Another… for every other kind and how long it takes; Media goes on with: Cut; Dissolve, 0.4 s; Dissolve, 1 s; Fade, 1 s; At the end of a song, Next: Goes On to the Next Song or Stays on the Last Slide, which is Continuous) and View ⌄ (Pictures, Words Only, A Table; Size: Small, Medium, Large, kept as `slide_size` in `preferences.json`, `home/slides.rs` `tiles_across`). In a narrow row Undo and Redo go first, then the first key narrows. The theme version switch has no key in the window (`versions.rs` still decides when a version ends). Add Slide is in a song's ⋯ menu and the File menu | `continuous on\|off`, `settings set view=… columns=…`, `version use NAME [--keep]`, `version off`, `undo`, `redo`, `menu NewSlide` |
| The media panel: the media strip | Pictures and videos with their names, a video with a play mark, its length and, when it starts again at its end, the repeat mark at the lower right of its picture (`media_row::video_badge`; the length is read with its small copy by the bin's readers, `sp_video::length`; a playlist's video tile has the length alone, `studio::length_chip`); in a media playlist's own view an item switched off in it is dimmed and says OFF, and a picture with a time of its own says it in that corner (`studio::playlist_marks`; the item's menu there has Turn Off in “<playlist>”/Turn On and Show For (a picture's time, or a video's, which says it before its length: `studio::video_chip`; Another Time… types any on the tile: `media_row::time_field`): `media_row::in_playlist_rows`; Play This Playlist, or Stop This Playlist while it plays, and Each Picture are in the first key's menu: `media_row::playlist_jobs`; kept in `media.json` as the playlist's `seconds` and `own`, `media::Playlist`; what a playlist going round does with them is `media::Round`; `sp media-playlist items|off|on|seconds|item-seconds`) (a file's name without its ending, kept for two files that differ only in it, one line ending in … when too long, the whole file name on hover and in menus: `media::label`, `media::ellipsize`); click shows one behind the words (it is ringed in orange), or one of the announcements (what plays or last played on the Announcements layer, what a macro plays there, the Canva Sync playlist's) on the Announcements layer (`announcements::for_media`); drag onto a slide (its media), onto a song's bar or under a song shown by itself (a slide of its own), or onto the playlist (an item, where the ink line shows) or a placeholder (it fills it); the tiles wrap into rows at their own size, in a section that shows whole rows and part of the next (a row and a half; its top edge drags to two and a half or three and a half: `studio::media_grip`, kept in the window's choices) and scrolls up and down; a drag moves a tile (and the others picked out with it) to where the ink line is (`studio::drop_slot_in_rows`), in All Media (the bin's own order: `MediaRequest::Move`, `App::move_bin_items`, `Show::reorder_media`, which changes places only and tells the screens nothing) as in a media playlist put together by hand (`studio::sweep_media`, `move_shown_media`); Command/Shift-click, or a box drawn from between the tiles, picks several; Delete asks; ⋯ or right-click for a picture's or a video's menu under three headings (`media_row::item_menu`: Put it on screen: Show, Play on Announcements Layer; Use it in: Add to Playlist, Add to the open song as a Slide, Media Playlists; This video or This picture: Scaling, for a video At the End: `MediaRequest::AtEnd`, and Show in Finder, elsewhere Show in Folder: `file_window::row`, the one row in every menu that has it; Copy into the Library, for a file that isn't there: `media_row::copy_in_row`, `MediaRequest::CopyIn`), then Move Earlier, Move Later (`studio::media_moves`), Delete…; a video input's has This video input: Change Input…, Sound, Rename… and Scaling, and no Play on Announcements Layer; the two Add tiles after the last tile are `media_row::add_tile` (the file picker) and `video_inputs::add_tile` (the window that chooses an input, `video_inputs::window`: one grid of cards with live pictures, `ThumbOf::Input`, kept by `App::keep_input_cards` only while it is open); an input's badge is `video_inputs::badge`; a file being copied into the library, or waiting to be, says so at the top left of its tile (`studio::copy_tag`, `library_copies.rs`); the first key of the row picks a media playlist (and for the one shown: Play This Playlist, Play on Announcements Layer, Add to Playlist, Each Picture, Rename, Follow a Folder…, Delete; New Media Playlist…, then Add the Sample Backgrounds while any of the seven is not in the bin), whose view shows its items in the order played and has Remove from “<playlist>” (and Delete) in place of Delete… (not for one following a folder); Transitions says how one gives way to the next; the Add tile after the last tile adds some (`media_row::add_tile`; an empty bin has its big button instead, with Or use the sample backgrounds beside it), and so do pictures and videos dropped on it from the Finder (it opens and lights up for those only; song files dropped on it go to the songs); Hide folds the strip away | `media`, `media show ITEM`, `media add FILE…`, `media samples`, `media copy ITEM`, `media move ITEM earlier\|later`, `media delete ITEM --yes`, `media-playlist play NAME`, `announce media ITEM`, `announce media-playlist NAME` |

### Right column: what is on screen

This is the right column of the Service and Bible views. Nothing from the preview down to Clear
All moves, whatever is on screen, but for a video's box opened or closed. Where the window is too low
for all of it, it scrolls as one page (`studio::right_column`, `small_window::RightPage`): Clear All
stays in sight, at the foot or at the top, and the tab keys stop under it. In the Edit view (slides, themes, props, stage layouts) the right column is the inspector
alone, from its top to its foot (`studio::edit_column`): no preview, layer keys or Clear All; the
keyboard clears there (see Keys in the Edit view).

| Part | Does | Command line |
|---|---|---|
| Preview block | What the audience screens show, drawn by the screens' own renderer (videos move in it); the switch at its head shows the stage picture instead; with more than two screens, a small arrow beside it opens a menu to look at one screen, drawn as that screen draws it (its own theme, layers and colour; a stage screen in its own layout; one switched off or not connected says so over the picture), and Audience or Stage goes back; ON SCREEN or CLEAR at the right, or WORDS + VIDEO while words lie over a video that is heard (`studio::words_over_video`). Under the picture, the slide's number in the song as played, its group and the song (with no slide on screen and the announcements playing, ANNOUNCEMENTS and what plays there); a second line only when there is something to say ("Looking at Stream", or how far the slide's click builds have got); a dimmed line saying what Next will put on screen ("Next: Verse 2", "Next: Amazing Grace, slide 1"; `studio::next_line`, worked out by `App::next_up` from the same decision as the key, and only when what it depends on changes), its room kept when it says nothing; then a row always there for what plays (Identify first, "Identifying the screens: the room sees it" with Stop, then a video's keys, a test pattern) | `status`, `status --wait SECONDS --since TOKEN` |
| The row under the readout | Whatever is playing. A video: its row (Play or Pause; a groove to click or drag through, hatched before its start point and after its end point; the time left, amber in the last 30 seconds and orange in the last 10 unless it loops; SOUND), and under it the VIDEO bar (a lamp, what happens at the end, CONTROLS), whose box holds FILE, GONE and LENGTH, AT THE END, JUMP, VOLUME, STARTS AT and ENDS AT, and, while either is set, The whole video again (`studio.rs`: `video_row`, `video_handle`, `video_controls`; the points and the end action are kept with the media item, `sp_model::VideoSettings`); for the video on the Announcements layer while it is over the slides, otherwise for the one on the media layer. A video input on the media layer: its sound meter (a bar a channel, colours fixed along the scale, `video_inputs::meter_parts`, `ndi_in::meter_place`) and SOUND, and under it the bar that says LIVE, No signal or Gone and where it comes from, whose box holds Source, Signal, On screen, Pictures, Sound and VOLUME (`video_inputs.rs`: `row`, `handle`, `stats`; kept by `App::keep_input_live` from `ndi_in::Inputs::stream` and `take_peaks`, only while the preview is in sight). Or a test pattern with Off. Its room is kept when nothing plays, so Clear All never moves (the Announce key and Clear All take the announcements off) | `video play\|pause\|restart`, `video seek SECONDS`, `video mute on\|off`, `video status`, `video end stop\|clear\|loop\|next`, `video starts-at\|ends-at here\|SECONDS\|reset` |
| Slide, Media, Props, Messages, Audio, Announce | The six layer keys: each is lit while its layer shows, and clears that layer alone (off a Mac also F2 slide, F3 media, F4 props, F5 audio, F6 messages; on a Mac no F key is used) | `clear slide\|media\|props\|messages\|audio\|announcements` |
| Clear All | Takes everything off the screens (Escape; off a Mac F1 too); orange while anything shows | `clear all` |
| Tabs: Timers | A card each: count down, count up, to a time of day; a lamp, green while it runs, the time in a black window, Reset and Start or Pause; a click on the card folds its settings out under it (one card open at a time; the days of the week a countdown to a time of day counts by itself; Clear after zero, for a countdown; a time of day typed, as 10:30, 1030 or 7 pm, or stepped with the clock key); ⋯ (or right-click) for Duplicate and Delete; + makes one, its name ready to type | `timers`, `timer start\|stop\|reset NAME`, `timer new\|set\|rename\|delete` |
| Tabs: Messages | A plate at the top to type a message and show it over the slides: Show or Return, Change it while it is up, Take off (whatever message is up where it goes, as SCREENS' or STAGE's lamp says: a saved one too); with a stage screen set up, SCREENS and STAGE choose where it goes, each keeping its own words, and both can show at once (`stage message`). The words typed for the screens are kept as one message, "Quick message" when made in English, found by its `quick` mark, not its name (`messages::quick_message`), and not listed under Saved. Under Saved, a card each: its name, a line of its words, "leaves after 20s" when it leaves by itself, and its look, with an orange lamp while it is on screen; a click folds out Name, Words (fill-in tokens typed in: `{Clock}`, `{Timer: NAME}`), Look (Band, Box, Lower third; an older message keeps its own look) and Leaves by itself; ⋯ for Duplicate and Delete; + makes one | `messages`, `message show NAME`, `message hide`, `message show --text WORDS`, `stage message TEXT\|clear` |
| Tabs: Props | Slides of their own laid over the show (logos, lower thirds), a card each: a small picture, its name, under it "Stays until taken off" or "Clears itself after 30s", Show or Hide, and an orange lamp while it is on screen; a click folds out its name, Open in the editor, Picture (a choice of the media's pictures, shown once it has been copied into the library, one step for Undo, `removed::Removed::PropDesign`; "Made in the editor" when it shows no one picture; which one is ticked worked out once each time it opens) and Clears itself (Off or On, with its seconds); a double-click opens it in the editor; ⋯ for Edit in the Editor, Duplicate, Delete; + makes one | `props`, `prop show\|hide NAME`, `prop new\|delete` |
| Tabs: Macros | Steps done in turn, a card each: a lamp in the macro's colour, its name, how many steps (and that it runs when SoftPresenter opens, when it does) and Run (only Run or its number runs it); a click on the card folds out its name, its colour, and its numbered steps (each a field that changes it from the steps in groups, dragged by its row into a new order, × to remove it; Add a step offers the same groups: Clear, Messages, Props, Timers, Audience Screens, Go to a Song, Show a Picture or Video, Announcements, and Sync from Canva); ⋯ for Run When SoftPresenter Opens (start-up is a macro), Duplicate, Delete; a card dragged onto a slide makes that slide run the macro when it goes on screen | `macros`, `macro run NAME`, `macro new\|add\|step\|move\|remove\|delete`, `macro startup NAME on\|off` |
| Tabs: Stage | Which stage screen (with more than one; all by default); every layout as a tile, two across, with a picture of the stage in it, a lamp and its name, the one in use the lighter grey with a green lamp, a click switches; Edit layouts… at the heading's right. The stage message is typed in the Messages tab. With no stage screen: Add a Stage Screen… at the heading's right (adds one and opens its editor in Settings), a line saying there is none yet, and the layouts as pictures only, as many rows as fit whole | `stage on\|off`, `stage layout SCREEN LAYOUT`, `stage message TEXT\|clear`, `stage objects\|picture\|frame LAYOUT …` |
| Tabs: Audio | Audio playlists (+ in the heading makes one, its name ready to type); the player, one plate: a slider through the track, previous, −15, play or pause, +15, next, mute and the level, Play through, Shuffle, Loop, Crossfade (`audio.rs`: the playlists, what follows a track, and the player; `audio/stream.rs` decodes each track ahead on its own thread, by the app or FFmpeg; `audio/resample.rs` makes it stereo at the card's rate; `audio/ring.rs` hands it over; `audio/deck.rs` joins, fades and mixes on the sound card's thread); the Playlist row under it (the playlist chosen, ⋯ for Rename and Delete…); the tracks, numbered, the one playing with a green play mark (click to play, drag to move, ⋯ for Rename, Show in Finder (`file_window::row`) and Remove; Add tracks… under them) | `audio`, `audio play\|pause\|stop\|next\|previous`, `audio volume N`, `audio shuffle\|through\|loop on\|off`, `audio seek TIME`, `audio add FILE…` |
| Tabs: Translation (once VoxLive is connected) | The church's VoxLive screens, a card each with its name, language and kind, and one key: a click on the card, or on Show, puts that screen's captions on the screens in place of a verse (a second click on the card leaves them on); while they show, the card's orange lamp is lit and its key stays down and reads On screen, and a click on that key alone takes them off (`HomeState::voxlive_off`, the slide layer cleared) | `voxlive show N\|NAME`, `clear slide` |

### Keys in the Service view

| Key | Does |
|---|---|
| Space, → | Next slide. With another item opened (↑, ↓ or a click on its row), starts that item at its first slide (a picture, video or media playlist on screen already isn't started again: it goes on in the words on screen, with words cleared while it is up, in their song, or with no slide on to the next song or Bible passage); at the end of a song, with Continuous on, goes on into the next song or Bible passage. While a slide picked waits for Enter, goes on with what is on screen; with nothing on screen, Space puts the picked slide on and → / ← move the pick |
| ← | Previous slide; starts another item opened, as Space does; at a song's first slide, with Continuous on, goes back into the item before |
| ↑, ↓ | Opens the playlist item above or below (nothing, and no notice, at either end); in the Bible view under Slides, picks the verse before or after without putting it on screen; on the Bible page, as ← and → (with a verse picked and nothing on screen, moves the pick to the verse above or below; with something on screen, goes on with it) |
| Enter | The slide picked goes on screen (the first slide or verse of what the find box or the reference field just opened, or the verse ↑ or ↓ picked in the Bible view); with none, the open item from its first slide (with a library listed, the song chosen) |
| Home, End | First, last slide of the song, or of the passage a command put on screen (`bible REFERENCE --show`) until a song is chosen |
| Escape (off a Mac, F1 too) | Clear all; with the chooser of playlists and libraries or Edit Words open, Escape closes it instead (Edit Words without keeping what was typed) and clears nothing. In the reference field it clears too, and the verse typed is picked for Enter; with the books listed under the field it closes the list, and with nothing on the audience's screens it only leaves the field (the stage message stays). Held down, anywhere, it does one thing: its repeats never go on to the next |
| F2, F3, F4, F5, F6 (off a Mac) | Clear slide, media, props, audio, messages. A Mac's F keys are the system's, so there these are the layer keys' alone ("Button only" in the list of keys) |
| A letter | The slide with that hot key, or the group it stands for (A for the first verse, S for the second, C for the chorus, E for the ending…; the letter shows at the right of a group's bar). In the Bible view a letter or number starts the next reference in the reference field instead |
| Delete | Delete what is picked out: what Undo brings back goes at once (a playlist's items, slides, and in a media playlist's view its items, taken out of it); songs in a library and media bin items ask first, saying "This can't be undone."; in Edit, with nothing picked on the canvas, the list's open one (its Delete key) |
| Command-N | New Song |
| Command-1, -2, -3 | Service, Bible (cursor in the reference), Edit (Ctrl on other computers, for all of these) |
| Command-B | Bible as well (Bold while editing a slide) |
| Command-P | The chooser of playlists and libraries |
| Option-1 … 7 (Alt elsewhere), then 1 … 9 | Opens that tool tab and numbers what is in it; a number then starts that timer, shows that message (numbered as `sp message show N` counts, the quick message too, which has no card) or prop, runs that macro, switches that stage layout or plays that track. The numbers go after four seconds; Escape puts them away and clears nothing |
| Shift-Command-M, then 1 … 9 | Shows that picture or video from the media strip |
| Shift-Command-1, -2 | Audience screens, stage screens, on or off |
| Command-O | The menu of the slide on screen (a verse or caption on screen has none, and a refusal's cue says so) |
| ? | Every key, as a list; the switch at its foot is Show keys on buttons |
| Show Keys on Buttons (the key list's foot and Settings › Keys) | A small amber tag of its key beside each view, the playlist and library chooser, Audience and Stage, all the time (a tool tab has none); off, never (kept with the preferences; holding Command no longer shows them) (`keys.rs`) |
| SoftPresenter › Set Up SoftPresenter… | The setup a fresh install starts with (`setup.rs`, a file for each step in `setup/`): a welcome, then Languages (`languages.rs`: they choose what is recommended, kept as `church_languages`), Songs (`songs.rs`: the songs found on this computer, with `find_songs`' own search and rows, and free songbooks, `free_songbooks.rs`, with the song catalog's in development builds, `songbooks.rs`), Bibles (`bibles.rs`), Screens (`screens.rs`) and Ready (`ready.rs`: what is set, what the system will ask, anonymous reports) |
| Import files beside the songs, File › Import… (a Mac), or a drop on the window (pictures and videos alone with no pointer position, as on Windows and X11: the media bin, `file_drop::straight_to_media`) | The chooser and drop go through `file_import.rs`. A batch reads each kind in file order, picks its first item and stays on the listed playlist or library. In a playlist it puts the items after the open item with `put_in_playlist`; more than `file_drop::ASK_OVER` songs wait for the operator's word, as a drop's do (`put_dropped_in_playlist`). Undo removes the batch from that list. A song pack goes through `App::open_pack` instead: its own playlist, and its window first (`home/pack_sheet.rs`). Song files are read by `load.rs`, OpenLyrics `.xml` songs by `load/openlyrics.rs` (told by their root element, not their ending; any other XML is looked into as an unknown file is). Editable PowerPoint files are read by `pptx.rs`, other presentation formats use `convert.rs`, and `deck.rs` makes one slide per PDF page or picture. The files chosen from New Slides go the same way, with the name, theme and card chosen there (`file_import::How`), and so does **Bring In as Pictures** on the notice that names slides to check (`as_pictures.rs`): a second presentation beside the first. The saved decks can finish filling in their pictures after a restart. |
| A song pack opened in the window, or a playlist's Take to Another Computer… (`HomeState::packs_to_bring`, `pack_to_take`) | The windows **Bring In** and **Take to Another Computer** (`home/pack_sheet.rs`). **Bring In** comes as soon as the pack's own list is read (`pack::contents`, `Bringing::early`), and what a pack is to this computer is worked out behind it, on the thread that opens it (`pack_look.rs`, `App::pack_is_open`). It is small; Choose Songs… makes it larger, with every song in Find's own rows (`find_card::song_to_look_at`) and its words beside the list; one that is different is shown slide by slide beside the one here, with Keep Both, Use the One from Home or Use the One at Church. **Take to Another Computer** is the same two sizes for a pack to be made (`Taking`), from a playlist's menu, a song's Export… and File › Export Songs…; what is unticked is planned out of it (`App::plan_without`), and the notice that it is saved shows the file (`unfinished_start::show_file`). `App::answer_packs` does what was answered; when an import came in since the pack was compared (`App::library_stands`), it is compared again first, on a thread. **Bring In** opens by itself only when nothing has been on the screens for ten minutes (`on_screen::LastUp`), no field has the keyboard and neither Settings, the editor nor another window is open (`HomeState::may_open_a_pack`); otherwise the pack waits in the notices, whose Choose Songs… opens it. The windows keep only their own keys (Escape, Return, Space, ← and →), so the show runs on. `notices answer N pack:look\|pack:bring-in\|pack:cancel\|pack:go-to`, `song import FILE.sppack --check` |
| Import Folder… in the library chooser, or File › Import Folder… | Bring one library folder or a folder of libraries across. |
| Free Songbooks… in the library chooser or File menu (`HomeState::free_songbooks`, `open`) | The window **Free Songbooks** (`free_songbooks::window`): the songbooks shared by churches, by language (the app's language and the computer's first), each with its songs and size, Install (its download's per cent), "Downloaded · its songs come in once nothing is on screen", or Installed with Remove (asking first, and saying when a song of it that goes is on the screens or the Announcements layer, as it comes off: `App::songbook_off_the_screens`); the problem last met at the top; whose songs they are under the list. Its asks (`free_songbooks::Ask`) are carried out by `App::handle_free_songbooks` (`free_songbooks_cli.rs`): the download, its checks and the reading on a thread, the songs into the library through `take_songs` once nothing is on screen; `songbooks`, `songbook install|remove`. Escape or Done closes it; it counts in `window_over_the_window`, so no key reaches the show |
| Command-L | Back to the song on screen |

Every command, with its words, is listed by `sp menu`; any of them can be chosen with
`sp menu ITEM`. The Mac's menu bar (`menubar.rs`: `MENUS`) holds six menus of the standard items
(SoftPresenter, File, Edit, View, Window, Help); `COMMANDS` is the longer list `sp menu` uses, and
each of those has its place in the window. Windows and Linux have no menu bar. SoftPresenter ›
Check for Updates… (under About) opens Settings › About and checks there; the check, its one-at-a-
time rule, GitHub's releases, the version compared, the Updates row (`updates::row`), every state's
words (`updates::view`) and the kinds of network trouble (`updates::trouble_of`: a certificate
nobody vouches for is a network that blocked it) are `updates.rs` (`update check`).
`updates::set_hook` lets a build answer some other way; an updater that fetches a newer version
says how far it is with `updates::report` (bytes of bytes, ready, failed and why, cancelled),
what Update and Restart does with `updates::set_install`, and stops when the row's Cancel asks
(`updates::cancel_asked`). What is on the screens, by kind, is one answer for every updater and
for NDI's installer: `App::on_screen` (`on_screen.rs`), worked out each time the window's loop
comes round and kept for any thread as `updates::on_screen_now`; `sp update` names it
(`on_screen`). With anything up, Update and Restart and NDI's card keys ask first, in their row,
and their yes is the window's Clear All (`HomeState::clear_all_asked`, done in `draw_home` by
`on_screen::clear_asked`), the restart or the installer following only if the screens are clear
by then: `updates::restart_now` in `App::updates_tick` (which also makes a plain Update and
Restart's restart, never the key's press itself), and `NdiDownload::after_clear` in
`App::sync_screens`, both with what is on screen just then. NDI's card asks only for Install
(a download waiting); the keys that open the window or download never ask. Keys that ask and
then answer in the same place take a press only on its own (`studio::press_taken`).

**Ready for the service?** (under Add to Playlist, and in a playlist's menu) opens a sheet
(`home/ready_sheet.rs`) whose check is `ready.rs`: the app's own state is taken in at once
(`ready/gather.rs`), and the files, disk, sound output and words are looked at on a thread of its
own, which `App::tick_ready` starts, times out and hands over. `sp ready` waits for the same check.
It never plays, shows or opens anything on the screens. One rule says what is good
(`Report::verdict`): an area is good only with something seen of it, else wrong (`Fault`) or not
checked (`Unchecked`), and one nothing was said of is not checked. A new check is a `Fault` in
`ready/words.rs`, found in one of those two places with where it is put right (`Goto`, which gives its
line a key); what it can't tell is an `Unchecked`. While the
report is on the window, `App::watch_ready` takes it back once what it stands on (`Basis`, and the
sound output) has changed. Taking that in is on the window's thread, each second: the media bin and
the library are gone through once for it (`Library`), and nothing there asks the disk. What a command
is told depends on who reads it (`Reader`). The sheet (`kit::sheet_beside`) holds nothing up: the show's keys and the
window beside it work while it is open, and only the keys of the lists behind it wait
(`HomeState::list_covered`).

**File › Song Report…** opens the date range sheet and then the system's save window for a CSV.
On Windows and Linux the same sheet opens from Choose Dates… in **Settings › Slides › Song Report**.
`sp menu SongReport` opens it and `sp songs report` reads the totals. The app keeps the live time,
song details and playlist name in `song-uses.jsonl` in the data folder (`song_report.rs`).
Playlist item IDs keep reprises separate and carry the day's count through a restart or reorder.

### Keys in the Edit view

The keyboard is the editor's: Space, the arrows, Home, End, Enter and the letters never run the
show from here. Only the keys that clear reach the screens (`home_key_command` in `main.rs`):

| Key | Does |
|---|---|
| F1, F2, F3, F4, F5, F6 (off a Mac) | Clear all, slide, media, props, audio, messages, as in the Service view; not while a text box has the keyboard |
| Escape | First whatever it does in the editor: puts back the words being typed in a box, keeps the old name of one being retyped, lets go of the picked objects, closes a menu, a question or the sheet adding a theme version, stops a drag. With none of those (`HomeState::escape_edits`), it clears all, but never as it repeats while held down. On a Mac it is the one key that clears from the Edit view (one layer alone is cleared from the Service view) |

## The Edit view (slides, themes, props, stage)

```
┌──────────────────┬─────────────────────────────────────────────┬───────────────────────────┐
│ SONG             │ ruler ─────────────────────────────────────  │ [Shape] [Text] [Build]   │
│ ▤ Song title     │  ADD Text Shape▾ Media Web Page NDI Source AirPlay Linked Text▾  (the open tab is light) │
│ SLIDES           │ ┌───────────────────────────────────────┐    │  font, size, colour,     │
│ Add Copy Del ↑ ↓ │ │                                       │    │  outline, shadow, fill,  │
│ ┌──────────────┐ │ │         the slide, full size          │    │  gradient, spacing,      │
│ └01 ● VERSE 1──┘ │ │   drag to move, handles to resize     │    │  linked text, builds…    │
│ Objects          │ └───────────────────────────────────────┘    │                          │
│   T Main         │ X  Y  W  H                     Grid   Fit    │ [Slide Notes] [Live Edit]│
│   ▢ photo        │                                              │                   [Show] │
└──────────────────┴──────────────────────────────────────────────┴───────────────────────────┘
```

- **Left**: at the top a switch, Slides · Themes · Props · Stage, for what is edited. Under it,
  for Themes the themes and the open theme's templates. Slides, Props and Stage share one look
  (`studio::list_heading`, `list_keys` and `list_picture`): SLIDES, PROPS or STAGE LAYOUTS, a
  row of keys acting on the one open (Add, Duplicate, Delete, ↑, ↓; `studio::list_keys`: the three names at the app's key size where they fit the column, and where they don't, in a language with longer words, all five as 28-point picture keys whose names are their tooltips, never smaller lettering), then each as its picture
  with a strip under it (number and name); a click opens one, a double click renames it in
  place, a drag moves it to the ink line (`home::list_drag`, as the slides do; templates and
  themes too, the built-in theme staying first), a right-click has its other choices (a prop's:
  Clears Itself, Rename, Duplicate, Delete; a layout's: Rename, Duplicate, Delete). Delete
  with nothing picked on the canvas is the list's Delete key. A prop, a layout, a template or a
  version deleted goes at once and Command-Z puts it back, open again: it is kept in the app's
  one history (`removed.rs`, `ShowHistory`), with a step in the Edit view's own undo order
  (`EditStep::Deleted`) so Command-Z there reaches it among the slide's own changes; slides
  deleted ask first. Props with none yet shows the list empty, with Add
  (`home::empty_props_view`). The objects of what is open sit at the foot, front first (lock,
  hide, rename, drag to reorder).
- **Slides** (`home::slide_list_head` and `slide_list`): SONG over the songs to choose from
  (`studio::list_choice` rows: the playlist's songs, or the library's, and the song open;
  click to edit another), then SLIDES and its keys, which act on the slides picked out or the
  one open (Add a slide after it, Duplicate, Delete at once, ↑, ↓), then the slides in the order
  written. A strip has the number, the group's dot and the group's name (and label); the
  slide on screen has an orange strip, slides picked out a faint ring, a slide switched off is
  dimmed. A double click (or Rename Group on the right-click menu, with Duplicate, Delete,
  Move Up and Move Down) retypes the group's name in the strip; dragging moves a slide (and
  those picked out with it) to the ink line. The pictures are 224 wide, the props' and
  layouts' 204: the design's slides view sits 10 in from the column's sides, not 20.
- **Canvas**: beside Grid in its line, the backdrop's key (`home::backdrop_key`, `EditBackdrop`,
  kept in the preferences as `edit_backdrop`): what shows behind the slide being edited where it
  is see-through or plain black (Checkered, As on Screen, Light, The Media on Screen), drawn only
  into the editor's own picture (`Thumbs::canvas`, `sp_render::build_layers_for_editor`). The Add toolbar over the slide (`add_bar.rs`, one list of kinds for every editor,
  `add_bar::kinds`): one rounded well, 34 tall, with a soft shadow and a thin line round it;
  in it the caption ADD, then a flat key per kind, 28 tall, its picture beside its name and as
  wide as they need, with a small ▾ after the name of those that open a choice under the key.
  `add_bar::Plan::of` picks the keys' form from the canvas's room and the window's width alone:
  with the caption from 1250 points of window, tighter without it under that, and every key
  its picture alone (a 28-point square, its name the tooltip) where the names don't all fit, as
  at 1100 × 700 with the left column beside the canvas. Fitted, well and slide are one block
  centred in the canvas, the well centred over the slide 34 points above it (`add_bar::fit`);
  zoomed, the well is pinned at the canvas's top left and takes presses (`add_bar::pinned`). A
  template's or a stage layout's name (and a layout's Undo and Redo) has a line of its own over
  it. Kinds: Text, Shape (the shapes with their pictures and keys, the plain rectangle first), Media (a picture or a video from a file, which plays in its box when the
  slide is on screen), Web Page (a box showing a live web page; its address is typed in the
  inspector's Web Page tab), NDI Source (a box over the whole slide showing a live NDI source, chosen in the inspector's NDI Source tab: Source menu, Look again, a line saying what is so, Fits, Quality, Sound; `ndi_in.rs`, `inspector::ndi_source`; the picture is received on a thread of its own and put where every drawing thread finds it, `sp_render::show_ndi`, and the screens only look for news in `Output::take_video_picture`); pictures and videos can be dropped on it from the Finder. Double-click a
  text box to type in it, on the slide itself (`type_on_slide.rs`; the caret and the selection
  are placed by the renderer's layout of the words, `sp_render::text_place`). The letter keys add objects (T for a text box, one key per shape).
- **Inspector** (the whole right column; `inspector.rs`): its tabs follow what is picked. The
  object's own tab is first, named for what it is: Text (font, whose menu lists the fonts chosen last at its top, kept with the settings (`recent_fonts.rs`), weight, size, B I U S, colour and
  alignment, effects, spacing, fitting, capitals, the colour behind the box, and Shows: its own
  words or linked text such as a clock or a timer (`inspector::link_choices`, the same list as
  Add › Linked Text), with the link's rows under it, the same in every editor (a timer's Format
  and Auto-start, a clock's Hours and Seconds, the notes' Lines, the next slide's Songs and
  Bible); a theme's boxes for words have Holds instead; it fits one screen, and what is set once
  opens from a key on its row as a small panel over the rows (`Panel`, `panel_over`, kept as
  `InspectorState::panel`; `more_key` is the dots, `ramp_swatch` a colour row's last swatch): the
  words' gradient, Outline's and Shadow's looks, Margins and spacing, Lines (breaks, bullets,
  scrolling, the band behind the lines), and the gradient of Behind, which sets the object's own
  `fill` and `gradient`; its head says
  THE WHOLE BOX, or SELECTED WORDS and the words quoted while words are selected in a box being
  typed in, and font, size, B I U S and colour then change only those words, a half-lit key or
  "Mixed" showing where they differ; Copy style and Paste style are keys at its foot, with Back
  to theme and Clear word styles under the dots beside them; in a template, Holds says which of a slide's words the box takes, or that it is fixed text), Shape (which shape, a rectangle's corners from sharp to fully round, fill, gradient, outline), Picture and Video (the file's name and how it
  fits; a video's line says it plays from the start while the slide is on screen), Web Page, NDI Source, AirPlay, Screen (each of these that shows a picture ends with Behind, the object's `fill`; `fill_rows`). Then Box, the same seven rows for every kind (Place,
  Align with the six line-up keys and, for three or more, the two that spread, Rotate with the two flips after the angle, Opacity, Effects: Outline (not for a shape) and Shadow, each a switch with dots that open its panel (`switch_with_more`, `Panel::BoxOutline`, `Panel::BoxShadow`),
  Order, Object: Rename (which retypes the name in the Objects list), Duplicate and Delete (their names where the three fit one line, else all three as picture keys: `object_keys_named`), Undo, Redo, Reset to theme), and Animation (two rows, Comes on and Goes off, each an effect, the dots to its panel (`Panel::BuildIn`, `Panel::BuildOut`) and a line saying what will happen (`build_says`), then Click order;
  not on a theme's template or a stage layout). Several objects of different kinds
  have Box and Animation only, under a line saying how many and what. With nothing picked the
  column has a plain heading (SLIDE, PROP, THEME SLIDE, LAYOUT); under SLIDE are the group the slide is in, with Change… (the song's groups to choose from, asked of the app as `SlideRequest::Group`, a step of the Edit view's Undo), and the slide's own Label, Template and Go to Next (`slide_panel`; its notes are the footer's Slide Notes). Every row is a caption in small
  capitals in a column at the left (`row`), then its controls: separate keys (`square_key`,
  `word_key`), numbers, menus, and colours as a row of swatches that always fits one line, ending
  in a well for any colour (`swatch_row`). A row that belongs to a switch on the same tab
  (a build's rows) stays while the switch is off,
  greyed, so no row moves on a click.
- **Footer** (at the foot of the inspector): Slide Notes, Live Edit (changes reach the screens
  as they are made), Done.
- **Stage** (Edit › Stage; Screens › Edit Stage Layouts… and the Stage tab's Edit Layouts… open
  it): the layouts for the stage screens, edited with the same canvas, Objects list and
  inspector as a slide. Left: STAGE LAYOUTS, Add, Duplicate, Delete, ↑ and ↓, and each layout as
  a live picture of the stage in it (shared with the Stage tab, `live_tabs::StagePictures`),
  its right-click menu for Rename, Duplicate, Delete. Over the canvas: the layout's name, Undo and Redo, and the
  Add toolbar (Text, Shape, Media, Web Page, NDI Source, AirPlay, Linked Text with the list every
  editor has, `add_bar::linked_choices`, Current Slide before Next Slide and Next Label after
  it; a link the stage has an item for adds the item, `stage::item_for`, with that item's own
  look, which Back to stage look gives it again, `stage::starting_look`; and Screen with the
  audience screens); under it two lines saying the keyboard edits here. The
  inspector, with nothing picked, is LAYOUT (its name, the stage screens using it); for an item
  the Text tab has, under Behind, the rows every linked box has: Shows (the item's name, or for
  a Timer the timers), a line saying what it shows, and its link's settings (the timer's
  Format, the clock's form, Lines of notes, Songs and Bible for Next Slide; Current Slide's
  Songs and Bible are `StageShows::songs` and `bible`), drawn by `stage::slide`, a block for each
  language; a screen picture's Screen tab has its screen, corners and
  label. The arrows move an object 10, Shift one pixel (on a slide 1, and Shift 10). While it
  is open the keyboard does not run the show, as in the rest of Edit: only the keys that clear
  reach it (see Keys in the Edit view).
- **Themes** (Edit › Themes; View › Themes, Control-T and `sp view themes` open it): the same canvas, tools and inspector, editing a theme's
  layouts (templates). A layout's text boxes say where each kind of words goes; its shapes,
  pictures and videos are drawn behind the words on every slide that uses it, or in front of
  them when the Objects list has them above the text boxes (`ThemeTemplate::in_front`; the
  editor's draft is `EditDraft::of_template`, whose `stack_slot` and `restack` keep them above
  or below all the boxes). With nothing picked on a song template, the inspector's rows are the
  theme's own, and among them Song end: the theme's mark for the end of a song, with Change…,
  which opens The end of a song over the editor for the theme open (Other windows, below; not on
  a Bible template); and, only when the template open leaves words off its screens, Not shown
  with this template: each kind of words in use that it has no box for, with Add a Box
  (`left_out.rs`, `inspector::left_out_rows`). The left column
  is in the slides view's look (`studio::section_head`, `plain_row`, `picture_actions`,
  `picture_card`): THEME with + and the themes as rows (MAIN on the main one; a right-click
  for Make It the Main Theme, Use On, Rename…, Duplicate, Delete…); then TEMPLATES with a
  switch, Usual | each version the theme has, and + Version (a sheet: the name, offered from
  other themes' versions, and which templates it starts as copies of); with a version shown,
  a line about it with ⋯ (Rename… in every theme, Add a Copy Of, Remove It From the theme);
  the row Add, Duplicate, Delete, ↑, ↓ acting on the templates shown; and the templates as
  pictures with a strip (number, name, what it is for; a right-click for Used For, Rename…,
  Duplicate, Delete). Over the canvas, at the left, the theme, the version and the template,
  with the tools at the right.

## The Bible view

```
╭─────────────────────────╮ ╭───────────────────────────────────────────────────────────────────╮
│ [Books|History]  [Hide] │ │ (John 3:16 ) [‹][›] [+ Add|▾] │ [Page|Slides] [Аа Auto] [Options] │
│ BOOK              [⊞|≡] │ │ TRANSLATIONS [SYN] [KJV] [Change]                                 │
│ [Gen][Exo][Lev][Num]…   │ │ John 3  [KJV + SYN]                                               │
│ [Mat][Mar][Luk][Joh]…   │ │  14  And as Moses lifted up the serpent…                          │
│ JOHN · CHAPTER          │ │      И как Моисей вознес змию…                                    │
│ [1][2][3][4][5][6]…     │ │ [16  For God so loved the world…   (picked: well, ring)]          │
│ VERSE · ⇧ FOR A PASSAGE │ │       Ибо так возлюбил Бог мир…                                   │
│ [1][2][3][4][5][6]…     │ │ MEDIA (All Media ▾)                       (Dissolve ▾) +          │
╰─────────────────────────╯ ╰───────────────────────────────────────────────────────────────────╯
```

- The left column, in place of the playlist (`bible_page.rs`, `left_column`): Books | History
  and Hide. Books: the Book heading with a switch at its right, Keypad (a grid icon, the first
  look) or Lists (lines), kept with the preferences (`bible_books`). The keypad: all 66 books as
  keys named short in the operator's language (`book_key`), then the book's chapters, then the
  chapter's verses, in one column that scrolls. The lists: book, chapter and verse side by side,
  each scrolling on its own, opened on what is chosen (the books in full under the testaments).
  Both dim what the first translation lacks and number chapters and verses as the page's Bible
  does (`BiblePage::page_bible`: the first in use of the language the page is read in); both hand
  a click to the one `choose`. History: the passages that were on screen, newest first, a click
  brings one back, and Clear history. Hide puts the column away and the middle takes its room;
  Books, beside the reference field, brings it back (kept with the preferences).
- The bar along the top (`home.rs`, `bible_bar`): the reference field (236 wide when there is
  room; a reference in English, Russian or Ukrainian, or words to find), ‹ and › (a verse longer
  at the start or end), + Add (the playlist in front; ▾ for another), Page | Slides, Аа (the
  language the page is read in: Auto, English, Русский, Українська; `bible_read_in`), Options. In
  a middle too narrow for one row, the right part takes a second.
- The translations line: TRANSLATIONS and each Bible's short name, Change. Opened: a row per
  translation (up to four), each a Bible (None frees it for another row), the box its verse goes
  in, the box its reference goes in, its licence (i) and ×; + Another translation, Manage
  Bibles…, Done.
- The passage (`BiblePage::shown`) is what was asked for: the title, Add and the lit verses
  and keys follow it. Its slides (`BiblePage::held`, one for each of the two places, with the
  passage's place among them) are, with a slide a verse and the passage in one chapter, the whole
  chapter's (`bible::page_deck`), so Space goes on through the chapter; otherwise its own. One too
  long for its slides is split (`passage_split.rs`: a thread measures with
  `sp_render::words_overflow`; a verse's parts are the slides of its group), and
  `split_passages_again` splits it again when that comes late or the Bible template changes. A
  playlist's passage runs as its own slides (`SlidesOf::Passage`); Open on the Bible Page opens
  it as the page opens any (`SlidesOf::Page`). The history notes the passage asked for
  (`passage_held`); its list reads no Bible on the window's thread: a row that needs one shows its
  passage as it was kept until `BiblePage::read_soon` has it.
- Page (`bible_page.rs`, `page_view`): the passage's whole chapter as the page's Bible numbers it,
  a verse to a row with the same verse in the next Bible under it (with that Bible's own reference
  in small faint figures when it numbers it otherwise); the passage's verses bright, the verse on screen tinted
  orange, the verse picked in a well with a ring. A click on a verse with a slide puts that slide
  on screen (its slide is its place among the verses the slides were made from); a click on a
  verse with none looks it up and picks it. Laid out once per passage,
  Bibles and width; only the verses in view are drawn. Slides: the slides made for the passage
  as tiles drawn by the Bible theme, at the Service view's size (`slide_grid`): with a slide a verse
  the chapter's, the passage's in a 2-point faint ring (`SlideDeck::ringed`, from
  `BiblePage::ringed`). Which is kept with the preferences.
- Options: how verses become slides, the theme and layout for Bible slides, and the Bibles
  installed (more can be downloaded).
- The Bibles window (`bible.rs`, `manage_bibles`): a search box, Install from File… (the
  system's window for choosing a file, `handle_bible_file_request` in `main.rs`), Done; the
  Bibles installed, each with Remove (but for the four built in); those offered, by language,
  the languages the person uses first (`your_languages_now`, `offered_in_order`),
  with Install. A Bible file dropped on the window (`file_drop::Kind::Bible`, found while it
  is held over the window; a file of any other ending is looked into when dropped) or chosen
  is read on a thread of its own (`App::start_bible_work` in `main.rs`, running
  `bible_store::run` with the shelf as it was, `Shelf::known`; `finish_bible_work` takes the
  result in): the app's own `.spbible` as it is (under a name of its own if it names a Bible
  built in or offered), another program's format read by `sp_bible::import` and made into one.
  The same Bible installed again replaces its earlier copy, which goes to the Trash once the
  new one is in; until then it waits beside it (`kjv.earlier.spbible`), and a start that finds
  one waiting puts it away, or back where the new one is missing or damaged
  (`bible_store::finish_replacing`). One that doesn't say its name, short name and language
  waits in the queue of sheets that ask
  (`bible::details_sheet`, a modal with Name, Short name, Language, Cancel and Install; several
  dropped together are asked about in turn), and its Install goes to a thread too.
  `sp bible install FILE --name --short --language` waits for its job.
- Add keeps the passage in a playlist, to open again with these settings.
- Keys: Return in the reference field (or in the find box) picks the passage's first verse and
  gives the keyboard back; ↑ and ↓ pick the verse before or after (never putting it on screen;
  on the page they follow `running::pick_key` as → and ← do, see `bible_pick_keys`);
  Enter puts the verse picked on screen (so does Space with nothing on screen, while → and ← move
  the pick); Space, → and ← then go verse by verse. The pick is `HomeState::picked` (`home.rs`),
  the rules for the keys `running.rs`.
- The keypad and the lists: a click on a book loads its first chapter, on a chapter that chapter
  (the whole chapter the passage), on a verse that verse alone (Shift for a passage), each with
  its first verse picked; one click puts nothing on screen (`bible_page.rs`, `choose`). A
  double-click on a verse looks it up as one click does, picks it and asks the app for Enter
  (`HomeState::enter_after`), which puts it on screen once the passage is in its place, through
  `App::enter_key` as the key does. Set to A Double-Click (Settings › Keys), a second click on the
  verse a click picked is the same however slow, on the page and its slides too
  (`HomeState::verse_click_does`, `key_table::two_clicks_do`).
- Words (not a reference) typed in the reference field list the verses holding them as they are
  typed, in place of the passage, found on a thread of their own (`find.rs`, `search_page` and
  `Finder`, compared folded by `verses_holding`); `sp bible search` lists them too. On the page
  they are a list (`bible_page.rs`, `found_list`), under Slides their slides
  (`home/slides.rs`, `found_grid`; each made once by `BiblePage::found_slide`); the words
  searched for are drawn lighter from where they stand in each verse (`catalog::found_in`,
  `bible_page::found_line`).
- Chapter and verse numbers follow the language: what is typed is read in the numbering of the
  language typed (`bible::numbering_of`: the first Bible in use in it, else English or Synodal,
  else the first translation's), turned into the first translation's for the slides
  (`bible::renumbered`, through the versification tables `sp_bible::convert` reads); a name the
  operator reads is numbered as its language numbers (`bible::named_in`). A playlist's passage
  and a history entry keep their numbering and the Bible they are counted in, which may have a few
  chapters in another numbering (`bible::KeptIn`, read by `SavedPassage::kept_in` and
  `HistoryEntry::kept_in`; a Bible no longer in use is still asked while it is installed, and one
  kept before the Bible was noted is read by the first translation when it is so numbered, else by
  the one in use that names the book so).
- What the operator reads (the reference field after a lookup, the books in the keypad and the
  lists, the page, the verses found, the find box's Bible rows) is in the language chosen with Аа
  (kept with the preferences, `bible_language`), or on Auto in the language the reference was
  typed in, or with nothing typed the session's (at first the computer's); the slides follow the
  rows above whatever the language, and choosing one makes nothing again. Chapter and verse
  numbers are the first row's. The rule is in `bible_language.rs` (`Reading`); the computer's
  language is read once at start in `system_language.rs`.
- **The app's own language** (not the Bible's): `i18n.rs` holds the language in use
  (`Choice`: the computer's, or English, German, Spanish, Russian, Ukrainian; kept in `Prefs.language`),
  `t`/`ts`/`tf`/`tn` look words up by place key with the English as the fallback, and the tables
  are `crates/sp-app/locales/<language>/<area>.json` (listed by `build.rs`). The Language card is
  `home.rs` (`language_card`, `language_menu`), also used by the setup's first step.
  `SOFTPRESENTER_LANGUAGE=es` stands in for the computer's language in a test copy.
- Command line: `bible REFERENCE [--show [--expect MARK]]`, `bible view page|slides`, `bible books keypad|lists`,
  `bible language auto|en|ru|uk|de|es`.

## Settings and dialogs

Settings replaces the left and middle columns of the operator’s window. The top bar, preview,
layer keys, Clear All and tool tabs stay available. Press the gear again or Escape with no field
or menu active to return to the previous view. Each Settings page scrolls in the middle.

| View or dialog | Opened from | Holds |
|---|---|---|
| Screen editor | A card in Settings › Screens, Screens › Configure Screens…, or a layer key’s menu | Audience and stage screens: where each goes (a display, a window, NDI, a DeckLink output with its Keyer first, one choice for an audience screen (Off, Fill and key, Over the card's input; keyed, the screen is see-through with premultiplied soft edges by `Screen::set_keyer`, with a small Soft edges choice under it; Off makes it solid; a keyed screen saved solid is made see-through as it loads, `screens::settle_keying`, which also turns off a stage screen's keyer), then its format (starting in the card's own, as Desktop Video Setup sets it, and saying where the format comes from, or in amber that Desktop Video Setup has another, with Use FORMAT), in `screens/decklink_ui.rs`; `decklink`, `screen set SCREEN output=decklink:N mode=FORMAT keyer=external`), its name, for a wall or another odd screen a card of its own, LED wall or other shape (its Use, Picture and Test picture rows, told below); its look (which layers, colour, covered edges; while VoxLive is connected and has screens, a line of its own under the layers, VoxLive captions with its On/Off key and a sentence saying what it does, `home.rs`'s `voxlive_row`: off, the screen shows nothing in place of VoxLive's captions while they are up, `screens::Look::voxlive`, drawn by `output::slide_shown`; `sp screen SCREEN voxlive on|off`); any screen's Test picture (Off, On this screen: the wall test picture at the screen's true size, `wall_test.rs`; on every screen from Wall in Settings › Screens' check strip; `sp test wall [SCREEN]`); any screen's Use (The whole display, or Only a part of it, with its size and place in the display's pixels, for an LED wall that shows a part of what it is sent; `screens/part.rs`; `sp screen set SCREEN part=WIDE,HIGH,LEFT,TOP|on|off`); any screen's Picture (Show the whole slide, or Fill the screen with the part to Keep, for a screen of another shape than the slides, with a line saying what that does on this one; `screens/shape_ui.rs`, drawn by `sp_render::Placement`; `sp screen set SCREEN picture=whole|fill keep=top|middle|bottom|left|right`); an audience screen's Background, Solid or See-through (clear where nothing is drawn, for lower thirds over a camera in a switcher or streaming app; Soft edges Straight or Premultiplied; not shown for a keyed DeckLink screen), and Key (shows another screen's key, white where solid, beside it on a second display or NDI name), in `screens/background_ui.rs`; an NDI screen's Sound, Send what plays (the sound of videos and audio playlists goes out with its picture; `sp screen set SCREEN sound=on|off`; the mix is made in `sp_video::sound`, which taps each sound output and, through `mac/tap.rs`, the Mac's own video player, and each block is handed to `sp_ndi::Sound` by `output.rs`'s `NdiSound`); what each is doing now (for NDI, how many receivers are watching, or that nobody is; why a key shows black); on Linux, under an NDI screen while NDI isn't installed, Download NDI… (NDI's SDK downloaded, its licence shown with Accept and Cancel, NDI's runtime installed in the data folder's `NDI/`; then the version and date, with Remove: `ndi_download.rs`, the download read in `ndi_download/sdk.rs`; the same under an NDI Source box's line in the inspector); Identify. `sp screen set SCREEN background=… alpha=… key=…`, `sp screens` |
| Settings | ⚙, ⌘, or Ctrl+, | Its list in four groups, each row ending in how its page stands (`home/settings.rs`). While it is open the keys that run the show do nothing, as when it was a window of its own (`home_key_command` and `enter_key_is_free` in `main.rs`); Escape closes it. The room: Screens (`home/settings/screens_page.rs`: how many are going out and how many need attention; the check strip, Identify and the test patterns as a segmented switch; All audience screens, All stage screens and Details, the technical line on every card, kept in the preferences as `screens_details`; then a card for each screen, audience screens first: a picture standing for it, its colour, name and On key (the screen's own switch, `Screen::on`, as Output's Off: off keeps where it goes, NDI and DeckLink sending black, `OutputMsg::Dark`; for a screen with nowhere to go yet, the key opens its editor in Settings), what it is doing, its kind and where it goes, and Use a window for now for a display that isn't plugged in; a click on a card opens that screen’s editor in the middle column; Add a screen adds an audience screen that goes nowhere; what happens at start is a macro run when SoftPresenter opens), AirPlay, Sound (a Routing card: Video sound, the one level every video plays at). On screen: Slides (the copyright line drawn on a small slide, where it falls as four keys, the CCLI licence; End of a song, a small slide with the mark and its On/Off, `end_mark.rs`, and Change how it looks…, which opens The end of a song over Settings for the main theme (below); the transition for all slides as keys with a picture and More…, Carry on to the next item; Grid, Words only or Table, and Interface size: Automatic, 80% to 175%, `interface_size.rs`, applied to the operator’s window in `main.rs`, `sp settings set interface_size=`; `home/settings/parts.rs` has the pieces every page is built from), Groups (names, colours, keys and how many slides use each), Language (This computer's and each language in its own name with its flag, as keys). Advanced: Keys (Show keys on buttons; Running the show (`home/settings/keys_card.rs`): Key layout, then Show a slide with, One Click or A Double-Click, which follows the layout until a half is clicked (`key_table::SlideClick`, kept as `slide_click` once chosen; `HomeState::set_coming_from_softprojector`, for the first-time setup, sets the key layout and puts Show a slide with back to following the layout), and a row for each key; then every key the list of keys has, from the same list, then the menus' shortcuts), Command line (the sp command's row: whether `sp` is installed, with Install, Use This Copy and Remove), Song files (Find songs on this computer: before a search one line, Look for songs you already have, its sentence saying where it looks (the first two folders added join it, the others counted; three lines' room kept from the start, the keys under it at its left where one folder of an ordinary name wouldn't fit beside them, a name too long cut in its middle, the whole paths under the pointer) and that nothing comes in until you choose, with Choose a Folder… and Find (84 points at least); Search Another Folder… and Find Again when nothing was found; looking, with Stop; a row for each songbook, library or folder of song files found, with what is new, already here and found twice, ticked to import, a caution under it in amber (copied while SoftProjector had it open, said once under the first of the file's libraries; cut short; more of its song files in the cloud), or dimmed when nothing is new, it couldn't be read (why, under its name in amber across the row, two lines at most, the whole of it under the pointer) or it is only in the cloud, only the rows in view laid out, and Import New Songs, its words and size the same whatever is ticked, with how many new songs come in beside it in room for two lines; over them, when the search ended before it had looked everywhere, why (stopped, its 90 seconds, its 200,000 files and folders, or gone wrong); bringing them in, and what came in; the search and its dry run are `find_songs.rs`, run on a thread of its own, the import and `sp songs find` are `find_songs_cli.rs`, the card is `home/settings/find_card.rs`, its Choose Songs… a list of one source's songs to tick (`choose_songs`); a library in `Songs.db` and `SongWords.db` is read by `load/song_pair.rs`. Then Read them again: Reload songs; what happens when a song was changed elsewhere), About (a row each for Updates, Go back to the last version and Safety copies (`safety_copy/window.rs`, which open its window over Settings: the list, and the question before either), What's new, Help, Something wrong, or an idea? (Report or Request…, the Report a Problem or Ask for Something window over Settings, `report_request.rs`), First-time setup (Set up SoftPresenter…) and Licences; What's new opens the What's new window over Settings (`whats_new.rs`): the version's changes in New, Better and Fixed, then the versions before it, from CHANGELOG.md as built in, each version in the app's language where `locales/<language>/CHANGELOG.md` has it; Help › What's New in SoftPresenter on a Mac and `sp menu WhatsNew` open it too; Updates says what the last Check for Updates found and when, with its key, and a newer version found on GitHub gets a row with Open the download page). Groups is a card of each group's colour, name, key and how many slides of the library use it (counted again only when the songs change, `kept.rs`). Connect: Integrations (one card for each service, the same for all, with its logo (`logos.rs`), name, line, light, how it stands and one key, opening its page with the way back; Worship Leader App only where the song catalog is offered. Each service's page is in Settings' cards and rows (`home/settings/parts.rs`): its long line, then what it shows first, then the connection and the account. VoxLive: Your VoxLive screens, a row each with Change Look › to change its look, with a preview, and save it to VoxLive; Connection, the key's start with Find Screens Again and Disconnect; or Connect with the key's field; `voxlive …`, `voxlive look`. Canva Sync: Sync (last updated, Sync Now or Stop), The presentation (its link, its pages as numbered tiles to click the divider in), Where it goes, Account; signed out, Connect with the church's integration, or take over the old sync script's sign-in; `canva …`. TimelyChurch: Upcoming services, then Connection with Check Now and Disconnect; or Connect to TimelyChurch, with only a pairing code (its address is built in). Worship Leader App, in development builds only: its songbooks on this computer with Remove, then the recommended ones and every other language with Download; `catalog …`. The last card, dashed, "Don't see what your church uses?", opens the Report a Problem or Ask for Something window over Settings at Connect an App or Device (`report_request.rs`: three kinds, three fields each, the tick for this computer's details and its cleaned recent log with See What's Sent, sent on a thread of its own to the reports server, with Open an Issue on GitHub ↗; the details and the log in `report_request/attachment.rs`).). AI assistants (`mcp/pane.rs`): How much it may do, Off, Prepare or Prepare and run the screens over the two switches, with what Prepare allows and what is never allowed; Connect one, a tile for Claude, ChatGPT, Gemini and Grok with its logo place, where SoftPresenter stands in its apps, Add (Remove once added, Replace where another program has the entry) and Copy setup (a message to paste into the assistant, What gets copied shows it), and Cursor and VS Code under Other apps; kept in `ai-assistants.json`; `sp mcp`, `sp mcp connect|disconnect|status`, docs/mcp.md). Phone remote (`remote/pane.rs`): Connect a phone (the first password with Show and Turn On; while on, the code to scan, which holds the page's address in figures and nothing else (`remote::PhoneDoor`, drawn from `room_screen::code_of`), three steps, and the address to type, by the computer's name and as figures, with Copy; with no code, why), Connected now with Disconnect, Devices remembered with Forget and Forget All, Remote Control (its switch while on, Change Password… with Cancel; folded under Port and certificate, the port, the key's fingerprint and Make a New Certificate), then Overlays (`remote …`) |
| The end of a song | Settings › Slides, Change how it looks… (the main theme); Edit › Themes, Song end's Change… (the theme open there) | A theme's look for the end of a song's mark (`end_look.rs`; the look is `sp_model::EndLook`, in the theme's file): a small last slide showing the mark as it will be, and five rows, Mark (seven), Size (40% to 160% of the words', A− and A+), Colour (the words' own or one of eight), Place (under the last line, or the bottom of the screen) and Under (Each language or The last words only, for a slide with a translation; greyed while Place is the bottom of the screen, where there is one mark). It is drawn over the window its door is in, which it dims. A change applies at once, to the theme, its file (written once the changes pause) and a last slide on screen; Done, ×, Escape or a click outside closes it. Opened in the Theme Editor, the keys that run the show wait for it only while the editor is there: it goes with the editor however that is left. Whether the mark shows at all is Settings › Slides' switch (`end_mark.rs`). Under the rows, a sentence says what a full last slide does: the mark moves down as far as the screen allows, then the words are made a little smaller for it, or the mark is (`sp-render`'s `end_mark_place` and `end_mark_shorter_box`) |
| AirPlay | Settings, AirPlay | Showing an iPhone's, iPad's or Mac's screen (its own Screen Mirroring; unofficial, and said so beside the switch): the switch (off until switched on), the name devices see, Ask me each time, who is connected with Stop, the ports. A device that asks is a question in the notices (Allow, Don't Allow). `mirror.rs` starts the separate program `softpresenter-mirror` (crate `sp-mirror`) only while it is on, and reads its events and pictures from pipes; the pictures show in AirPlay boxes (`ObjectKind::Mirror`) through the renderer's door for NDI sources (`sp_render::show_mirror`), and the sound plays in step with them (`mirror_sound.rs`, `audio/live.rs`) (`mirror …`) |

## Where the app keeps things

On a Mac, in `~/Documents/SoftPresenter/` (or the folder `SOFTPRESENTER_DATA` names). An
earlier version kept it in `~/Library/Application Support/SoftPresenter/`; the first start
of this one copies it to Documents, checks the copy, and keeps the old folder as
"SoftPresenter (moved to Documents)" (`library_folder.rs`).

| File or folder | Holds |
|---|---|
| `Songs/*.sppres` | Songs made or changed in the app (JSON), each named by its id. Written on a thread of their own (`writer.rs`), in the order they were saved, as are `services.json`, `libraries.json`, `media.json` and every settings file below (those at most every 300 ms each, `writer::Paced`), so the window never waits for the disk; each is flushed to the disk before it is renamed into place, and its folder once a run of files into it is written (`whole_file.rs`); quitting waits until all are written |
| `Themes/*.sptheme` | Themes (JSON), each with its versions' names and templates under `versions`; `themes-in-use.txt` says which theme songs and Bible slides use. Both are written by the library's writer, as songs are (`theme_store.rs`) |
| `Images/` | Pictures put on slides, and slides made from PDFs and presentations; any nothing uses goes to the Trash after a week (`sweep.rs`) |
| `Media/` | Videos brought in by song packs (a slide names one as `Media/<file>`), and the sample backgrounds when they are added to the media bin (`samples.rs`, under their own names); tidied as `Images/` is |
| `Bibles/` | Downloaded Bibles |
| `NDI/` | The NDI that Install NDI put there on a Mac or Linux (`ndi_download.rs`): NDI's runtime (`libndi.dylib`, or `libndi.so.6`), `libndi_licenses.txt`, on Linux `NDI SDK License Agreement.txt`, and `installed.json` (the version, the day it was downloaded, what NDI's server said of the download, a hash of the licence accepted, and the SHA-256 of the runtime file, which it is held to each time before it is used: `ndi_download/trust.rs`); `download/` holds NDI's download only until it is installed, cancelled or found wrong; `next/` holds an update that was unpacked while NDI was in use, until the next start puts it in place. sp-ndi looks for the runtime here right after `NDI_RUNTIME_DIR_V6`. Beside it, `ndi-check.json` notes the last check for a newer NDI |
| `Catalog/worshipleaderapp/<language>/` | The song catalog, apart from the library: the song pack as downloaded (`songs-<hash>.qsp`), `index.json` (each song's key, title, first line, place in the pack and a fingerprint of its text; the ETag and Last-Modified the source gave; when it was fetched; the songs the source has dropped) and `status.json` (when it was last checked). `catalog/store.rs` |
| `services.json` | Playlists; a song in them is named by its id |
| `libraries.json` | Libraries, each a list of song ids |
| `media.json` | The media bin and media playlists |
| `media-scaling.json` | The ids of the videos whose scaling was decided or chosen by 1.0.2 or later. 1.0.1 leaves this out of `media.json` as it saves it, and doesn't touch this file, so going back to it and forward again changes no scaling |
| `timers.json`, `messages.json`, `macros.json` | Timers, messages and macros |
| `canva-sync.json` | Canva Sync's presentation, divider page, last video and the videos it made (nothing secret: the integration's secret and the sign-in are in the computer's store for secrets (the Keychain, Credential Manager on Windows, the keyring on Linux), under SoftPresenter Canva Sync) |
| `.canva-sync.lock` | The lock two copies of the app take to refresh or keep the Canva sign-in |
| `Media/Canva Sync/` | The announcements video Canva Sync made, one at a time, which the media playlist Announcements follows |
| `stage-layouts.json` | The stage layouts, each kept as a theme's template: `objects` are its objects in order from the back (an item such as the clock is a text object whose role says what it shows and whose `link` holds its settings, as a linked box's does: which timer, the clock's form, lines of notes, which words of the next slide; the current slide keeps `songs` and `bible` in `shows`; `shows` is also written from the link for earlier versions, which read it, `stage::layouts_to_save_at`, and read from the file a timer item, the notes and the next words take their settings from `shows` (a timer's format from the link where `shows` has none), since an earlier version that saves the file changes only `shows`, `stage::follow_shows`; a screen picture names its screen by id, or none for the main one), and `boxes` hold each item's look and place as earlier versions read them |
| `screens.json` | The screens and their looks |
| `preferences.json`, `bible-page.json`, `bible-history.json` | Small choices, how the Bible page was left, and the Bible passages looked up |
| `ai-assistants.json` | Settings › AI assistants: whether assistants may use SoftPresenter, and change the screens (both off unless switched on). Also `full_control: true` while Full control is the choice, with `computer`, a hash of the system's id for the computer it was chosen on: written only by the window's own question, taken out by Revoke, Stop assistants and another level, and said in the notices at each start that finds it; on another computer it comes back off, said so, and the file is left as it is for the computer it was chosen on. No command or page writes it; assistants' sessions are never kept |
| `agent-actions.jsonl` | What AI assistants changed, and what was refused them (`mcp/audit.rs`; `sp agents log`); at 10 MB it is moved aside to `agent-actions.1.jsonl` |
| `live-values.json`, `sources.json` | Live values (`live_values.rs`), and the sources that fetch them (`sources/config.rs`) |
| `outputs.json` | The outputs to other programs: OSC, text files, webhooks (`outputs/config.rs`) |
| `atem.json`, `mixer.json` | The switcher and the sound desk: the address, what is allowed, the names and the camera rows (`atem/`, `mixer/store.rs`) |
| `atem-on-HASH.json`, `mixer-on-HASH.json`, `outputs-on-HASH.json`, `sources-on-HASH.json` | Which of these run at one computer, a file for each computer that uses the library (`gear/here.rs`) |
| `deck.json` | A Stream Deck's keys, once they are the church's own (`streamdeck/`) |
| `overlays/` | The church's own overlay pages, a folder for each (`remote/overlays.rs`) |
| `room/` | On a main computer: `rooms.json`, the boxes attached to it, in a folder only the user may enter (`room/link.rs`) |
| `.softpresenter-library` | Says the folder is SoftPresenter's library |
| `Not saved/` | SoftPresenter's version of a song or theme whose file changed outside the app, kept on quitting before Reload or Keep mine was chosen |
| `Removed/` | What was to go from the library to the Trash and the Trash wouldn't take (`put_away.rs`): `Deleted songs/` by title, `Songbooks/`, `Bibles/` by name, `Pictures and videos/` nothing used, and `Leftovers/` of saves cut short. Nothing in it is read again, and nothing takes it away: it takes up its room until the owner deletes it |
| `<name> (could not be read).json` | A settings file the start couldn't read (cut short, zeros, not text, from a newer version), kept as it was beside where it was, with ` 2`, ` 3`… for later ones; the notices said where (`whole_file.rs`) |
| `<name> (changed elsewhere DATE TIME).json` | A settings file, the playlists, the libraries or the media bin as another computer or program saved it while the app ran, kept before the app's own went over it, the newest five of each, the others for 30 days, 50 at most; the notices said where (`whole_file.rs`) |
| `Backup before song ids/` | Files as they were before songs were named by id (only where that was done in place) |
| `Backup before tidying DATE/` | Each song's file as it was before `sp library tidy --apply` changed it (`tidy_cli.rs`); a second tidy the same day makes `… DATE 2/` |
| `Backup before replacing DATE/` | Each song's file as it was before a song pack's version went over it, and the app's version where the file isn't that (Replace; copied on a thread, `pack_keep.rs`); a second time the same day makes `… DATE 2/` |
| `.opening-pack-<id>/` | A song pack being opened; one a quit left behind goes to the Trash after a day |
| `.last-used-by` | The version that used the library last (development builds and pre-releases only). An older one that finds a newer one named there copies the settings files at the top of the library (`preferences.json`, those `whole_file.rs` reads, `ai-assistants.json`, `mirror.json`, `canva-sync.json`; not `remote/`) into `Settings from SoftPresenter <newer>/` (then `… 2/`) before it reads them, since it leaves out the settings it doesn't know when it saves, and the notices say so once (`went_back.rs`) |
| `Safety copies/` | A dated folder for each copy of the songs, playlists, themes and settings: made before an update (the last three kept), before a copy was put back, and before going back a version (the last five kept, and any still needed). Only the files named in `safety_copy::WORK`, the songs and the themes are put back from one: what allows or connects something stays as it is now. In each, `Songs and settings.zip` and `copy.json`, which says when, before what, and the zip's SHA-256. Hidden notes beside them say what is under way (`safety_copy.rs`) |
| `.last-tidy` | When the library was last tidied (at most once a day: pictures and videos nothing uses, and files left half-saved, go to the Trash, else into `Removed/`) |
| `remote/` | Remote Control, in a folder only the user may enter: `settings.json` (on or off, the port, the password's argon2id hash, and the devices remembered, each with only its token's SHA-256), `cert.der` and `key.der` (its certificate and key, readable by the user only) |
| `mirror.json` | AirPlay: on or off, the name devices see, whether to ask each time, and a made-up device id (never the computer's real address). Nothing secret |

The command line's socket, while the app runs, is `~/Library/Caches/SoftPresenter/control/ctl.sock`
(outside Documents, so `sp` reaches the app from any terminal or over ssh), or
`control/ctl.sock` in a folder `SOFTPRESENTER_DATA` names. On Windows it is
`%LOCALAPPDATA%\SoftPresenter\control\ctl.sock`.

On Windows, the app's own FFmpeg is kept in `%LOCALAPPDATA%\SoftPresenter\ffmpeg`
(`ffmpeg.exe`, `ffprobe.exe`, `COPYING.LGPLv2.1`, `LICENSE.md`, `SOURCE.txt`; `ffmpeg_fetch.rs`),
checked at each start by the programs' SHA-256s, and copied there from beside the program or
fetched where it isn't the app's own; once checked, the lookup (`sp_video::ffmpeg`) tries it
first, before the program's own folder. `ffmpeg.part` beside it holds a copy or a fetch under
way, and is gone once it is over. `ffmpeg.next` holds a fetched one waiting to go in,
because the older one in `ffmpeg` was in use; that one is never deleted while it has both
programs. A test copy with `SOFTPRESENTER_FFMPEG_FETCH_URL` uses
`ffmpeg/` in its data folder instead.

On Windows, with 256 song files or more, `songs-at-start.cache` holds a copy of the text of every song file,
so a start opens one file instead of thousands (`song_pack.rs`). It is in
`%LOCALAPPDATA%\SoftPresenter`, or in the data folder with `SOFTPRESENTER_DATA`. It is only a copy, and can be deleted at any time: the song files are the
library, and a file that isn't as it was when it was copied is read itself. A song deleted leaves
it the next time it is written, about five seconds after the next start has read the songs. There is none for a
library on a network folder or on an exFAT or FAT disk.

Private copies of large font files are made in `~/Library/Caches/SoftPresenter/font copies`
(on Linux, `SoftPresenter/font copies` in the caches folder; with `SOFTPRESENTER_DATA`, `font
copies` in that folder), a folder only the user may enter. Each copy loses its name as soon as it
is opened, so the folder is empty almost all the time; one left by a run that ended at that
moment is cleared the next time a copy is made.

The log is `~/Library/Logs/SoftPresenter/SoftPresenter.log`: what went on screen, commands that
change something (not those that only read, such as `sp status`), problems, and once a minute
how long drawing took. Beside it, `running` says which version started when, for as long as the
app runs (`applog/last_run.rs`); quitting removes it, and a start that finds one left behind logs
once that the last run ended without quitting (it crashed, or was closed from outside). Told to stop
by the system (SIGTERM on a Mac and Linux: `systemctl stop`, a shut-down), the app saves and stops
first, asking nobody anything (`stop_signal.rs`, `App::leave_as_told`); a second signal ends it at
once. Once a quit has everything saved, a watch ends the program should a driver stand still while the
graphics, the sound and the windows are let go (`quit_watch.rs`). A start told to stop after 20 s without its window counts as one that never finished. Changes a run could save nowhere as it ended stay in `running`, and the next start says which
in its notices. When a run
ended before its window was up, the start says so in a message window too, with Continue and Open
Folder (the log's), and goes on; after two in a row it tries software graphics (Windows and Linux),
and the start after that the computer's own again. Once software graphics got a start through
(`software-graphics` beside the log says so), one more that never finishes is enough to go back to
them, until the computer's own get one through (`unfinished_start.rs`). On Windows, where the window comes up with its
first picture in it, a small "SoftPresenter is starting…" window is up from the moment the log is
open, before the songs are read, until then (`starting.rs`, drawn by `sp_winapi::Sign` with the
pictures in `assets/starting`). The app's window takes its place at once, without fading in
(`sp_winapi::ComesUpAtOnce`). The small one also goes before a message that the app can't start, and
after a start that never finished it comes only once that message is answered; if the message is
left open, the start goes on without it. A start of over 3 s is said in the log to have been slow.

When the screens are held up, the log says where the time went. The screens' thread
(`output.rs`) times each pass of its loop (the work between two waits) step by step, with the
clock alone (`output/held.rs`). A pass held 100 ms or more writes one `[output]` line: when it
began, its longest step and what that step was for, the time and count of each kind of step,
and what was left over ("other"). The kinds are video fetch (asking the player for its newest
picture) and video copy, scene build, vello paint (with its wait for the GPU, and how many
times it ran the picture and ran it again for room), NDI readback and NDI rows (copying a
picture back from the GPU), hand-over (to NDI and DeckLink, which never waits), surface acquire
(a window's next picture from the window system), blit, present, window set-up, GPU poll,
painter rest, locks, waking the window, pauses taken on purpose, and capture. The line also
gives the time spent within those steps waiting for the locks every drawing thread shares and
writing the log, each DeckLink output's state and last try at opening its device, and each NDI
source's receivers and longest send lately (NDI and DeckLink send on threads of their own).
From a test copy laid out as the church's, its window held back for a second with
`SOFTPRESENTER_HOLD_WINDOW_PICTURE=1000@40` before that wait was taken off the thread:

    [output] The screens' thread was held 1021.7 ms from 11:13:24.243. Longest step: surface acquire for the window of "TV", 1005.0 ms. All steps: surface acquire 1005.0 ms ×1; vello paint 6.1 ms ×5 (GPU wait 2.7 ms, 5 runs, 0 again for room); scene build 0.1 ms ×5; video fetch 0.0 ms ×1; video copy 0.3 ms ×2; NDI readback 0.1 ms ×3; waking the window 0.0 ms ×1; pauses 10.0 ms ×1; other 0.0 ms. Within them: waiting for the pictures' and fonts' locks 0.0 ms, writing the log 0.0 ms. DeckLink "DeckLink Duo (1)": waiting for its device; last tried 1.0 s before the end, for 0.1 ms (not opened). DeckLink "DeckLink Duo (2)": waiting for its device; last tried 1.0 s before the end, for 0.1 ms (not opened). NDI "SPTEST Stage": 1 receiver, longest send lately 46.9 ms. NDI "SPTEST Main": 0 receivers, longest send lately 0.0 ms.

The per-minute `[output]` line adds the longest pass, how many passes were over 50 ms and over
100 ms, how many pictures reached the windows and how many didn't (a covered window shows
none), how late the thread woke when that was 50 ms or more, and, when any of its waits with a
time limit ended by the limit (no message came), how late those ended: "N timed waits ended
X ms late on average, Y ms at most, N over 4 ms" (`held.rs`, `Overshoot`). On Windows such a
wait ends on a tick of the system's clock, 15.6 ms apart unless the program asks for finer, so
the thread raises the timer to 1 ms (`sp_winapi::FineTimer`) before a wait shorter than 16 ms
(the looks at a playing video and at NDI pictures on their way back) and lets it go before any
other wait; the log says so the first time, with where the timer stood. At start the log says
(`[start]`) how Windows' timer stands and that Windows was asked never to slow the program
down or coarsen its timers while another program is in front (`sp_winapi::never_throttled`).
Its "N NDI" is how many NDI
sources are switched on (one that could not start included); its "video pictures" are the new
pictures that came in to be shown (videos, and NDI Source boxes), never the pictures sent out
over NDI.

The video behind the words writes a `[video]` line each minute while it plays, and one for the
part of a minute it played as it stops (`sp-video`, `pace.rs`, counted where the screens take
each picture from the player, whichever engine plays it): the pictures its time playing called
for at its own rate, FFmpeg's decoded, those shown, dropped (a newer one there before the screens
looked), FFmpeg's never taken at a start (replaced before the screens had taken any picture since
FFmpeg started; not in dropped), repeated (a picture's time over one that the picture before stayed up, the next not yet
taken) and late (taken more than a picture's time after it was due), and the longest gap. On a
Mac the system's player says each picture's time; FFmpeg's pictures carry theirs from its clock,
which follows the sound when there is sound. Each time FFmpeg starts, its sound waits, silent,
until its first picture is put out for the screens (two seconds at most), so the clock starts with
that picture (`sound_may_start` in `ffmpeg.rs`).

With `SOFTPRESENTER_LOG_REPAINTS=1` (or a file `log-repaints` in the data folder), `repaints.rs`
writes two `[repaints]` lines a minute: the operator window's drawings, where each one's time
went and what asked for it, and how often the loop woke, for what, and which of its clocks it
slept until. On Linux the line also says how many wake-ups the loop slept through without a pass:
those that came before its time and brought no event, which the window system's answers to the
graphics driver give it, about one for each picture a screen's window is given with Mesa's
(`WAKES_FOR_NOTHING_SLEPT_THROUGH` in `main.rs`). A drawing that took a tenth of a second or
more gets a `[repaints]` line of its own, with the time it began and where its time went.

Each NDI source's own thread (`sp-ndi`, `Pace` in `lib.rs`) writes an `[ndi]` line each minute,
counted only while somebody watches it (or NDI can't count its receivers), like the
`[decklink]` lines: new pictures sent (and how many a second, against the rate the
source says it sends); repeated (the same picture sent again because nothing new came for one
picture's time, as it is all the time while a slide stays: a watched source sends at its rate
whatever the screens do, `Gate` in `lib.rs`; and once between every two pictures of a video
that comes at half the source's rate, a 30 fps video at 59.94 a second, so that each new
picture goes two of the source's turns after the one before, `Beat` in `lib.rs`); late (a new picture more than one and a
half pictures' times after the one before, while pictures are moving, at the pictures' own
pace: a thirtieth of a second for a 30 fps video, a 24 fps video's own time for that, which
the source follows slowly from the gaps on time, so a slower video's steady pace is no
lateness); skipped (a picture
handed over that a newer one replaced before it could be sent, the source's thread busy; and
one put off on the screens' thread while the GPU still read back the one before, then passed
over); the longest gap between new pictures while moving; not drawn (the GPU too slow with
it, or unable to draw it); lost on the way back from the GPU, and the longest one took to
come back; the receivers; and the longest send (NDI paces its sending, so a send waits up to
a picture's time for its turn). Pictures count as moving once three gaps in a row were on
time (a playing video). Late gaps (each up to two seconds) then count
once the gaps after them show the pictures went on moving: one more gap of up to a quarter
of a second after a short late gap, three after a longer hold-up (a picture late beside a
hold-up is part of the same stutter, whose longest gap is the hitch); two gaps over a
quarter of a second say the pictures had stopped, and they count nothing. So a slide that
stays, a video that ends, the stage screens' time once a second and slides changed now and
then count nothing, and a hitch is known a picture or three after it ends. The screens'
thread also says which picture is the last that moves (`NdiOutput::show_shared_last`: a slide
that stays, a fade's last picture with no video playing), and the wait after it is not judged:
the rest on a verse between two fades used to count as a picture that stood still, the next
fade's pictures coming soon after it. A web page box's page doesn't count as moving by itself
either (`Output::ndi_moves_steadily`): it draws only when what it shows changes (VoxLive's
captions, as their words come), and the waits between its words were said to stand still,
though a new picture of it still has the screens drawn again. With
nobody watching all minute the line says only that. The screens' thread tells a source what
became of its pictures before they reached it (`NdiOutput::note`); the minute's figures are
kept for other code too (`sp_ndi::Watch::last_minute`, reached through the `NdiEntry` each
screen's source has in the window's statuses).

When a new picture comes more than two pictures' times after the one before while pictures
move (a hitch someone watching could see), the source's thread notes it, and the screens'
thread, which looks at each source's count of hitches at the end of every pass (one atomic
load), writes one `[ndi]` line at most every five seconds for each source (the next says how
many more there were): the gap and when it ended; how long after the picture before was sent
this one was handed over, how long it waited for the source's thread and how long it took to
send; and what the screens' thread was doing in that time, from `output/held.rs`, which keeps
the last four passes of a picture's time or more and the last sixteen of the other things
that can hold a picture up (a fade in the windows, a picture the GPU was too slow with, an
NDI picture lost or put off, the video giving no new picture): those that fell in the gap,
and the longest pass then, written as a held pass is. From a test copy playing a video
behind a song, with a receiver watching: a minute of the video, and the line a slide changed
with a 0.4 s dissolve gave before NDI was sent the fade itself (a hold-up reads the same way
now, with what the thread was doing in place of the fade):

    [ndi] NDI "SPTEST Main" at 1920x1080 29.97fps: 1796 pictures sent (29.9/s), 0 repeated, 0 late, 0 skipped, longest gap 46.1 ms, 0 not drawn, 0 lost on the way back from the GPU (back in up to 13.4 ms), receivers 1, send took up to 38.5 ms in the last minute
    [ndi] NDI "SPTEST Main" stood still: 424.2 ms between two new pictures, up to 20:58:26.792, while pictures were moving and somebody watched. The picture was handed over 417.8 ms after the one before was sent, waited 0.0 ms for NDI's thread and took 6.4 ms to send. On the screens' thread then: a fade ran in the windows for 368.0 ms of it; no pass took 33.3 ms or more.

A minute in which a watched source sent no new picture though some were meant for it (passed
over, not drawn or lost) says so first on its line: "no new picture went out though 1800 were
wanted". Only a minute in which more of the pictures meant for a source failed to reach it than
went out (that one, all the more), or a picture that stood still half a second or more while
pictures moved (`sp_ndi::TROUBLE_FROM`), makes a minute's line or a hitch's line a problem
(`applog::problem`); the rest (a few pictures late, skipped, not drawn or lost while the rest
went out, and shorter hitches) is written as an event. A DeckLink output's line each minute has the frames its card played, late and dropped,
and the new pictures it was given (the card plays the one it has for as long as none comes).

An NDI picture's copy back from the GPU that the graphics library never says is done is not
waited for without end (`finish_ndi` in `output.rs`): one whose answer was dropped (wgpu-core
30 drops the answers of the copies that finish while a window's surface is set up, if another
thread hands the GPU work at that moment) is looked for in its buffer at once, and one nothing
was said of for two seconds then. The picture found there is sent; one not there whose answer
was dropped counts as lost, and one not there yet after two seconds, still being copied by a slow
GPU, is waited for on, as before the limit. Each is an `[output]` line with how long it was waited for, as is each set-up of a
window's surface that met other work on the GPU (how many tries, the size, and whether the next
try worked); each kind is written at most once a second, the next line saying how many more.

A DeckLink output's thread says when opening its device took 100 ms or more, and the window
says when a screen's window is covered or uncovered and when the displays change (`[screens]`:
"Displays now" when the list of displays differs, and "The system says the displays changed"
each time macOS says so, at most once a second, both with every display's size and place). Where a screen's window goes when displays change is decided by `window_plan.rs` (a pure function: displays, screens' targets and where each window is, in; open, keep, put back, hide out, with the notice for a display that went; tested with made-up displays) and carried out by `App::sync_screens` in `main.rs`. On a Mac the window is placed by `sp_video::cover_display` (`crates/sp-video/src/mac/cover.rs`: level, Spaces behaviour, exact frame), and `sp_video::DisplayWatch` wakes the loop when macOS says the displays changed; elsewhere `App::look_at_displays` looks once a second. Testing aids: `SOFTPRESENTER_SCREENS_FILL=<display name>` (a quiet run's screens fill that one display), with `SOFTPRESENTER_SCREENS_ON_TOP=1` for the real window level; `spikes/virtual-display` makes a virtual display to try it on. A screen's window that fills a display shows a large X in its top-right corner when the pointer keeps moving over it, which switches that screen off: the clock, the place and what a press does are `close_button.rs` (a pure state machine held on each `ScreenWindow`, fed by `App::window_event`'s pointer events and run by `App::tick_close_buttons` from `about_to_wait`, which also shows the pointer while it is up); the screens' thread is told how strongly to draw it (`OutputMsg::CloseButton`) and lays it over the window's picture as that goes into the window (`show_in_window_timed`, with `sp_render::CloseMark`, a small shader pass), never into the window's texture, so NDI, keys, stage screens, the preview and captures never have it; a change of the X alone shows the window's picture again without painting it (`Output::show_windows_again`). Testing aids: `SOFTPRESENTER_CLOSE_BUTTON_IN_WINDOWS=1` (screens in an ordinary window get it too) and `SOFTPRESENTER_CLOSE_BUTTON_PLAY=1` (a played pointer moves over the first such window and presses its X; `=move` only moves).

While a screen is on, the display is kept awake by `keep_awake.rs`: `App::sync_screens` works out whether any screen that fills a display, sends over NDI or a DeckLink output, or shows in a window (an automatic screen's too, on a laptop with no other display) is switched on (`keep_awake::shows`, from where a person's copy would place the screens, before a quiet run moves them into windows) and tells `KeepAwake::set` every frame, which asks the system only when that changes; `about_to_wait` lets it look now and then (`tick_keep_awake`: two seconds after asking, then every 30 seconds, and a minute after a failure) whether what holds it still does; `begin_quit` lets go for good (`KeepAwake::end`). How each system is asked is behind the `Hold` trait: `caffeinate -d -i -w <pid>` on a Mac, a power request through `sp_winapi::keep_display_on` on Windows, and on Linux `systemd-inhibit --what=idle` and `gnome-session-inhibit --inhibit=idle:suspend`, each running `cat` on a pipe the app holds, so a helper never outlives the app. The log says `[power]` when it holds, lets go or can't; `sp status` says "Display kept awake". A quiet run holds a pretend hold unless `SOFTPRESENTER_KEEP_AWAKE=1` (or `fail`, to see a refusal).

The operator's window is drawn with the interface toolkit into a surface
each, which is set up again whenever its window has another size. Setting a surface up waits for
the GPU to come idle and is lost when the screens' thread hands in work at that moment; the
surface then still has the size before. `surface_setup.rs` keeps whether the last set-up worked:
a window is drawn only while its surface is set up at the size the frame is made for, and a set-up
that was lost, or a surface that refuses its picture, is tried again at a later drawing: a frame
on at the soonest, each failure in a row doubling the wait up to a second, since a try waits for
the GPU the screens draw with. A window larger than the device's largest texture has its surface
at that size and is stretched. A set-up that keeps failing the same way is written in the log
once, then once a minute with its count, as graphics errors are (`output::said_again`); a
graphics device that is lost is said once (`[gpu]`) and is not made again: nothing is drawn until
the app is started again (testing aid: `SOFTPRESENTER_SURFACE_RACE=<n>`).

A screen window's next picture to draw into is asked for on a thread of the window's own
(`output/next_picture.rs`). The window system lends a window a few pictures and takes each back
once shown; when it isn't showing the window for a moment, asking for the next one can wait
about a second on a Mac. The screens' thread waits 50 ms at most, then passes the window over (it
keeps the picture it shows) and looks again for 8 ms at each drawing, so NDI, the stage,
DeckLink and the preview go on. While an NDI source somebody watches or a DeckLink card is drawn
for too, one pass waits 16 ms in all for its windows (`Output::windows_until`,
`next_picture::wait_for`), so a slow display never makes their pictures late. When a picture
the screens' thread stopped waiting for comes, the window's thread says so
(`OutputMsg::NextPictureCame`), and the window is shown the picture it is owed, copied from its
texture with nothing painted (`Output::show_windows_again`, which shows a changed X the same
way). The log says when a window's next picture took 50 ms or longer, and when it came:

    [output] The window of "TV" was not given its next picture by the system within 50 ms. The other screens go on; it keeps the picture it shows until the next comes.
    [output] The window of "TV" was given its next picture after 1005 ms.

## How the code is laid out

| Crate | Holds |
|---|---|
| `sp-model` | The data: songs (presentations, groups, slides, objects), themes and layouts, transitions, builds, actions |
| `sp-engine` | The show's state: what is selected, what is on screen, next and previous, clearing layers |
| `sp-render` | Drawing slides on the GPU with vello: screens, thumbnails, transitions |
| `third_party/vello` | Not a workspace crate: vello 0.12.0's main crate with SoftPresenter's change, which sizes the renderer's GPU working memory from what is drawn and checks that a picture fitted the first time it is drawn (a picture too heavy to draw is an error, and the one before it stays up) (`PROVENANCE.md` there, and `docs/licences/vello.md`) |
| `third_party/fontique` | Not a workspace crate: fontique 0.13.0, which finds the computer's fonts for the text layout, with SoftPresenter's change: a font file is mapped only where nothing else can change it (a Mac's read-only system volume, or a private copy left with no name, `mapped.rs`), and SoftPresenter has the rest read into memory itself (once for every thread, never on the screens' thread), so a font file rewritten while the app runs cannot crash it (`PROVENANCE.md` there, and `docs/licences/fontique.md`) |
| `sp-video` | Playing videos: macOS's own player (its pictures can go to the GPU as they are decoded, with no copy: `mac/gpu.rs`), FFmpeg for other formats (`ffmpeg.rs`, whose sound decoding, `decode_sound` and `sound_info`, the audio player shares); web pages drawn off-screen by macOS's web view (`web`, `web_mac`), copied into frames as a video's are; the sound output and the mix NDI sends (`sound.rs`) |
| `sp-ndi` | Sending screens over NDI, and finding and receiving NDI sources for slides (`receive.rs`: a `Finder` and an `Incoming` per source, each on its own thread; the runtime is opened when the first is needed) |
| `sp-decklink` | Playing screens out of Blackmagic Design DeckLink cards: finding the devices, their modes and each one's own default format on a thread of its own, choosing the format a new output starts in (`Device::start`), and SoftPresenter's C++ bridge to the driver (`bridge/bridge.cpp`, the only place it is called, through `src/ffi.rs`); the SDK's headers are in `third_party/decklink-sdk` |
| `sp-bible` | Bibles: references, verse numbering (and judging it from a Bible's chapters), search, and reading Bibles in other programs' formats (`import`: Zefania, OSIS, Beblia, `<b>`/`<c>`/`<v>` XML, USFM, USX, SoftProjector's `.spb`, zipped or not, with limits for untrusted files) |
| `sp-wayland` | Files dragged onto the window on a Wayland desktop, which the window library doesn't hand over there: the order of a drag apart from the wire (`drag.rs`: accept, ask for the list, tell the app, finish), the list of files' reader (`uri_list.rs`), and the answer the app gives the clipboard that hears of a drag (`destination.rs`, `FileDrops`). `sp-app`'s `file_drop::Listening` starts it for the operator's window and `file_drop::Told` puts what it says the way the window library says it elsewhere. Linux only; on X11 it does nothing |
| `sp-streamdeck` | A Stream Deck plugged into this computer's USB, with no other program between: the table of models (`MODELS`: keys, picture size, which way up, report lengths), the reports put together and read (`image_reports`, `keys_in`, `reset_report`, `brightness_report`), the decks found from `/sys/class/hidraw` (`find`) and one opened (`Deck`); feature reports go through an `ioctl` (`feature.rs`, the crate's only `unsafe`). `examples/probe.rs` tries a real deck by itself. `sp-app`'s `streamdeck` decides what the keys show and do (`deck.json`, the pages built from the show, `deck list\|page\|set\|clear\|brightness`). Linux only; elsewhere no deck is found |
| `sp-kms` | A screen shown through the display hardware's own planes on Linux with no window system (`plan.rs` for the decisions, `linux.rs` for the card), and a Raspberry Pi's own video decoders |
| `sp-capture` | Cameras and capture cards on this computer (AVFoundation on a Mac, Media Foundation on Windows) |
| `sp-winapi` | The few Windows calls SoftPresenter makes itself; on other systems they do nothing |
| `sp-mirror` | `softpresenter-mirror`, a separate program that receives an iPhone's, iPad's or Mac's screen (unofficial; [licences/screen-mirroring.md](licences/screen-mirroring.md)) |
| `third_party/smithay-clipboard` | Not a workspace crate: smithay-clipboard 0.7.3, the clipboard egui-winit runs on a Linux Wayland desktop, with SoftPresenter's changes: every window's clipboard shares one thread and one data device (GNOME keeps one for a program), and that device answers drags from other programs too, as a registered `DragDestination` says (`src/dnd.rs`) (`PROVENANCE.md` there, and `docs/licences/smithay-clipboard.md`) |
| `sp-app` | The app: the window (egui), the screens' thread (`output.rs`), the views (`home.rs`, `studio.rs`, `editor.rs`, `inspector.rs`), the stage layouts (`stage.rs` for what they hold and show, `stage_editor.rs` for their parts of the Edit view), the command line (`control.rs`, `slide_cli.rs` for changing slides, and `cli_install.rs` for putting `sp` where a terminal finds it: Settings' Command line card, `install-cli`, and once as the app starts), the song catalog (`catalog/`: the songbooks the source publishes and which to recommend (`books.rs`), reading the song pack (`read.rs`), the files (`store.rs`), search (`search.rs`, `fold.rs`), the conditional download (`fetch.rs`), making a song and judging an update (`present.rs`); whether the windows offer it (`catalog::offered`: development builds); `catalog_cli.rs` is the app's side: the `catalog` commands, joining the library, use the newer version, the check on the idle loop, and what the songbook windows ask; `songbooks.rs` is those windows: the setup's Free Songs step and the rows of Settings › Integrations › Worship Leader App; `catalog_songs.rs` is its songs in the window: the find box's part (on a thread of its own, through `find::Asker`), the two places for a song looked at, and the asks that make one join the library), the free songbooks shared by churches (`free_songbooks.rs`: the list with each file's size and SHA-256, the HTTPS-only download and its checks, reading a songbook with the import and marking its songs, which songbooks to recommend, the Free Songbooks window and the setup's part of the Free Songs step; `free_songbooks_cli.rs`: the downloads' threads, bringing the songs in, Remove, `songbooks` and `songbook`), TimelyChurch (`timelychurch/`, its Worship API's address built in, `SOFTPRESENTER_TIMELYCHURCH_URL` pointing a test copy at a stand-in: the API's requests and replies (`wire.rs`), a song made from its sections, order sung and lined-up translation (`song.rs`), a setlist or plan made into a playlist (`plan.rs`), the requests (`client.rs`), the device token in the secure store (`token.rs`), what is kept on disk (`store.rs`), the connection and its checks and song-use sends on threads of their own (`sync.rs`), putting what a check found into the library and playlists and counting songs shown (`app.rs`), the card's state (`view.rs`, drawn in `integrations.rs`), `sp timelychurch` (`cli.rs`) and the demo church the tests run against (`mock.rs`); see `docs/timelychurch.md`), styled words in a box (`sp-model`'s `spans.rs`, and `text_map.rs` for following them through caps, lists and line changes; drawn in `sp-render`'s `scene.rs`), the menu bar (`menubar.rs`), theme versions while the show runs and their commands (`versions.rs`), what was deleted that Undo puts back (`removed.rs`), the sample backgrounds and how they are added to the media bin (`backgrounds.rs` finds the files, `samples.rs` adds them as one step for Undo), the notices and their status button (`notices.rs`), AI assistants (`mcp.rs` and `mcp/`: `sp mcp`'s server over its standard input and output, both eras of the protocol, questions and tasks (`protocol.rs`), its tools as `sp` commands and the plans of those that ask first (`tools.rs`), its two skills (`skills.rs`, `skills/*/SKILL.md`), which commands the app lets an assistant send and what each needs (`policy.rs`), adding SoftPresenter to assistant apps and `sp mcp connect|disconnect|status` (`connect.rs`), and Settings' card (`pane.rs`); see `docs/mcp.md`), Remote Control (`remote.rs` and `remote/`: the HTTPS and WebSocket server on its own thread (`server.rs`; `server/api.rs` is `/api/v1/`, the state over plain HTTP and its changes and events as Server-Sent Events), sign-in and devices (`auth.rs`), the certificate (`cert.rs`), which commands a page may send (`policy.rs`), what the app publishes for pages and the pictures it draws for them (`state.rs`), its Settings pane (`pane.rs`) and the page and its sign-in built in (`page/`: `index.html`, `app.js`, `style.css`, `fonts/`, `login.html`, `login.js`, packed from `remote-page/`); the API is in `docs/remote-api.md`), the show's state for everyone reading it from outside the window, one engine for the run with its versioned parts and its events (`showstate.rs`, `showstate/hub.rs`, and `showstate/edges.rs` for the events said where a slide or media changes) |
| `remote-page/` | Not a crate: the source of the Remote Control page (scripts, styles and the sign-in page), with its [guide](../remote-page/README.md). `bundle.py` packs it into `crates/sp-app/src/remote/page/`, which `sp-app` serves (`remote/server.rs`) |

### How a fade is drawn

A fade is two whole pictures (`sp_render::build_layers` for the screen's size, built once when the
new slide goes on) and a transition from `sp_render::transition`, which lays them one over the
other with a share each, a clip or a move. The screens' thread (`output.rs`) keeps each window's
fade as a `Fade`: the two scenes, and, when the fade is cached, a texture of each.

- **Cached** (the default): when a fade starts, `Output::cache_sides` paints each of the two
  scenes once into a texture of the window's size (`Painter::cache_whole`, a `CachedSide`). Each step
  then only blends the textures. The kinds that are a plain sum of the two pictures (Dissolve, Fade,
  Fade Black, Fade White: `sp_render::blend_weights`) are one pass over the two textures
  (`sp_render::FadeBlend`, no scene at all); the kinds that clip (Wipe, Split, Iris, Clock, Blinds,
  Checkerboard: `sp_render::fade_cacheable`) are drawn by the renderer from two image scenes
  (`CachedSide::scene`) through the same `transition`. Both textures are let go when the fade ends,
  and the last step is the real new scene, painted as before.
- **Drawn from the slides, as before:** every other kind (those that move or scale a picture would
  sample the texture between its texels); a see-through screen; a fade while a video, an NDI picture
  or a video box is on screen (they move during it), but for the one below; and one the GPU was too
  slow for, or too heavy. `SOFTPRESENTER_FADE_CACHE=0` (or a file `fade-cache-off` in the data
  folder) chooses this for everything.
- **From one slide to the next over the same playing video** (`Output::sides_over_video`): the kinds
  that are a plain sum (Dissolve, Fade, Fade Black, Fade White) keep each slide's own part in a
  texture on clear (`Painter::cache_split`; the old slide's is the one kept over the video already,
  see the next point) and each step paints the video's newest picture with the renderer and blends
  the two textures over it in one pass (`FadeBlend::draw_over`, `Output::paint_over_video`). Nothing
  of either slide is laid out or drawn again, and neither texture goes into the renderer's own
  texture of pictures. The windows, the live preview and the NDI and DeckLink pictures that are no
  window's all fade so; when the fade ends, the new slide's texture is the one kept over the video.
  It holds one more texture of the place's size (four bytes a pixel) for as long as the fade lasts.
  Drawn from the slides instead: a video that starts, stops or changes with the slide; two slides
  whose part below the words differs (`sp_render::under_of`: another backdrop or theme colour); the
  first drawing over a video (no slide kept yet); the kinds that clip or move; and whatever the next
  point leaves out. The fade's log line ends "from textures of the two slides, over the video's
  pictures".
- **The picture behind the slide, without the renderer** (`Output::lay_media`): where the part under a
  slide is one whole picture on whole pixels over one flat colour (`UnderOf::lone_media`), a pass puts
  it into the window's picture (`sp_render::MediaPass`) and the slide's texture is laid over it by
  `FadeBlend::draw_over`, or by nothing where the slide draws nothing. For a video's pictures under a
  kept slide and in a fade between two slides over it, and in windows for a live input on the Media
  layer (`Output::steady_input`). The renderer still paints a picture that is cut at the slide's
  edges, a slide area between two pixels (1366 x 768), a theme's or the Backdrop's picture under it, an input that is fading, and
  see-through screens. Not on a display's planes, nor where slides are painted on the processor.
  Nor where the graphics refuse the pass as it is made (the log says why).
  Where they refuse the blend (`FadeBlend`), no slide or fade is kept in a texture at all. Words that scroll anywhere,
  the Announcements layer, a layout's own boxes and a screen's own theme too (`Output::scrolling`), have
  every picture painted whole.
  `SOFTPRESENTER_MEDIA_PASS=0` has the renderer paint all.
- **A slide over a playing video** (`Output::steady_scene`): the screens used to lay out and draw the
  whole picture again for every picture of the video. Now, once only the video is moving (the
  drawing `draw_video` asks for with `moving_only`), the part above the media (`sp_render::build_layer_parts`:
  the words, outlines, shadows, props and message) is drawn once on clear into a texture
  (`Painter::cache_split`), and each picture of the video is the video's own part (`build_under`,
  which holds the video's moving picture and so shows each new picture as it comes) with that texture
  drawn over it. It is kept per screen and size, for the audience windows, the live preview and the
  NDI and DeckLink pictures, until the next whole drawing (any message, a click, the second a clock ticks, a
  new size). Not used while the slide has a video, NDI or web box, the Announcements layer has a
  video, the slide builds or scrolls, screens are identified, or on stage, see-through and key
  screens.
- NDI and DeckLink outputs fade with the windows, by the same clock (`Output::begin_ndi_fades`,
  `NdiFade`): each picture drawn for them (`ndi_groups`) keeps the scene it was last sent
  (`ndi_shown`) and fades from it, cached like a window's when nothing moves. The fade's steps
  give them a picture when one is owed (`fade_owes_ndi`: each new picture of a playing video,
  or one each picture's time of the fastest NDI screen while only the fade moves) and none is on its way back
  from the GPU (`Output::step_ndi_fade`); `send_ndi_of` draws a fading picture as far as the
  fade has got whoever asks, and copies it straight from a window's texture when that window
  has just painted the same picture at NDI's size (`window_is_ndi_picture`). After the fade
  the whole new picture goes with the video's next picture, or at NDI's next picture time
  (`ndi_after_fade`). The fade's log line says how many of its pictures went to NDI and
  DeckLink. Stage screens change at once.
- The time on the stage screens draws only them (`Which::Stage`, and `Which::MovingAndStage`
  with a playing video's picture as a second begins: `video_drawing`), so the slides kept over
  a video stay and the other NDI sources are sent nothing for it.

`crates/sp-render/tests/golden.rs` compares each kind through five points of a fade, cached against
drawn from the slides, with outlined, shadowed words and a translation line over a picture.

## Trying the app safely (for agents and tests)

- Every test run sets `SOFTPRESENTER_QUIET=1`: its windows open behind everything, its screens
  never go full screen, it sends no NDI and it opens no DeckLink card. Point it at a copy of the data with
  `SOFTPRESENTER_DATA`, and for the command line set `SOFTPRESENTER_CONTROL_SOCKET` to a short
  path, so nothing reaches the copy someone is using.
- `softpresenter --capture-home FILE.png` saves a picture of the window and quits;
  `SOFTPRESENTER_CAPTURE_AFTER=SECONDS` waits before taking it, and
  `SOFTPRESENTER_CAPTURE_OUTPUT=FILE.png` saves the first screen's picture, so many seconds after the
  screens first drew (`_CAPTURE_OUTPUT_AFTER`), or, for a test that has just asked for something, once a
  file it makes is there (`_CAPTURE_OUTPUT_WHEN`), with what was asked before that on it.
- Testing aids (environment variables) open a view or do something at start. Those that act or
  fail on purpose work only in a test copy (`SOFTPRESENTER_DATA` set), those for a picture in a
  test copy or a `--capture-home` run (`testing_aids.rs` lists which):
  `SOFTPRESENTER_GO_LIVE=1` (a slide on screen), `_GO_LIVE_MEDIA=1` (the first media item),
  `_CAPTURE_EDITOR` (`=selected-typing`: the song in front, its words being typed in), `_CAPTURE_BIBLE` (with `_BIBLE_LOOKUP=REFERENCE`, and `_BIBLE_GO_LIVE=1` to put the verse picked on screen), `_CAPTURE_THEMES` (`=version` shows the theme's first
  version, `=add-version` opens the sheet that adds one, `=left-out` its Bible template without its second translation's two boxes and `=left-out-song` its first template without its Translation box, for the rows saying what a template leaves out; `=fixed-text` adds a text box that holds fixed text, `=no-main` opens the first template without its Main box, for the line under the canvas, and `=real-song`, `=real-song-version`, `=real-song-version-no-main` and `=real-song-version-no-translation` switch Real song on, over the first template or over that of a version made for the picture), `_CAPTURE_SETTINGS`,
  `_PLAYLIST`, `_OPEN_ITEM=N`, `_MENU=ItemId,ItemId`, `_DROP=FILES` (files dropped on the
  window, separated as in PATH), `_HOVER=FILES` (files kept over the window, for a picture of
  where they would land), `_DROP_AT=X,Y` (where the pointer is for those, in the window's
  points), `_PICK=songs:0,2` (or `media:…`, `items:…` for the playlist in front),
  `_WINDOW_SIZE=WxH`, `_NDI=NAME`, `_HIDE_NDI=1`, `_SLOW_PAGES=MS` (each page of a PDF takes that long longer to draw, to try a quit part way, or to
  see "Page N…"), `_HIDE_PICTURE_APPS=1` (as on a Mac where no app can
  open a presentation to draw it: the import notice and New Slides' cards),
  `_PRETEND_PICTURE_APPS=FOLDER` (as where apps draw every kind: the folder's pictures are what they drew), `_ONLY_PICTURE_APP=ID` (only that exporting app is asked), `_HIDE_DECKLINK=1`, `_PRETEND_DECKLINK=1` (made-up
  DeckLink devices that play into nothing), `_TRACE_PREVIEW=1`, `_LIVE_TAB=NAME` (open a
  tool tab; `kit` draws one of each part of the dashboard kit, `kit.rs`, in the first tab's place), `_REDUCE_MOTION=1` (the kit's lamps, keys and folds change at once, as with the system's reduce motion setting on; `=0` as with it off, whatever the computer is set to), `_TAB_SCROLL=POINTS` (scroll the right column down, for a picture of what is further down it),
  `_LANGUAGE=ru|uk|en` (as if the computer were set to that language, for the Bible view's start),
  `_FIND_RETURN=WORDS` (types the words in the find box and presses Return once something is
  listed, in any test copy, so `sp` can be tried on what it opens and picks), `_FIND_DRAG=WORDS@X,Y`
  (types the words, then drags the first result to X,Y in the window's points and holds it
  there, for a picture of a drag; `WORDS@X,Y,drop` lets go there; for a capture run, as macOS
  doesn't draw a quiet copy's window kept behind the others), `_RENAME=WHAT` (starts
  retyping a name where it is shown, as a double click does: `playlist`, `library`, `song`,
  `header`, `theme`, `template`, `stage-layout`, `group`, `object`, `message`, `prop` or
  `macro`, for a picture beside one taken without it), `_MACRO_STEPS=open` (the first macro's
  steps open; `menu=N` with its step N's menu open, `drag=N>M` with its step N carried over the
  lower half of step M and held there, for a capture run; steps count from 1), `_EDIT=props|stage` (opens the Edit view
  on the props, making one when there is none, or on the stage layouts, in any run, so a quiet
  copy can be watched idling there).
- A quiet copy never tidies the library (moves unused pictures to the Trash) unless
  `SOFTPRESENTER_SWEEP=DAYS` is set with a data folder of its own; it then tidies as if every file
  were that many days older. `touch -t` can't make a file look old to it: it goes by the newest of
  a file's modified, created and status-changed times, and a copied picture keeps its original's
  first two.
- The command line drives a quiet copy as it would the real one:
  `SOFTPRESENTER_DATA=… SOFTPRESENTER_CONTROL_SOCKET=… sp status` (see
  [cli.md](cli.md#trying-it-safely)).
