//! A Stream Deck plugged straight into this computer: its keys show and run the show, with no
//! other program and no network between (Linux; the reports are `sp-streamdeck`'s).
//!
//! - **Who does what.** A thread looks every two seconds for decks plugged in or taken away
//!   ([`watch`]) and tells the main thread only when that changed. Each deck then has a thread
//!   that waits for its keys ([`read`]) and one that sends it pictures ([`paint`]). The main
//!   thread decides what each key shows and carries its commands out.
//! - **A press** comes to the main thread as an event and is carried out there at once, through
//!   the handler `sp` and the remote pages use (`run_control`), with the Buttons role unless
//!   `deck.json` says otherwise: the least a paired panel may do. How long it took from the
//!   report being read is in the log, and in `deck list`.
//! - **What the keys show** is worked out again when something has happened, at most once every
//!   [`REFRESH`]. Only a key whose face changed is sent ([`face::Face`]), and a face drawn once
//!   for a deck is kept by its painter thread, so a prop going on and off draws nothing again.
//!   A face is drawn by the app's own painter, as a thumbnail is; reading it back from the GPU,
//!   making the JPEG and writing it to the deck are done on the deck's painter thread.
//!   What a deck has of each face, and when one that didn't come is drawn again, is [`faces`]'s to say.
//! - **The commands** (`deck list|page|set|clear|brightness|on|off`) are
//!   [`crate::App::deck_command`], from `sp`, a page (as its role allows) and Settings ›
//!   Integrations › Stream Deck; a key of a deck may only turn its own deck's page.
//! - **A deck plugged in is used at once on a Room box only** (`--screens-only`). On any other
//!   computer it is left alone until someone switches it on (`deck on`, Settings), as another
//!   program may run it. One another program has open is never opened over it: Settings and
//!   `deck list` name the program, and the deck is taken once it closes.
//! - **A deck switched off** (`deck off SERIAL`, kept in `deck.json`) is left alone: listed, and
//!   never opened, painted or read, because another program (Companion) may own it. Switched off
//!   while open, its painter ends at once and its file is closed; the thread waiting for its
//!   keys ends at the deck's next report, which is not carried out.
//!
//! A test copy (`SOFTPRESENTER_DATA`) and a quiet run open no real deck unless
//! `SOFTPRESENTER_STREAMDECK_ALLOW` is set in the test copy; `SOFTPRESENTER_PRETEND_STREAMDECK`
//! gives a test copy a made-up XL whose key pictures are files in a folder.

mod face;
mod faces;
pub(crate) mod layout;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::host::{Host, LoopWaker};

use crate::commands::codes::Code;
use crate::control::Reply;
use crate::i18n::tf;
use crate::remote::policy;
use crate::thumbs::small::Try;
use crate::thumbs::{Alone, Who};
use crate::{App, AppEvent, By, applog, testing_aids};
use face::Face;
use layout::{Facts, Feedback, Key, Layout, Page};

/// How often the decks plugged in are looked for.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// The keys are brought up to date at most this often.
const REFRESH: Duration = Duration::from_millis(16);
/// How long a face's picture is waited for once it is drawn: graphics that work in software take seconds
/// for one. (Only the deck's own thread waits.)
const DRAWN_WITHIN: Duration = Duration::from_secs(10);
/// The most faces drawn in one go, so the window never waits long for a deck just plugged in.
const DRAW_AT_ONCE: usize = 8;
/// How soon the rest are drawn.
const AGAIN: Duration = Duration::from_millis(16);
/// Who the log and the history say did it.
const FROM: &str = "Stream Deck";

const USAGE: &str = "deck list | deck page next|previous|NUMBER|NAME | deck set PAGE KEY LABEL… | deck clear [PAGE KEY] | deck brightness PERCENT | deck on|off [SERIAL]";

/// The device files another program has open, each with that program's name.
type Held = Vec<(PathBuf, String)>;

fn held(found: &[sp_streamdeck::Found]) -> Held {
    found.iter().filter_map(|one| Some((one.path.clone(), sp_streamdeck::held_by(&one.path)?))).collect()
}

/// What the decks' threads tell the main thread.
pub(crate) enum Event {
    /// The decks plugged in are now these, and these of them another program has open.
    Plugged(Vec<sp_streamdeck::Found>, Held),
    /// A key went down or came up; `read` is when its report was read.
    Key { deck: u32, key: usize, down: bool, read: Instant },
    /// What a deck's painter thread says ([`Said`]).
    Made { deck: u32, said: Said },
    /// A deck stopped answering (unplugged).
    Gone { deck: u32 },
}

/// What a painter thread says of a face it was to show on a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    /// Its picture was made of this drawing, or couldn't be.
    Drawing { key: usize, face: u64, drawing: u64, made: bool },
    /// It has no picture of the face: the key still has the one from before.
    NotThere { key: usize, face: u64 },
}

/// Where a deck's pictures go: the deck, or for a made-up one a folder.
enum Link {
    Usb(sp_streamdeck::Deck),
    Folder(PathBuf),
}

impl Link {
    fn set_key(&mut self, key: usize, jpeg: &[u8]) -> std::io::Result<()> {
        match self {
            Link::Usb(deck) => deck.set_key(key, jpeg),
            Link::Folder(folder) => std::fs::write(folder.join(format!("key-{key:02}.jpg")), jpeg),
        }
    }

    fn set_brightness(&mut self, percent: u8) -> std::io::Result<()> {
        match self {
            Link::Usb(deck) => deck.set_brightness(percent),
            Link::Folder(folder) => std::fs::write(folder.join("brightness"), percent.to_string()),
        }
    }
}

/// A face just drawn, still on the GPU.
struct Drawn {
    /// Which drawing it is ([`faces::Faces::in_hand`]).
    drawing: u64,
    /// Reads it back as the key's JPEG, waiting for the graphics.
    read: Box<dyn FnOnce() -> Option<Vec<u8>> + Send>,
}

/// What a deck's painter thread is asked.
enum Paint {
    /// Show this face on this key; `drawn` when the thread hasn't been given the face before.
    Key {
        key: usize,
        face: u64,
        drawn: Option<Drawn>,
    },
    Brightness(u8),
}

/// A deck plugged in.
struct Plugged {
    id: u32,
    path: PathBuf,
    name: String,
    serial: String,
    model: &'static sp_streamdeck::Model,
    /// The page it shows, from 0.
    page: usize,
    /// The face each key was last sent.
    shown: Vec<Option<u64>>,
    /// The faces it was to show so far.
    faces: faces::Faces,
    brightness: Option<u8>,
    to_painter: Sender<Paint>,
    /// Set as the deck is let go, so the thread waiting for its keys ends.
    let_go: Arc<AtomicBool>,
}

impl Drop for Plugged {
    fn drop(&mut self) {
        self.let_go.store(true, Ordering::Release);
    }
}

/// Whether decks are looked for on this computer, for Settings to say why none is listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Looking {
    /// Yes (or a made-up one stands in).
    Yes,
    /// Not on this system: a deck is spoken to on Linux only.
    #[default]
    NotOnThisSystem,
    /// A test copy or a quiet run, which leaves the church's deck alone.
    TestCopy,
}

/// The decks plugged in, and what their keys show and do.
#[derive(Default)]
pub(crate) struct StreamDecks {
    started: bool,
    layout: Layout,
    /// Every deck found plugged in, those left alone (switched off) too.
    found: Vec<sp_streamdeck::Found>,
    /// The made-up deck's folder, in a test copy given one.
    pretend: Option<PathBuf>,
    looking: Looking,
    decks: Vec<Plugged>,
    /// Device files that couldn't be opened, said once each, and why.
    refused: Vec<(PathBuf, crate::studio_cards::NotOpened)>,
    /// Decks to be used that another program has open, and the same for the thread that looks for
    /// decks: it tells when one is let go.
    held: Held,
    waits: Arc<Mutex<Held>>,
    /// A deck nobody switched on or off is used: on a Room box, and a test copy's made-up one.
    taken: bool,
    next_id: u32,
    /// Set to have the thread that looks for decks say what it finds at its next look, changed
    /// or not: a deck that stopped answering may be there still, or again.
    look_again: Arc<AtomicBool>,
    brought_up_to_date: Option<Instant>,
    /// The last key pressed (from 1), how long after its report was read the main thread took it
    /// up, and how long its commands then took.
    last_press: Option<(usize, Duration, Duration)>,
}

fn layout_file() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|folder| folder.join("deck.json"))
}

/// The layout as last saved. A file that is there and can't be read is kept beside itself, so
/// the next save doesn't go over what a person wrote, and the pages are the built ones.
fn load(path: &Path) -> Layout {
    let Ok(text) = std::fs::read_to_string(path) else { return Layout::default() };
    match serde_json::from_str(&text) {
        Ok(layout) => layout,
        Err(error) => {
            let aside = path.with_file_name("deck (could not be read).json");
            let kept = std::fs::rename(path, &aside).is_ok();
            applog::problem(
                "streamdeck",
                &format!("deck.json could not be read ({error}); {}", if kept { "kept aside" } else { "left there" }),
            );
            Layout::default()
        }
    }
}

/// Whether the main thread is told what was found: when the decks plugged in changed, or when it
/// asked (`again`: a deck it held stopped answering). A deck pulled out and put back between two
/// looks is found the same as before, at the same device file, and only the asking has it opened
/// again.
fn tells(before: &[sp_streamdeck::Found], found: &[sp_streamdeck::Found], again: bool) -> bool {
    again || before != found
}

/// Looks for decks until the app ends, telling the main thread when those plugged in change, or
/// when it asked to be told again; and while decks wait for other programs (`waits`), when one of
/// those lets go of its deck.
fn watch(proxy: LoopWaker, again: Arc<AtomicBool>, waits: Arc<Mutex<Held>>) {
    let mut before = Vec::new();
    loop {
        let found = crate::main_pool::pass(sp_streamdeck::find);
        let tell = tells(&before, &found, again.swap(false, Ordering::AcqRel));
        let waiting = waits.lock().map(|waits| waits.clone()).unwrap_or_default();
        if tell || !waiting.is_empty() {
            let held = held(&found);
            if tell || waiting.iter().any(|one| !held.contains(one)) {
                if proxy.send_event(AppEvent::StreamDeck(Event::Plugged(found.clone(), held))).is_err() {
                    return;
                }
                before = found;
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Waits for a deck's keys until it is gone.
fn read(mut deck: sp_streamdeck::Deck, id: u32, proxy: LoopWaker, let_go: Arc<AtomicBool>) {
    let mut before = Vec::new();
    loop {
        let read = deck.read_keys();
        // Let go meanwhile (switched off, or unplugged): the report is another program's now.
        if let_go.load(Ordering::Acquire) {
            return;
        }
        let event = match read {
            Ok(Some(now)) => {
                let read = Instant::now();
                let changed = sp_streamdeck::changes(&before, &now);
                before = now;
                let mut sent = true;
                for change in changed {
                    let key = Event::Key { deck: id, key: change.key, down: change.down, read };
                    sent &= proxy.send_event(AppEvent::StreamDeck(key)).is_ok();
                }
                if sent {
                    continue;
                }
                return;
            }
            Ok(None) => continue,
            Err(_) => Event::Gone { deck: id },
        };
        let _ = proxy.send_event(AppEvent::StreamDeck(event));
        return;
    }
}

/// A made-up deck's keys: a file `press` in its folder, holding a key's number from 1, is that
/// key pressed and let go.
fn read_pretend(folder: PathBuf, id: u32, proxy: LoopWaker, let_go: Arc<AtomicBool>) {
    let press = folder.join("press");
    loop {
        std::thread::sleep(Duration::from_millis(20));
        if let_go.load(Ordering::Acquire) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&press) else { continue };
        let _ = std::fs::remove_file(&press);
        let Some(key) = text.trim().parse::<usize>().ok().and_then(|key| key.checked_sub(1)) else { continue };
        let read = Instant::now();
        for down in [true, false] {
            if proxy.send_event(AppEvent::StreamDeck(Event::Key { deck: id, key, down, read })).is_err() {
                return;
            }
        }
    }
}

/// Sends a deck what it is asked to show until the deck is gone or the app lets it go. A face
/// comes drawn once; its JPEG is kept until another is made, so showing it again is only the writing.
/// `said` hears of each drawing whether its picture was made (the graphics card may be busy, or reset), and
/// of each key left as it was: it does the new face's action already, so the face is to be drawn again.
fn paint(mut link: Link, asked: Receiver<Paint>, said: impl Fn(Said), gone: impl Fn()) {
    let mut pictures: HashMap<u64, Vec<u8>> = HashMap::new();
    for paint in asked {
        // (A picture is read back from the graphics card: `main_pool`.)
        let written = crate::main_pool::pass(|| match paint {
            Paint::Brightness(percent) => link.set_brightness(percent),
            Paint::Key { key, face, drawn } => {
                if let Some(Drawn { drawing, read }) = drawn {
                    let jpeg = read();
                    said(Said::Drawing { key, face, drawing, made: jpeg.is_some() });
                    // (One it has from before is better than another face: it says what the key does.)
                    pictures.extend(jpeg.map(|jpeg| (face, jpeg)));
                }
                match pictures.get(&face) {
                    Some(jpeg) => link.set_key(key, jpeg),
                    None => {
                        said(Said::NotThere { key, face });
                        Ok(())
                    }
                }
            }
        });
        if written.is_err() {
            gone();
            return;
        }
    }
}

impl Plugged {
    fn new(
        id: u32,
        found: &sp_streamdeck::Found,
        model: &'static sp_streamdeck::Model,
        to_painter: Sender<Paint>,
        let_go: Arc<AtomicBool>,
    ) -> Plugged {
        Plugged {
            id,
            path: found.path.clone(),
            name: found.name.clone(),
            serial: found.serial.clone(),
            model,
            page: 0,
            shown: vec![None; model.keys],
            faces: faces::Faces::default(),
            brightness: None,
            to_painter,
            let_go,
        }
    }

    /// What the painter says of a face. A key without its picture is taken for not shown yet, so that it is
    /// given the face once that is there; not if it was sent another since.
    fn painter_says(&mut self, said: Said, now: Instant) {
        match said {
            Said::Drawing { key, face, drawing, made } => {
                let went = self.faces.made(face, drawing, made, now);
                if went.news {
                    applog::problem("streamdeck", &format!("key {}: its picture couldn't be made yet", key + 1));
                }
                if went.anew {
                    self.show_anew(&[face]);
                }
            }
            Said::NotThere { key, face } => {
                if let Some(shown) = self.shown.get_mut(key) {
                    shown.take_if(|shown| *shown == face);
                }
            }
        }
    }

    /// A file has been read: the keys showing a face without it are to show it anew.
    fn file_read(&mut self, file: &str, now: Instant) {
        let faces = self.faces.file_read(file, now);
        self.show_anew(&faces);
    }

    /// The keys that show one of these faces are to be given it anew.
    fn show_anew(&mut self, faces: &[u64]) {
        for shown in &mut self.shown {
            if shown.is_some_and(|face| faces.contains(&face)) {
                *shown = None;
            }
        }
    }
}

impl StreamDecks {
    /// The graphics have been set up anew: what couldn't be drawn may be now.
    pub(crate) fn graphics_anew(&mut self) {
        for deck in &mut self.decks {
            let words_alone = deck.faces.graphics_anew(Instant::now());
            deck.show_anew(&words_alone);
        }
    }

    /// The pages a deck with this many keys shows: the church's own, or those built from the show.
    fn pages(&self, facts: &Facts, columns: usize, rows: usize) -> Cow<'_, [Page]> {
        if self.layout.automatic {
            Cow::Owned(layout::from_show(facts, columns, rows))
        } else {
            Cow::Borrowed(&self.layout.pages)
        }
    }

    /// The keys in a row and the rows the pages are built for when they become the church's own:
    /// the first deck plugged in, or an XL.
    fn grid(&self) -> (usize, usize) {
        let found = || self.found.iter().find_map(|found| sp_streamdeck::model(found.product));
        self.decks.first().map(|deck| deck.model).or_else(found).map_or((8, 4), |model| (model.columns, model.rows))
    }

    /// Whether a key is lit by the playlist's item on screen, which is worked out only then.
    fn wants_item(&self) -> bool {
        let lit_by_item = |key: &Key| matches!(key.feedback, Feedback::Item { .. });
        !self.layout.automatic && self.layout.pages.iter().any(|page| page.keys.iter().any(lit_by_item))
    }

    /// What a press of this key runs now, with the role it runs with.
    fn pressed(&self, deck: u32, key: usize, facts: &Facts) -> Option<Vec<Vec<String>>> {
        let deck = self.decks.iter().find(|plugged| plugged.id == deck)?;
        let pages = self.pages(facts, deck.model.columns, deck.model.rows);
        let key = pages.get(deck.page)?.key(key)?;
        let on = facts.on(&key.feedback) && !key.when_on.is_empty();
        Some(if on { key.when_on.clone() } else { key.action.clone() })
    }

    /// `deck …`, from `sp` (`by_key` none) or from a key of a deck, which may only turn its own
    /// deck's page. Says with the reply whether the layout changed and is to be saved.
    fn command(&mut self, by_key: Option<u32>, args: &[String], facts: &Facts) -> Result<(Reply, bool), String> {
        let word = args.get(1).map(|word| word.to_lowercase());
        let rest = args.get(2..).unwrap_or_default();
        if by_key.is_some() && word.as_deref() != Some("page") {
            return Err("A key may turn the deck's page; the deck's other commands are sp's.".to_owned());
        }
        match word.as_deref() {
            None | Some("list") => Ok((self.list(facts), false)),
            Some("page") => self.turn_page(by_key, rest, facts).map(|reply| (reply, false)),
            Some("set") => self.set(rest, facts).map(|reply| (reply, true)),
            Some("clear") => self.clear(rest, facts).map(|reply| (reply, true)),
            Some("brightness") => self.set_brightness(rest).map(|reply| (reply, true)),
            Some(word @ ("on" | "off")) => self.switch(word == "on", rest).map(|reply| (reply, true)),
            Some(_) => Err(USAGE.to_owned()),
        }
    }

    /// The reply of `deck on` (the one with the deck's `serial` and `on` true) for a deck another
    /// program has: it names that program.
    fn says_who_has_it(&self, reply: &mut Reply) {
        if reply.data["on"] == true
            && let Some(serial) = reply.data["serial"].as_str().map(str::to_owned)
            && let Some(found) = self.found.iter().find(|found| found.serial == serial)
            && let Some(program) = self.holder(found)
        {
            reply.text = format!(
                "{} ({serial}) is on, but {program} is using it: SoftPresenter takes it once {program} closes.",
                model_name(found)
            );
            reply.put("used_by", serde_json::json!(program));
        }
    }

    /// The other program that has a deck SoftPresenter is to use.
    fn holder(&self, found: &sp_streamdeck::Found) -> Option<&str> {
        self.held.iter().find(|(path, _)| *path == found.path).map(|(_, program)| program.as_str())
    }

    /// `deck list`: the decks plugged in, and every page's keys.
    fn list(&self, facts: &Facts) -> Reply {
        let (columns, rows) = self.grid();
        let pages = self.pages(facts, columns, rows);
        let left_alone: Vec<&sp_streamdeck::Found> =
            self.found.iter().filter(|found| !self.layout.uses(&found.serial, self.taken)).collect();
        let mut lines: Vec<String> = self
            .decks
            .iter()
            .map(|deck| {
                let count = self.pages(facts, deck.model.columns, deck.model.rows).len();
                format!("{} ({}): page {} of {count}", deck.model.name, deck.serial, deck.page + 1)
            })
            .collect();
        lines.extend(left_alone.iter().map(|found| {
            format!(
                "{} ({}): off, left alone for another program (deck on {})",
                model_name(found),
                found.serial,
                found.serial
            )
        }));
        lines.extend(self.found.iter().filter_map(|found| {
            let program = self.holder(found)?;
            Some(format!("{} ({}): {program} is using it", model_name(found), found.serial))
        }));
        if lines.is_empty() {
            lines.push("No Stream Deck is plugged in.".to_owned());
        }
        lines.push(format!(
            "{} Brightness {}. Keys act with the {} role.",
            if self.layout.automatic { "The keys are built from the show." } else { "The keys are this church's own." },
            self.layout.brightness,
            self.layout.role.word()
        ));
        let said =
            |commands: &[Vec<String>]| commands.iter().map(|words| words.join(" ")).collect::<Vec<_>>().join("; ");
        for (at, page) in pages.iter().enumerate() {
            lines.push(match page.name.as_str() {
                "" => format!("Page {}", at + 1),
                name => format!("Page {} ({name})", at + 1),
            });
            let mut keys: Vec<&Key> = page.keys.iter().collect();
            keys.sort_by_key(|key| key.at);
            for key in keys {
                let mut line = format!("{:>5}. {}: {}", key.at + 1, key.label, said(&key.action));
                if !key.when_on.is_empty() {
                    line.push_str(&format!("; while on: {}", said(&key.when_on)));
                }
                if !key.feedback.is_none() {
                    line.push_str(&format!(" ({})", key.feedback.words()));
                }
                lines.push(line);
            }
        }
        if let Some((key, waited, took)) = self.last_press {
            lines.push(format!(
                "Last press: key {key}, taken up {} µs after it was read; its commands took {} µs.",
                waited.as_micros(),
                took.as_micros()
            ));
        }
        let mut decks: Vec<serde_json::Value> = self
            .decks
            .iter()
            .map(|deck| {
                serde_json::json!({
                    "name": deck.name, "model": deck.model.name, "serial": deck.serial, "on": true,
                    "keys": deck.model.keys, "columns": deck.model.columns, "rows": deck.model.rows,
                    "page": deck.page + 1,
                })
            })
            .collect();
        decks.extend(left_alone.iter().map(|found| {
            serde_json::json!({ "name": found.name, "model": model_name(found), "serial": found.serial, "on": false })
        }));
        decks.extend(self.found.iter().filter_map(|found| {
            let program = self.holder(found)?;
            Some(serde_json::json!({
                "name": found.name, "model": model_name(found), "serial": found.serial, "on": true, "used_by": program,
            }))
        }));
        let data = serde_json::json!({
            "decks": decks,
            "automatic": self.layout.automatic,
            "brightness": self.layout.brightness,
            "role": self.layout.role.word(),
            "off": self.layout.off,
            "pages": &*pages,
            "last_press": self.last_press.map(|(key, waited, took)| serde_json::json!({
                "key": key, "taken_up_microseconds": waited.as_micros() as u64, "commands_microseconds": took.as_micros() as u64,
            })),
        });
        Reply::with(lines.join("\n"), data)
    }

    /// `deck page next|previous|NUMBER|NAME`: every deck's page, or from a key that deck's.
    fn turn_page(&mut self, only: Option<u32>, words: &[String], facts: &Facts) -> Result<Reply, String> {
        let wanted = words.join(" ");
        if wanted.is_empty() {
            return Err("deck page next|previous|NUMBER|NAME".to_owned());
        }
        if self.decks.is_empty() {
            return Err("No Stream Deck is plugged in.".to_owned());
        }
        let mut turned = Vec::new();
        for at in 0..self.decks.len() {
            let deck = &self.decks[at];
            if only.is_some_and(|only| only != deck.id) {
                continue;
            }
            let pages = self.pages(facts, deck.model.columns, deck.model.rows);
            let count = pages.len().max(1);
            let page = match wanted.to_lowercase().as_str() {
                "next" => (deck.page + 1) % count,
                "previous" | "prev" | "back" => (deck.page + count - 1) % count,
                other => match other.parse::<usize>() {
                    Ok(number) if (1..=count).contains(&number) => number - 1,
                    Ok(_) => {
                        return Err(format!(
                            "There {} {count}.",
                            if count == 1 { "is one page:" } else { "are pages 1 to" }
                        ));
                    }
                    Err(_) => pages
                        .iter()
                        .position(|page| page.name.eq_ignore_ascii_case(other))
                        .ok_or_else(|| format!("No page called \u{201c}{wanted}\u{201d}."))?,
                },
            };
            drop(pages);
            self.decks[at].page = page;
            turned.push(page + 1);
        }
        match turned.first() {
            Some(page) => Ok(Reply::with(format!("Page {page}."), serde_json::json!({"page": page}))),
            None => Err("That deck is gone.".to_owned()),
        }
    }

    /// The page and key `deck set` and `deck clear` name (both from 1) among `pages` pages, each
    /// from 0.
    fn place(&self, words: &[String], pages: usize) -> Result<(usize, usize), String> {
        let number = |at: usize| words.get(at).and_then(|word| word.parse::<usize>().ok()).filter(|n| *n > 0);
        let (Some(page), Some(key)) = (number(0), number(1)) else {
            return Err(format!("Give the page and the key, each as a number from 1. {USAGE}"));
        };
        if page > pages {
            return Err(format!("There is no page {page}: the last is page {}.", pages.max(1)));
        }
        let (columns, rows) = self.grid();
        if key > columns * rows {
            return Err(format!("The deck has keys 1 to {}.", columns * rows));
        }
        Ok((page - 1, key - 1))
    }

    /// `deck set PAGE KEY LABEL… [--color …] [--picture …] [--on …] [--do …] [--when-on …]`.
    fn set(&mut self, words: &[String], facts: &Facts) -> Result<Reply, String> {
        // Worked out beside the layout, which changes only once every word has been understood.
        let (columns, rows) = self.grid();
        let mut pages = self.pages(facts, columns, rows).into_owned();
        // A page one past the last is a new page.
        let (page, at) = self.place(words, pages.len() + 1)?;
        let key = layout::key_from_words(at, &words[2..])?;
        if page == pages.len() {
            pages.push(Page::default());
        }
        let keys = &mut pages[page].keys;
        keys.retain(|have| have.at != key.at);
        let label = if key.label.is_empty() { "set" } else { key.label.as_str() };
        let said = format!("Page {}, key {}: {label}.", page + 1, at + 1);
        keys.push(key);
        keys.sort_by_key(|key| key.at);
        self.layout.pages = pages;
        self.layout.automatic = false;
        Ok(Reply::done(said))
    }

    /// `deck clear`: the pages built from the show again. `deck clear PAGE KEY`: that key empty.
    fn clear(&mut self, words: &[String], facts: &Facts) -> Result<Reply, String> {
        if words.is_empty() {
            self.layout.automatic = true;
            self.layout.pages.clear();
            return Ok(Reply::done("The keys are built from the show again."));
        }
        let (columns, rows) = self.grid();
        let mut pages = self.pages(facts, columns, rows).into_owned();
        let (page, key) = self.place(words, pages.len())?;
        pages[page].keys.retain(|have| have.at != key);
        self.layout.pages = pages;
        self.layout.automatic = false;
        Ok(Reply::done(format!("Page {}, key {} is empty.", page + 1, key + 1)))
    }

    /// `deck brightness PERCENT`.
    fn set_brightness(&mut self, words: &[String]) -> Result<Reply, String> {
        let percent = words
            .first()
            .and_then(|word| word.trim_end_matches('%').parse::<u8>().ok())
            .filter(|percent| *percent <= 100)
            .ok_or("deck brightness PERCENT, from 0 to 100")?;
        self.layout.brightness = percent;
        Ok(Reply::done(format!("Brightness {percent}.")))
    }

    /// `deck on|off [SERIAL]`: whether SoftPresenter uses a deck or leaves it alone, kept. The
    /// serial may be left out while one deck is plugged in. Off lets the deck go at once; on is
    /// opened by [`App::deck_command`], which has the threads to give it.
    fn switch(&mut self, on: bool, words: &[String]) -> Result<Reply, String> {
        let serial = match words {
            [] => match self.found.as_slice() {
                [one] => one.serial.clone(),
                [] => return Err("No Stream Deck is plugged in. deck on|off SERIAL".to_owned()),
                several => {
                    let serials: Vec<&str> = several.iter().map(|found| found.serial.as_str()).collect();
                    return Err(format!("Which deck? deck on|off SERIAL: {}.", serials.join(", ")));
                }
            },
            [serial] => serial.clone(),
            _ => return Err("deck on|off [SERIAL]".to_owned()),
        };
        let plugged = self.found.iter().find(|found| found.serial.eq_ignore_ascii_case(&serial));
        // A deck's own spelling of its serial is the one kept. One not plugged in can be switched
        // back on (its entry taken away), and not off: a mistyped serial would be kept for ever.
        let known = self.layout.is_off(&serial) || self.layout.on.iter().any(|on| on.eq_ignore_ascii_case(&serial));
        let (serial, name) = match plugged {
            Some(found) => (found.serial.clone(), model_name(found).to_owned()),
            None if on && known => (serial, "Stream Deck".to_owned()),
            None => return Err(format!("No Stream Deck with the serial number {serial} is plugged in.")),
        };
        let plugged = plugged.map(|found| found.path.clone());
        self.layout.off.retain(|off| !off.eq_ignore_ascii_case(&serial));
        self.layout.on.retain(|on| !on.eq_ignore_ascii_case(&serial));
        if on {
            self.layout.on.push(serial.clone());
            self.layout.on.sort();
            // One that couldn't be opened is tried again.
            self.refused.retain(|(path, _)| plugged.as_ref() != Some(path));
            return Ok(Reply::with(
                format!("{name} ({serial}) is on: SoftPresenter shows its keys and runs them."),
                serde_json::json!({ "serial": serial, "on": true }),
            ));
        }
        self.layout.off.push(serial.clone());
        self.layout.off.sort();
        // Its painter ends as its sender goes, and its file is closed with it.
        self.decks.retain(|deck| !deck.serial.eq_ignore_ascii_case(&serial));
        self.held.retain(|(path, _)| plugged.as_ref() != Some(path));
        Ok(Reply::with(
            format!("{name} ({serial}) is off: SoftPresenter leaves it alone, for another program to use."),
            serde_json::json!({ "serial": serial, "on": false }),
        ))
    }

    /// The decks, the keys and their settings as Settings › Integrations › Stream Deck shows them.
    pub(crate) fn view(&self, facts: &Facts) -> crate::studio_cards::DeckView {
        use crate::studio_cards::{DeckKey, DeckPage, DeckRow, DeckView};
        let (columns, rows) = self.grid();
        let pages = self.pages(facts, columns, rows);
        let decks = self
            .found
            .iter()
            .map(|found| {
                let open = self.decks.iter().find(|deck| deck.path == found.path);
                DeckRow {
                    model: model_name(found).to_owned(),
                    serial: found.serial.clone(),
                    on: self.layout.uses(&found.serial, self.taken),
                    page: open.map(|deck| {
                        (deck.page + 1, self.pages(facts, deck.model.columns, deck.model.rows).len().max(1))
                    }),
                    not_opened: self
                        .refused
                        .iter()
                        .find(|(path, _)| open.is_none() && *path == found.path)
                        .map(|(_, why)| *why),
                    used_by: self.holder(found).map(str::to_owned),
                }
            })
            .collect();
        DeckView {
            looking: self.looking,
            decks,
            automatic: self.layout.automatic,
            brightness: self.layout.brightness,
            columns,
            rows,
            pages: pages
                .iter()
                .map(|page| DeckPage {
                    name: page.name.clone(),
                    keys: page
                        .keys
                        .iter()
                        .map(|key| DeckKey {
                            at: key.at,
                            label: key.label.clone(),
                            color: layout::color_of(&key.color),
                            on: facts.on(&key.feedback),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// A deck found, by its model's name (what it calls itself, for a model not spoken to).
fn model_name(found: &sp_streamdeck::Found) -> &str {
    sp_streamdeck::model(found.product).map_or(found.name.as_str(), |model| model.name)
}

impl App {
    /// What of the show the keys are built from and lit by, now.
    pub(crate) fn streamdeck_facts(&self) -> Facts {
        let Some(state) = self.running.as_ref().map(|running| &running.home_state) else { return Facts::default() };
        Facts {
            props: state.props.iter().map(|prop| prop.name.clone()).collect(),
            props_on: state.props_live.iter().map(|(prop, _)| prop.name.clone()).collect(),
            macros: state.macros.iter().map(|m| (m.name.clone(), layout::color_words(m.color))).collect(),
            item: if self.streamdeck.wants_item() {
                self.showing().and_then(|showing| showing.item).map(|at| at + 1)
            } else {
                None
            },
        }
    }

    /// `deck list|page|set|clear|brightness`: the words after `deck` are `args[1..]`, as every
    /// command's are. From a key (`by_key`, its deck) only `page` is carried out.
    pub(crate) fn deck_command(&mut self, by_key: Option<u32>, args: &[String]) -> Result<Reply, String> {
        self.start_streamdeck();
        let facts = self.streamdeck_facts();
        let (reply, changed) = self.streamdeck.command(by_key, args, &facts)?;
        if changed {
            self.save_streamdeck();
            // A deck switched on is opened now, not at the next look.
            let found = self.streamdeck.found.clone();
            let waits = |one: &&sp_streamdeck::Found| !self.streamdeck.decks.iter().any(|deck| deck.path == one.path);
            let shut: Vec<_> = found.iter().filter(waits).cloned().collect();
            let held = held(&shut);
            self.streamdeck_plugged(&found, held);
        }
        // Switched on while another program has it: said now, as it stays dark.
        let mut reply = reply;
        self.streamdeck.says_who_has_it(&mut reply);
        // Shown on the keys now, not at the next refresh.
        self.streamdeck.brought_up_to_date = None;
        Ok(reply)
    }

    /// Hands `deck.json` to the library's writer, which writes it whole: under another name,
    /// flushed, then renamed into place.
    fn save_streamdeck(&mut self) {
        let Some(path) = layout_file() else { return };
        let bytes = serde_json::to_vec_pretty(&self.streamdeck.layout).unwrap_or_default();
        self.writer.then(vec![path.clone()], move || {
            let written = (|| {
                if let Some(folder) = path.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                let temporary = path.with_file_name(format!(".deck.json.{}.part", std::process::id()));
                crate::whole_file::replace(&path, &temporary, &bytes)
            })();
            written.map_err(|error: std::io::Error| {
                tf(
                    "streamdeck.not_saved",
                    "The Stream Deck's keys could not be saved: {error}",
                    &[("error", &crate::notices::write_problem(&error))],
                )
            })
        });
    }

    /// Reads `deck.json` and starts looking for decks, once.
    fn start_streamdeck(&mut self) {
        if std::mem::replace(&mut self.streamdeck.started, true) {
            return;
        }
        if let Some(path) = layout_file() {
            self.streamdeck.layout = load(&path);
        }
        let Some(proxy) = self.waker.clone() else { return };
        if let Some(folder) = testing_aids::var_os("SOFTPRESENTER_PRETEND_STREAMDECK").map(PathBuf::from) {
            if std::fs::create_dir_all(&folder).is_ok() {
                let found = sp_streamdeck::Found {
                    path: folder.clone(),
                    product: 0x008f,
                    name: "A made-up Stream Deck XL".to_owned(),
                    serial: "PRETEND".to_owned(),
                };
                self.streamdeck.pretend = Some(folder);
                self.streamdeck.looking = Looking::Yes;
                self.streamdeck.taken = true;
                self.streamdeck_plugged(&[found], Vec::new());
            }
            return;
        }
        // A test copy and a quiet run leave the church's real deck alone unless told otherwise.
        let quiet = std::env::var_os("SOFTPRESENTER_QUIET").is_some_and(|set| !set.is_empty());
        let test = testing_aids::test_copy() || quiet;
        if !cfg!(target_os = "linux") {
            return;
        }
        if test && !testing_aids::set("SOFTPRESENTER_STREAMDECK_ALLOW") {
            self.streamdeck.looking = Looking::TestCopy;
            return;
        }
        self.streamdeck.looking = Looking::Yes;
        self.streamdeck.taken = crate::screens_only::on();
        let again = Arc::clone(&self.streamdeck.look_again);
        let waits = Arc::clone(&self.streamdeck.waits);
        let started =
            std::thread::Builder::new().name("streamdeck-watch".to_owned()).spawn(move || watch(proxy, again, waits));
        if let Err(error) = started {
            applog::problem("streamdeck", &format!("Could not start looking for Stream Decks: {error}"));
        }
    }

    /// Opens the made-up XL of a test copy: its key pictures are written into `folder`, and a file
    /// `press` put there presses a key.
    fn open_pretend_streamdeck(
        id: u32,
        found: &sp_streamdeck::Found,
        folder: PathBuf,
        proxy: LoopWaker,
    ) -> std::io::Result<Plugged> {
        let model = sp_streamdeck::model(found.product).ok_or_else(|| std::io::Error::other("no such model"))?;
        let (to_painter, asked) = channel();
        let let_go = Arc::new(AtomicBool::new(false));
        let (keys, stop) = (folder.clone(), Arc::clone(&let_go));
        let again = proxy.clone();
        let said = move |said| {
            let _ = again.send_event(AppEvent::StreamDeck(Event::Made { deck: id, said }));
        };
        std::thread::Builder::new()
            .name("streamdeck-paint".to_owned())
            .spawn(move || paint(Link::Folder(folder), asked, said, || {}))?;
        std::thread::Builder::new()
            .name("streamdeck-keys".to_owned())
            .spawn(move || read_pretend(keys, id, proxy, stop))?;
        Ok(Plugged::new(id, found, model, to_painter, let_go))
    }

    /// Something a deck's thread told the main thread.
    pub(crate) fn streamdeck_event(&mut self, el: &dyn Host, event: Event) {
        match event {
            Event::Plugged(found, held) => self.streamdeck_plugged(&found, held),
            Event::Gone { deck } => {
                let before = self.streamdeck.decks.len();
                self.streamdeck.decks.retain(|plugged| plugged.id != deck);
                if self.streamdeck.decks.len() != before {
                    applog::event("streamdeck", "a deck stopped answering: let go");
                    // If it is there still, or again (pulled out and put straight back), the
                    // next look opens it anew.
                    self.streamdeck.look_again.store(true, Ordering::Release);
                }
            }
            Event::Made { deck, said } => {
                if let Some(plugged) = self.streamdeck.decks.iter_mut().find(|plugged| plugged.id == deck) {
                    plugged.painter_says(said, Instant::now());
                }
            }
            Event::Key { deck, key, down: true, read } => self.streamdeck_press(el, deck, key, read),
            Event::Key { down: false, .. } => {}
        }
    }

    /// Lets go of the decks taken away and opens those newly plugged in that are to be used, but
    /// for those another program has (`held`): these wait until it lets go.
    fn streamdeck_plugged(&mut self, found: &[sp_streamdeck::Found], held: Held) {
        let there = |path: &Path| found.iter().any(|one| one.path == path);
        self.streamdeck.decks.retain(|deck| {
            let stays = there(&deck.path);
            if !stays {
                applog::event("streamdeck", &format!("{} ({}) was unplugged", deck.model.name, deck.serial));
            }
            stays
        });
        self.streamdeck.refused.retain(|(path, _)| there(path));
        self.streamdeck.found = found.to_vec();
        let before = std::mem::take(&mut self.streamdeck.held);
        let Some(proxy) = self.waker.clone() else { return };
        for one in found {
            let known = |path: &PathBuf| *path == one.path;
            if self.streamdeck.decks.iter().any(|deck| known(&deck.path))
                || self.streamdeck.refused.iter().any(|(path, _)| known(path))
            {
                continue;
            }
            // Switched off, or never switched on: left alone, for another program. Never opened.
            if !self.streamdeck.layout.uses(&one.serial, self.streamdeck.taken) {
                continue;
            }
            if let Some(theirs) = held.iter().find(|(path, _)| *path == one.path) {
                if !before.contains(theirs) {
                    applog::event(
                        "streamdeck",
                        &format!("{} ({}) is in use by {}: not opened", model_name(one), one.serial, theirs.1),
                    );
                }
                self.streamdeck.held.push(theirs.clone());
                continue;
            }
            let id = self.streamdeck.next_id;
            let started = if self.streamdeck.pretend.as_deref() == Some(one.path.as_path()) {
                Self::open_pretend_streamdeck(id, one, one.path.clone(), proxy.clone())
            } else {
                let opened = sp_streamdeck::Deck::open(one).and_then(|deck| Ok((deck.another()?, deck)));
                opened.and_then(|(reader, deck)| {
                    let model = deck.model;
                    let (to_painter, asked) = channel();
                    let (keys, gone, again) = (proxy.clone(), proxy.clone(), proxy.clone());
                    let said = move |said| {
                        let _ = again.send_event(AppEvent::StreamDeck(Event::Made { deck: id, said }));
                    };
                    let let_go = Arc::new(AtomicBool::new(false));
                    let stop = Arc::clone(&let_go);
                    std::thread::Builder::new().name("streamdeck-paint".to_owned()).spawn(move || {
                        paint(Link::Usb(deck), asked, said, move || {
                            let _ = gone.send_event(AppEvent::StreamDeck(Event::Gone { deck: id }));
                        })
                    })?;
                    std::thread::Builder::new()
                        .name("streamdeck-keys".to_owned())
                        .spawn(move || read(reader, id, keys, stop))?;
                    Ok(Plugged::new(id, one, model, to_painter, let_go))
                })
            };
            match started {
                Ok(plugged) => {
                    self.streamdeck.next_id += 1;
                    applog::event(
                        "streamdeck",
                        &format!("{} ({}) plugged in: {} keys", plugged.model.name, plugged.serial, plugged.model.keys),
                    );
                    self.streamdeck.decks.push(plugged);
                }
                Err(error) => {
                    let (why, hint) = match error.kind() {
                        std::io::ErrorKind::PermissionDenied => (
                            crate::studio_cards::NotOpened::NotAllowed,
                            " (this user may not open it: the Linux package's rule, 70-softpresenter-streamdeck.rules, lets whoever is signed in at the screen)",
                        ),
                        _ if sp_streamdeck::model(one.product).is_none() => {
                            (crate::studio_cards::NotOpened::NotSpoken, "")
                        }
                        _ => (crate::studio_cards::NotOpened::Failed, ""),
                    };
                    applog::problem(
                        "streamdeck",
                        &format!("{} at {} was not opened: {error}{hint}", one.name, one.path.display()),
                    );
                    self.streamdeck.refused.push((one.path.clone(), why));
                }
            }
        }
        if let Ok(mut waits) = self.streamdeck.waits.lock() {
            waits.clone_from(&self.streamdeck.held);
        }
        self.streamdeck.brought_up_to_date = None;
    }

    /// A key went down: its commands are carried out now, in order, through the handler `sp`
    /// uses, with the deck's role deciding what is refused.
    fn streamdeck_press(&mut self, el: &dyn Host, deck: u32, key: usize, read: Instant) {
        let waited = read.elapsed();
        let began = Instant::now();
        let facts = self.streamdeck_facts();
        let Some(commands) = self.streamdeck.pressed(deck, key, &facts) else { return };
        let role = self.streamdeck.layout.role;
        for args in &commands {
            if args.first().is_some_and(|word| word.eq_ignore_ascii_case("deck")) {
                if let Err(why) = self.deck_command(Some(deck), args) {
                    applog::problem("streamdeck", &format!("key {}: {why}", key + 1));
                }
                continue;
            }
            let ndi_on_screen = self.live_ndi_item().is_some();
            // Refused as a page's command is, and said with its code as its reply would be.
            let room_box = self.remote.shared().is_some_and(|shared| shared.is_room_box());
            let refused = key_refusal(role, room_box, args, ndi_on_screen)
                .or_else(|| self.refused_at_a_room_box(role, policy::Via::Deck, args));
            if let Some((code, refused)) = refused {
                applog::problem("streamdeck", &format!("key {} ({}): {refused}", key + 1, code.word()));
                continue;
            }
            // At a box a main computer drives, a key only watches, as a room phone does.
            let asker = crate::room::follow::Asker::of_device(role, policy::Via::Deck);
            let main_connected = self.room_main_in_control();
            if crate::room::follow::refused_while_main_drives(asker, args, main_connected) {
                let refused = crate::room::follow::main_in_control();
                applog::problem("streamdeck", &format!("key {} ({}): {refused}", key + 1, Code::RefusedRole.word()));
                continue;
            }
            // As for a page: files and folders on the computer stay closed while it runs.
            self.remote_call = true;
            self.remote_from = Some((role, policy::Via::Deck));
            self.remote_main_connected = Some(main_connected);
            self.run_control(el, args, Some(FROM), By::Page(FROM.to_owned()), false, move |reply| {
                if !reply.ok {
                    let code = reply.code.as_deref().unwrap_or(Code::Failed.word());
                    applog::problem("streamdeck", &format!("key {} ({code}): {}", key + 1, reply.text));
                }
                // Done, but with something to see to (a change not saved): said too.
                for warned in &reply.warnings {
                    applog::problem("streamdeck", &format!("key {}: {}", key + 1, warned.text));
                }
            });
            self.remote_call = false;
            self.remote_from = None;
            self.remote_main_connected = None;
        }
        let took = began.elapsed();
        self.streamdeck.last_press = Some((key + 1, waited, took));
        applog::event(
            "streamdeck",
            &format!(
                "key {}: taken up {} µs after it was read; its commands took {} µs",
                key + 1,
                waited.as_micros(),
                took.as_micros()
            ),
        );
        self.streamdeck.brought_up_to_date = None;
    }

    /// A file a slide or a key shows has been read (`AppEvent::SlidePictureRead`).
    pub(crate) fn streamdeck_file_read(&mut self, file: &str) {
        self.streamdeck.decks.iter_mut().for_each(|deck| deck.file_read(file, Instant::now()));
        self.streamdeck.brought_up_to_date = None;
    }

    /// Draws a face with the app's painter, as a thumbnail is drawn; without its picture, its words alone.
    fn draw_streamdeck_face(&mut self, face: &Face, number: u64, at: Try, picture: bool) -> Alone {
        let face = &Face { picture: face.picture.clone().filter(|_| picture), ..face.clone() };
        static THEME: std::sync::OnceLock<sp_model::Theme> = std::sync::OnceLock::new();
        let theme = THEME.get_or_init(sp_model::Theme::builtin);
        let Some(running) = self.running.as_mut() else {
            return Alone::Tried(Err(sp_render::PaintError::NotNow("the window isn't there yet".to_owned())));
        };
        let slide = face::slide(face);
        let layers = sp_render::Layers {
            media_fit: sp_model::ImageFit::Fill,
            media: None,
            slide: Some(&slide),
            overlay: None,
            time: 0.0,
            backdrop: None,
            backdrop_picture: None,
            mask: [0.0; 4],
            ndi_media: None,
            announcement: None,
            waiting: None,
            placement: sp_render::Placement::default(),
        };
        running.thumbs.draw_alone(
            &running.gpu,
            (Who::Deck, sp_model::Uuid::from_u128(number.into()), at),
            &layers,
            theme,
        )
    }

    /// Whether a face may be drawn now (`Thumbs::room_for`).
    fn turn_for_a_face(&mut self, at: Try) -> bool {
        self.running.as_mut().is_none_or(|running| running.thumbs.may_be_drawn(Who::Deck, at))
    }

    /// Brings the decks' keys up to date with the show: each key whose face changed is sent its
    /// new one, at most once every [`REFRESH`]. Says when to look again, if it must without
    /// anything happening first.
    pub(crate) fn tick_streamdeck(&mut self) -> Option<Instant> {
        self.start_streamdeck();
        // (Nothing can be drawn for a key while the graphics are lost: they catch up after.)
        if self.streamdeck.decks.is_empty() || self.graphics_away() {
            return None;
        }
        let now = Instant::now();
        if let Some(due) = self.streamdeck.brought_up_to_date.map(|last| last + REFRESH)
            && now < due
        {
            return Some(due);
        }
        self.streamdeck.brought_up_to_date = Some(now);
        let facts = self.streamdeck_facts();
        let mut decks = std::mem::take(&mut self.streamdeck.decks);
        let (mut more, mut again) = (false, None::<Instant>);
        let (mut drew, mut refused) = (0, false);
        for deck in &mut decks {
            let brightness = self.streamdeck.layout.brightness;
            if deck.brightness != Some(brightness) && deck.to_painter.send(Paint::Brightness(brightness)).is_ok() {
                deck.brightness = Some(brightness);
            }
            let pages = self.streamdeck.pages(&facts, deck.model.columns, deck.model.rows).into_owned();
            deck.page = deck.page.min(pages.len().saturating_sub(1));
            let page = pages.get(deck.page);
            let (whole, then) = deck.faces.tried_whole(now);
            deck.show_anew(&whole);
            again = again.into_iter().chain(then).min();
            let face = |key: usize| {
                let face = match page.and_then(|page| page.key(key)) {
                    Some(key) => Face::of(key, facts.on(&key.feedback)),
                    None => Face::empty(),
                };
                (key, face.number(), face)
            };
            let mut changed: Vec<(usize, u64, Face)> =
                (0..deck.model.keys).map(face).filter(|(key, number, _)| deck.shown[*key] != Some(*number)).collect();
            // (Those that failed after those not tried yet.)
            changed.sort_by_key(|(_, number, _)| deck.faces.next_try(*number) != Try::First);
            for (key, number, face) in changed {
                let at = deck.faces.next_try(number);
                let drawn = match deck.faces.next(&face, number, now) {
                    faces::Do::Show => None,
                    faces::Do::Wait(then) => {
                        again = again.into_iter().chain(then).min();
                        continue;
                    }
                    faces::Do::Draw { picture } => {
                        // (Refused, the first has the decks' place in the line, not those after it.)
                        refused = refused || drew >= DRAW_AT_ONCE || !self.turn_for_a_face(at);
                        if refused {
                            more = true;
                            continue;
                        }
                        drew += 1;
                        match self.draw_streamdeck_face(&face, number, at, picture) {
                            Alone::Tried(Ok(texture)) => self.running.as_ref().map(|running| {
                                let (device, queue) = (running.gpu.device.clone(), running.gpu.queue.clone());
                                let (model, drawing) = (deck.model, deck.faces.in_hand(number));
                                let read = move || {
                                    let rgba =
                                        sp_render::read_pixels_gently(&device, &queue, &texture, DRAWN_WITHIN).ok()?;
                                    face::key_jpeg(rgba, texture.width(), texture.height(), model.key_size, model.flip)
                                };
                                Drawn { drawing, read: Box::new(read) }
                            }),
                            not_drawn => {
                                match not_drawn {
                                    Alone::Reading(files) => deck.faces.reading(number, files, now),
                                    Alone::Tried(Err(why)) => deck.faces.not_come(number, &why, Instant::now()),
                                    _ => {}
                                }
                                more = true;
                                continue;
                            }
                        }
                    }
                };
                if deck.to_painter.send(Paint::Key { key, face: number, drawn }).is_ok() {
                    deck.shown[key] = Some(number);
                }
            }
        }
        self.streamdeck.decks = decks;
        if let Some(running) = self.running.as_mut().filter(|_| !more) {
            running.thumbs.leave(Who::Deck);
        }
        // (One in the line for its turn needn't ask before anybody may have one.)
        let behind = self.running.as_ref().map(|running| &running.thumbs).filter(|thumbs| thumbs.behind());
        if more { Some(behind.map_or(now + AGAIN, |thumbs| thumbs.look_again(now))) } else { again }
    }
}

/// Why a key's command is refused, with the code a page's reply would carry
/// (`policy::refusal_here`, then what is on screen, as `remote_event` asks): a key is pressed
/// by anyone at the deck, so it is never the admin, whatever its layout's role. `None` when it
/// may be carried out.
fn key_refusal(role: policy::Role, room_box: bool, args: &[String], ndi_on_screen: bool) -> Option<(Code, String)> {
    policy::refusal_here(role, policy::Via::Deck, room_box, args)
        .or_else(|| policy::refusal_on_screen(role, args, ndi_on_screen).map(|refused| (Code::RefusedRole, refused)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    fn facts() -> Facts {
        Facts {
            props: vec!["Logo".to_owned(), "Live".to_owned()],
            props_on: Vec::new(),
            macros: vec![("Welcome".to_owned(), "#aa5500".to_owned())],
            item: None,
        }
    }

    /// Decks with a made-up XL plugged in, and what its painter thread would be asked.
    fn with_an_xl() -> (StreamDecks, Receiver<Paint>) {
        let model = sp_streamdeck::model(0x008f).expect("the XL");
        let found = sp_streamdeck::Found {
            path: PathBuf::from("/dev/hidraw0"),
            product: 0x008f,
            name: "Elgato Stream Deck XL".to_owned(),
            serial: "A1".to_owned(),
        };
        let (to_painter, asked) = channel();
        let mut decks =
            StreamDecks { found: vec![found.clone()], looking: Looking::Yes, taken: true, ..StreamDecks::default() };
        decks.decks.push(Plugged::new(7, &found, model, to_painter, Arc::new(AtomicBool::new(false))));
        (decks, asked)
    }

    #[test]
    fn a_press_runs_the_keys_commands_and_the_other_ones_while_it_is_on() {
        with_language(Language::English, || {
            let (decks, _asked) = with_an_xl();
            let mut facts = facts();
            assert_eq!(decks.pressed(7, 1, &facts), Some(vec![words("next")]));
            assert_eq!(decks.pressed(7, 2, &facts), Some(vec![words("clear all")]));
            assert_eq!(decks.pressed(7, 3, &facts), Some(vec![words("prop show Logo")]));
            facts.props_on.push("Logo".to_owned());
            assert_eq!(decks.pressed(7, 3, &facts), Some(vec![words("prop hide Logo")]), "on: the press takes it off");
            assert_eq!(decks.pressed(7, 4, &facts), Some(vec![words("prop show Live")]));
            assert_eq!(decks.pressed(7, 5, &facts), Some(vec![words("macro run Welcome")]));
            assert_eq!(decks.pressed(7, 20, &facts), None, "an empty key does nothing");
            assert_eq!(decks.pressed(8, 1, &facts), None, "nor a deck that is gone");
        });
    }

    #[test]
    fn a_key_runs_the_show_only_unless_the_file_says_otherwise() {
        let layout = Layout::default();
        assert_eq!(layout.role, policy::Role::Buttons);
        let refused = |text: &str| policy::refusal(layout.role, &words(text)).is_some();
        // What the built keys send is open to the Buttons role.
        for open in ["next", "previous", "clear all", "prop show Logo", "prop hide Logo", "macro run Welcome"] {
            assert!(!refused(open), "{open}");
        }
        // What keeps or deletes something is not, whatever a key in deck.json says.
        for closed in ["song delete 1", "screen delete 1", "undo", "remote off", "settings set language de"] {
            assert!(refused(closed), "{closed}");
        }
        // Nor, in a layout the file gives Control, setting up the outputs: a password sign-in's
        // alone, refused_role as a paired device's. Listing them is open.
        let control = |text: &str| {
            with_language(Language::English, || key_refusal(policy::Role::Control, false, &words(text), false))
        };
        for admin in ["output add osc 192.168.1.20:8000", "output remove webhook-1", "output pause osc-1"] {
            let (code, why) = control(admin).unwrap_or_else(|| panic!("{admin}"));
            assert_eq!(code, Code::RefusedRole, "{admin}");
            assert!(why.contains("Stream Deck key"), "{admin}: {why}");
        }
        // Nor setting which camera opens a microphone, whoever put the command on the key (the
        // owner, 24 Dec 2026), in any role a file can give a deck.
        for text in ["mixer follow 1 unmute 1", "mixer link 1", "atem audio 2 afv"] {
            for role in [policy::Role::Control, policy::Role::Buttons, policy::Role::Room, policy::Role::Read] {
                assert!(key_refusal(role, false, &words(text), false).is_some(), "{text}: {role:?}");
            }
        }
        assert_eq!(control("output list"), None);
        assert_eq!(control("next"), None);
        // A key's refusals carry the codes a page's do: what no page may is refused_here, what
        // the Buttons role may not is refused_role, as is muting an NDI item's sound kept with it.
        let buttons =
            |text: &str, ndi: bool| key_refusal(policy::Role::Buttons, false, &words(text), ndi).map(|(code, _)| code);
        assert_eq!(buttons("remote off", false), Some(Code::RefusedHere));
        assert_eq!(buttons("song delete 1", false), Some(Code::RefusedRole));
        assert_eq!(buttons("video mute", true), Some(Code::RefusedRole));
        assert_eq!(buttons("video mute", false), None);
    }

    #[test]
    fn deck_set_makes_the_pages_the_churchs_own_and_deck_clear_gives_the_built_ones_back() {
        with_language(Language::English, || {
            let (mut decks, _asked) = with_an_xl();
            let facts = facts();
            let run = |decks: &mut StreamDecks, text: &str| decks.command(None, &words(text), &facts);
            let (listed, save) = run(&mut decks, "deck list").expect("a list");
            assert!(!save);
            assert!(listed.text.contains("Stream Deck XL (A1): page 1 of 1"), "{}", listed.text);
            assert!(
                listed.text.contains("built from the show") && listed.text.contains("buttons role"),
                "{}",
                listed.text
            );
            assert!(listed.text.contains(
                "    4. Logo: prop show Logo; while on: prop hide Logo (on while the prop Logo is on screen)"
            ));
            assert_eq!(listed.data["pages"][0]["keys"][1]["action"][0][0], "next");

            let (said, save) = run(
                &mut decks,
                "deck set 1 9 Lower third --color #112233 --do prop show Logo --when-on prop hide Logo",
            )
            .expect("set");
            assert!(save);
            assert_eq!(said.text, "Page 1, key 9: Lower third.");
            assert!(!decks.layout.automatic);
            let page = &decks.layout.pages[0];
            assert_eq!(page.keys.len(), 7, "the six built keys are kept, and the new one added");
            assert_eq!(
                page.key(8).map(|key| (key.label.as_str(), key.color.as_str())),
                Some(("Lower third", "#112233"))
            );
            // Setting a key again replaces it; a page one past the last is a new page.
            run(&mut decks, "deck set 1 9 Other --do next").expect("set");
            assert_eq!(decks.layout.pages[0].keys.len(), 7);
            assert_eq!(decks.layout.pages[0].key(8).map(|key| key.label.as_str()), Some("Other"));
            run(&mut decks, "deck set 2 1 Second --do next").expect("a new page");
            assert_eq!(decks.layout.pages.len(), 2);
            // The church's own pages no longer follow the show.
            let mut more = facts.clone();
            more.props.push("New".to_owned());
            assert_eq!(decks.pages(&more, 8, 4).len(), 2);
            assert!(decks.pages(&more, 8, 4)[0].keys.iter().all(|key| key.label != "New"));

            run(&mut decks, "deck clear 1 9").expect("a key cleared");
            assert_eq!(decks.layout.pages[0].key(8), None);
            // What can't be done changes nothing, and says why.
            let before = decks.layout.clone();
            for wrong in [
                "deck set 4 1 X --do next",
                "deck set 1 33 X --do next",
                "deck set 1 x",
                "deck clear 3 1",
                "deck clear 1",
                "deck nonsense",
            ] {
                assert!(run(&mut decks, wrong).is_err(), "{wrong}");
            }
            assert_eq!(decks.layout, before);

            let (said, save) = run(&mut decks, "deck clear").expect("cleared");
            assert!(save && said.text.contains("built from the show"));
            assert_eq!(decks.layout, Layout::default());
            assert!(decks.pages(&more, 8, 4)[0].keys.iter().any(|key| key.label == "New"), "a new prop gets its key");
            // A mistake in `deck set` leaves the built pages built.
            assert!(run(&mut decks, "deck set 1 1 X --color nonsense").is_err());
            assert!(decks.layout.automatic);
            assert!(run(&mut decks, "deck clear 9 9").is_err());
            assert!(decks.layout.automatic);
        });
    }

    #[test]
    fn pages_turn_round_and_a_key_turns_only_its_own_decks() {
        with_language(Language::English, || {
            let (mut decks, _asked) = with_an_xl();
            let mut facts = facts();
            facts.props = (1..=40).map(|n| format!("Prop {n}")).collect();
            let count = decks.pages(&facts, 8, 4).len();
            assert_eq!(count, 2);
            let turn = |decks: &mut StreamDecks, by: Option<u32>, text: &str| {
                decks.command(by, &words(text), &facts).map(|(reply, save)| (reply.text, save))
            };
            assert_eq!(turn(&mut decks, None, "deck page next"), Ok(("Page 2.".to_owned(), false)));
            assert_eq!(
                turn(&mut decks, None, "deck page next"),
                Ok(("Page 1.".to_owned(), false)),
                "round to the first"
            );
            assert_eq!(turn(&mut decks, Some(7), "deck page previous"), Ok(("Page 2.".to_owned(), false)));
            assert_eq!(turn(&mut decks, None, "deck page 1"), Ok(("Page 1.".to_owned(), false)));
            assert!(turn(&mut decks, None, "deck page 3").is_err());
            assert!(turn(&mut decks, None, "deck page Stream").is_err());
            assert!(turn(&mut decks, None, "deck page").is_err());
            assert!(turn(&mut decks, Some(9), "deck page next").is_err(), "a deck that is gone");
            assert_eq!(decks.decks[0].page, 0);
            // From a key, nothing of the deck's commands but the page.
            for closed in ["deck set 1 1 X --do next", "deck clear", "deck brightness 10", "deck list", "deck"] {
                assert!(turn(&mut decks, Some(7), closed).is_err(), "{closed}");
            }
            assert!(decks.layout.automatic);
            // The built page keys send exactly that.
            let page_key = decks.pressed(7, 31, &facts).expect("the page key");
            assert_eq!(page_key, [words("deck page next")]);
            // With no deck there is no page to turn.
            assert!(StreamDecks::default().command(None, &words("deck page next"), &facts).is_err());
        });
    }

    #[test]
    fn a_deck_that_stopped_answering_is_looked_for_again() {
        let xl = sp_streamdeck::Found {
            path: PathBuf::from("/dev/hidraw0"),
            product: 0x008f,
            name: "Elgato Stream Deck XL".to_owned(),
            serial: "A1".to_owned(),
        };
        let one = std::slice::from_ref(&xl);
        assert!(tells(&[], one, false), "plugged in");
        assert!(tells(one, &[], false), "taken away");
        assert!(!tells(one, one, false), "nothing changed: the main thread is left alone");
        assert!(!tells(&[], &[], false));
        // Pulled out and put back between two looks: found as before, and told because it was asked.
        assert!(tells(one, one, true));
        // The asking is one look's: the flag is taken as it is read.
        let again = AtomicBool::new(true);
        assert!(tells(one, one, again.swap(false, Ordering::AcqRel)));
        assert!(!tells(one, one, again.swap(false, Ordering::AcqRel)));
    }

    /// A deck switched off is let go at once, listed as left alone, and the choice is the
    /// layout's, so it is kept; switched on, it is the app's to open again.
    #[test]
    fn a_deck_switched_off_is_let_go_and_listed_as_left_alone() {
        with_language(Language::English, || {
            let (mut decks, asked) = with_an_xl();
            let facts = facts();
            let let_go = Arc::clone(&decks.decks[0].let_go);
            let view = decks.view(&facts);
            assert_eq!(view.looking, Looking::Yes);
            assert_eq!((view.columns, view.rows, view.pages.len()), (8, 4, 1));
            assert_eq!(view.decks.len(), 1);
            assert_eq!((view.decks[0].model.as_str(), view.decks[0].serial.as_str()), ("Stream Deck XL", "A1"));
            assert!(view.decks[0].on && view.decks[0].page == Some((1, 1)));
            assert_eq!(view.pages[0].keys[1].label, "Next");
            // From a key, never.
            assert!(decks.command(Some(7), &words("deck off A1"), &facts).is_err());
            assert!(decks.layout.off.is_empty() && decks.decks.len() == 1);
            // A serial that isn't plugged in is not kept.
            for wrong in ["deck off B2", "deck on B2", "deck off A1 B2"] {
                assert!(decks.command(None, &words(wrong), &facts).is_err(), "{wrong}");
            }
            assert!(decks.layout.off.is_empty());

            let (said, save) = decks.command(None, &words("deck off a1"), &facts).expect("off");
            assert!(save, "the choice is saved");
            assert!(said.text.contains("Stream Deck XL (A1) is off"), "{}", said.text);
            assert_eq!(said.data, serde_json::json!({"serial": "A1", "on": false}));
            assert_eq!(decks.layout.off, ["A1"], "kept as the deck spells it");
            assert!(decks.decks.is_empty(), "let go");
            assert!(let_go.load(Ordering::Acquire), "the thread waiting for its keys is told to end");
            assert!(asked.recv().is_err(), "its painter's asks end, and with them the painter");
            assert_eq!(decks.pressed(7, 1, &facts), None, "a press of it runs nothing");
            assert!(decks.command(None, &words("deck page next"), &facts).is_err(), "no deck to turn");
            let (listed, _) = decks.command(None, &words("deck list"), &facts).expect("a list");
            assert!(listed.text.contains("Stream Deck XL (A1): off, left alone"), "{}", listed.text);
            assert_eq!(listed.data["decks"][0]["on"], false);
            assert_eq!(listed.data["off"], serde_json::json!(["A1"]));
            let view = decks.view(&facts);
            assert!(!view.decks[0].on && view.decks[0].page.is_none());
            assert_eq!(view.pages.len(), 1, "the keys are still shown, for the deck's shape");
            // Kept: the layout written and read back leaves it off.
            let text = serde_json::to_string(&decks.layout).expect("JSON");
            assert!(serde_json::from_str::<Layout>(&text).expect("read").is_off("A1"));

            // On again, with the serial left out while one deck is plugged in.
            let (said, save) = decks.command(None, &words("deck on"), &facts).expect("on");
            assert!(save && said.text.contains("(A1) is on"), "{}", said.text);
            assert!(decks.layout.off.is_empty());
            assert!(decks.view(&facts).decks[0].on);
            // A deck switched off and taken away can still be switched back on.
            decks.command(None, &words("deck off"), &facts).expect("off");
            decks.found.clear();
            assert!(decks.command(None, &words("deck off A1"), &facts).is_err());
            assert!(decks.command(None, &words("deck on"), &facts).is_err(), "which deck?");
            decks.command(None, &words("deck on A1"), &facts).expect("on, by its serial");
            assert!(decks.layout.off.is_empty());
        });
    }

    /// Away from a Room box a deck is left alone until it is switched on, and the choice is kept;
    /// one another program has open names that program.
    #[test]
    fn a_deck_nobody_switched_on_is_used_on_a_room_box_only() {
        with_language(Language::English, || {
            let (mut decks, _asked) = with_an_xl();
            let facts = facts();
            assert!(decks.view(&facts).decks[0].on, "a Room box");
            decks.taken = false;
            decks.decks.clear();
            assert!(!decks.view(&facts).decks[0].on);
            let listed = decks.command(None, &words("deck list"), &facts).expect("a list").0;
            assert!(listed.text.contains("Stream Deck XL (A1): off, left alone"), "{}", listed.text);
            let (said, save) = decks.command(None, &words("deck on"), &facts).expect("on");
            assert!(save && said.text.contains("(A1) is on"), "{}", said.text);
            assert!(decks.view(&facts).decks[0].on);
            let text = serde_json::to_string(&decks.layout).expect("JSON");
            let kept: Layout = serde_json::from_str(&text).expect("read");
            assert!(kept.uses("a1", false) && !kept.uses("B2", false) && kept.uses("B2", true));
            // Another program has it.
            decks.held = vec![(decks.found[0].path.clone(), "companion".to_owned())];
            let view = decks.view(&facts);
            assert_eq!((view.decks[0].on, view.decks[0].used_by.as_deref()), (true, Some("companion")));
            let listed = decks.command(None, &words("deck list"), &facts).expect("a list").0;
            assert!(listed.text.contains("(A1): companion is using it"), "{}", listed.text);
            assert_eq!(listed.data["decks"][0]["used_by"], "companion");
            let mut said = decks.command(None, &words("deck on"), &facts).expect("on").0;
            decks.says_who_has_it(&mut said);
            assert!(said.text.contains("is on, but companion is using it"), "{}", said.text);
            assert_eq!(said.data["used_by"], "companion");
            // Off: nothing waits for it.
            decks.command(None, &words("deck off"), &facts).expect("off");
            assert!(decks.held.is_empty() && decks.layout.on.is_empty() && !decks.view(&facts).decks[0].on);
            assert!(!decks.layout.uses("A1", true), "off holds on a Room box too");
        });
    }

    #[test]
    fn brightness_is_a_percentage() {
        let (mut decks, _asked) = with_an_xl();
        let facts = facts();
        assert_eq!(decks.layout.brightness, layout::USUAL_BRIGHTNESS);
        let (said, save) = decks.command(None, &words("deck brightness 35"), &facts).expect("set");
        assert_eq!((said.text.as_str(), save, decks.layout.brightness), ("Brightness 35.", true, 35));
        assert!(decks.command(None, &words("deck brightness 40%"), &facts).is_ok());
        for wrong in ["deck brightness", "deck brightness 101", "deck brightness bright"] {
            assert!(decks.command(None, &words(wrong), &facts).is_err(), "{wrong}");
        }
        assert_eq!(decks.layout.brightness, 40);
    }

    /// Every key with a face that couldn't be made is taken for not shown, and the face for one still to be
    /// drawn; not a key that was given another face since.
    #[test]
    fn a_key_whose_picture_failed_is_drawn_again() {
        let (mut decks, _asked) = with_an_xl();
        let deck = &mut decks.decks[0];
        let (face, now) = (Face::default(), Instant::now());
        let drawings = [7, 8].map(|number| {
            assert_eq!(deck.faces.next(&face, number, now), faces::Do::Draw { picture: false });
            deck.faces.in_hand(number)
        });
        (deck.shown[0], deck.shown[1], deck.shown[2]) = (Some(7), Some(8), Some(7));
        deck.painter_says(Said::NotThere { key: 2, face: 7 }, now);
        assert_eq!((deck.shown[0], deck.shown[2]), (Some(7), None), "that key alone");
        assert_eq!(deck.faces.next(&face, 7, now), faces::Do::Show, "its drawing is still in hand");
        deck.shown[2] = Some(7);
        deck.painter_says(Said::Drawing { key: 1, face: 8, drawing: drawings[1], made: true }, now);
        deck.painter_says(Said::Drawing { key: 0, face: 7, drawing: drawings[0], made: false }, now);
        assert_eq!((deck.shown[0], deck.shown[1], deck.shown[2]), (None, Some(8), None), "every key with it");
        assert!(matches!(deck.faces.next(&face, 7, now), faces::Do::Wait(Some(_))));
        assert_eq!(deck.faces.next(&face, 8, now), faces::Do::Show);
        deck.painter_says(Said::NotThere { key: 1, face: 7 }, now);
        assert_eq!(deck.shown[1], Some(8), "it has another face by now");
    }

    #[test]
    fn the_painter_keeps_a_face_it_was_sent_and_stops_when_the_deck_is_gone() {
        let folder = crate::test_folder::folder().join(format!("sp-streamdeck-paint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let mut link = Link::Folder(folder.clone());
        link.set_key(3, b"picture").expect("written");
        link.set_brightness(55).expect("written");
        assert_eq!(std::fs::read(folder.join("key-03.jpg")).expect("the key's file"), b"picture");
        assert_eq!(std::fs::read_to_string(folder.join("brightness")).expect("its file"), "55");
        // A face it has no picture of is not written, and said, so that it is drawn again; once
        // the folder is gone the painter says so and ends.
        let (to_painter, asked) = channel();
        for key in 0..32 {
            to_painter.send(Paint::Key { key, face: 1, drawn: None }).expect("asked");
        }
        to_painter.send(Paint::Brightness(10)).expect("asked");
        std::fs::remove_dir_all(&folder).expect("removed");
        to_painter.send(Paint::Brightness(20)).expect("asked");
        let gone = std::sync::atomic::AtomicBool::new(false);
        let again = std::cell::RefCell::new(Vec::new());
        let said = |said| again.borrow_mut().push(said);
        paint(link, asked, said, || gone.store(true, std::sync::atomic::Ordering::Release));
        assert_eq!(*again.borrow(), (0..32).map(|key| Said::NotThere { key, face: 1 }).collect::<Vec<_>>());
        assert!(gone.load(std::sync::atomic::Ordering::Acquire));
        assert!(!folder.exists());
    }

    /// A later drawing of a face that can't be read back leaves the picture the painter has of it: a key given
    /// the face then shows it.
    #[test]
    fn a_drawing_that_fails_leaves_the_faces_picture() {
        let folder = crate::test_folder::folder().join(format!("sp-streamdeck-keeps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let (to_painter, asked) = channel();
        let drawn = |drawing, jpeg: Option<&[u8]>| {
            let jpeg = jpeg.map(<[u8]>::to_vec);
            Some(Drawn { drawing, read: Box::new(move || jpeg) })
        };
        for (key, drawn) in [(0, drawn(1, Some(b"good"))), (1, drawn(2, None)), (2, None)] {
            to_painter.send(Paint::Key { key, face: 1, drawn }).expect("asked");
        }
        drop(to_painter);
        let heard = std::cell::RefCell::new(Vec::new());
        paint(Link::Folder(folder.clone()), asked, |said| heard.borrow_mut().push(said), || {});
        let answer = |key, drawing, made| Said::Drawing { key, face: 1, drawing, made };
        assert_eq!(*heard.borrow(), [answer(0, 1, true), answer(1, 2, false)]);
        for key in 0..3 {
            assert_eq!(std::fs::read(folder.join(format!("key-{key:02}.jpg"))).expect("the key's file"), b"good");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_that_cant_be_read_is_kept_aside() {
        let folder = crate::test_folder::folder().join(format!("sp-streamdeck-load-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join("deck.json");
        assert_eq!(load(&path), Layout::default(), "no file: the built pages");
        std::fs::write(&path, r#"{"automatic": false, "brightness": 20, "pages": [{"name": "One"}]}"#)
            .expect("written");
        let read = load(&path);
        assert_eq!((read.automatic, read.brightness, read.pages.len()), (false, 20, 1));
        std::fs::write(&path, "{ not json").expect("written");
        assert_eq!(load(&path), Layout::default());
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(folder.join("deck (could not be read).json")).expect("kept"), "{ not json");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
