# Where this copy of Fontique comes from, and what was changed

This folder is the `fontique` crate, version 0.14.0, as published on crates.io on 2026-12-02
(<https://crates.io/crates/fontique/0.14.0>, SHA-256 of the published file
`ed8fc5fa81f4bf159a67873d2536575bc7b6e4cc21453aa232573372b19aac6b`), built from commit
`030e8f77d21a23591412c9b77d22d2c48cf65e40` of <https://github.com/linebender/parley>, where it
lives in `fontique`. The copy was first made from 0.13.0; "Updating", below, says how it was
moved. `.cargo_vcs_info.json` is the record crates.io ships with it. Fontique finds
the computer's fonts and picks the one each letter is drawn in, for Parley, which lays out
SoftPresenter's slide text.

Fontique is copyright the Parley Authors and licensed under Apache-2.0 OR MIT; both licences are
here as `LICENSE-APACHE` and `LICENSE-MIT`, unchanged. SoftPresenter's changes are offered under
the same two licences, so the folder stays usable on Fontique's own terms.

The workspace's `Cargo.toml` puts this copy in place of the published crate with
`[patch.crates-io]`. Parley and every other crate are the published ones, unchanged.

## Why

Fontique 0.13 and 0.14 map every font file they hand to the shaper and the renderer
(`memmap2::Mmap::map` in `SourceCache`'s `load_blob`, and in `FontInfo::from_source`). A mapped
file that another program cuts short, or writes over in place, while it is mapped kills the
process with a bus error (SIGBUS) the next time a page past the file's new end is read. Safe code
can neither prevent that nor catch it.

That happened to SoftPresenter in use: another program rewrote an installed font file, shorter,
while the app had it mapped, and some minutes later the app was killed in the middle of shaping
a slide's text (in pair kerning, reading a part of the font not read before). A presentation
app is often left running for a whole service with fonts in use, while font managers, system
updates and font installers rewrite font files.

There is no option in 0.13 or 0.14 to read instead of map: `SourceCache` always maps a font
that comes from a file. Registering the fonts SoftPresenter uses from data it reads itself
(`Collection::register_fonts`) was looked at and not taken: the fonts Fontique falls back on for
other alphabets, the generic families, alternative family names and the last-resort fonts all
come from the computer's own collection, by file, and would still be mapped, or would have to be
done again outside Fontique, with a risk of slides looking different.

## What was changed

Everything is marked `SoftPresenter:` in the source. Removed from the published crate:
`Cargo.lock`, `Cargo.toml.orig` and `.cargo-ok`, which only crates.io's packaging uses.

- **`src/source_cache.rs`:**
  - `load_blob` reads the file into memory of its own (`std::fs::read`) where it was mapped.
    Only the fonts the shaper asks for are loaded, as before; each costs its file's size in
    memory, where mapped pages could be dropped by the system. SoftPresenter doesn't use it
    (it gives the cache a loader, below), so this costs it nothing.
  - New: the type `SourceLoader` and `SourceCache::set_loader`. A cache given a loader has it
    read font files in place of reading them itself, and a loader may say no (`None`), which the
    cache remembers as a failure until `prune` is asked to forget failures, as before.
    SoftPresenter uses it to keep one copy of each font file for every thread, to check the data
    is still a font before it is used, and to refuse to read on the thread that draws the
    screens (a loader thread reads the file meanwhile).
- **`src/mapped.rs`:** new. `map_unchanging` maps a font file, but only where nothing another
  program does can change what is mapped, and `None` elsewhere (the caller then reads the file
  whole). Reading every font whole cost too much: measured on a Mac (2026-11-21), a slide with
  one emoji read Apple Color Emoji whole (188 MB, about 20 ms), and a sign the theme's font lacks
  (a cross, ✝) led the shaper on to STHeiti Medium (54 MB), each kept until the app quit. A map
  costs only the pages used, and the system can drop those again. Two cases are mapped:
  - On macOS, a file on the system volume the computer started from: `fstatfs` on the open
    descriptor must say read-only, local, the root file system and a snapshot (`MNT_RDONLY`,
    `MNT_LOCAL`, `MNT_ROOTFS`, `MNT_SNAPSHOT`). Apple documents a read-only system volume since
    macOS 10.15 and the signed system volume, built on APFS snapshots, since macOS 11; that the
    running system is mounted from such a snapshot with all four flags was seen on the Mac this
    was written on (`mount` says `sealed, local, read-only`), and the check rests on the flags
    themselves, not on the version. A read-only snapshot can't be written to, and the root
    can't be unmounted while the system runs; the large fallback fonts are on it. A read-only
    disk image or share lacks some of those flags (it could be ejected beneath the map; tried
    with a read-only HFS+ disk image), and is never mapped in place.
  - On macOS and Linux, a private copy: the file is copied with `std::fs::copy` under a name no
    copy has had, into a folder the caller keeps to its user. On macOS `std::fs::copy` tries
    `fclonefileat` first (an APFS clone, which clonefile(2) says shares the data blocks, writes
    to either staying private to it) and falls back to `fcopyfile`; on Linux it uses
    `copy_file_range`, which its manual says lets a file system use copy-on-write sharing (a
    reflink) where it can. The copy is opened, its name removed, and mapped only if it then has
    no name anywhere (`st_nlink` 0, so no program can open it) and is on a disk of this computer
    (macOS: `MNT_LOCAL`; Linux: ext2 to ext4, Btrfs, XFS or F2FS by statfs(2)'s numbers, not
    tmpfs, which would save nothing, nor a network file system). Whatever then happens to the
    original (cut short, written over, replaced, deleted) leaves the copy as it was. A file
    locked with `chflags` (or in the Finder) is not copied: macOS gives the copy the same lock,
    and it could never lose its name. Nothing is left in the folder unless the process ends
    between the copy and the removal of its name; such copies end in `COPY_SUFFIX`, for the
    caller to clear.
  Windows is not mapped at all: Microsoft's documentation says a file with a mapping can't be
  cut short (`SetEndOfFile`), and a handle opened without `FILE_SHARE_WRITE` and
  `FILE_SHARE_DELETE` keeps any other program from opening it to write, delete or rename it, so
  holding the file open that way and mapping it would do; but it could not be run here, so Windows
  still reads font files whole.
- **`Cargo.toml`:** `rustix` (with `fs` and `std`) on Unix, enabled by the `std` feature, for
  `fstatfs`. SoftPresenter already ships that version of `rustix` through another library.
- **`src/font.rs`:** `FontInfo::from_source` reads a font file where it mapped it, and only the
  tables it looks at (new: `info_data`), each at its own place in data as long as the file. The
  DirectWrite (Windows) and fontconfig (Linux) backends call it for each face of a family, the
  first time the family is looked up. Until 2026-12-22 it read the whole file each time.
- **`src/scan.rs`:** not changed, only commented. Looking for the computer's fonts still maps
  each file while its names and a few small tables are read, and lets the mapping go before the
  next file: there are about a gigabyte of font files on a Mac, too many to read. Nothing kept
  from a scan holds any of the file's data. A file cut short during the moment it is being
  scanned can still kill the process; SoftPresenter scans once, as it starts, on a thread that
  doesn't draw the screens.
- **`src/collection/faces.rs`:** new, with `Collection::learn_face_names` and `has_face_named` in
  `src/collection/mod.rs`, whose `family_id`, `family_name` and `family` ask it last. A face is found by
  its own name where no family has that name: its old family name or its full name, "Calibri Light" or
  "Arial Black", which Office files use, and which DirectWrite and the scan on a Mac file under
  "Calibri" and "Arial", the families they belong to. The names of all faces are learnt once, when
  SoftPresenter has found the fonts and before any thread gets a copy of the collection, so that no
  look-up opens a file. Bold and italic words in it are in its family's bold and italic, as SoftPresenter
  draws no face heavier or slanted. Such a face isn't listed among the family names, no name a family has leads
  anywhere else than before, and variable fonts are passed over. No `unsafe` code. On Linux the
  system's fonts are left as they were: fontconfig lists the old family name itself, for the whole
  family.
- **`src/collection/installed.rs`:** new, for the above on Windows: reads the names from the files in the
  two folders fonts are installed in, only the tables needed (`table_data` and `info_data` in
  `src/font.rs`), and keeps them in a small file between starts, with each font file's size and time of
  change (`CharmapIndex::from_parts` and `FontInfo::of_one_weight` make a face from what was kept).
  On one PC with 529 files in them, this took 0.6 s when DirectWrite made every face, as long when every
  file was mapped, 45 to 70 ms this way, all with the files at hand, and 11 ms once they are kept, no
  file being opened. A hard disk just switched on would need many seconds for all of them, which is why
  they are kept, why SoftPresenter's first start reads for 0.15 s at most, and why `keep_face_names`
  reads what is left later, one by one. The folders are listed and the files opened on threads the caller
  leaves behind when its time is over (`Limit`): a file may be a link to a computer that is switched off,
  and the system may take long to say so. The names in such a file are then unknown, those in the others
  aren't. A damaged face in a collection is passed over and the ones after it are read; how many faces a
  file says it has (`face_count` in `src/font.rs`) and how much is read of it are bounded. A file left
  half written by a program that was ended is cleared away by a later start once it is an hour old.
- **`src/lib.rs`:** exports `SourceLoader`, `map_unchanging`, `MappedFrom`, `COPY_SUFFIX`, `face_count`
  and what belongs to `learn_face_names`, and `info_data` for SoftPresenter's tests.

Changing this copy removes two of upstream's `unsafe` blocks (the two maps above) and adds one:
the map in `src/mapped.rs`, of files nothing else can change, which says why it is sound. The
crate keeps upstream's other `unsafe` code: the scan's map, and the calls into Core Text,
DirectWrite and fontconfig that look for the computer's fonts. The owner agreed to the copy
carrying `unsafe` code of its own on 2026-11-21.

## Checking it

`cargo test -p sp-render --lib fonts` runs SoftPresenter's tests of this: text is laid out and
drawn in a copy of a font file; the copy is then cut short, written over, or taken away, and the
same text, with letters and kerning pairs not used before, is laid out and drawn again, in a
process of its own, which must neither be killed nor draw anything different. It is done once
with the font read whole and once mapped from a private copy (the test checks the copy was
mapped, and left no name behind). With the published crate, cutting the file short or writing
over it kills that process with SIGBUS, and so it does if the file itself is mapped (tried by
hand, 2026-11-21: the helper ended with signal 10). Another test checks that a font file under
the test's folder is never mapped in place and that a system font on a Mac is.

## Updating

To move to a newer Fontique, check first whether it can read font files instead of mapping them
and take a loader (then this copy can go). If not, copy the new crate here and carry the
changes above across.

**0.13.0 to 0.14.0 (2026-12-16).** 0.14.0 still maps (`load_blob` in `src/source_cache.rs`,
`FontInfo::from_source` in `src/font.rs`) and has no loader. Done as a three-way merge of each
file (the published 0.13.0 as the base, this copy, the published 0.14.0). Two places met:
upstream made the shared cache's `get` private, and the copy's has one more argument (the
loader); and both changed the same lines of `Cargo.toml` (the copy adds `rustix`, upstream
names more systems that use fontconfig). Everything SoftPresenter changed in 0.13.0 is in
0.14.0 line for line, but for that `pub`: the lines of `diff` between the published crate and
this copy are the same set for both versions.
