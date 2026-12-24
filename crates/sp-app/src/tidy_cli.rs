//! `sp library tidy [--apply] [--keep-numbers] [--titles-from FOLDER]`: the tidying every import does
//! (`sp_model::tidy_song`: titles and words put right, slides parted at blank and "* * *" lines
//! and when too long), for the songs already in the library.
//!
//! Without `--apply` nothing changes: the reply lists every change it would make (each title
//! before and after, each slide it would part, the letters and spaces it would put right, song
//! by song), the slides it would leave whole and why, and the songs with the same words (listed
//! only). With `--apply` the songs are put in place and saved as any change is, keeping their
//! ids (so playlists, libraries and arrangements keep finding them) and themes. Before a song's
//! file is written, a copy of it as it was goes into a folder beside the songs, "Backup before
//! tidying" and the date, never over a copy already there. A song whose file changed outside
//! the app is left as it is, and said. Run again, it finds nothing left to change.
//!
//! `--titles-from FOLDER` names songs imported from that folder's song documents (`.pro`) as an
//! import names them now: by their files' names, which used to lose to the name kept inside
//! each document. A song is found by what it was imported as: the old title and the words, as
//! they were read. One found in several files that would name it differently is left to the
//! rules, and listed; one already named after its file is recognised. The folder is only read.
//!
//! Songs kept in step with an outside source (the song catalog, TimelyChurch) are left alone:
//! a change of ours would read as the church's own, and stop their updates. So are Bible
//! passages and the VoxLive item, which aren't songs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sp_model::{Presentation, SplitWhy, Tidied, TidyOptions, TitleFix, WholeWhy};

use crate::commands::perform::{Outcome, Plan, Refusal, Run, Step};
use crate::commands::resolve::Parsed;
use crate::control::Reply;
use crate::i18n::{t, tf, tn};

/// The start of the name of the folder the files are kept in before a tidy, in the data folder.
pub const BACKUP_FOLDER: &str = "Backup before tidying";

const USAGE: &str = "library tidy [--apply] [--keep-numbers] [--titles-from FOLDER]";

/// The two halves of `library tidy --apply` (`commands::perform`).
pub const RUN: Run = Run { plan, apply };

/// `library tidy --apply` as planned: the library looked over, each song as it would be put, and
/// those that would be left as they are, with why.
#[derive(Clone, Debug)]
pub struct Planned(Box<LookedOver>);

/// The library's songs looked over: what a tidy would do to each.
#[derive(Clone, Debug)]
struct LookedOver {
    /// Whether `--apply` was given.
    apply: bool,
    looked: Vec<Looked>,
    /// The songs in the library, and those of them kept in step with an outside source.
    listed: usize,
    kept_in_step: usize,
    /// With `--titles-from`: the song documents read there, and those that couldn't be.
    folder: Option<(usize, usize)>,
}

/// A song the tidy looked at, and what it would do to it.
#[derive(Clone, Debug)]
struct Looked {
    at: usize,
    before: Arc<Presentation>,
    tidied: Tidied,
    libraries: Vec<String>,
    /// With `--apply`: why it was left as it was, if it was.
    not_done: Option<String>,
    /// With `--titles-from`: whether it was found there.
    from_file: FromFile,
    /// Found there, and its file names it otherwise than the rules alone would.
    named_from_file: bool,
    /// Found there and named as the rules alone would name it: what the rules do to its title.
    rules_fixes: Vec<TitleFix>,
}

impl Looked {
    /// What was done to its title, as listed: what the rules did to it, unless it took its
    /// file's name (then what they did to that).
    fn listed_fixes(&self) -> &[TitleFix] {
        match self.from_file {
            FromFile::Found(_) if !self.named_from_file => &self.rules_fixes,
            _ => &self.tidied.title_fixes,
        }
    }
}

/// Whether a song was found among the documents of the folder it was imported from.
#[derive(Clone, Debug, PartialEq)]
enum FromFile {
    /// No folder was given.
    NotLooked,
    /// Not there (imported from somewhere else, or changed since): named by the rules alone.
    NotFound,
    /// Imported from this file, whose name it now takes.
    Found(String),
    /// Named after its file already.
    Already,
    /// Imported from one of these files, which would name it differently: left to the rules.
    Several(Vec<String>),
}

/// A song document in the folder songs were imported from.
struct Document {
    /// Its file's name.
    file: String,
    /// The title an import gives it now: its file's name, before tidying.
    title: String,
    /// The same, tidied.
    tidied_title: String,
}

/// The song documents of a folder, by how a song imported from each looks.
#[derive(Default)]
struct Folder {
    documents: Vec<Document>,
    /// By the title an import gave before (the name inside the document) and the words as read,
    /// in lower case as an import compares them: the documents a song so named may come from.
    before: HashMap<(String, String), Vec<usize>>,
    /// The same for the songs as an import tidies them now.
    after: std::collections::HashSet<(String, String)>,
    /// Song documents that couldn't be read.
    unread: usize,
}

/// How an import compares songs: the title in lower case, and the words as song text.
fn song_key(song: &Presentation) -> (String, String) {
    (song.title.trim().to_lowercase(), sp_model::to_song_text(song))
}

/// Reads the song documents in a folder and the folders in it, as an import of it would.
fn read_folder(folder: &Path, options: TidyOptions) -> Folder {
    let mut found = Folder::default();
    let untitled = crate::i18n::t("left.untitled", "Untitled");
    let documents = crate::load::files_to_import(&[folder.to_path_buf()]);
    for (path, _) in documents {
        if !path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case(crate::load::PRO_ENDING)) {
            continue;
        }
        let small = std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= sp_model::LARGEST_PRO_FILE as u64);
        let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let Some(document) = small.then(|| std::fs::read(&path).ok()).flatten().and_then(|bytes| {
            let document = sp_model::read_pro_document(&bytes, &stem).ok()?;
            let words = document.song.slides().any(|(_, slide)| {
                slide.objects.iter().any(|object| object.as_text().is_some_and(|text| !text.trim().is_empty()))
            });
            words.then_some(document)
        }) else {
            found.unread += 1;
            continue;
        };
        // The title an import gave before: the name inside, else the file's name.
        let was = if !document.own_name.is_empty() {
            document.own_name.clone()
        } else if !stem.trim().is_empty() {
            stem.clone()
        } else {
            untitled.to_owned()
        };
        let mut before = document.song.clone();
        before.title = was;
        let tidied = sp_model::tidy_song(&document.song, options);
        let place = found.documents.len();
        found.before.entry(song_key(&before)).or_default().push(place);
        found.after.insert(song_key(&tidied.song));
        let file = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        found.documents.push(Document { file, title: document.song.title, tidied_title: tidied.song.title });
    }
    found
}

impl Looked {
    fn changes(&self) -> bool {
        self.tidied.song != *self.before
    }
}

/// The songs a tidy would change and not leave as they are, each at its place as it would be.
fn put_right(looked: &[Looked]) -> impl Iterator<Item = &Looked> {
    looked.iter().filter(|one| one.changes() && one.not_done.is_none())
}

impl LookedOver {
    fn summary<'a>(&self, applied: bool, backup: Option<&'a str>) -> Summary<'a> {
        Summary { listed: self.listed, kept_in_step: self.kept_in_step, applied, backup, folder: self.folder }
    }

    /// The report of the songs looked over, `applied` or not.
    fn reply(&self, applied: bool, backup: Option<&str>) -> Reply {
        let duplicates = duplicates(&self.looked);
        let summary = self.summary(applied, backup);
        Reply::with(report_text(&self.looked, &duplicates, &summary), report_data(&self.looked, &duplicates, &summary))
    }
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        let (done, left) = (put_right(&self.0.looked).count(), self.left());
        if done + left == 0 {
            return t(
                "control.plan.library.tidy_nothing",
                "Tidy the library: its songs are as an import leaves them, so nothing changes.",
            )
            .to_owned();
        }
        let mut words = Vec::new();
        if done > 0 {
            words.push(tn(
                "control.plan.library.tidy",
                done as u64,
                "Put the titles and words of {n} song right, keeping a copy of its file.",
                "Put the titles and words of {n} songs right, keeping a copy of each one's file.",
                &[],
            ));
        }
        if left > 0 {
            words.push(tf(
                "control.plan.library.tidy_left",
                "Left as they are, changed outside SoftPresenter: {n}.",
                &[("n", &left.to_string())],
            ));
        }
        words.join(" ")
    }

    /// How many songs it would change if their files hadn't changed outside the app.
    fn left(&self) -> usize {
        self.0.looked.iter().filter(|one| one.changes() && one.not_done.is_some()).count()
    }

    /// The same for a program: the report `library tidy` gives, with why a song would be left as
    /// it is (`not_done`).
    pub fn data(&self) -> serde_json::Value {
        self.0.reply(false, None).data
    }

    /// What it would change, as the real call's reply names it in `data.changed`: each song it
    /// puts right, with the revision it would have unless a slide is parted (the new slide's id
    /// is known once it is made), then each playlist that has one whose title changes.
    pub(crate) fn changed(&self, app: &crate::App) -> Vec<serde_json::Value> {
        let state = app.running.as_ref().map(|running| &running.home_state);
        changed(&self.0.looked, state, &app.show)
    }
}

fn changed(
    looked: &[Looked],
    state: Option<&crate::home::HomeState>,
    show: &sp_engine::Show,
) -> Vec<serde_json::Value> {
    let mut songs = Vec::new();
    let mut changed = Vec::new();
    for one in put_right(looked) {
        let after = Arc::new(one.tidied.song.clone());
        let mut song = serde_json::json!({"kind": "song", "id": after.id.to_string(), "title": after.title});
        if one.tidied.splits.is_empty() {
            song["rev"] = crate::control::song_rev(&after).into();
        }
        changed.push(song);
        songs.push((one.at, after));
    }
    if let Some(state) = state {
        changed.extend(crate::commands::songs::playlists_once(state, show, &songs, None));
    }
    changed
}

/// `library tidy --apply`: its words read and refused as ever, and the library looked over.
fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let looked = app.look_over(parsed.rest()).map_err(|text| Refusal::of(text, "library"))?;
    Ok(Plan { id: parsed.spec.id, step: Step::Tidy(Planned(Box::new(looked))) })
}

/// The songs put as they were planned, and the report; refused, with nothing changed, when one
/// of them isn't as it was looked over.
fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let refused = |text: String| Refusal::of(text, "library");
    let Step::Tidy(Planned(looked)) = plan.step else {
        return Err(refused(format!("{} isn't a tidy.", plan.id)));
    };
    let removed = app.running.as_ref().map(|running| running.home_state.removed_songs.as_slice()).unwrap_or_default();
    if let Some(moved) = moved(&looked.looked, app.show.presentations(), removed) {
        return Err(Refusal::moved("song", moved));
    }
    app.carry_out_tidy(*looked).map_err(refused)
}

/// The title of a song a tidy would change that isn't as it was looked over.
fn moved<'a>(looked: &'a [Looked], songs: &[Arc<Presentation>], removed: &[usize]) -> Option<&'a str> {
    let as_it_was = |one: &Looked| {
        let now = songs.get(one.at).filter(|_| !removed.contains(&one.at));
        now.is_some_and(|now| Arc::ptr_eq(now, &one.before) || **now == *one.before)
    };
    looked.iter().find(|one| one.changes() && !as_it_was(one)).map(|one| one.before.title.as_str())
}

impl crate::App {
    /// `library tidy`, for the words the row of `--apply` doesn't take: the list alone, and words
    /// refused. Both are the same look over the library.
    pub(crate) fn ctl_library_tidy(&mut self, words: &[String]) -> Result<Reply, String> {
        let looked = self.look_over(words)?;
        if looked.apply { self.carry_out_tidy(looked) } else { Ok(looked.reply(false, None)) }
    }

    /// The songs looked over put in place and saved, and the report.
    fn carry_out_tidy(&mut self, mut over: LookedOver) -> Result<Reply, String> {
        let backup = self.apply_tidy(&mut over.looked)?;
        let shown = backup.as_deref().map(|folder| folder.display().to_string());
        Ok(over.reply(true, shown.as_deref()))
    }

    /// The words of `library tidy` read, and the library's songs looked over: nothing is changed.
    fn look_over(&self, words: &[String]) -> Result<LookedOver, String> {
        self.only_at_the_computer(crate::remote::policy::AtComputer::TidyLibrary)?;
        let mut apply = false;
        let mut options = TidyOptions::default();
        let mut from = None;
        let mut words = words.iter();
        while let Some(word) = words.next() {
            match word.as_str() {
                "--apply" => apply = true,
                "--keep-numbers" => options.keep_numbers = true,
                "--titles-from" => from = Some(PathBuf::from(words.next().ok_or(USAGE)?)),
                _ => return Err(USAGE.to_owned()),
            }
        }
        if let Some(folder) = from.as_ref().filter(|folder| !folder.is_dir()) {
            return Err(format!("There is no folder {}.", folder.display()));
        }
        let folder = from.as_deref().map(|folder| read_folder(folder, options));
        let listed = self.listed_songs();
        let mut kept_in_step = 0;
        let mut looked: Vec<Looked> = Vec::new();
        for (at, _) in &listed {
            let Some(song) = self.show.presentations().get(*at).cloned() else { continue };
            if song.catalog.is_some() {
                kept_in_step += 1;
                continue;
            }
            // Named after the file it was imported from, when it is found there.
            let mut input = (*song).clone();
            let mut named_from_file = false;
            let mut rules_fixes = Vec::new();
            let from_file = match &folder {
                None => FromFile::NotLooked,
                Some(folder) => {
                    let key = song_key(&song);
                    match folder.before.get(&key).map(|places| places.iter().map(|&at| &folder.documents[at])) {
                        Some(documents) => {
                            let documents: Vec<&Document> = documents.collect();
                            if documents.iter().all(|one| one.tidied_title == documents[0].tidied_title) {
                                let first = sp_model::first_line(&song);
                                let (by_rules, fixes) = sp_model::tidy_title(&song.title, first.as_deref(), options);
                                named_from_file = documents[0].tidied_title != by_rules;
                                rules_fixes = fixes;
                                input.title = documents[0].title.clone();
                                FromFile::Found(documents[0].file.clone())
                            } else {
                                FromFile::Several(documents.iter().map(|one| one.file.clone()).collect())
                            }
                        }
                        None if folder.after.contains(&key) => FromFile::Already,
                        None => FromFile::NotFound,
                    }
                }
            };
            let tidied = sp_model::tidy_song(&input, options);
            let libraries = self.libraries_of(*at);
            looked.push(Looked {
                at: *at,
                before: song,
                tidied,
                libraries,
                not_done: None,
                from_file,
                named_from_file,
                rules_fixes,
            });
        }
        // Said before it is done, for `--apply`: the list alone says what a tidy finds.
        if apply {
            for one in looked.iter_mut().filter(|one| one.changes()) {
                one.not_done = self.why_not_tidied(one.at).map(str::to_owned);
            }
        }
        Ok(LookedOver {
            apply,
            looked,
            listed: listed.len(),
            kept_in_step,
            folder: folder.as_ref().map(|found| (found.documents.len(), found.unread)),
        })
    }

    /// The file a song is saved in, when it is there or on its way.
    fn file_there(&self, at: usize) -> Option<PathBuf> {
        let file = self.sources.get(at).cloned().flatten().map(|path| crate::load::song_file_for(&path));
        file.filter(|file| file.is_file() || self.stamps.is_writing(file))
    }

    /// Why a tidy leaves the song at `at` as it is, if it does: its file changed outside the app.
    fn why_not_tidied(&self, at: usize) -> Option<&'static str> {
        if self.held_songs.contains(&at) {
            return Some("it waits on Reload or Keep mine");
        }
        let changed = self.file_there(at).is_some_and(|file| self.stamps.check(&file) != crate::outside::Now::Same);
        changed.then_some("its file changed outside SoftPresenter")
    }

    /// The names of the libraries a song is in.
    fn libraries_of(&self, at: usize) -> Vec<String> {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Vec::new() };
        let Some(key) = state.song_keys.get(at) else { return Vec::new() };
        state.libraries.iter().filter(|library| library.has(key)).map(|library| library.name.clone()).collect()
    }

    /// Puts the tidied songs in place and hands them to the library's writer, which copies each
    /// song's file into the backup folder before writing over it (a song whose copy can't be
    /// made isn't written, and is said in the notices, as any save that fails is). Returns the
    /// folder the copies go in, if any are made.
    fn apply_tidy(&mut self, looked: &mut [Looked]) -> Result<Option<PathBuf>, String> {
        let folder = crate::bible_store::data_dir().ok_or("Could not find the library folder.")?;
        let backup = backup_folder(&folder, BACKUP_FOLDER, &crate::when::now().strftime("%Y-%m-%d").to_string());
        let mut made_backup = false;
        let mut changed = Vec::new();
        for one in looked.iter_mut().filter(|one| one.changes()) {
            let at = one.at;
            // Looked at again as it is put: a file can change at any time.
            one.not_done = self.why_not_tidied(at).map(str::to_owned);
            if one.not_done.is_some() {
                continue;
            }
            made_backup |= self.file_there(at).is_some();
            let old_ids: Vec<sp_model::Uuid> = one.before.slides().map(|(_, slide)| slide.id).collect();
            self.history.forget(at);
            self.show.replace_presentation_following(at, Arc::new(one.tidied.song.clone()));
            self.unsaved.retain(|have| *have != at);
            self.save_song_file(at, Some(backup.clone()));
            if let Some(running) = self.running.as_mut() {
                for id in old_ids {
                    running.thumbs.forget(id);
                }
            }
            changed.push(at);
        }
        if let Some(running) = self.running.as_mut() {
            // An editor open on a song tidied shows the slide it had, wherever it now is.
            let open = running.home_state.editing.as_ref().map(|draft| (draft.at, draft.slide.id));
            if let Some((at, id)) = open.filter(|(at, _)| changed.contains(&at.presentation)) {
                let place = self.show.presentations().get(at.presentation).and_then(|song| {
                    song.groups.iter().flat_map(|group| &group.slides).position(|slide| slide.id == id)
                });
                running.home_state.editing = place
                    .and_then(|slide| crate::editor::EditDraft::of(&self.show, sp_engine::SlideRef { slide, ..at }));
            }
            running.home_window.request_redraw();
        }
        self.refresh_output();
        let saved = put_right(looked).count();
        crate::applog::event(
            "library",
            &format!(
                "tidied {saved} songs{}",
                if made_backup {
                    format!("; their files as they were are in {}", backup.display())
                } else {
                    String::new()
                }
            ),
        );
        Ok(made_backup.then_some(backup))
    }
}

/// The folder songs' files are copied into before they are written over: "Backup before tidying
/// 2026-11-25" (`what` and the date) in the data folder, or the same with a number when that is
/// there already.
pub(crate) fn backup_folder(data: &Path, what: &str, date: &str) -> PathBuf {
    let name = format!("{what} {date}");
    std::iter::once(data.join(&name))
        .chain((2..).map(|n| data.join(format!("{name} {n}"))))
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .unwrap_or_else(|| data.join(name))
}

/// The songs with the same words (after tidying), by their places in `looked`, two or more to
/// a list; songs without words are never the same.
fn duplicates(looked: &[Looked]) -> Vec<Vec<usize>> {
    let mut by_words: HashMap<String, Vec<usize>> = HashMap::new();
    for (place, one) in looked.iter().enumerate() {
        let key = sp_model::words_key(&one.tidied.song);
        if !key.is_empty() {
            by_words.entry(key).or_default().push(place);
        }
    }
    let mut lists: Vec<Vec<usize>> = by_words.into_values().filter(|list| list.len() > 1).collect();
    lists.sort_by_key(|list| one_title(&looked[list[0]]).to_lowercase());
    lists
}

fn one_title(one: &Looked) -> &str {
    &one.tidied.song.title
}

/// What kind of title change a song is listed under, in the text: the first that applies.
fn title_kind(fixes: &[TitleFix]) -> Option<TitleFix> {
    [
        TitleFix::Number,
        TitleFix::Garbled,
        TitleFix::Untitled,
        TitleFix::Ending,
        TitleFix::Punctuation,
        TitleFix::Letters,
    ]
    .into_iter()
    .find(|kind| fixes.contains(kind))
}

fn split_words(why: SplitWhy) -> String {
    match why {
        SplitWhy::Separator => "at a \u{201c}* * *\u{201d} line".to_owned(),
        SplitWhy::Blank => "at a blank line".to_owned(),
        SplitWhy::Long(lines) => format!("{lines} lines"),
    }
}

fn split_word(why: SplitWhy) -> &'static str {
    match why {
        SplitWhy::Separator => "separator",
        SplitWhy::Blank => "blank_line",
        SplitWhy::Long(_) => "long",
    }
}

fn whole_words(why: WholeWhy) -> &'static str {
    match why {
        WholeWhy::Translation => "its translation doesn't part the same way",
        WholeWhy::Styled => "some of its words are styled on their own",
        WholeWhy::Boxes => "it has more than one box of words",
    }
}

fn whole_word(why: WholeWhy) -> &'static str {
    match why {
        WholeWhy::Translation => "translation",
        WholeWhy::Styled => "styled",
        WholeWhy::Boxes => "boxes",
    }
}

/// A song's character fixes in words: "3 joined letters, 1 line separator".
fn chars_words(chars: &sp_model::CharFixes) -> String {
    let names = [
        ("joined letter", "joined letters"),
        ("line separator made a line break", "line separators made line breaks"),
        ("odd space", "odd spaces"),
        ("tab", "tabs"),
        ("zero-width character", "zero-width characters"),
        ("run of spaces", "runs of spaces"),
        ("line trimmed", "lines trimmed"),
        ("\u{201c}* * *\u{201d} line", "\u{201c}* * *\u{201d} lines"),
        ("blank line", "blank lines"),
    ];
    chars
        .counts()
        .iter()
        .zip(names)
        .filter(|((_, n), _)| *n > 0)
        .map(|((_, n), (one, many))| format!("{n} {}", if *n == 1 { one } else { many }))
        .collect::<Vec<_>>()
        .join(", ")
}

/// "1 song", "2 songs".
fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What the reply says besides the songs.
struct Summary<'a> {
    /// The songs in the library.
    listed: usize,
    kept_in_step: usize,
    applied: bool,
    /// Where the copies went, with `--apply`.
    backup: Option<&'a str>,
    /// With `--titles-from`: the song documents read there, and those that couldn't be.
    folder: Option<(usize, usize)>,
}

/// Where a changed title is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Heading {
    /// Taken from the file it was imported from, its old title garbled.
    GarbledFile,
    /// Taken from the file it was imported from.
    File,
    /// Put right by a rule.
    Fix(TitleFix),
}

/// The heading a song's new title is listed under, if its title changes: taken from its file
/// (apart for a garbled one), or the first kind of fix that applies (a number title always
/// under numbers, which `--keep-numbers` leaves).
fn title_heading(one: &Looked) -> Option<Heading> {
    if one.tidied.song.title == one.before.title {
        return None;
    }
    if title_kind(&one.tidied.title_fixes) == Some(TitleFix::Number) {
        return Some(Heading::Fix(TitleFix::Number));
    }
    match title_kind(one.listed_fixes()) {
        _ if one.named_from_file && sp_model::repair_garbled(&one.before.title).is_some() => Some(Heading::GarbledFile),
        _ if one.named_from_file => Some(Heading::File),
        kind => kind.map(Heading::Fix),
    }
}

/// The reply's words: what it would do (or did), by kind, every song named.
fn report_text(looked: &[Looked], duplicates: &[Vec<usize>], summary: &Summary) -> String {
    let Summary { listed, kept_in_step, applied, backup, folder } = *summary;
    let changing: Vec<&Looked> = looked.iter().filter(|one| one.changes()).collect();
    let mut out = Vec::new();
    let done = changing.iter().filter(|one| one.not_done.is_none()).count();
    out.push(if applied {
        format!("Tidied {done} of the library's {listed} songs.")
    } else if changing.is_empty() {
        format!("Nothing to tidy: the library's {listed} songs are as an import leaves them.")
    } else {
        format!(
            "Tidying would change {} of the library's {listed} songs. Nothing has changed yet: sp library tidy --apply does it.",
            changing.len()
        )
    });
    if let Some(folder) = backup {
        out.push(format!("Their files as they were are kept in {folder}."));
    }
    if kept_in_step > 0 {
        out.push(format!("Left alone: {kept_in_step} songs kept in step with the song catalog or TimelyChurch."));
    }
    let not_done: Vec<String> = changing
        .iter()
        .filter_map(|one| one.not_done.as_ref().map(|why| format!("    {}: {why}", one_title(one))))
        .collect();
    if !not_done.is_empty() {
        out.push(format!("\nLeft as they were ({}):", not_done.len()));
        out.extend(not_done);
    }
    if let Some((documents, unread)) = folder {
        let found = looked.iter().filter(|one| matches!(one.from_file, FromFile::Found(_))).count();
        let already = looked.iter().filter(|one| one.from_file == FromFile::Already).count();
        let mut line = format!(
            "The folder the songs were imported from has {}; {} of the library's songs were found there",
            counted(documents, "song document", "song documents"),
            found + already
        );
        if already > 0 {
            line.push_str(&format!(" ({already} named after their files already)"));
        }
        if unread > 0 {
            line.push_str(&format!("; {} couldn't be read", counted(unread, "document", "documents")));
        }
        out.push(format!("{line}."));
    }
    let sections = [
        (Heading::GarbledFile, "Garbled titles, named after the files the songs were imported from"),
        (Heading::File, "Titles taken from the files the songs were imported from"),
        (Heading::Fix(TitleFix::Garbled), "Garbled titles put back"),
        (Heading::Fix(TitleFix::Untitled), "\u{201c}Untitled\u{201d} titles given the song's first line"),
        (Heading::Fix(TitleFix::Ending), "File endings taken off titles"),
        (Heading::Fix(TitleFix::Punctuation), "Commas, semicolons and colons taken off the end of titles"),
        (Heading::Fix(TitleFix::Letters), "Spaces and letters put right in titles"),
        (Heading::Fix(TitleFix::Number), "Number-only titles given the song's first line (--keep-numbers leaves them)"),
    ];
    for (kind, heading) in sections {
        let lines: Vec<String> = changing
            .iter()
            .filter(|one| title_heading(one) == Some(kind))
            .map(|one| format!("    {}  \u{2192}  {}", one.before.title, one.tidied.song.title))
            .collect();
        if !lines.is_empty() {
            out.push(format!("\n{heading} ({}):", lines.len()));
            out.extend(lines);
        }
    }
    let several: Vec<String> = looked
        .iter()
        .filter_map(|one| match &one.from_file {
            FromFile::Several(files) => Some(format!("    {}: {}", one_title(one), files.join(", "))),
            _ => None,
        })
        .collect();
    if !several.is_empty() {
        out.push(format!(
            "\nFound in several files that name them differently, so named by the rules alone ({}):",
            several.len()
        ));
        out.extend(several);
    }
    let not_found: Vec<String> = looked
        .iter()
        .filter(|one| one.from_file == FromFile::NotFound)
        .map(|one| format!("    {}", one_title(one)))
        .collect();
    if !not_found.is_empty() {
        out.push(format!(
            "\nNot found in the folder (imported from elsewhere, or changed since), so named by the rules alone ({}):",
            not_found.len()
        ));
        out.extend(not_found);
    }
    let parted: Vec<String> = changing
        .iter()
        .filter(|one| !one.tidied.splits.is_empty())
        .map(|one| {
            let each: Vec<String> = one
                .tidied
                .splits
                .iter()
                .map(|split| format!("slide {} into {} ({})", split.slide, split.into, split_words(split.why)))
                .collect();
            format!("    {}: {}", one_title(one), each.join("; "))
        })
        .collect();
    if !parted.is_empty() {
        let slides: usize = changing.iter().map(|one| one.tidied.splits.len()).sum();
        out.push(format!(
            "\nSlides parted ({} in {}):",
            counted(slides, "slide", "slides"),
            counted(parted.len(), "song", "songs")
        ));
        out.extend(parted);
    }
    let lettered: Vec<String> = changing
        .iter()
        .filter(|one| !one.tidied.chars.is_empty())
        .map(|one| format!("    {}: {}", one_title(one), chars_words(&one.tidied.chars)))
        .collect();
    if !lettered.is_empty() {
        let mut total = sp_model::CharFixes::default();
        changing.iter().for_each(|one| total.add(one.tidied.chars));
        out.push(format!(
            "\nWords put right in {}: {}.",
            counted(lettered.len(), "song", "songs"),
            chars_words(&total)
        ));
        out.extend(lettered);
    }
    let whole: Vec<String> = looked
        .iter()
        .filter(|one| !one.tidied.left_whole.is_empty())
        .map(|one| {
            let each: Vec<String> = one
                .tidied
                .left_whole
                .iter()
                .map(|left| format!("slide {} ({})", left.slide, whole_words(left.why)))
                .collect();
            format!("    {}: {}", one_title(one), each.join("; "))
        })
        .collect();
    if !whole.is_empty() {
        out.push(format!("\nSlides left whole, to look at by hand ({}):", counted(whole.len(), "song", "songs")));
        out.extend(whole);
    }
    if !duplicates.is_empty() {
        out.push(format!("\nSongs with the same words, listed only ({}):", counted(duplicates.len(), "set", "sets")));
        for list in duplicates {
            let named: Vec<String> = list
                .iter()
                .map(|&place| {
                    let one = &looked[place];
                    match one.libraries.as_slice() {
                        [] => one_title(one).to_owned(),
                        names => format!("{} ({})", one_title(one), names.join(", ")),
                    }
                })
                .collect();
            out.push(format!("    {}", named.join("  =  ")));
        }
    }
    out.join("\n")
}

/// The reply's data: every song with a change or a slide left whole, the songs with the same
/// words, and the counts.
fn report_data(looked: &[Looked], duplicates: &[Vec<usize>], summary: &Summary) -> serde_json::Value {
    let Summary { listed, kept_in_step, applied, backup, folder } = *summary;
    let mut titles: HashMap<&'static str, usize> = HashMap::new();
    let mut total = sp_model::CharFixes::default();
    let mut songs = Vec::new();
    let noted = |one: &Looked| matches!(one.from_file, FromFile::Several(_) | FromFile::NotFound);
    for one in looked.iter().filter(|one| one.changes() || !one.tidied.left_whole.is_empty() || noted(one)) {
        if one.tidied.song.title != one.before.title {
            for fix in one.listed_fixes() {
                *titles.entry(fix.word()).or_default() += 1;
            }
        }
        total.add(one.tidied.chars);
        let chars: serde_json::Map<String, serde_json::Value> = one
            .tidied
            .chars
            .counts()
            .iter()
            .filter(|(_, n)| *n > 0)
            .map(|(k, n)| ((*k).to_owned(), (*n).into()))
            .collect();
        songs.push(serde_json::json!({
            "id": one.before.id,
            "title_before": one.before.title,
            "title": one.tidied.song.title,
            "title_fixes": one.listed_fixes().iter().map(|fix| fix.word()).collect::<Vec<_>>(),
            "libraries": one.libraries,
            "changes": one.changes(),
            "splits": one.tidied.splits.iter().map(|split| serde_json::json!({
                "slide": split.slide, "into": split.into, "why": split_word(split.why),
                "lines": match split.why { SplitWhy::Long(n) => Some(n), _ => None },
            })).collect::<Vec<_>>(),
            "left_whole": one.tidied.left_whole.iter().map(|left| serde_json::json!({
                "slide": left.slide, "why": whole_word(left.why),
            })).collect::<Vec<_>>(),
            "chars": chars,
            "not_done": one.not_done,
            "from_file": match &one.from_file {
                FromFile::NotLooked => serde_json::Value::Null,
                FromFile::NotFound => serde_json::json!({"found": "not_found"}),
                FromFile::Found(file) => serde_json::json!({
                    "found": "found", "file": file, "named_after_it": one.named_from_file,
                }),
                FromFile::Already => serde_json::json!({"found": "already"}),
                FromFile::Several(files) => serde_json::json!({"found": "several", "files": files}),
            },
        }));
    }
    let same: Vec<Vec<serde_json::Value>> = duplicates
        .iter()
        .map(|list| {
            list.iter()
                .map(|&place| {
                    let one = &looked[place];
                    serde_json::json!({"id": one.before.id, "title": one_title(one), "libraries": one.libraries})
                })
                .collect()
        })
        .collect();
    let changing = looked.iter().filter(|one| one.changes()).count();
    serde_json::json!({
        "applied": applied,
        "songs_looked_at": listed,
        "songs_changing": changing,
        "songs_done": if applied { Some(put_right(looked).count()) } else { None },
        "kept_in_step": kept_in_step,
        "backup": backup,
        "counts": {
            "titles": titles,
            "titles_from_files": looked.iter().filter(|one| matches!(title_heading(one), Some(Heading::File))).count(),
            "garbled_titles_from_files": looked.iter().filter(|one| title_heading(one) == Some(Heading::GarbledFile)).count(),
            "slides_parted": looked.iter().map(|one| one.tidied.splits.len()).sum::<usize>(),
            "songs_parted": looked.iter().filter(|one| !one.tidied.splits.is_empty()).count(),
            "slides_left_whole": looked.iter().map(|one| one.tidied.left_whole.len()).sum::<usize>(),
            "chars": total.counts().iter().map(|(k, n)| ((*k).to_owned(), serde_json::Value::from(*n))).collect::<serde_json::Map<_, _>>(),
            "duplicate_sets": duplicates.len(),
            "from_files": folder.map(|(documents, unread)| {
                let count = |which: fn(&FromFile) -> bool| looked.iter().filter(|one| which(&one.from_file)).count();
                serde_json::json!({
                    "documents": documents,
                    "unread": unread,
                    "found": count(|from| matches!(from, FromFile::Found(_))),
                    "already": count(|from| *from == FromFile::Already),
                    "several": count(|from| matches!(from, FromFile::Several(_))),
                    "not_found": count(|from| *from == FromFile::NotFound),
                })
            }),
        },
        "songs": songs,
        "duplicates": same,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_never_go_over_a_folder_or_file_already_there() {
        let dir = std::env::temp_dir().join(format!("sp-tidy-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = backup_folder(&dir, BACKUP_FOLDER, "2026-11-25");
        assert_eq!(first, dir.join("Backup before tidying 2026-11-25"));
        std::fs::create_dir_all(&first).unwrap();
        assert_eq!(backup_folder(&dir, BACKUP_FOLDER, "2026-11-25"), dir.join("Backup before tidying 2026-11-25 2"));
        // Each song's file is copied in by the library's writer before the tidied song is written
        // over it, never over a copy there.
        let song = dir.join("song.sppres");
        std::fs::write(&song, "one").unwrap();
        let writer = crate::writer::Writer::start(|| {});
        for tidied in ["two", "three"] {
            let mut save =
                crate::writer::Save::new(song.clone(), crate::writer::Kind::Song, crate::writer::Guard::Any, {
                    let tidied = tidied.to_owned();
                    move || tidied.into_bytes()
                });
            save.keep_old_in = Some(first.clone());
            writer.write(save);
            writer.drain();
        }
        assert_eq!(std::fs::read_to_string(first.join("song.sppres")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(first.join("song 2.sppres")).unwrap(), "two");
        assert_eq!(std::fs::read_to_string(&song).unwrap(), "three");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A song looked at, as `library tidy` looks at it.
    fn looked(at: usize, title: &str, words: &str) -> Looked {
        let before = Arc::new(sp_model::parse_song_text(title, words));
        let tidied = sp_model::tidy_song(&before, TidyOptions::default());
        Looked {
            at,
            before,
            tidied,
            libraries: Vec::new(),
            not_done: None,
            from_file: FromFile::NotLooked,
            named_from_file: false,
            rules_fixes: Vec::new(),
        }
    }

    /// A tidy's plan names the songs it puts right, and not one left as it is; with the revision
    /// each would have, unless a slide is parted. It is refused once a song it would change isn't
    /// as it was looked over, but not for one it leaves alone.
    #[test]
    fn a_tidys_plan_names_what_it_puts_right_and_holds_to_it() {
        let long = (1..=14).map(|n| format!("Line {n} of the words")).collect::<Vec<_>>().join("\n");
        let mut songs = vec![
            looked(0, "River,", "[Verse 1]\nOne"),
            looked(1, "Morning", "[Verse 1]\nTwo"),
            looked(2, "Evening,", "[Verse 1]\nThree"),
            looked(3, "Noon", &format!("[Verse 1]\n{long}")),
        ];
        songs[2].not_done = Some("its file changed outside SoftPresenter".to_owned());
        assert!(!songs[3].tidied.splits.is_empty(), "the long slide is parted: {:?}", songs[3].tidied);
        let mut show = sp_engine::Show::new(songs.iter().map(|one| one.before.clone()).collect());
        let named = changed(&songs, None, &show);
        let titles: Vec<_> = named.iter().map(|song| song["title"].as_str().unwrap_or_default()).collect();
        assert_eq!(titles, ["River", "Noon"], "{named:?}");
        let after = Arc::new(songs[0].tidied.song.clone());
        assert_eq!(named[0]["rev"], crate::control::song_rev(&after));
        assert!(named[1].get("rev").is_none(), "the new slide's id is known once it is made: {named:?}");

        let plan =
            Planned(Box::new(LookedOver { apply: true, looked: songs, listed: 4, kept_in_step: 0, folder: None }));
        assert_eq!(
            plan.words(),
            "Put the titles and words of 2 songs right, keeping a copy of each one's file. Left as they are, changed \
             outside SoftPresenter: 1."
        );
        let data = plan.data();
        assert_eq!((&data["applied"], &data["songs_changing"]), (&false.into(), &3.into()), "{data}");

        let over = &plan.0.looked;
        assert_eq!(moved(over, show.presentations(), &[]), None);
        assert_eq!(moved(over, show.presentations(), &[3]), Some("Noon"), "deleted since");
        show.replace_presentation(1, Arc::new(sp_model::parse_song_text("Morning", "Else")));
        assert_eq!(moved(over, show.presentations(), &[]), None, "a song it leaves alone may change");
        show.replace_presentation(0, Arc::new(sp_model::parse_song_text("River,", "Else")));
        assert_eq!(moved(over, show.presentations(), &[]), Some("River,"));
    }

    #[test]
    fn a_number_title_is_listed_as_one_whatever_else_was_done() {
        assert_eq!(title_kind(&[TitleFix::Garbled, TitleFix::Number]), Some(TitleFix::Number));
        assert_eq!(title_kind(&[TitleFix::Letters, TitleFix::Punctuation]), Some(TitleFix::Punctuation));
        assert_eq!(title_kind(&[]), None);
    }

    /// The documents of a folder are known by what a song imported from each was before (the
    /// name inside, and its words) and by what an import makes of it now (its file's name).
    #[test]
    fn a_folders_documents_are_known_by_their_old_names_and_their_files() {
        let dir = std::env::temp_dir().join(format!("sp-tidy-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Hymns")).unwrap();
        // Made up for this test: the name inside is the first line as first typed.
        let document = sp_model::pro_example::titled_song_showing("Harbour Lights,", &[]);
        std::fs::write(dir.join("Hymns").join("12 - Harbour Lights.pro"), &document).unwrap();
        std::fs::write(dir.join("Hymns").join("notes.txt"), "not a song document").unwrap();
        let found = read_folder(&dir, TidyOptions::default());
        assert_eq!(found.documents.len(), 1, "only song documents are read");
        assert_eq!(
            (found.documents[0].file.as_str(), found.documents[0].title.as_str()),
            ("12 - Harbour Lights.pro", "12 - Harbour Lights")
        );
        let old = sp_model::read_pro_document(&document, "").unwrap().song;
        assert_eq!(found.before.get(&song_key(&old)), Some(&vec![0]), "as imported before: {}", old.title);
        let mut now = sp_model::tidy_song(&old, TidyOptions::default()).song;
        now.title = "12 - Harbour Lights".to_owned();
        assert!(found.after.contains(&song_key(&now)), "as an import makes it now");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
