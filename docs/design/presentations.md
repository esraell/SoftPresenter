# One kind of thing: presentations

A song and a set of slides are the same thing in the program: every song is a
`sp_model::Presentation` (a title, groups of slides, a theme, a transition). What makes one a song
is optional: words split into parts, a translation, arrangements, an author and CCLI number, the
catalog it came from. This page says how the window calls and lists them as one kind, and where it
still says "song". **Phase 1** was the design with a working prototype of the New window and the
library. The owner approved it on 6 December 2026 with the answers in §8, and **phase 2** made
the rename across the app; §8 says what was done and what is left.

Pictures of the prototype are kept with the design requests (`presentations/`, with a README).

## 1. The name

The general thing is a **presentation**. "Song" stays wherever the app means a song's words or a
song's details: CCLI, author, the parts (verse, chorus), arrangements, the song catalog, free
songbooks, TimelyChurch songs, song files and song packs as formats, the end-of-a-song mark, the
song-use report.

| | en | es | ru | uk | de |
|---|---|---|---|---|---|
| the thing | presentation | presentación | презентация | презентація | Präsentation |
| the library's whole list | All Presentations | Todas las presentaciones | Все презентации | Усі презентації | Alle Präsentationen |
| …where it must be short | (never) | Todas | Все | Усі | Alle |
| Command-N (24 December 2026: two keys, §3) | New Song | Canción nueva | Новая песня | Нова пісня | Neues Lied |
| its other key | New Slides | Diapositivas nuevas (the key: Diapositivas) | Новые слайды | Нові слайди | Neue Folien |
| the copy | Duplicate (as now) | Duplicar | Дублировать | Дублювати | Duplizieren |
| "Delete {n} presentations?" | | ¿Eliminar {n} presentaciones? | Удалить {n} презентаций? | Видалити {n} презентацій? | {n} Präsentationen löschen? |
| the filter | All · Songs · Other | Todas · Canciones · Otras | Все · Песни · Другие | Усі · Пісні · Інші | Alle · Lieder · Andere |
| a song (unchanged) | song | canción | песня | пісня | Lied |

Russian and Ukrainian decline the word (презентации, презентацию; презентації, презентацію), and
counted strings need their three forms, as "songs" has today. German compounds stay apart from
"Lied" ones: Liedtext, Liednummer, Liederbuch keep "Lied". Where a sentence only needed a noun to
hang on ("No songs match."), it loses the noun instead of gaining a longer one ("Nothing
matches."), which is also shorter in all four languages.

## 2. What counts as a song

One rule, used by the library's filter (`kept::is_song`) and, in phase 2, by the few places that
still tell the kinds apart (the tag in the find box, an item's kind in a playlist):

> A presentation is a **song** when a slide of it has words to sing (in the Main or the
> Translation box, shown), or when it has something only a song has: an author or CCLI number,
> an order to sing it in, or the song catalog it came from.

So a presentation whose boxes for words are still empty is not a song yet (the owner's answer;
the prototype counted an empty box), and neither are pictures, a PDF's pages, a presentation
file's slides (their text boxes are not Main or Translation boxes) or blank slides. Nothing new
is saved in the file: the kind is read from what is there, so it follows the presentation as it is
edited (blank slides given a Main box with words become a song).

## 3. The New window (Command-N, File › New Song… and New Slides…, the library's two keys)

Since 24 December 2026 (the owner, from the pictures of a first look at the app) New Presentation
is two keys with words, **New Song** and **New Slides**, on the same window. New Song opens it at
its first card, called Song (it was Words); New Slides at Blank slides, with Files beside it. The
title, and the name offered until one is typed, say what the card chosen makes. `sp menu "New
Presentation"` still opens New Song.

One sheet, in the look of the import sheets, the same size whatever is chosen:

- **Name**, with "New Song" (then "New Song 2"…; "New Slides" for the other two cards) ready to type over. Enter creates.
- **Start with**: three cards of one size, the chosen one ringed.
  - **Song** (chosen at first): the box to type or paste into, with the same example and the
    same rules as New Song had (a line in square brackets starts a group, a blank line a new
    slide, `--` a translation). **Theme** under it. Once there are words, two more rows appear:
    **Author** and **CCLI song number**; they fill the song's details unless the words pasted
    gave them. With no words it makes one empty slide in "Verse 1", as New Song did.
  - **Blank slides**: **Theme**, then **Template**: the theme's templates, Blank first (shown as
    a switch while there are four or fewer, a menu beyond that; the row is absent when the theme
    has only one). It makes one slide drawn with that template: Blank gets nothing on it, a
    template with boxes gets an empty Main box.
  - **Files**: two cards of one size, side by side: **Slides you can edit** (a .pptx or .ppsx) and
    **Slides as pictures** (any presentation, a PDF or picture files). Each opens its file window,
    and both windows let every kind of presentation be chosen. Where no app on the computer can
    draw a presentation the second card says so, and what to do instead, before a file is chosen;
    where only some kinds can't be drawn, a note under the cards names them. The Name field is empty and says "The file's name, unless you type one here":
    a name typed is used when one presentation is made (pictures chosen together, or one file);
    several files each become a presentation named after its file. There is no Create.
- **Cancel** and **Create**; Escape closes.

The new presentation goes where New Song's went: into the library shown, and, made with a
playlist listed, into that playlist after its open item (`PlaylistSpot`, `place_made_song`,
`item_put_in`, unchanged). If the library was listing one kind and the new presentation is of the
other, the list goes back to All, so nothing is made out of sight.

Slides made from files chosen here go into the playlist listed too, after its open item, as
the others do (Import › Slides… itself still brings them into the library only).

## 4. The library

- The list of everything is **All Presentations** (heading, the chooser's first row).
- The foot's keys are **New Song** and **New Slides**. A library with nothing in it says so there, and the
  middle has the ways to begin: New Song, Find songs on this computer, Free songbooks, Import files.
- Above **Order**, a row **Show: All · Songs · Other**, a switch like Order's. It is there only
  when the library listed has both kinds; a library of songs alone (most song libraries, every
  songbook) looks as it does today. **Other** is what isn't a song: pictures, PDFs, presentation
  files' slides, blank slides. The Filter field still narrows by title within the kind.
- The choice is for the run, not saved, and goes back to All when the row goes away.

## 5. The command line, MCP and the phone remote

- `sp presentations` lists them; `sp songs` stays, as the same list (scripts and the phone page
  use it). `sp presentation new|rename|duplicate|delete|theme|transition|reload|keep|export|import`
  become the documented names; every `sp song …` command stays as an alias with the same replies
  in JSON (the `song` and `songs` fields keep their names: scripts read them).
- `song text`, `song info`, `song arrangement(s)`, `songs find`, `songbook(s)` and `catalog` are
  about song words and details, and keep their names (with `presentation text|info|…` accepted
  too, so nobody has to remember which is which).
- `sp presentation new TITLE --blank [TEMPLATE]` is new, for the Blank start.
- Replies in words stay as they were ("Made the song River."); only a presentation made with no
  words says "Made the presentation River." A reply about words or details still says song.
- MCP tools keep their names (assistants' set-ups name them); their descriptions are reworded,
  and `mcp/policy.rs` lists the new command words beside the old.
- The phone page's own words are built from the app's tables (the harvest), never edited by
  hand: after phase 2's tables change, the table is built again. 25 of its English lines say
  "song"; they follow the same calls as the window's (New song → New presentation, Song
  libraries → Libraries, Add a song → Add a presentation; Import Songs and Song Files… stay).

## 6. Doubtful, for the owner

- **D1. The find box**: "Find a song, a line, or a verse". Finding a song is what it is used for
  nine times in ten; it stays, though it finds any presentation by its title.
- **D2. Themes' "Songs" templates** (a template is "for songs", a theme is "used for Songs and
  Bible"). They are really the templates for slides with word boxes. Left alone in phase 2.
- **D3. Song packs** (`.sppack`, Export Songs): a pack holds any presentation. The format's name
  stays; "Export Songs" could become "Export…" later.
- **D4. Settings › Song files** (Reload songs, "Songs are plain files…"): the page covers every
  presentation's file. It stays "Song files" in phase 2, since Find songs on this computer shares
  the page.
- **D5. AI assistants' lines** ("Find and read your songs"): stay, as what assistants are asked for.
- **D6. The reports' promise** ("Never your songs…") is also in PRIVACY.md and on the site; it
  stays word for word.
- **Add to playlist › A Song** becomes **A Presentation** in this inventory; "A Song or
  Presentation" would keep the word volunteers look for, at the cost of a longer row.
- **A playlist item's kind and the find box's tag** would say Song for a song and Slides for
  any other presentation, by the rule in §2.

## 7. Inventory

The table is as phase 1 wrote it, before the rename: "English now" is the wording that was
there. §8 lists what phase 2 did differently from its calls.

Every string of the app's own words whose English says "song" (328 keys; the four
languages have each of them). **→** gives the new English; the translations follow §1's table.
78 change, 209 stay because they mean a song's words, details, files or sources,
34 stay for now but are doubtful (D1 to D6 above), and 7 are new in phase 1.

Phase 1 already changed, outside this table: `left.all_songs` → `left.all_presentations` (All
Presentations), `left.new_song` → `left.new_presentation`, and the sheet's `dialogs.new_song`,
`.name`, `.title`, `.words` and two hints → `dialogs.new.*`, `quickhelp.new.*`.

| Key | English now | Call |
|---|---|---|
| `dialogs.delete_song.note` | A song made in SoftPresenter goes to the Trash. One opened from elsewhere stays where it is on your Mac. | **→** A presentation made in SoftPresenter goes to the Trash. One opened from elsewhere stays where it is on your Mac. |
| `dialogs.delete_songs` | Delete {n} songs? | **→** Delete {n} presentations? |
| `dialogs.delete_songs.note` | Songs made in SoftPresenter go to the Trash. Ones opened from elsewhere stay where they are on your Mac. | **→** Presentations made in SoftPresenter go to the Trash. Ones opened from elsewhere stay where they are on your Mac. |
| `dialogs.delete_theme.main` | It is the main theme: songs and Bible slides will use the built-in theme instead. | **→** It is the main theme: presentations and Bible slides will use the built-in theme instead. |
| `dialogs.font.about` | This song uses fonts that are not installed on this computer. It is shown with a substitute until they are installed. | **→** This presentation uses fonts that are not installed on this computer. … |
| `dialogs.new.ccli` | CCLI song number | new in phase 1 (means song words or details) |
| `dialogs.new.words.line` | Type or paste them. They are split into slides and parts, as a song’s are | new in phase 1 (means song words or details) |
| `dialogs.used_for.both` | Songs and Bible | stays (doubtful, D2) |
| `dialogs.used_for.songs` | Songs | stays (doubtful, D2) |
| `dock.continuous.hint` | Next at the end of a song goes on to the next song | **→** Next at the end of a presentation goes on to the next one |
| `edit.kind.slides.hint` | Edit a song's slides | **→** Edit a presentation’s slides |
| `edit.list.song` | Song | **→** Presentation |
| `edit.no_song` | There is no song to edit yet. Make one with New Song ({key}), or import some. | **→** There is nothing to edit yet. Make a presentation with New ({key}), or import songs or slides. |
| `edit.why.one_slide` | A song always keeps one slide | **→** A presentation always keeps one slide |
| `editor.item.song_title` | The title of the song on screen. | **→** The title of what is on screen. |
| `editor.item.songs` | Songs | stays |
| `find.looking.songbooks` | Looking in the songbooks… | stays |
| `find.tag.catalog` | SONG · {language} | stays |
| `find.tag.song` | SONG | **→** SONG for a song, SLIDES for any other presentation |
| `find.tag.song_group` | SONG · {group} | **→** SONG · {group} for a song, SLIDES · {group} otherwise |
| `freesongbooks.already` | {name} is installed already ({songs}). To install it again, remove it first: Remove in the Free Songbooks window, or sp songbook remove {id} --yes. | stays |
| `freesongbooks.answered` | The site that shares {name} answered {code}, not the songbook. | stays |
| `freesongbooks.changed` | The file for {name} on the site that shares it has changed since this version of SoftPresenter was made, so it was not installed. A copy you trust can be brought in with Import Songs › Song Files… | stays |
| `freesongbooks.downloading_notice` | Downloading {name} in the background; its songs come into your library when it is done. | stays |
| `freesongbooks.held` | Downloaded · its songs come in once nothing is on screen | stays |
| `freesongbooks.installed` | Installed {name}: {songs}, in the library {name}. | stays |
| `freesongbooks.installed_row` | Installed · {songs} | stays |
| `freesongbooks.menu` | Free Songbooks… | stays |
| `freesongbooks.menu.hint` | Free songbooks shared by churches, to download | stays |
| `freesongbooks.not_https` | The songbook's address isn't a secure (https) one, so nothing was downloaded. | stays |
| `freesongbooks.remove_note` | Its songs leave your library and go to the Trash, except songs you have changed and songs a playlist or another library uses, which stay as yours. It can be installed again. | stays |
| `freesongbooks.removed` | Removed {name}: {songs} taken out of your library. | stays |
| `freesongbooks.removed_some_kept` | Removed {name}: {songs} taken out of your library; {kept} stay in it as yours (you changed them, or a playlist or another library uses them). | stays |
| `freesongbooks.rights` | The songs belong to their writers; a church’s licence (such as CCLI) covers showing them in its services. | stays |
| `freesongbooks.setup.heading` | Free songbooks shared by churches | stays |
| `freesongbooks.trash_folder` | {name} (removed songbook) | stays |
| `freesongbooks.unreachable` | Could not reach the site that shares the songbook: {error} | stays |
| `freesongbooks.window.about` | Free songbooks shared by churches. Install downloads one from the page that shares it, and its songs come into your library, in a library of its own, each with its number. | stays |
| `freesongbooks.window.title` | Free Songbooks | stays |
| `inspector.link.song_title` | Song Title | **→** Title |
| `inspector.theme.about` | A song's slide uses, of the templates marked Songs, the one that suits what is on it: with the main language and a translation, the first with a box for both; with one language, the first with no translation box. Bible slides use the template marked Bible. Right-click a template to change what it is for. Songs and Bible slides are drawn with the main theme; right-click a theme to make it the main one. | stays (doubtful, D2) |
| `inspector.theme.song_end` | Song end | stays |
| `inspector.theme.song_end.hint` | The mark under the last slide of a song drawn with this theme, when Settings › Slides has it on | stays |
| `integrations.ask.problem.what.hint` | For example: the video froze on the second song | stays |
| `integrations.ask.see.about` | This is all that goes with what you typed. It is cleaned as the anonymous reports are: no song words, no Bible text, no file names. | stays |
| `integrations.ask.see.about.also` | This is all that goes with what you typed. The first part says what else goes; this computer’s details and its recent log after it are cleaned as the anonymous reports are: no song words, no Bible text, no file names. | stays |
| `integrations.songbooks.about` | Free songs from Worship Leader App, a songbook for each language. They are kept on this computer, apart from your own songs, and join your library only when you use one. Removing a songbook leaves the songs already in your library. | stays |
| `integrations.songbooks.hint` | Download songbooks, or remove them | stays |
| `integrations.songbooks.looking` | Looking for the songbooks at Worship Leader App… | stays |
| `integrations.songbooks.on_computer` | On this computer · {songs} | stays |
| `integrations.songbooks.remove_note` | Its songs leave this computer. Songs already in your library stay, and the songbook can be downloaded again. | stays |
| `integrations.songbooks.remove_title` | Remove the {name} songbook? | stays |
| `integrations.songbooks.service` | Free songbooks, one for each language | stays |
| `integrations.timelychurch.about` | Your church's upcoming setlists and service plans in TimelyChurch become playlists here, and their songs join the library with their translations, kept up to date during the week. A song or playlist you change here is never overwritten: TimelyChurch's newer version is only offered. SoftPresenter tells TimelyChurch which songs were shown in each service, for your church's song use report. | stays |
| `integrations.timelychurch.connection.line` | Check Now asks TimelyChurch for changes now (it is asked every few minutes anyway). Disconnect forgets the connection on this computer; the songs and playlists it made stay | stays |
| `integrations.timelychurch.disconnect.note` | This computer stops following TimelyChurch and forgets its connection. The songs and playlists it made stay as they are. | stays |
| `integrations.timelychurch.no_song` | TimelyChurch's answer wasn't a song. | stays |
| `keys.add.none` | Open a song in a library, or a passage in Bible, to add it to the playlist. | **→** Open a presentation in a library, or a passage in Bible, to add it to the playlist. |
| `keys.changing.3` | Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist's items); songs in a library, pictures in the bin and screens ask first | **→** … presentations in a library, pictures in the bin and screens ask first |
| `keys.changing.4` | A new song | **→** A new presentation; since 24 December A new song again |
| `keys.changing.7` | Duplicate the picked slides or the open song (objects in Edit) | **→** Duplicate the picked slides or the open presentation (objects in Edit) |
| `keys.list.add_to_playlist` | Add the open song, or the passage, to the playlist | **→** Add the open presentation, or the passage, to the playlist |
| `keys.list.first` | First slide of the song, or verse in Bible | **→** First slide of the presentation, or verse in Bible |
| `keys.list.last` | Last slide of the song, or verse in Bible | **→** Last slide of the presentation, or verse in Bible |
| `keys.places.5` | Find a song, a line or a verse | stays (doubtful, D1) |
| `left.add.song` | A Song | **→** A Presentation |
| `left.empty.all` | No songs yet. Make one, or import some. | **→** Nothing here yet. Make a presentation, or import songs or slides. |
| `left.empty.filter` | No songs match. | **→** Nothing matches. |
| `left.empty.library` | No songs here yet. Make one, import some, or drag songs onto this library’s name. | **→** Nothing here yet. Make a presentation, import some, or drag them onto this library’s name. |
| `left.empty.playlist` | Nothing yet. Use Add to playlist below, drag songs here from a library, or drag a picture or video here from the media strip. | **→** … drag presentations here from a library … |
| `left.export.hint` | Save the playlist and its songs as a song pack | stays (doubtful, D3) |
| `left.import` | Import songs or slides | stays |
| `left.import.bundle` | A Song Bundle… | stays |
| `left.import.bundle.hint` | Song bundles and song packs: songs with the pictures and videos they show | stays |
| `left.import.documents` | Song Files… | stays |
| `left.import.documents.hint` | Song documents, ChordPro and lyric files, and songbooks | stays |
| `left.import.folder.hint` | A folder of song documents; each folder in it becomes a library | stays |
| `left.import.songs` | Import Songs | stays |
| `left.import.words.hint` | Text, rich-text and Word files: a song from each | stays |
| `left.item.fill` | Fill with Song | **→** Fill from the Library |
| `left.item.gone.song` | This song is not open in the library | **→** This presentation is not open in the library |
| `left.item.placeholder.hint` | A place kept for something to come: fill it with a song from its menu, or drag a picture or video onto it | **→** … fill it with a presentation from its menu … |
| `left.item.song` | Song | **→** Song for a song, Slides for any other presentation |
| `left.item.version.only_here` | It applies in this playlist only; the song itself doesn’t change | **→** It applies in this playlist only; the presentation itself doesn’t change |
| `left.kind.other.hint` | Only what isn’t a song: pictures, a PDF’s pages, a presentation file’s slides, blank slides | new in phase 1 (means song words or details) |
| `left.kind.songs` | Songs | new in phase 1 (means song words or details) |
| `left.kind.songs.hint` | Only the songs: the presentations with words to sing | new in phase 1 (means song words or details) |
| `left.libraries` | Song libraries | **→** Libraries |
| `left.library.delete.hint` | The songs stay in All Songs | **→** They stay in All Presentations |
| `left.order.longest.hint` | The songs with the most slides first | **→** Those with the most slides first |
| `left.song.add_to_new.hint` | A new playlist with this song in it | **→** A new playlist with this in it |
| `left.song.delete_from_library` | Delete Song from Library… | **→** Delete from Library… |
| `left.song.delete_from_library.hint` | Deletes the song itself, not just this item, after asking | **→** Deletes the presentation itself, not just this item, after asking |
| `left.song.export.hint` | Save as a song pack, to open on another computer | stays (doubtful, D3) |
| `left.song.no_slide_on` | That song has no slide that is on | **→** That presentation has no slide that is on |
| `left.song.theme.main.hint` | The theme songs use unless they set their own | **→** The theme presentations use unless they set their own |
| `left.song.transition.use` | Use This for the Song | **→** Use This for the Presentation |
| `left.song_picker.none` | No song has that in its title. | **→** Nothing has that in its title. |
| `left.song_picker.search` | Search songs | **→** Search the library |
| `left.timelychurch.song` | Song | stays |
| `mcp.can.make` | Make songs and playlists, and add to a playlist | stays (doubtful, D5) |
| `mcp.can.songs` | Find and read your songs | stays (doubtful, D5) |
| `mcp.level.prepare.about` | Songs, Bible and playlists. The screens stay as they are | stays (doubtful, D5) |
| `media.add_as_slide` | Add to Song as Slide | **→** Add to Presentation as Slide |
| `media.add_as_slide.hint` | A slide that shows this when it goes on screen, after the song's chosen slide | **→** … after the presentation’s chosen slide |
| `menubar.file.new_song` | New Song | **→** New Presentation…; since 24 December New Song… and New Slides… |
| `notices.ask.a_song` | A song | stays |
| `notices.bundle.no_song` | {name} has no song in it. | stays |
| `notices.bundle.none_read` | None of the songs in {name} could be read: {list}. | stays |
| `notices.bundle.none_read_more` | None of the songs in {name} could be read: {list} and {more} more. | stays |
| `notices.bundle.not_bundle` | {name} isn't a song bundle SoftPresenter can read. | stays |
| `notices.bundle.not_media` | not a song, picture or video | stays |
| `notices.bundle.pdf` | a PDF, which doesn't come in with a bundle's songs | stays |
| `notices.bundle.song_too_large` | {name}: its song is too large to be a song. | stays |
| `notices.bundle.too_large` | too large to be a song | stays |
| `notices.bundle.too_many_files` | {name} has too many files in it to be a song bundle. | stays |
| `notices.bundle.too_many_words` | the bundle's songs are too large together | stays |
| `notices.bundle.unshown` | no song in the bundle shows it | stays |
| `notices.catalog.answered` | The song source answered {code}, not the songs. | stays |
| `notices.catalog.downloaded` | Downloaded the {language} songs: {songs} songs. | stays |
| `notices.catalog.downloaded_changes` | Downloaded the {language} songs: {songs} songs ({added} new, {changed} changed, {gone} gone from the source). | stays |
| `notices.catalog.joined` | {song} is in your library now, in {library}. | stays |
| `notices.catalog.not_checked` | The {language} songs could not be checked: {error} | stays |
| `notices.catalog.refused.no_songs` | The {lang} songs has no songs in it. | stays |
| `notices.catalog.refused.not_a_pack` | The {lang} songs isn't a song pack that could be read. | stays |
| `notices.catalog.refused.too_big` | The {lang} songs unpacks to more than a song pack should. | stays |
| `notices.catalog.refused.too_many` | The {lang} songs holds more files than a song pack should. | stays |
| `notices.catalog.too_big` | The song pack is bigger than a song pack should be, so it was not downloaded. | stays |
| `notices.catalog.too_big_kept` | The song pack is bigger than a song pack should be, so it was not kept. | stays |
| `notices.catalog.unreachable` | Could not reach the song source: {error} | stays |
| `notices.catalog.up_to_date` | The {language} songs are up to date ({songs} songs); nothing was downloaded. | stays |
| `notices.changed_outside` | This song was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter's version? | **→** This presentation was changed outside SoftPresenter. … |
| `notices.dialog.filter.bundles` | Song bundles and song packs | stays |
| `notices.dialog.filter.documents` | Song documents and bundles | stays |
| `notices.dialog.filter.pack` | Song pack | stays |
| `notices.dialog.filter.song_files` | Song files | stays |
| `notices.dialog.folder_or_files` | Import a folder of song documents (each folder in it becomes a library), or song documents and bundles themselves? | stays |
| `notices.dialog.import_bundle` | Import a Song Bundle | stays |
| `notices.dialog.import_song_files` | Import Song Files | stays |
| `notices.export.ask_videos` | The songs use {videos} ({size}). Put them in the song pack? | stays (doubtful, D3) |
| `notices.export.file_name` | Songs | stays (doubtful, D3) |
| `notices.export.title` | Export Songs | stays (doubtful, D3) |
| `notices.import.all_here` | All {n} songs are already in the library. | stays |
| `notices.import.empty_folder` | {folder}: no songs in this folder | stays |
| `notices.import.imported_many` | Imported {n} songs{into}. | stays |
| `notices.import.many_songs` | {name} holds many songs: import it with File › Import Songs › Song Files… or by dropping it on the window. | stays |
| `notices.import.no_songs` | {name} has no songs in it. | stays |
| `notices.import.none` | No songs imported. {problem} | stays |
| `notices.import.none_more` | No songs imported. {problem} (and {more} more; see the log) | stays |
| `notices.import.not_song_kind` | {name} isn't a kind of file songs come in. Songs come from text, lyric and ChordPro files, rich text, Word and OpenDocument files, .pro and .proBundle files, .sps and .sqlite songbooks (zipped or not), .qsp song packs and SoftPresenter songs; PDFs, presentation files (.pptx, .ppsx, .key, .odp, .ppt, .pps) and folders of pictures come in as slides. | stays |
| `notices.import.not_songbook` | {name} isn't a SoftProjector songbook SoftPresenter can read. | stays |
| `notices.import.nothing` | There were no songs to import there. | stays |
| `notices.import.reason.document_damaged` | the file is damaged or isn't a song document | stays |
| `notices.import.reason.document_too_large` | the file is too large to be a song | stays |
| `notices.import.reason.newer_song_file` | the song file was made by a newer SoftPresenter (format {version}; this one reads up to {reads}) | stays |
| `notices.import.reason.no_slides` | it has no slides in it, or isn't a song document | stays |
| `notices.import.reason.no_version` | the song file does not say which version it is | stays |
| `notices.import.reason.no_words_or_pictures` | it has no words or pictures in it, or isn't a song document | stays |
| `notices.import.reason.not_json` | this is not a SoftPresenter song file ({error}) | stays |
| `notices.import.reason.not_song_file` | this is not a SoftPresenter song file | stays |
| `notices.import.reason.song_file_damaged` | the song file is damaged ({error}) | stays |
| `notices.import.reason.song_too_long` | one of its songs is too long to be a song | stays |
| `notices.import.reason.text_too_large` | it is larger than any songbook | stays |
| `notices.import.reason.too_many_pages` | the database is larger than any songbook | stays |
| `notices.import.reason.too_many_rows` | the database has more rows than any songbook | stays |
| `notices.import.reason.too_many_songs` | it has more songs than any songbook | stays |
| `notices.import.reason.too_much` | the database holds more than any songbook | stays |
| `notices.import.reason.xml_songbook` | it is a songbook saved as XML, which SoftPresenter doesn't read yet | stays |
| `notices.import.some` | Imported {n} of {total} songs{into}. {problem} | stays |
| `notices.import.some_here` | Imported {n} of {total} songs{into}; the other {rest} are already in the library. | stays |
| `notices.import.some_more` | Imported {n} of {total} songs{into}. {problem} (and {more} more; see the log) | stays |
| `notices.import.songbook_cut_short` | {name} ends part way through a song, as a file cut short while it was copied or downloaded does: that song was left out, and any after it are missing. | stays |
| `notices.import.too_large` | {name} is too large to be a song. | stays |
| `notices.import.too_large_file` | too large to be a song file | stays |
| `notices.import.why.no_songs` | it has no songs in it | stays |
| `notices.import.why.not_songbook` | it isn't a SoftProjector songbook SoftPresenter can read | stays |
| `notices.import.why.zip_no_songbook` | it has no SoftProjector songbook in it that SoftPresenter can read | stays |
| `notices.import.why.zip_too_much` | it unpacks to more than any songbook | stays |
| `notices.import.word_mac_only` | Word files can be imported on macOS for now; save the song as a .txt or .rtf file | stays |
| `notices.import.zip_no_songbook` | {name} has no SoftProjector songbook in it that SoftPresenter can read. | stays |
| `notices.import.zip_too_much` | {name} unpacks to more than any songbook, so it wasn't read. | stays |
| `notices.keep.no_file` | That song has no file. | **→** That presentation has no file. |
| `notices.keep.song_deleted` | That song was deleted. | **→** That presentation was deleted. |
| `notices.macro.song_gone` | Nothing plays on the Announcements layer: the song a step{holder} plays is no longer in the library. Open the macro in the Macros tab and choose what it plays. | **→** … the presentation a step{holder} plays is no longer in the library … |
| `notices.opening.song` | the song {title} | **→** the presentation {title} |
| `notices.opening.song_gone` | a song that is no longer in the library, so nothing plays until you choose what it plays | **→** a presentation that is no longer in the library, … |
| `notices.pack.empty` | The pack had no songs in it. | stays (doubtful, D3) |
| `notices.pack.import_title` | Import Song Pack | stays |
| `notices.pack.missing_many` | {n} pictures or videos the songs name couldn't go in (not on this computer, or not pictures or videos). | stays |
| `notices.pack.missing_one` | A picture or video the songs name couldn't go in (not on this computer, or not a picture or video). | stays |
| `notices.pack.no_songs` | No songs to pack. | stays (doubtful, D3) |
| `notices.pack.not_pack` | {name} isn't a SoftPresenter song pack. | stays |
| `notices.pack.not_written` | The song pack could not be written: {error} | stays |
| `notices.pack.opening` | Opening {name}; the window says when its songs are in. | stays |
| `notices.pack.second_copy` | {name} (a second copy of a song) | stays |
| `notices.pack.too_many_files` | {name} has too many files in it to be a song pack. | stays |
| `notices.pack.too_much` | {name} holds more songs and themes than a song pack can. | stays |
| `notices.reload.nothing` | Every song is as its file has it. | **→** Every presentation is as its file has it. |
| `notices.song.not_trashed` | Could not move the song to the Trash: {error} | **→** Could not move the presentation to the Trash: {error} |
| `notices.songbooks.done` | The {name} songbook is on this computer: {songs} from Worship Leader App. | stays |
| `notices.songbooks.downloading` | Downloading the {name} songbook from Worship Leader App in the background. | stays |
| `notices.songbooks.failed` | The {name} songbook didn’t download: {problem} | stays |
| `notices.songbooks.remove_failed` | The {name} songbook couldn’t be removed: {problem} | stays |
| `notices.songbooks.unchanged` | The {name} songbook is up to date. | stays |
| `quickhelp.copyright.every` | Show the copyright line on every slide of a song. | stays |
| `quickhelp.copyright.first` | Show the copyright line on a song’s first slide. | stays |
| `quickhelp.copyright.last` | Show the copyright line on a song’s last slide. | stays |
| `quickhelp.edit.slide` | Edit this slide. Drag it to another place in the song. | **→** Edit this slide. Drag it to another place in the presentation. |
| `quickhelp.edit.song` | Edit this song’s slides. | **→** Edit this presentation’s slides. |
| `quickhelp.edit.words` | All the song’s words at once, as text: a blank line starts a new slide. | stays |
| `quickhelp.find.again` | Look for song files again. | stays |
| `quickhelp.find.another` | Look for song files in another folder. | stays |
| `quickhelp.left.add_to_playlist` | Add a song, a Bible passage, a header, a placeholder or media to this playlist. | **→** Add a presentation, a Bible passage, a header, a placeholder or media to this playlist. |
| `quickhelp.left.song` | Open this song. Its slides show in the middle; nothing changes on screen. | **→** Open this presentation. Its slides show in the middle; nothing changes on screen. |
| `quickhelp.left.unreadable` | This song's file can't be read. It stays listed so it isn't lost, and its file is never written over. | **→** This presentation’s file can’t be read. … |
| `quickhelp.mcp.prepare` | An assistant can find songs and passages and prepare playlists. It can’t change the screens. | stays (doubtful, D5) |
| `quickhelp.new.author` | Who wrote the song, for its copyright line. | new in phase 1 (means song words or details) |
| `quickhelp.new.ccli` | The song’s number in the CCLI catalogue, for its copyright line. | new in phase 1 (means song words or details) |
| `quickhelp.new_song.words` | The song’s words, if you have them: a blank line starts a new slide. | stays |
| `quickhelp.setup.choose` | Choose song files on this computer to bring in. | stays |
| `quickhelp.setup.language` | Choose this language if your church shows it; its free songbooks and Bible are then recommended. | stays |
| `quickhelp.setup.look_here` | Look on this computer for song libraries, songbooks and song files. | stays |
| `quickhelp.setup.songbook` | Download this songbook once the setup is done. | stays |
| `quickhelp.setup.test_slide` | Put the first slide of the song open on the screens. | **→** Put the first slide of the presentation open on the screens. |
| `quickhelp.slides.missing_font` | This song uses a font this computer doesn’t have: where to find it. | **→** This presentation uses a font this computer doesn’t have: where to find it. |
| `quickhelp.stage.songs` | Which of a song's languages this box shows. | stays |
| `remote.at_computer.catalog` | Downloading, checking for and removing catalog songs is done at the computer, not from the remote page. | stays |
| `remote.at_computer.download` | Downloading songs is done at the computer, not from the remote page. | stays |
| `remote.at_computer.export` | Exporting a song pack is done at the computer, not from the remote page. | stays |
| `remote.at_computer.find_songs` | Looking for songs on the computer is done at the computer, not from the remote page. | stays |
| `remote.at_computer.import` | Importing songs is done at the computer, not from the remote page. | stays |
| `remote.at_computer.newer` | Checking for newer songs is done at the computer, not from the remote page. | stays |
| `remote.at_computer.remove` | Removing songs is done at the computer, not from the remote page. | stays |
| `remote.at_computer.words_file` | Reading a song's words from a file is done at the computer, not from the remote page. | stays |
| `remote.refused.one_word_song` | From the remote page, give the song as one word (quoted, spaces and all): song text “…” | stays |
| `remote.refused.reload_all` | From the remote page, name the song to read again: song reload SONG | stays |
| `reports.about` | SoftPresenter sends anonymous reports of how it runs and what goes wrong: the kind of computer, speeds, crashes. Never your songs, Bible text, file names or anything about you. | stays (doubtful, D6) |
| `reports.about.off` | SoftPresenter can send anonymous reports of how it runs and what goes wrong: the kind of computer, speeds, crashes. Never your songs, Bible text, file names or anything about you. | stays (doubtful, D6) |
| `reports.notice` | Anonymous reports are on. SoftPresenter sends how it runs and what goes wrong, so problems get fixed; never your songs, Bible text, file names or anything about you. You can see what's sent, and turn it off, in Settings › About. | stays (doubtful, D6) |
| `reports.setup.line` | Anonymous: speeds and crashes. Never your songs, Bible text, file names or anything about you. | stays (doubtful, D6) |
| `reports.setup.line_off` | Off until turned on; they help us fix problems. Never your songs, Bible text, file names or anything about you. | stays (doubtful, D6) |
| `settings.continuous.about` | Next at the end of a song opens the one after it | **→** Next at the end of a presentation opens the one after it |
| `settings.copyright.about` | Where the small line under a song’s words shows | stays |
| `settings.copyright.details` | A song's writer, publisher and CCLI song number are set with the Info icon in its header. | stays |
| `settings.copyright.empty` | Fill in a song’s details to see its line | stays |
| `settings.endlook.title` | The end of a song · {theme} | stays |
| `settings.find.about` | Songbooks, libraries and song files | stays |
| `settings.find.busy` | Songs are being brought in; find again once they are in. | stays |
| `settings.find.caution.cut_short` | Cut short when it was copied or downloaded: its last songs are missing | stays |
| `settings.find.import_failed` | Something went wrong, so it stopped before every song had come in. Report or Request… can send us what happened. | stays |
| `settings.find.import_new` | Import New Songs | stays |
| `settings.find.importing_already` | Songs are being brought in already. | stays |
| `settings.find.kind.song_files` | Song files | stays |
| `settings.find.line` | {kind} · {where} · {songs} | stays |
| `settings.find.look` | Look for songs you already have | stays |
| `settings.find.none` | No songbooks, libraries or song files were found in {places}. | stays |
| `settings.find.none_ticked` | Nothing ticked has songs new to your library. | stays |
| `settings.find.tick` | Tick what to bring in. Songs already here stay out. | stays |
| `settings.find.title` | Find songs on this computer | stays |
| `settings.groups.about` | A song’s parts: their names, colours and jump keys | stays |
| `settings.language.not_this` | Songs and Bibles keep their own languages: Set up SoftPresenter › Languages. The Bible page has its own reading language (\u{410}\u{430}). | stays |
| `settings.pane.song_files` | Song files | stays (doubtful, D4) |
| `settings.slides.end.caption` | What the room sees under a song’s last slide | stays |
| `settings.slides.end.line` | Mark the end of a song | stays |
| `settings.slides.end.note` | A mark under the words of a song’s last slide as sung, on the audience screens | stays |
| `settings.slides.end.title` | End of a song | stays |
| `settings.song_files.about` | Songs are plain files that can be changed outside the app | stays (doubtful, D4) |
| `settings.song_files.changed` | When a song was changed elsewhere | stays (doubtful, D4) |
| `settings.song_files.reload` | Reload songs | stays (doubtful, D4) |
| `settings.song_files.reload.hint` | Brings in songs and themes changed outside the app | stays (doubtful, D4) |
| `settings.song_files.title` | Song files | stays (doubtful, D4) |
| `settings.transition.own` | A song or a slide can have its own | **→** A presentation or a slide can have its own |
| `setup.asks.mac.documents.why` | When SoftPresenter looks for a library of song documents or opens songs, pictures and videos kept there. | stays |
| `setup.from.line` | Yes keeps SoftProjector’s keys (Esc hides the words, F5 shows, F2 adds to the playlist), its double-click to show a slide, and its * * * under a song’s last slide. All can be changed in Settings › Keys and Settings › Slides. | stays |
| `setup.from.line.mac` | Yes keeps SoftProjector’s Esc, which hides the words and leaves the background up, its double-click to show a slide, and its * * * under a song’s last slide. All can be changed in Settings › Keys and Settings › Slides. | stays |
| `setup.languages.about` | Songs and Bible passages can show two, one above the other. | stays |
| `setup.languages.more` | {language} songs and Bibles are there too, for when you want them. | stays |
| `setup.languages.one` | One language on screen. Choose a second for songs and passages in two. | stays |
| `setup.languages.two` | How a song will look. | stays |
| `setup.ready.keys.mark` | {keys} · * * * at a song’s end | stays |
| `setup.ready.look` | How songs will look. Change the look in Edit › Themes. | stays |
| `setup.ready.no_languages` | Not chosen yet. Songbooks and Bibles are recommended by the app’s language until they are. | stays |
| `setup.ready.no_songs` | None yet. Your own songs, or free songbooks, can come in at any time. | stays |
| `setup.songs.about` | What you already have, and free songbooks to start with. Nothing comes in until you choose. | stays |
| `setup.songs.choose` | Choose Song Files… | stays |
| `setup.songs.free` | Free songbooks | stays |
| `setup.songs.free.catalog` | From Worship Leader App, kept on this computer apart from your own songs | stays |
| `setup.songs.here.about` | Song libraries, EasyWorship and SoftProjector songs, and song files | stays |
| `setup.songs.mac_asks` | macOS may ask whether SoftPresenter can look in each folder. Choose OK; it only reads songs. | stays |
| `setup.songs.none_found` | No song libraries or song files were found in {places}. | stays |
| `setup.songs.stay_out` | Songs already in your library stay out. | stays |
| `setup.songs.title` | Bring your songs in | stays |
| `setup.step.songs` | Songs | stays |
| `setup.welcome.lead` | A minute to get ready for Sunday: your languages, your songs, your Bibles and the screens. Everything can be changed later, in Settings. | stays |
| `slides.arrangement` | Arrangement: play the song's groups in another order | stays |
| `slides.arrangement.chorus_after.hint` | Sing the chorus again after every verse; the order follows the song's parts until you change it | stays |
| `slides.catalog.add.hint` | Add to {list}: the song joins your library, in {library} | stays |
| `slides.catalog.words.hint` | Edit Words: the song joins your library, in {library}, to be changed | stays |
| `slides.choose_song` | Choose a song… | **→** Choose a presentation… |
| `slides.details` | Details: the song's writer, publisher and CCLI number | stays |
| `slides.details.ccli` | CCLI Song # | stays |
| `slides.empty.add_hint` | Songs are added with Add to playlist, at the foot of the left column. | **→** Presentations are added with Add to playlist, at the foot of the left column. |
| `slides.empty.no_song_open` | No song is open | **→** Nothing is open |
| `slides.empty.no_song_open.about` | Pick a song on the left to see its slides. | **→** Pick a presentation on the left to see its slides. |
| `slides.empty.no_songs` | No songs yet | **→** No presentations yet |
| `slides.empty.no_songs.about` | Make a song, or import some. | **→** Make one, or import songs or slides. Gone since 24 December (four keys instead) |
| `slides.empty.playlist.about` | A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come. | stays |
| `slides.menu.one_slide` | A song always keeps one slide | **→** A presentation always keeps one slide |
| `slides.note.missing` | This song is not in the library any more. | **→** This presentation is not in the library any more. |
| `slides.placeholder.hint` | Fill the placeholder with a song from the library | **→** Fill the placeholder with a presentation from the library |
| `slides.words.hint` | Edit Words: the song's words as text, to change | stays |
| `slides.words.hint_key` | Edit Words: the song's words as text, to change ({key}) | stays |
| `themes.make_main.hint` | Songs and Bible slides are drawn with the main theme | stays (doubtful, D2) |
| `themes.sheet.kind_left` | A kind it has no template for (songs or Bible) keeps the usual look while the version is on. | stays (doubtful, D2) |
| `themes.sheet.songs` | The song templates | stays (doubtful, D2) |
| `themes.sheet.songs.named` | The song templates ({names}) | stays (doubtful, D2) |
| `themes.used_for.both` | Songs pick among it, and Bible slides use it | stays (doubtful, D2) |
| `themes.used_for.songs` | A song's slide uses, of these, the one that suits it | stays (doubtful, D2) |
| `tools.announce.no_slide` | That song has no slide that is on. | **→** That presentation has no slide that is on. |
| `tools.stage.item.title` | Song Title | **→** Title |
| `tools.stage.sample.title` | Song Title | **→** Title |
| `tools.step.gone.song` | (a song no longer in the library) | **→** (a presentation no longer in the library) |
| `tools.step.song` | Go to Song: {name} | **→** Go to Presentation: {name} |
| `tools.steps.announce_song` | Song | **→** Presentation |
| `tools.steps.song` | Go to a Song | **→** Go to a Presentation |
| `topbar.find` | Find a song, a line, or a verse | stays (doubtful, D1) |
| `topbar.find.hint` | Find a song by its title or a line of its words, or a Bible passage or verse (press /, or {key}) | stays (doubtful, D1) |

### Counted strings, and strings only a translation says "song" in

Found by reading the four languages' tables for their words for song (55 more keys). Most
are counted strings ("{n} song", with each language's plural forms), which the first table's
search of the code passed over; 3 change, 42 stay, and 10 have no "song" in English
but one in a translation, to be read again in phase 2. The translations themselves are not written
yet for any changed string: §1's table is the glossary they follow.

| Key | English now (one form) | Call |
|---|---|---|
| `dialogs.delete_song.live` | It’s on the screens now; it comes off. | the English has no "song"; a translation does: read each again in phase 2 |
| `edit.songs.no_slides` | {title} has no slides yet | the English has no "song"; a translation does: read each again in phase 2 |
| `editor.item.group` | The group of the slide on screen. | stays: the translations say "part of a song", which a group is |
| `freesongbooks.busy` | {name} is being downloaded already. | stays |
| `freesongbooks.failed` | {name} wasn’t installed: {problem} | stays |
| `freesongbooks.installed_some_here` | Installed {name}: {songs}, in the library {name}; {n} of them was in your library already. | stays |
| `freesongbooks.not_installed` | {name} isn’t installed. | stays |
| `freesongbooks.not_saved` | {name} couldn’t be saved for reading: {error} | stays |
| `freesongbooks.remove_busy` | {name} is being downloaded; wait for that to end. | stays |
| `freesongbooks.remove_title` | Remove {name}? | stays |
| `freesongbooks.songs` | {n} song | stays |
| `freesongbooks.unreadable` | {name} was downloaded, but this computer couldn’t read it. | stays |
| `inspector.link.group` | Group | stays: the translations say "part of a song", which a group is |
| `integrations.ask.what.hint` | For example: bring this week’s set list in as a playlist | the English has no "song"; a translation does: read each again in phase 2 |
| `integrations.songbooks.count` | {n} songbook | stays |
| `integrations.songbooks.songs` | {n} song | stays |
| `integrations.timelychurch.songs` | {n} song | stays |
| `integrations.timelychurch.uses_waiting` | {n} song shown is waiting to be told to TimelyChurch. | stays |
| `left.added_songs` | Added {n} song to {list}. | **→** Added {n} presentation(s) to {list}. |
| `left.import.words` | Words from Text… | stays |
| `left.song.announce.hint` | Its slides go round by themselves over the slides (each for its Go to Next time, or 8 seconds) | the English has no "song"; a translation does: read each again in phase 2 |
| `left.songs` | {n} song | **→** {n} presentation(s) |
| `notices.bundle.more_songs` | {n} more song (a bundle brings in at most {most} songs) | stays |
| `notices.bundle.no_room` | Could not make room for the bundle: {error} | the English has no "song"; a translation does: read each again in phase 2 |
| `notices.catalog.offered` | {n} song you changed has a newer version in {source}; yours is kept | stays |
| `notices.catalog.updated` | {n} song from {source} brought up to date | stays |
| `notices.dialog.import_words` | Import Words from Text | stays |
| `notices.import.imported_one` | Imported {title}{into}. | stays |
| `notices.import.takes_long` | {name} is still being read. Its songs come in as soon as it has been. | stays |
| `notices.pack.ask_same` | {n} song in the pack is already here. Replace them with the pack's, keep both, or skip them? | stays |
| `notices.pack.imported` | Imported {n} song: {names}. | stays |
| `notices.pack.no_room` | Could not make room for the pack: {error} | the English has no "song"; a translation does: read each again in phase 2 |
| `notices.pack.songs` | {n} song | stays |
| `notices.songbooks.downloading_several` | Downloading {n} songbook from Worship Leader App in the background: {names}. | stays |
| `notices.songs.unreadable` | {n} song can't be read and stays in the library, marked as can't be read: {list} | **→** {n} presentation(s) can’t be read and stay in the library, marked as can’t be read: {list} |
| `notices.timelychurch.offered` | {n} song you changed has a newer version in TimelyChurch; yours is kept. | stays |
| `notices.timelychurch.updated` | {n} song from TimelyChurch brought up to date. | stays |
| `quickhelp.setup.from_yes` | Keep SoftProjector’s keys, its double-click and its end mark. | the English has no "song"; a translation does: read each again in phase 2 |
| `quickhelp.slides.end_look` | Choose the end mark’s sign, size, colour and place. | the English has no "song"; a translation does: read each again in phase 2 |
| `remote.refused.no_slide` | {title} has {n} slide; there is no slide {number}. | the English has no "song"; a translation does: read each again in phase 2 |
| `settings.find.bringing` | Bringing in {n} song… {percent} | stays |
| `settings.find.came` | {n} song came in | stays |
| `settings.find.came_once` | {n} found in more than one place came in once. | stays |
| `settings.find.caution.cloud` | {n} more song file here is only in the cloud, so it wasn’t looked at | stays |
| `settings.find.coming` | {n} new song comes in, each songbook or library as a library of its own name. Songs already here stay out. | stays |
| `settings.find.found` | {n} songbook or library found | stays |
| `settings.find.left_out` | {n} already in your library was left out. | stays |
| `settings.find.songs` | {n} song | stays |
| `settings.pane.groups` | Groups | stays: the translations say "part of a song", which a group is |
| `setup.languages.free_songs` | {n} free song | stays |
| `setup.ready.free_songs` | {n} song from free songbooks | stays |
| `setup.ready.from_computer` | {n} song from this computer, in {libraries} | stays |
| `setup.songs.coming` | {n} song comes in with Continue, each library under its own name. | stays |
| `slides.catalog.hint` | From {source}, not in your library: it joins it, in {library}, once you add it to a playlist or change it. Putting it on screen adds nothing. | the English has no "song"; a translation does: read each again in phase 2 |
| `tools.stage.item.group` | Group | stays: the translations say "part of a song", which a group is |

### Outside the tables

| Place | Now | Call |
|---|---|---|
| Menu bar, File | New Song (the test `menubar.rs` names it) | **→** New Presentation…; since 24 December New Song… and New Slides… |
| Menu bar, File › Import Songs › Song Files…, A Song Bundle… | | stay |
| `sp songs` | lists every presentation already | stays, with `sp presentations` beside it |
| `sp song new, rename, duplicate, delete, theme, transition, reload, keep, export, import` | | `sp presentation …` documented, `sp song …` kept as aliases |
| `sp song text, info, arrangement(s)`, `sp songs find`, `sp songbook(s)`, `sp catalog` | | stay |
| Replies in words ("Made the song River.", "Deleted the library X; its songs stay in All Songs.") | | follow the window |
| JSON fields `song`, `songs`, `songId` | | stay |
| docs/cli.md (310 lines say song), docs/app-map.md, docs/features.md, README | | reworded with the code, by the same calls |
| MCP tool names and `mcp/policy.rs` | | names stay, descriptions reworded, new words listed |
| The phone page (`remote/page/app.js`), 25 English lines | | built again from the tables |
| Code names (`NewSong`, `song_list`, `add_song_to`, the Songs folder) | | stay: nobody sees them, and other branches touch them |

## 8. Phase 2: the owner's answers, and what was done

The answers (6 December 2026): a song needs actual words (§2); the short heading is the noun
(Präsentationen, Presentaciones, Презентации, Презентації); the find box keeps "Find a song, a
line, or a verse"; Add to playlist › A Song is A Presentation; song packs, Settings › Song files
and the themes' Songs templates keep their names; Files: one file takes a typed name, several are
each named after their file; the Show row hides where a library has only songs.

Done as the inventory called it, in English, Spanish, Russian, Ukrainian and German, but for:

- **Song Title** (the stage layout's item, the linked text, and their hint) stays: the stage
  layouts and the command line know the item by that name.
- **A playlist item's kind** is not told apart: its menu is **Presentation** for all. The find
  box does tell them apart: SONG for a song, SLIDES for anything else.
- **The menu bar** says New Presentation… (New Song… and New Slides… since 24 December).
- **The command line**: `sp presentation …` and `sp presentations` are turned into `song …` and
  `songs` by the `sp` program itself, so the app, the phone page's rules and the assistants'
  rules still know one word for each command. `song new TITLE --blank` is new. Replies in words
  are as they were, but `song new` with no words says "Made the presentation …".
- **Assistants (MCP)**: tool names as before; three descriptions say that presentations that
  aren't songs are found, named and shown the same way.
- **Left**: the phone page's own words (its table is built in the design prototype's folder, and
  a build from there now would also bring page changes the app doesn't have yet), the
  translations not read by native speakers, and the kind chosen in Show is still not saved.
