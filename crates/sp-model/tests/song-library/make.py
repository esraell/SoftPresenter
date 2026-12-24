"""Makes the two databases the song library's tests read, with SQLite itself: Songs.db and
SongWords.db, their tables as a worship program keeps them. Every word in them was written for
these tests. Run from this folder:

    python3 make.py
"""

import os
import sqlite3


def letters(text):
    """Text as rich text writes it: letters past ASCII by their UTF-16 numbers."""
    out = ""
    for c in text:
        if c in "\\{}":
            out += "\\" + c
        elif ord(c) < 128:
            out += c
        else:
            units = c.encode("utf-16-le")
            for at in range(0, len(units), 2):
                out += "\\u%d?" % int.from_bytes(units[at : at + 2], "little", signed=True)
    return out


def words(slides):
    """A song's words: each slide's part (hidden from the slide) and its lines."""
    out = "{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Tahoma;}}{\\colortbl ;}\n"
    for at, (part, lines) in enumerate(slides):
        if at:
            out += "{\\pard\\sdslidemarker\\qc\\plain\\f0\\par}\n"
        out += "{\\pard\\sdparawysiwghidden\\qc\\plain\\f0 %s\\par}\n" % letters(part)
        for line in lines:
            out += "{\\pard\\qc\\plain\\f0{\\*\\sdfsreal 24} %s\\par}\n" % letters(line)
    return out + "}"


def database(name):
    if os.path.exists(name):
        os.remove(name)
    db = sqlite3.connect(name)
    db.create_collation("UTF8_U_CI", lambda a, b: (a.lower() > b.lower()) - (a.lower() < b.lower()))
    db.execute("PRAGMA page_size = 1024")
    return db


SONGS = [
    (
        "Harbour Song",
        "A. Writer",
        "\u00a9 1998 Harbour Music",
        "1234567",
        words(
            [
                ("Verse 1", ["Morning on the water", "Lights along the shore"]),
                ("", ["Gulls above the harbour"]),
                ("Chorus", ["Sing again for morning"]),
                ("Verse 2", ["Evening on the water"]),
                ("Chorus", ["Sing again for morning"]),
            ]
        ),
    ),
    (
        "Тихий свет",
        "",
        "",
        "",
        words([("Куплет 1", ["Тихо светит ранний свет", "и поёт ручей"]), ("Припев", ["Пойте вместе, пойте вновь"])]),
    ),
    # Longer than a page of the file, so its words run on over several.
    ("Long Road", "", "", "", words([("Verse %d" % n, ["Step %d along the long road home" % n]) for n in range(1, 41)])),
    # Words brought along from an older version: no marks, parts on lines of their own.
    ("Older Song", "", "", "", "{\\rtf1\\ansi Verse 1\\par First line\\par Second line\\par\\par Chorus\\par Sing\\par}"),
    ("Gone", "", "", "", words([("", ["Taken out again"])])),
    ("Without Words", "", "", "", None),
]

songs, texts = database("Songs.db"), database("SongWords.db")
songs.execute(
    "CREATE TABLE song (rowid integer PRIMARY KEY AUTOINCREMENT NOT NULL, song_item_uid text UNIQUE COLLATE BINARY, "
    "title text NOT NULL COLLATE UTF8_U_CI, author text COLLATE UTF8_U_CI, copyright text COLLATE UTF8_U_CI, "
    "administrator text COLLATE UTF8_U_CI, description text, tags text, reference_number text, vendor_id integer, "
    "presentation_id integer)"
)
songs.execute("CREATE INDEX song_title ON song (title)")
texts.execute(
    "CREATE TABLE word (rowid integer PRIMARY KEY AUTOINCREMENT NOT NULL, song_id integer UNIQUE, words rtf, slide_uids blob)"
)
for at, (title, author, owner, number, text) in enumerate(SONGS):
    songs.execute(
        "INSERT INTO song (song_item_uid, title, author, copyright, reference_number, vendor_id) VALUES (?, ?, ?, ?, ?, 0)",
        ("song-%d" % at, title, author, owner, number),
    )
    if text is not None:
        texts.execute("INSERT INTO word (song_id, words, slide_uids) VALUES (?, ?, ?)", (at + 1, text, b"\1" * 16))
# A song deleted, with its words, as SQLite leaves its page.
songs.execute("DELETE FROM song WHERE title = 'Gone'")
texts.execute("DELETE FROM word WHERE song_id = 5")
for db in (songs, texts):
    db.commit()
    db.close()
