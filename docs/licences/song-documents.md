# Reading song documents saved by ProPresenter 7

SoftPresenter can import songs from the `.pro` documents ProPresenter 7 saves, so a church can
bring its library across (File › Import Folder… or File › Import…, or dropping the files or their
folders on the window), and from the `.proBundle` bundles songs are exported in with their
pictures and videos. It only ever reads them; it never writes either format.

## Where the format comes from

The documents are Protocol Buffers. SoftPresenter's reader
(`crates/sp-model/src/pro_file.rs`) uses the field numbers from the unofficial `.proto`
definitions published by greyshirtguy at
[github.com/greyshirtguy/ProPresenter7-Proto](https://github.com/greyshirtguy/ProPresenter7-Proto),
under the MIT licence. Their author says that he reverse-engineered them as a user of the program,
speaks of extracting them, and says that a tool run on the program's own files now does it more
easily. So the numbers were, at least in part, taken out of the program, by others. The reader takes
from these definitions only the numbers and names: it is SoftPresenter's own code, and the
definitions themselves are not copied into this repository. It was written from what is published
and from what this page says was seen in documents and bundles; nothing in this work looked inside
the program or its own files.

The reader also reads which picture or video each slide shows and where its file is (the media
action, its media element, what that element says it is, and its address), and the boxes on its
slides filled with a picture, a video or a web page, with their places and the slide's size, and
which boxes show a live camera or a timer (to say they don't come across), from the same
definitions. That a document lists a slide's boxes front first, and
that some documents mark a picture or video on its media element rather than on the action, was
seen on 2026-12-06, at the owner's request, in documents a church made (a countdown's timer, and
a small picture, listed before the picture filling the slide behind them); nothing from those
documents is in this repository.

Since 23 December 2026 the reader also reads a group's own colour, and looks at every other field of
the parts of a document it goes into, to count what doesn't come across: chords, timelines, sounds,
macros, hot keys, looks and the rest, and any field it doesn't know. The numbers were looked up that
day in the same project's files at commit 291251f21, in both its folders `Proto 7.16` and
`Proto 19beta`: `presentation`, `cue`, `action`, `presentationSlide`, `slide`, `graphicsData`,
`groups`, `hotKey`, `color`, `effects` and `url`. Which field is what is in one table
(`crates/sp-model/src/pro_file/left_out.rs`), written for SoftPresenter.

## Bundles

A `.proBundle` is an ordinary zip file holding a `.pro` document and the pictures and videos it
uses. That much, and the two ways the files inside are named (the whole path the file had on the
computer it came from, for a bundle the program exports; a bare file name, for one other tools
write), and that exported archives give the place of their ZIP64 end record wrongly, come from
public descriptions: the prose format notes of the MIT-licensed propresenter7-php-lib project, and
an open-source presentation program's notes that it unpacks bundles as zip files. The reader takes
only these facts from them.

That a bundle can hold several `.pro` documents side by side, with folders named `Media` and
`PDF` beside them, and no record of an order beyond the order of its entries, was learnt on
2026-11-21, at the owner's request, by listing the entries of the owner's own bundles and
checking which pictures, videos or PDFs their songs name (none did). The one with several
songs was written the way the bare-name bundles are, not the way the program's own exports
are, so it may have come from another tool. Nothing from those bundles is in this repository:
the tests make their own bundles, in every layout, with words written for them. SoftPresenter's reader
(`crates/sp-app/src/bundle.rs`) reads the zip file with the same zip library song packs use,
takes out only the songs and the pictures and videos they show, names everything else it leaves
out, and puts the one wrong number right as it reads.

## Playlists

`crates/sp-model/src/pro_file/playlists.rs` reads the file a library keeps its playlists in, and the
ones it keeps its lists of pictures and videos and of sounds in, for a church bringing its whole
library across (the owner's decision, 23 December 2026). The field numbers are from the same
definitions, looked up that day in the files `playlist`, `propresenter`, `planningCenter`, `cue` and
`url` of the folder `Proto 19beta` on the project's branch `master`, whose last commit was 0307b58; for
playlists `Proto 7.16` has the same numbers and lacks only the name of the order an item asks for.
Two other projects have the same definitions, propresenter7-php-lib and pro-crud, but both say they
took them from this one, so they are no second proof of the numbers.
That the three files hold the same outer message is from pro-crud's notes (MIT); that an exported
playlist's list comes without that message, and that its songs give the order's name, from
propresenter7-php-lib's (MIT). The two differ on the first, so both forms are read. The reader takes
only these facts from them. The tests make their own files; when this was written, no playlist file
saved by the program had been tried.

## Which library is there

Find songs on this computer also says which ProPresenter libraries a computer or a folder holds
(`crates/sp-app/src/which_library.rs`), agreed by the owner on 23 December 2026. It lists folders
and looks at names and times only; it opens none of the files, and never the database version 22
keeps its songs in. Where each version keeps its library, and what the folders in it are called, are
facts learnt on 23 December 2026 from the maker's own support pages (Documents up to version 19;
the place on Windows from version 20) and from the notes and code of open-source projects: pro-crud (MIT) and propresenter-garage (GPL version 3; facts only) for the
folders and for version 22, and Churchfront Screens (Apache-2.0), the only one found to name the
place of versions 20 and 21 on a Mac. Only these facts are taken from them. A place only one
project names is said to be found, not confirmed.

ProPresenter is a trademark of Renewed Vision, LLC. SoftPresenter is not affiliated with or
endorsed by Renewed Vision, and names ProPresenter only to say which documents it can read.

## The licence of the definitions

The definitions are under the MIT licence, which asks that its notice be kept with copies of
the work. It is reproduced in [NOTICE.md](../../NOTICE.md).

## Why this is an exception

[AGENTS.md](../../AGENTS.md) otherwise forbids file formats taken from other products. The
owner agreed this one exception on 2026-11-19, for reading a church's own songs only, through
the definitions above. It does not extend to writing the format, to other files of that
program than those named on this page, or to any other product. Reading the bundles songs are
exported in (the same song documents in a zip file, with their pictures and videos) was asked for
by the owner on 2026-11-21, and bringing in the pictures, videos and web pages a church's documents show, as the
program shows them (documents with no words among them), in December 2026.

## SoftProjector song databases and songbooks

SoftPresenter also imports songs from SoftProjector (its `spData.sqlite` database and the
`.sps` songbooks it exports), so a church moving from it keeps its songs. The layout was learnt
by reading SoftProjector's source code, which is published under the GPL version 3
(github.com/SoftProjector/softprojector): the names of its tables and columns, and how it splits
a song's text into verses and choruses, and, for the songbooks kept as text that it made before
its version 2 and still offers for download, which line holds the title and which signs
separate a song's parts, its verses and its lines. Those are facts about the format; no code was
copied.
The files are SQLite databases. SoftPresenter reads them with a small reader of its own
(`crates/sp-model/src/sqlite_read.rs`), written from the description of the file format that
SQLite's authors publish (sqlite.org/fileformat2.html); it uses no code from SQLite or from
anyone else, links no library and runs no other program, and it only reads. The songs in a church's own
SoftProjector files are the church's to bring across; the songbooks SoftProjector offers for
download carry their publishers' copyrights, and SoftPresenter does not ship any of them.

SoftProjector's schedules (`.spsc`) are SQLite databases too, read by the same reader
(`crates/sp-model/src/service_database.rs`), with the songs each one holds. Their layout was learnt
from the same source at commit 97a88e729: the tables and columns, what each kind of item keeps, and
that an item whose name has an apostrophe is left out of the list of items while what it holds is
kept. The tests make their own schedules, with songs written for them.

## EasyWorship song libraries

SoftPresenter also imports songs from EasyWorship 6 and later, which keeps them in two SQLite
databases side by side, `Songs.db` and `SongWords.db`, so a church moving from it keeps its songs.
The owner agreed it on 23 December 2026. The layout was learnt from what other people published
about the files: the source of an open-source importer (GPL version 3 or later), and the notes and
source of three smaller open-source projects. From them come the names of the tables and columns,
that the words are rich text kept by the number of the song's row, that a hidden paragraph names a
slide's part and a marked empty one starts the next slide, and where the files are kept. Those are
facts about the format; none of their code or text was copied. How each of those projects learnt
them was not looked into.

Version 2009 and older keep the songs in a Paradox table, `Songs.DB`, with the words in `Songs.MB`.
How such a table is laid out is long published, and was checked by looking at files of that kind.
SoftPresenter reads them with its own reader (`crates/sp-model/src/song_database/older.rs`); no
Paradox library is linked.

Nothing in this work looked inside the EasyWorship program, and no database of anyone's is in this
repository: the tests make their own, with words written for them. The newer files are read with
SoftPresenter's own SQLite reader (above). They are only ever read; SoftPresenter never writes the
format. EasyWorship is a trademark of its owner, which has nothing to do with SoftPresenter; it is
named only to say which songs can be brought across.

## Tidying imported songs: Unicode normalisation

Every import, and `sp library tidy`, joins letters written as a letter and a combining mark
into one (Unicode's NFC: и and a breve become й) with the
[`icu_normalizer`](https://crates.io/crates/icu_normalizer) crate, version 2.3, under the
Unicode-3.0 licence, a permissive licence that can be combined with the GNU GPL version 3. It
was already built into SoftPresenter for web addresses (through `idna`); `sp-model` now uses it
directly, with only its compiled-in data (`compiled_data`), so it brings no other crate.

## Songs as XML files, with marks in the lyrics

SoftPresenter can also read songs kept one to a file as XML, whose lyrics are lines of text with
marks (`[V1]`, `[C]`) at their starts, a folder of them, and the sets that name them, so a church
that has such a library keeps its songs. The layout was learnt in December 2026 from what is
published:

- the page about the file formats, and the guide for new users, of the program the form comes from:
  the elements of a song and of a set, the marks, and the signs that begin a line or part a slide;
- its page for developers about its remote commands, for the commas an order of singing can have;
- the manual of another program that keeps its songs the same way: the semicolon, `|`, the mark for
  a part in two languages and the column break;
- 396 songs of four public collections on GitHub, looked at only for their marks, their orders and
  the first sign of each line, for marks in small letters, `C` and `C1` as one part, the spaces in
  an order and verses written together line by line: those of kechnt (commit dad9f7c30), ivankohut
  (`bratske-piesne`, 97b872ee4, and `chvaly`, bb085d851) and reformatus (bf940b1ee, under the GPL
  version 3; the others state no licence). None of them is in this repository, and no words of
  theirs were kept.

The source of the program the form comes from was not opened. Before the reader was written, the
opening comment of OpenLP's importer for these files was read (GPL version 3 or later): it lists the
marks, that a verse's letter may be left out, the lines written together, and that an order can be
given. No code or text of it was copied, and what the reader does rests on the sources above.

The readers (`crates/sp-model/src/marked_song.rs` and `marked_set.rs`) are SoftPresenter's own. They
only read, and they count what they don't bring across. Their tests use songs written for them.

## FreeShow songs and projects

SoftPresenter can also read the songs FreeShow keeps, one `.show` file each (or `.json`), and the
projects it exports (`.project`, or a `.zip`), so a church moving from it keeps its songs. The owner agreed on
23 December 2026 that the layout may be learnt from FreeShow's public source, which is under the
GPL version 3 (github.com/ChurchApps/FreeShow). Read that day were the pages about both formats,
written for people who make such files (freeshow.app/docs/format-show and format-project), and the
source at commit 9107f605f:

- `src/types/Show.ts` and `src/types/Projects.ts` for the names of the fields and what each holds;
- `src/electron/data/save.ts` and `src/electron/data/export.ts` for a song's file being a list of
  its id and the song, and a project with pictures and videos being a zip with `data.json` in it;
- `src/frontend/components/export/project.ts` for what a project's file has beside the project;
- `src/electron/data/defaults.ts` for the names the program gives a song's parts.

Those are facts about the format; no code, wording or artwork was copied. The readers
(`crates/sp-model/src/json_show.rs` and `json_project.rs`) are SoftPresenter's own. They only read,
and they count what they don't bring across. Their tests use songs written for them, not files
FreeShow saved.

FreeShow is named only to say what can be read. SoftPresenter is not affiliated with it.

## OpenLP songs

SoftPresenter can also read the songs OpenLP keeps, in one SQLite database (`songs.sqlite`), or in
its data folder, so a church moving from it keeps its songs. The owner agreed on 23 December 2026
that the layout may be learnt from OpenLP's public source, which is under the GPL version 3 or later
(gitlab.com/openlp/openlp). It was read on 23 and 24 December 2026 at commit
19743f9cf5e59163599323156ade193b5640eabd, for these facts:

- the tables and columns, of now and of older versions: `openlp/plugins/songs/lib/db.py` and
  `upgrade.py` (version 9 of the layout), and `openlp/core/db/types.py` for how a file's path is
  written;
- how a song's words are kept as XML, the letters for the kinds of part, and what an order names:
  `openlp/plugins/songs/lib/openlyricsxml.py`, `importers/openlp.py`, `forms/editsongform.py` and
  `forms/editverseform.py`;
- the marks in the words for another slide, for looks and for chords:
  `openlp/core/display/render.py` and `openlp/core/lib/formattingtags.py`;
- which songs its list leaves out: `openlp/plugins/songs/lib/mediaitem.py`;
- where the data folder has the songs, the Bibles, the looks, the custom slides and the lists of
  pictures, videos and presentations: `openlp/core/common/applocation.py`, `openlp/core/db/mixins.py`,
  and the `db.py` or plugin file of each of those parts.

The songs are read with SoftPresenter's own SQLite reader (above), by a reader of its own
(`crates/sp-model/src/verse_database.rs`).

## Quelea songs

SoftPresenter can also read Quelea's song packs (`.qsp`) and its own song database, for the same
reason and by the same agreement of 23 December 2026. Quelea is under the GPL version 3 or later
(github.com/quelea-projection/Quelea). Its source was read on 23 and 24 December 2026 at commit
7073c2e2d1dbcb1fa12bca599483a3e529676956 (under `Quelea/src/main/java/org/quelea/`), for these facts:

- a pack is a zip with an XML file for each song, and what is in one: `services/utils/SongPack.java`,
  `data/displayable/SongDisplayable.java` and `data/displayable/TextSection.java`;
- the columns of the table of songs, and where the database is: `data/db/model/Song.java`,
  `data/db/HibernateUtil.java` and `data/db/SongManager.java`;
- which lines are titles or chords, how an order names parts, and which section a piece of a
  translation belongs to: `services/utils/LineTypeChecker.java`, `SongDisplayable.java` and
  `windows/lyrics/LyricDrawer.java`.

The database is one of the HSQLDB engine, which keeps its rows as SQL statements in a text file, and
what was changed since in another. That was learnt from the engine's published guide
(hsqldb.org/doc/2.0/guide, the chapters on management and deployment), and from the small sample
database of 2011 in Quelea's own repository. How Java writes an object out, by which the words in
other languages are counted, is in its published serialization specification. SoftPresenter's reader
(`crates/sp-model/src/section_song.rs` and `section_script.rs`) runs none of the statements, uses no
code of the engine's, and links no library.

What was taken from both programs is facts about their files; no code, wording, test or artwork was
copied. The readers only read, and they count what they don't bring across. Their tests use songs
written for them, not files either program saved. OpenLP and Quelea are named only to say what can
be read; SoftPresenter is not affiliated with either.
