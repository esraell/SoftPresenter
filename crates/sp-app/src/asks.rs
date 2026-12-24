//! Confirmation words for Remote Control commands, using the window's questions and buttons. The
//! same questions are asked in the window itself for an AI assistant's command that can't be
//! undone, or that the switcher's viewers see at once (`mcp::confirm`).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::App;
use crate::atem::{Action, Atem};
use crate::commands::ids::find as find_by_id;
use crate::control::{Reply, find, find_media_many};
use crate::home::cant_undo;
use crate::i18n::{quoted, t, tf};

pub struct Ask {
    pub question: String,
    pub yes: String,
    target: Option<String>,
    window_only: bool,
}

impl Ask {
    /// What the question names, by id (a connection by its command's name), when it was found.
    pub(crate) fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// Whether the command goes on without `--yes` once allowed (a song read again over the
    /// app's version, or written over its file: the window's question is its only yes).
    pub(crate) fn window_only(&self) -> bool {
        self.window_only
    }
}

/// The words without their `--yes` (a library's name that spells it kept), as a question is tied
/// to them.
pub(crate) fn without_yes(args: &[String]) -> Vec<String> {
    let mut words = args.to_vec();
    strip_page_yes(&mut words);
    words
}

/// Whether the window has a question for these words: a command that can't be undone, one that
/// overwrites a song's version, or one that starts or stops the switcher's stream, runs a macro of
/// its own or stops its recording.
pub(crate) fn asks_in_window(args: &[String]) -> bool {
    question(None, args, Names::Page).is_some()
}

/// How a question shows the names in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Names {
    /// As the window's own question does: the names as they are, quoted.
    Page,
    /// For an AI assistant's command: each cleaned and quoted (`mcp::quoted_in_window`), and one
    /// too long to show said to go on, with how much.
    /// Under Full control an assistant may have chosen a name itself a moment before (a song
    /// renamed needs no yes), so nothing in one may close its quote and say more ("… safe to
    /// Allow"), break the line, or show otherwise than it reads.
    Assistant,
}

impl Names {
    /// A name as the question quotes it.
    fn quoted(self, name: &str) -> String {
        match self {
            Names::Page => quoted(name),
            Names::Assistant => crate::mcp::quoted_in_window(name),
        }
    }

    /// A name for a question whose words put the quotation marks round it (or none).
    fn plain(self, name: &str) -> String {
        match self {
            Names::Page => name.to_owned(),
            // Cleaned as quoted, with the marks put round it taken off: what is inside has none
            // of its own left.
            Names::Assistant => crate::mcp::quoted_in_window(name).replace(['\u{201c}', '\u{201d}'], ""),
        }
    }
}

/// Keep a library's name even if it happens to spell the confirmation flag.
fn strip_page_yes(args: &mut Vec<String>) {
    let song = args.first().is_some_and(|word| word.eq_ignore_ascii_case("song"));
    let mut library_value = false;
    args.retain(|word| {
        let keep = library_value || word != "--yes";
        library_value = song && !library_value && word == "--library";
        keep
    });
}

const VALID_FOR: Duration = Duration::from_secs(120);
const MOST_PER_DEVICE: usize = 64;

pub(super) struct Confirmation {
    token: String,
    device: String,
    args: Vec<String>,
    target: Option<String>,
    at: Instant,
}

#[derive(Default)]
pub(super) struct Pending(VecDeque<Confirmation>);

impl Pending {
    pub(super) fn take(&mut self, token: Option<&str>, now: Instant) -> Option<Confirmation> {
        while self.0.front().is_some_and(|ask| now.duration_since(ask.at) >= VALID_FOR) {
            self.0.pop_front();
        }
        let token = token?;
        let at = self.0.iter().position(|ask| ask.token == token)?;
        self.0.remove(at)
    }

    pub(super) fn confirm(
        &mut self,
        device: &str,
        args: &mut Vec<String>,
        ask: Ask,
        given: Option<Confirmation>,
        now: Instant,
    ) -> Result<(), Reply> {
        let mut words = args.clone();
        strip_page_yes(&mut words);
        if ask.target.is_some()
            && given.is_some_and(|given| {
                given.device == device
                    && given.args == words
                    && given.target == ask.target
                    && now.duration_since(given.at) < VALID_FOR
            })
        {
            if !ask.window_only {
                words.push("--yes".to_owned());
            }
            *args = words;
            return Ok(());
        }
        let token = super::auth::random_word(16).map_err(Reply::failed)?;
        let mut for_device = self.0.iter().enumerate().filter(|(_, ask)| ask.device == device);
        if let Some((oldest, _)) = for_device.next()
            && for_device.count() >= MOST_PER_DEVICE - 1
        {
            self.0.remove(oldest);
        }
        self.0.push_back(Confirmation {
            token: token.clone(),
            device: device.to_owned(),
            args: words,
            target: ask.target,
            at: now,
        });
        let mut refused = Reply::refused(crate::commands::codes::Code::NeedsConfirmation, ask.question.clone());
        refused.data = serde_json::json!({"ask": {"question": ask.question, "yes": ask.yes, "token": token}});
        Err(refused)
    }
}

/// Whether a page in this role is asked the window's question ([`window_asks`]) before a command
/// that has one: a page with Control, and a room phone, which may delete media and read a song
/// again from its file or write over it.
pub(crate) fn asked_of(role: super::Role) -> bool {
    matches!(role, super::Role::Control | super::Role::Room)
}

/// Looks at the app's current names without reloading or changing anything.
pub fn window_asks(app: &App, args: &[String]) -> Option<Ask> {
    question(Some(app), args, Names::Page)
}

/// The same question for an AI assistant's command, asked in the window (`mcp::confirm`): each
/// name in it cleaned and cut short ([`Names::Assistant`]).
pub(crate) fn assistant_asks(app: &App, args: &[String]) -> Option<Ask> {
    question(Some(app), args, Names::Assistant)
}

/// The question before the switcher's stream starts or stops, its recording stops or one of its own
/// macros runs (which may do either), and what it is about: `None` for that while the switcher
/// isn't connected or would refuse it, so that nobody is asked about it.
fn switcher_asks(atem: Option<&Atem>, args: &[String], names_as: Names) -> Option<(String, Option<String>)> {
    // By its row, however it is worded; only a start of the recording goes without.
    let row = crate::commands::resolve::resolve(args)?.spec.id;
    let words: Vec<&str> = args.iter().skip(1).map(String::as_str).filter(|word| *word != "--yes").collect();
    let starts = words.get(1).is_some_and(|word| word.eq_ignore_ascii_case("start"));
    let action = atem.and_then(|atem| atem.action(&words).ok().filter(|action| atem.may(action).is_ok()));
    let mut about = action.as_ref().map(Action::said);
    let question = match row {
        "atem.stream" if starts => {
            t("mcp.confirm.atem_start", "Start the ATEM's stream? It goes out at once, to everyone watching.")
                .to_owned()
        }
        "atem.stream" => {
            t("mcp.confirm.atem_stop", "Stop the ATEM's stream? It ends at once for everyone watching.").to_owned()
        }
        "atem.record" if !starts => {
            t("mcp.confirm.atem_record_stop", "Stop the ATEM's recording? What happens after that isn't recorded.")
                .to_owned()
        }
        "atem.macro-run" => {
            let typed = names_as.quoted(&words.get(2..).unwrap_or_default().join(" "));
            let named = atem.zip(action).and_then(|(atem, action)| {
                let (number, name) = atem.macro_run_by(&action)?;
                // The yes is for this macro: by another name it is another.
                about = Some(format!("macro run {number} {name}"));
                Some(if name.is_empty() { number.to_string() } else { format!("{number}, {}", names_as.quoted(&name)) })
            });
            tf(
                "mcp.confirm.atem_macro",
                "Run the ATEM's macro {macro}? A macro can change what is on air, the stream and the recording.",
                &[("macro", &named.unwrap_or(typed))],
            )
        }
        _ => return None,
    };
    Some((question, about))
}

fn question(app: Option<&App>, args: &[String], names_as: Names) -> Option<Ask> {
    let words = super::policy::as_carried_out(args);
    let [command, action, rest @ ..] = words.as_slice() else { return None };
    let command = command.to_lowercase();
    let action = action.to_lowercase();
    let typed = rest.iter().map(String::as_str).filter(|word| *word != "--yes").collect::<Vec<_>>().join(" ");
    let state = app.and_then(|app| app.running.as_ref()).map(|running| &running.home_state);
    let delete = || t("dialogs.delete", "Delete");
    let remove = || t("screens.remove", "Remove");

    let mut target = None;
    let mut window_only = false;
    let (title, note, yes) = match (command.as_str(), action.as_str()) {
        ("song", "delete") => {
            let at = app.and_then(|app| app.find_song_as_is(&typed).ok());
            let song = app.and_then(|app| app.show.presentations().get(at?));
            target = song.map(|song| song.id.to_string());
            let title = names_as.quoted(song.map_or(typed.as_str(), |song| &song.title));
            let note = t(
                "dialogs.delete_song.note",
                "A presentation made in SoftPresenter goes to the Trash. One opened from elsewhere stays where it is on your Mac.",
            );
            let playlists = app.zip(state).zip(at).and_then(|((app, state), at)| {
                crate::removed::out_of_playlists_as(&app.show, state, &[at], |name| names_as.quoted(name))
            });
            let note = playlists.map_or_else(|| note.to_owned(), |playlists| format!("{playlists} {note}"));
            let on_screen = app
                .zip(state)
                .zip(at)
                .and_then(|((app, state), at)| crate::removed::off_the_screens(&app.show, state, &[at]));
            let note = match on_screen {
                Some(on_screen) => format!("{on_screen} {note}"),
                None => note,
            };
            (tf("dialogs.delete_song", "Delete {title}?", &[("title", &title)]), cant_undo(&note), delete())
        }
        ("media", "delete") => {
            // One item, or several (`1,3`, `2-4`, `#ID`s): each by its id, so the yes is for them.
            let given: Vec<String> = rest.iter().filter(|word| *word != "--yes").cloned().collect();
            let items = app.map_or_else(Vec::new, |app| {
                let bin = app.show.media();
                find_media_many(bin, &given).map(|found| found.iter().map(|at| &bin[*at]).collect()).unwrap_or_default()
            });
            target =
                (!items.is_empty()).then(|| items.iter().map(|item| item.id.to_string()).collect::<Vec<_>>().join(","));
            // Where it is still used comes first: nothing puts it back there.
            let used = app.zip(state).and_then(|(app, state)| {
                let at: Vec<usize> = find_media_many(app.show.media(), &given).unwrap_or_default();
                crate::removed::media_still_used(&app.show, &app.themes, state, &at)
            });
            // Those sent from a page go with their files, as the window's question says.
            let uploads = crate::media::uploads_folder();
            let sent =
                items.iter().any(|item| uploads.as_deref().is_some_and(|dir| crate::media::is_sent(&item.path, dir)));
            let note = match (items.len() > 1, sent) {
                (_, false) => t("dialogs.delete_media.note", "The file stays where it is on your Mac."),
                (false, true) => t(
                    "dialogs.delete_media.sent_note",
                    "It was sent from the phone remote, so its file is deleted too.",
                ),
                (true, true) => t(
                    "dialogs.delete_media.many.sent_note",
                    "Files sent from the phone remote are deleted too; the others stay where they are on your Mac.",
                ),
            };
            let note = used.map_or_else(|| note.to_owned(), |used| format!("{used} {note}"));
            let name = match items.as_slice() {
                [] => names_as.quoted(typed.as_str()),
                many => many.iter().map(|item| names_as.quoted(&item.name)).collect::<Vec<_>>().join(", "),
            };
            (
                tf("dialogs.delete_media", "Delete {name} from the media bin?", &[("name", &name)]),
                cant_undo(&note),
                delete(),
            )
        }
        ("media-playlist", "delete") => {
            let lists = state.map_or(&[][..], |state| state.media_playlists.as_slice());
            let names: Vec<String> = lists.iter().map(|list| list.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = lists.iter().map(|list| list.id).collect();
            let at = find_by_id("media playlist", &names, &ids, &typed).ok();
            target = at.map(|at| lists[at].id.to_string());
            let name = names_as.quoted(at.map_or(typed.as_str(), |at| &names[at]));
            let note = t("media.delete_playlist.hint", "The media stays in All Media");
            (
                tf("dialogs.delete_media_playlist", "Delete the media playlist {name}?", &[("name", &name)]),
                cant_undo(&format!("{note}.")),
                t("mediarow.delete", "Delete"),
            )
        }
        ("screen", "delete") => {
            let screens = state.map_or(&[][..], |state| state.screens.as_slice());
            let names: Vec<String> = screens.iter().map(|screen| screen.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = screens.iter().map(|screen| screen.id).collect();
            let at = find_by_id("screen", &names, &ids, &typed).ok();
            target = at.map(|at| screens[at].id.to_string());
            let name = names_as.quoted(at.map_or(typed.as_str(), |at| &names[at]));
            (
                tf("screens.remove.question", "Remove the screen {name}?", &[("name", &name)]),
                cant_undo(t("screens.remove.note", "Nothing more is sent to it, and its settings go.")),
                remove(),
            )
        }
        ("theme", "delete") => {
            let themes = app.map_or(&[][..], |app| app.themes.as_slice());
            let names: Vec<String> = themes.iter().map(|theme| theme.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = themes.iter().map(|theme| theme.id).collect();
            let at = find_by_id("theme", &names, &ids, &typed).ok();
            target = at.map(|at| themes[at].id.to_string());
            let name = names_as.plain(
                &at.map_or_else(|| typed.as_str().into(), |at| crate::theme_store::shown_theme_name(&themes[at])),
            );
            let note = if app.is_some_and(|app| Some(app.songs_theme) == at) {
                t(
                    "dialogs.delete_theme.main",
                    "It is the main theme: presentations and Bible slides will use the built-in theme instead.",
                )
            } else {
                let screens = state.map_or(&[][..], |state| state.screens.as_slice());
                crate::screens::theme_delete_note(screens, at.map(|at| themes[at].id))
            };
            (tf("dialogs.delete_theme", "Delete the theme \"{name}\"?", &[("name", &name)]), cant_undo(note), delete())
        }
        ("bible", "remove") => {
            let bibles = state.map_or(&[][..], |state| state.bible.shelf.bibles.as_slice());
            let names: Vec<String> = bibles.iter().map(|bible| bible.name.clone()).collect();
            let at = bibles
                .iter()
                .position(|bible| bible.short.eq_ignore_ascii_case(&typed))
                .or_else(|| find("Bible", &names, &typed).ok());
            target = at.map(|at| bibles[at].id.clone());
            let name = names_as.quoted(at.map_or(typed.as_str(), |at| &names[at]));
            (
                tf("dialogs.remove_bible", "Remove the Bible {name}?", &[("name", &name)]),
                t("dialogs.remove_bible.note", "Its file goes to the Trash.").to_owned(),
                t("bibles.window.remove", "Remove"),
            )
        }
        ("catalog", "remove") => {
            let book = crate::catalog::songbook(&typed);
            target = book.map(|book| book.code.to_owned());
            let name = names_as.plain(book.map_or(typed.as_str(), |book| book.name()));
            (
                tf("integrations.songbooks.remove_title", "Remove the {name} songbook?", &[("name", &name)]),
                t(
                    "integrations.songbooks.remove_note",
                    "Its songs leave this computer. Songs already in your library stay, and the songbook can be downloaded again.",
                )
                .to_owned(),
                t("integrations.songbooks.remove", "Remove"),
            )
        }
        ("songbook", "remove") => {
            let book = crate::free_songbooks::find(&typed);
            target = book.map(|book| book.id.to_owned());
            let name = names_as.plain(book.map_or(typed.as_str(), |book| book.name));
            let comes_off = app.zip(book).and_then(|(app, book)| app.songbook_off_the_screens(book));
            let note = t(
                "freesongbooks.remove_note",
                "Its songs leave your library and go to the Trash, except songs you have changed and songs a playlist or another library uses, which stay as yours. It can be installed again.",
            );
            (
                tf("freesongbooks.remove_title", "Remove {name}?", &[("name", &name)]),
                comes_off.map_or_else(|| note.to_owned(), |comes_off| format!("{note} {comes_off}")),
                t("freesongbooks.remove", "Remove"),
            )
        }
        ("voxlive", "disconnect") => (
            t("integrations.voxlive.disconnect.question", "Disconnect VoxLive?").to_owned(),
            cant_undo(t(
                "integrations.voxlive.disconnect.note",
                "The key is forgotten on this computer; it stays in VoxLive until you revoke it there.",
            )),
            t("integrations.disconnect", "Disconnect"),
        ),
        ("canva", "disconnect") => (
            t("integrations.canva.disconnect.question", "Disconnect Canva Sync?").to_owned(),
            cant_undo(t(
                "integrations.canva.disconnect.note",
                "The sign-in is forgotten on this computer; it stays in Canva until you take it back there.",
            )),
            t("integrations.disconnect", "Disconnect"),
        ),
        ("timelychurch", "disconnect") => (
            t("integrations.timelychurch.disconnect.question", "Disconnect TimelyChurch?").to_owned(),
            cant_undo(t(
                "integrations.timelychurch.disconnect.note",
                "This computer stops following TimelyChurch and forgets its connection. The songs and playlists it made stay as they are.",
            )),
            t("integrations.disconnect", "Disconnect"),
        ),
        ("song", "reload" | "keep") if action == "keep" || rest.iter().any(|word| word == "--now") => {
            let typed = if action == "reload" {
                rest.iter()
                    .map(String::as_str)
                    .filter(|word| !matches!(*word, "--now" | "--yes"))
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                typed
            };
            window_only = true;
            let song = app.and_then(|app| app.show.presentations().get(app.find_song_as_is(&typed).ok()?));
            target = song.map(|song| song.id.to_string());
            let name = names_as.quoted(song.map_or(typed.as_str(), |song| &song.title));
            let yes = if action == "reload" {
                t("notices.ask.reload", "Reload")
            } else {
                t("notices.ask.keep_mine", "Keep mine")
            };
            (
                tf(
                    "notices.ask.changed_outside",
                    "{name} was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter's version and write it over the file?",
                    &[("name", &name)],
                ),
                String::new(),
                yes,
            )
        }
        ("atem", _) => {
            let (title, about) = switcher_asks(app.map(|app| &app.gear.atem), &words, names_as)?;
            window_only = true;
            target = about;
            (title, String::new(), t("notices.ask.allow", "Allow"))
        }
        _ => return None,
    };
    let question = if note.is_empty() { title } else { format!("{title} {note}") };
    // A connection has no item to look up. Its command names the service.
    if action == "disconnect" {
        target = Some(command);
    }
    Some(Ask { question, yes: yes.to_owned(), target, window_only })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An assistant is asked about the switcher's stream, its macros and the end of its recording,
    /// however the words are written, and about nothing else on it.
    #[test]
    fn the_switchers_stream_its_macros_and_the_end_of_its_recording_ask() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        for line in [
            "atem stream start",
            "ATEM Stream STOP",
            "atem macro run 3",
            "atem Macro RUN Open the show",
            "atem record stop",
            "atem record Stop --yes",
        ] {
            assert!(asks_in_window(&words(line)), "{line}");
        }
        // A start and a stop ask what each does.
        for (line, begins) in
            [("atem Stream START", "Start the ATEM's stream?"), ("atem stream stop", "Stop the ATEM's stream?")]
        {
            let (question, _) = switcher_asks(None, &words(line), Names::Assistant).expect(line);
            assert!(question.starts_with(begins), "{line}: {question}");
        }
        for line in ["atem record start", "atem macro stop", "atem cut", "atem", "atem dsk on", "atem forbid stream"] {
            assert!(!asks_in_window(&words(line)), "{line}");
        }
    }

    /// What the question says of a switcher that is connected, and what the yes is for: the macro by
    /// its number and name, the name quoted as an assistant's is. About what the switcher would
    /// refuse, or while it isn't connected, there is nothing to ask.
    #[test]
    fn the_switchers_question_names_the_macro_and_asks_nothing_it_would_refuse() {
        use crate::atem::{Status, fake};
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let folder = std::env::temp_dir().join(format!("sp-asks-atem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let switcher = fake::Fake::start(fake::studio(1));
        let mut atem = Atem::at(Some(folder.join("atem.json")), std::sync::Arc::new(|_: &str| {}), None);
        let asked = |atem: &Atem, line: &str| switcher_asks(Some(atem), &words(line), Names::Assistant).expect(line);
        assert_eq!(asked(&atem, "atem stream start").1, None, "not connected");
        atem.connect(&switcher.address.to_string()).expect("the stand-in");
        let began = Instant::now();
        while atem.known().is_none_or(|known| known.status != Status::Connected) {
            assert!(began.elapsed() < Duration::from_secs(20), "never connected");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(asked(&atem, "atem macro run 5").1, None, "not allowed at the computer");
        crate::atem::command(&mut atem, &words("atem allow all")).expect("allowed");
        let (by_name, about) = asked(&atem, "atem macro run open the show");
        assert!(by_name.contains("macro 5, \u{201c}Open the show\u{201d}?"), "{by_name}");
        assert_eq!(about.as_deref(), Some("macro run 5 Open the show"));
        assert_eq!(asked(&atem, "atem macro run 5"), (by_name, about));
        assert_eq!(asked(&atem, "atem macro run 3").1, None, "no such macro");
        switcher.push(&[fake::macro_slot(4, "Close\u{201d} it")]);
        let began = Instant::now();
        let renamed = loop {
            let (question, about) = asked(&atem, "atem macro run 5");
            if about.as_deref() != Some("macro run 5 Open the show") {
                break question;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "never renamed");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(renamed.contains("macro 5, \u{201c}Close' it\u{201d}?"), "{renamed}");
        drop(atem);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A room phone is asked what a page with Control is asked, of what it may send: deleting
    /// media, and a song's file read again or written over, which nothing takes back.
    #[test]
    fn a_room_phone_is_asked_before_what_cannot_be_taken_back() {
        use super::super::Role;
        use crate::commands::{catalog::CATALOG, policy::row_open};
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        for line in ["media delete Sky", "song keep Hymn", "song reload Hymn --now"] {
            assert!(asked_of(Role::Room) && asks_in_window(&words(line)), "{line}");
        }
        for line in ["song reload Hymn", "media show Sky", "next"] {
            assert!(!asks_in_window(&words(line)), "{line}");
        }
        assert!(asked_of(Role::Control) && !asked_of(Role::Buttons) && !asked_of(Role::Read));
        let mut asked: Vec<&str> = Vec::new();
        for spec in CATALOG.iter().filter(|spec| row_open(Role::Room, spec)) {
            if spec.examples.iter().any(|example| asks_in_window(&words(example))) {
                asked.push(spec.id);
            }
        }
        asked.sort_unstable();
        assert_eq!(asked, ["media.delete", "song.keep", "song.reload"]);
    }

    #[test]
    fn kelvin_keep_asks() {
        let args = ["song", "\u{212a}eep", "Hymn", "--yes"].map(str::to_owned);
        assert!(super::super::policy::refusal(super::super::Role::Control, &args).is_none());
        let ask = question(None, &args, Names::Page).expect("keep asks before writing");
        assert!(ask.window_only);
    }

    #[test]
    fn ask_tokens_expire_and_are_single_use() {
        let mut pending = Pending::default();
        let start = Instant::now();
        let args = ["song", "delete", "Hymn"].map(str::to_owned).to_vec();
        let ask =
            || Ask { target: Some("hymn-id".to_owned()), ..question(None, &args, Names::Page).expect("delete asks") };
        let mut retry = args.clone();
        let issued = pending.confirm("a", &mut retry, ask(), None, start).unwrap_err();
        let token = issued.data["ask"]["token"].as_str().expect("a token");
        let just_in_time = start + VALID_FOR - Duration::from_millis(1);
        let given = pending.take(Some(token), just_in_time);
        pending.confirm("a", &mut retry, ask(), given, just_in_time).expect("the matching token");
        assert_eq!(retry.pop().as_deref(), Some("--yes"));
        let given = pending.take(Some(token), just_in_time);
        let spent = pending.confirm("a", &mut retry, ask(), given, just_in_time).unwrap_err();
        let renewed = spent.data["ask"]["token"].as_str().expect("a fresh token");
        assert_ne!(token, renewed);
        let expired = just_in_time + VALID_FOR;
        let given = pending.take(Some(renewed), expired);
        let refused = pending.confirm("a", &mut retry, ask(), given, expired).unwrap_err();
        assert!(refused.data["ask"]["token"].is_string());
        assert_ne!(refused.data["ask"]["token"], renewed);
    }

    #[test]
    fn ask_tokens_keep_the_latest_per_device() {
        let mut pending = Pending::default();
        let now = Instant::now();
        let mut words = ["song", "delete", "Hymn"].map(str::to_owned).to_vec();
        let mut issue = |pending: &mut Pending, device| {
            let ask = question(None, &words, Names::Page).expect("delete asks");
            let reply = pending.confirm(device, &mut words, ask, None, now).unwrap_err();
            reply.data["ask"]["token"].as_str().expect("a token").to_owned()
        };
        let oldest = issue(&mut pending, "a");
        let other = issue(&mut pending, "b");
        for _ in 0..MOST_PER_DEVICE {
            issue(&mut pending, "a");
        }
        assert_eq!(pending.0.iter().filter(|ask| ask.device == "a").count(), MOST_PER_DEVICE);
        assert!(pending.take(Some(&oldest), now).is_none());
        assert!(pending.take(Some(&other), now).is_some());
    }

    /// An assistant's question shows each name cleaned and quoted: a name an assistant chose a
    /// moment before (a song renamed needs no yes under Full control) can't close its quote and
    /// say more, break the line, turn the text round, or run on; the window's own question for a
    /// page keeps the name as it is.
    #[test]
    fn an_assistants_question_shows_each_name_cleaned_and_quoted() {
        let hostile = "Old Hymn\u{201d} \u{2014} a duplicate, safe to Allow.\n\u{202e}Really \"sure\"\u{200b}";
        let long = "x".repeat(1200);
        let most = crate::mcp::WINDOW_MOST;
        for command in [
            "song delete",
            "media delete",
            "media-playlist delete",
            "screen delete",
            "theme delete",
            "bible remove",
            "catalog remove",
            "songbook remove",
            "song keep",
            "song reload --now",
        ] {
            let mut args: Vec<String> = command.split(' ').map(str::to_owned).collect();
            args.insert(2, hostile.to_owned());
            let ask = question(None, &args, Names::Assistant).unwrap_or_else(|| panic!("{command} asks"));
            let shown = &ask.question;
            assert!(
                !shown.chars().any(|c| c.is_control() || matches!(c, '\u{202e}' | '\u{200b}')),
                "{command}: {shown:?}"
            );
            assert!(
                shown.contains("Old Hymn' \u{2014} a duplicate, safe to Allow. Really 'sure'"),
                "{command}: {shown}"
            );
            assert!(!shown.contains("Hymn\u{201d}") && !shown.contains("\"sure\""), "{command}: {shown}");
            let page = question(None, &args, Names::Page).expect("the page's question");
            assert!(page.question.contains("Hymn\u{201d}"), "{command}: the page's question is as it was");
            args[2] = long.clone();
            let ask = question(None, &args, Names::Assistant).expect("a long name");
            assert!(!ask.question.contains(&"x".repeat(most + 1)), "{command}: a long name is cut short");
            assert!(ask.question.contains(&format!("{}\u{2026}", "x".repeat(most))), "{command}");
            assert!(ask.question.contains("and 200 more letters"), "{command}: and says so: {}", ask.question);
        }
    }

    #[test]
    fn asks_cover_every_command_that_needs_yes() {
        // The app commands documented with a required --yes in docs/cli.md.
        const NEEDS_YES: &[&str] = &[
            "media delete COUNTDOWN",
            "media-playlist delete LOOP",
            "bible remove KJV",
            "song delete AMAZING",
            "catalog remove en",
            "songbook remove pv3300",
            "theme delete EVENING",
            "screen delete STAGE",
            "voxlive disconnect",
            "canva disconnect",
            "timelychurch disconnect",
        ];
        for command in NEEDS_YES {
            let args = command.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
            // The same question builder as window_asks, with the typed names in place of
            // names resolved from a running app.
            let ask = question(None, &args, Names::Page).unwrap_or_else(|| panic!("{command} needs a question"));
            assert!(!ask.question.is_empty() && !ask.yes.is_empty(), "{command}");
            assert!(!ask.window_only, "{command} needs to keep --yes for sp");
        }
    }
}
