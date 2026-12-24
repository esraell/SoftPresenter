//! Settings › About's two rows, Go back to the last version and Safety copies, and the window
//! they open over it: the list of copies, and the question before one is put back or the version
//! before is gone back to. It says what will happen, what stays and what doesn't, before anything
//! does; the keys that restart SoftPresenter are greyed while anything is on the screens.

use egui::{Align, Color32, FontId, Layout, Rect, Sense, pos2, vec2};

use super::app::{self, Doing, Way, Wish};
use super::{Copy, Why};
use crate::home::HomeState;
use crate::home::settings::parts;
use crate::i18n::{t, tf};
use crate::kit;
use crate::quick_help::Hint;
use crate::studio::{Flat, TEXT, TEXT_DIM, TEXT_FAINT, flat_button, semibold};

/// What the window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    List,
    /// The question before this copy is put back.
    PutBack(Copy),
    /// The question before the version before is gone back to.
    GoBack,
}

/// The window's state, kept with the rest of the window's.
#[derive(Default)]
pub struct View {
    page: Option<Page>,
    /// Going back, the songs and settings are put back too.
    with_data: bool,
    /// What the window asked for, done by the app's loop (`App::safety_tick`).
    pub wish: Option<Wish>,
}

impl View {
    pub fn is_open(&self) -> bool {
        self.page.is_some()
    }

    pub fn open_list(&mut self) {
        app::read_again();
        self.page = Some(Page::List);
    }

    pub fn open_go_back(&mut self) {
        app::seen();
        self.with_data = false;
        self.page = Some(Page::GoBack);
    }

    /// Testing aid: the question before the newest copy there is is put back.
    pub fn open_put_back(&mut self) {
        self.page = app::info().and_then(|info| info.copies.first().cloned()).map(Page::PutBack);
    }

    /// Testing aid: with the songs and settings put back too.
    pub fn choose_data(&mut self) {
        self.with_data = true;
    }

    pub fn close(&mut self) {
        self.page = None;
    }
}

/// The two rows under Updates.
pub fn rows(ui: &mut egui::Ui, state: &mut HomeState) {
    let info = app::info().unwrap_or_default();
    let label = t("safety.go_back.label", "Go back to the last version");
    let words = t("safety.go_back.key", "Go Back\u{2026}");
    let size = parts::key_size(ui, words);
    match &info.before {
        Some((version, _)) => {
            let note = tf(
                "safety.go_back.about",
                "If this version lets you down: SoftPresenter {version}. It says what stays before anything changes.",
                &[("version", version)],
            );
            parts::row(ui, label, &note, size, |ui, place| {
                if parts::key(ui, place, ui.scope_id().with("go back"), words, false).hint(&note).clicked() {
                    state.safety.open_go_back();
                }
            });
        }
        None => {
            let note = app::nothing_before_words();
            parts::row_greyed(ui, label, note, size, |ui, place| {
                let id = ui.scope_id().with("go back");
                flat_button(ui, place, id, words, FontId::proportional(12.5), Flat::Plain, false).hint(note);
            });
        }
    }
    let note = t(
        "safety.about",
        "Your songs, playlists, themes and settings are copied before every update, and the last three copies are kept. Pictures, videos and Bibles aren\u{2019}t copied.",
    );
    let note = match info.room {
        0 => note.to_owned(),
        room => {
            let size = (room / 1_000_000).max(1).to_string();
            format!("{note} {}", tf("safety.room", "The copies take {size} MB.", &[("size", &size)]))
        }
    };
    let words = t("safety.key", "See the Copies\u{2026}");
    let size = parts::key_size(ui, words);
    parts::row(ui, t("safety.title", "Safety copies"), &note, size, |ui, place| {
        if parts::key(ui, place, ui.scope_id().with("safety copies"), words, false).hint(&note).clicked() {
            state.safety.open_list();
        }
    });
}

/// How wide the window is inside its frame, and the most the list is tall.
const INSIDE: f32 = 540.0;
const LIST_HIGH: f32 = 300.0;

/// What a key of the window does.
enum Press {
    Close,
    Back,
    Ask(Copy),
    Wish(Wish),
    Open(String),
    Copy(String),
}

/// The window, over Settings, while it is open.
pub fn window(ctx: &egui::Context, state: &mut HomeState) {
    let Some(page) = state.safety.page.clone() else { return };
    let info = app::info().unwrap_or_default();
    let doing = app::doing();
    let form = state.clock.known().clone();
    let busy = matches!(doing, Doing::Downloading { .. } | Doing::Checking | Doing::Copying | Doing::Leaving);
    let live = !app::on_screen().is_empty();
    let mut press = None;
    kit::sheet(ctx, egui::Id::unique("safety copies"), vec2(0.0, -20.0), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.set_width(INSIDE);
        let title = match &page {
            Page::List => t("safety.title", "Safety copies").to_owned(),
            Page::PutBack(_) => t("safety.put_back.title", "Put this copy back?").to_owned(),
            Page::GoBack => {
                let version = info.before.as_ref().map_or("", |(version, _)| version);
                tf("safety.go_back.title", "Go back to SoftPresenter {version}?", &[("version", version)])
            }
        };
        let (head, _) = ui.allocate_exact_size(vec2(INSIDE, 30.0), Sense::hover());
        kit::sheet_title(ui, head.left_center(), &title);
        if !busy {
            let close = Rect::from_min_size(pos2(head.max.x - 30.0, head.min.y), vec2(30.0, 30.0));
            let id = ui.scope_id().with("close safety copies");
            if kit::sheet_close(ui, close, id).hint(t("settings.whats_new.close", "Close (Esc)")).clicked() {
                press = Some(Press::Close);
            }
        }
        ui.add_space(8.0);
        let asked = match &page {
            Page::List => list(ui, &info, &form),
            Page::PutBack(copy) => {
                lines(ui, &app::put_back_words(copy, &form));
                question(
                    ui,
                    &doing,
                    live,
                    t("safety.put_back.do", "Put Back and Restart"),
                    t(
                        "safety.put_back.do.hint",
                        "Copy everything as it is now, put this copy back and start SoftPresenter again.",
                    ),
                    Wish::PutBack(copy.name.clone()),
                    None,
                )
            }
            Page::GoBack => go_back(ui, &info, &doing, live, &mut state.safety.with_data, &form),
        };
        press = press.take().or(asked);
    });
    if press.is_none() && !busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        press = Some(Press::Close);
    }
    match press {
        None => {}
        Some(Press::Close) => {
            app::seen();
            state.safety.close();
        }
        Some(Press::Back) => {
            app::seen();
            state.safety.page = Some(Page::List);
        }
        Some(Press::Ask(copy)) => state.safety.page = Some(Page::PutBack(copy)),
        Some(Press::Wish(wish)) => {
            state.safety.wish = Some(wish);
            crate::updates::wake();
        }
        Some(Press::Copy(words)) => ctx.copy_text(words),
        Some(Press::Open(page)) => {
            if let Err(e) = crate::canva::open_page(&page) {
                state.notices.trouble(tf(
                    "settings.about.not_opened",
                    "Could not open the web page: {error}",
                    &[("error", &e.to_string())],
                ));
            }
        }
    }
}

/// Sentences, each its own paragraph.
fn lines(ui: &mut egui::Ui, words: &[String]) {
    for line in words {
        paragraph(ui, line, TEXT_DIM);
    }
}

fn paragraph(ui: &mut egui::Ui, words: &str, ink: Color32) {
    ui.add(egui::Label::new(egui::RichText::new(words).size(13.0).color(ink)).wrap());
    ui.add_space(9.0);
}

/// The copies, each with what it is and its key.
fn list(ui: &mut egui::Ui, info: &app::Info, form: &crate::clock::TimeForm) -> Option<Press> {
    let copies = &info.copies;
    let mut press = None;
    if copies.is_empty() {
        paragraph(ui, app::none_words(), TEXT_DIM);
    }
    let words = t("safety.put_back", "Put Back\u{2026}");
    let size = parts::key_size(ui, words);
    egui::ScrollArea::vertical().id_salt("safety copies").max_height(LIST_HIGH).auto_shrink([false, true]).show(
        ui,
        |ui| {
            ui.set_width(INSIDE - 10.0);
            for (at, copy) in copies.iter().enumerate() {
                let hint = t("safety.put_back.hint", "Say what putting this copy back does, and ask first.");
                let draw = |ui: &mut egui::Ui, place: Rect| {
                    let id = ui.scope_id().with(("put back", &copy.name));
                    if parts::key(ui, place, id, words, false).hint(hint).clicked() {
                        press = Some(Press::Ask(copy.clone()));
                    }
                };
                let (when, what) = (app::when_words(copy.record.made, form), app::what_words(copy));
                if at == 0 {
                    parts::row_unlined(ui, &when, &what, size, draw);
                } else {
                    parts::row(ui, &when, &what, size, draw);
                }
            }
        },
    );
    if copies.iter().any(|copy| copy.record.why != Why::Update) {
        ui.add_space(6.0);
        paragraph(
            ui,
            t(
                "safety.kept_since",
                "Of the copies made before something was put back, or before going back, the last five are kept.",
            ),
            TEXT_FAINT,
        );
    }
    if info.kept > 0 {
        ui.add_space(6.0);
        paragraph(
            ui,
            &tf(
                "safety.kept_programs",
                "To go back without the internet, SoftPresenter also keeps the downloads of this version and the one before: {size} MB. Older ones are deleted.",
                &[("size", &(info.kept / 1_000_000).max(1).to_string())],
            ),
            TEXT_FAINT,
        );
    }
    press
}

/// The question before going back: what it does, whether the songs and settings go back too, and
/// how it stands.
fn go_back(
    ui: &mut egui::Ui,
    info: &app::Info,
    doing: &Doing,
    live: bool,
    with_data: &mut bool,
    form: &crate::clock::TimeForm,
) -> Option<Press> {
    let Some((version, way)) = &info.before else {
        paragraph(ui, app::nothing_before_words(), TEXT_DIM);
        return None;
    };
    let said = app::go_back_words(version);
    // The copy made when this version took that one's place.
    let its = info.copies.iter().find(|copy| copy.record.why == Why::Update && copy.record.from == *version);
    match way {
        Way::Itself { kept } => {
            let data = its.filter(|_| *with_data);
            paragraph(ui, &said[0], TEXT_DIM);
            match data {
                None => lines(ui, &said[1..]),
                Some(copy) => lines(
                    ui,
                    &[
                        tf(
                            "safety.go_back.data.what",
                            "Songs, playlists, themes and settings go back to how they were on {when}.",
                            &[("when", &app::when_words(copy.record.made, form))],
                        ),
                        t(
                            "safety.go_back.data.since",
                            "What you did since is not lost: everything as it is now is copied first and kept in Safety copies. The earlier version may not have that list; update again to use it.",
                        )
                        .to_owned(),
                        app::stays_words().to_owned(),
                    ],
                ),
            }
            if let Some(copy) = its {
                let label = t("safety.go_back.data", "Put the songs and settings back too");
                let note = tf(
                    "safety.go_back.data.about",
                    "Only if the update spoiled them. The copy is from {when}.",
                    &[("when", &app::when_words(copy.record.made, form))],
                );
                parts::row(ui, label, &note, parts::on_off_size(ui), |ui, place| {
                    let id = ui.scope_id().with("safety with data");
                    if parts::on_off(ui, place, id, *with_data).hint(&note).clicked() {
                        *with_data = !*with_data;
                    }
                });
                ui.add_space(6.0);
            }
            if !kept {
                paragraph(
                    ui,
                    &tf(
                        "safety.go_back.download",
                        "{version} isn\u{2019}t kept on this computer, so it is downloaded first (about 100 MB).",
                        &[("version", version)],
                    ),
                    TEXT_FAINT,
                );
            }
            let with_data = data.map(|copy| copy.name.clone());
            let anyway = with_data.is_none().then_some(Wish::GoBack { with_data: None, anyway: true });
            question(
                ui,
                doing,
                live,
                t("safety.go_back.do", "Go Back and Restart"),
                t(
                    "safety.go_back.do.hint",
                    "Copy everything as it is now, then start SoftPresenter again as the earlier version.",
                ),
                Wish::GoBack { with_data, anyway: false },
                anyway,
            )
        }
        Way::System(command) => {
            lines(ui, &said[1..]);
            paragraph(
                ui,
                t(
                    "safety.go_back.system",
                    "On this computer the system puts versions in. Quit SoftPresenter, then type this in a terminal:",
                ),
                TEXT_DIM,
            );
            ui.add(egui::Label::new(egui::RichText::new(command).font(crate::studio::fixed(12.5)).color(TEXT)).wrap());
            ui.add_space(12.0);
            let words = t("safety.go_back.copy_command", "Copy the Command");
            foot(
                ui,
                None,
                &[(
                    words,
                    t("safety.go_back.copy_command.hint", "Copy it, to paste in the terminal."),
                    Flat::Amber,
                    true,
                )],
            )
            .map(|_| Press::Copy(command.clone()))
        }
        Way::Page(page) => {
            lines(ui, &said[1..]);
            paragraph(
                ui,
                t(
                    "safety.go_back.page",
                    "This copy of SoftPresenter can\u{2019}t replace itself. Quit it, then put the earlier version in from its download page.",
                ),
                TEXT_DIM,
            );
            let words = t("settings.updates.open", "Open the Download Page");
            foot(
                ui,
                None,
                &[(words, t("safety.go_back.page.hint", "Open the earlier version\u{2019}s page."), Flat::Amber, true)],
            )
            .map(|_| Press::Open(page.clone()))
        }
    }
}

/// How it stands (or that something is on the screens), and the keys: the one that does it and
/// Cancel; while something is under way, Cancel alone; after a failure, trying again, or going on
/// `anyway` where nothing can be lost by it.
fn question(
    ui: &mut egui::Ui,
    doing: &Doing,
    live: bool,
    words: &'static str,
    hint: &'static str,
    wish: Wish,
    anyway: Option<Wish>,
) -> Option<Press> {
    let cancel = t("settings.updates.cancel", "Cancel");
    let stop = |ui: &mut egui::Ui, said: &str| {
        let hint = t("safety.stop.hint", "Stop. Nothing is changed.");
        foot(ui, Some((said, TEXT)), &[(cancel, hint, Flat::Plain, true)]).map(|_| Press::Wish(Wish::Stop))
    };
    let again = t("settings.updates.again", "Try Again");
    match doing {
        Doing::Downloading { done, total } => {
            let megabytes = |bytes: u64| (bytes / 1_000_000).to_string();
            let said = if *total == 0 {
                t("safety.doing.asking", "Looking for the earlier version\u{2026}").to_owned()
            } else {
                tf(
                    "safety.doing.downloading",
                    "Downloading the earlier version: {done} of {total} MB",
                    &[("done", &megabytes(*done)), ("total", &megabytes(*total))],
                )
            };
            stop(ui, &said)
        }
        Doing::Checking => stop(ui, t("safety.doing.checking", "Checking the earlier version\u{2026}")),
        Doing::Copying => stop(ui, t("safety.doing.copying", "Copying your songs and settings first\u{2026}")),
        Doing::Leaving => {
            foot(ui, Some((t("safety.doing.leaving", "SoftPresenter closes now and opens again\u{2026}"), TEXT)), &[]);
            None
        }
        Doing::NoProgram(why) => {
            let said = tf(
                "safety.doing.no_program",
                "The earlier version couldn\u{2019}t be fetched: {why}. Nothing was changed.",
                &[("why", why)],
            );
            foot(ui, Some((&said, TEXT)), &[(again, hint, Flat::Plain, !live)]).map(|_| Press::Wish(wish))
        }
        Doing::NotCopied(why) => {
            let said = tf(
                "safety.doing.not_copied",
                "Your songs and settings couldn\u{2019}t be copied first: {why}. Nothing was changed.",
                &[("why", why.words())],
            );
            let mut keys = vec![(again, hint, Flat::Plain, !live)];
            if anyway.is_some() {
                keys.push((
                    t("safety.go_back.anyway", "Go Back Anyway"),
                    t(
                        "safety.go_back.anyway.hint",
                        "Go back without a copy. Settings the earlier version doesn\u{2019}t know may be lost.",
                    ),
                    Flat::Plain,
                    !live,
                ));
            }
            match foot(ui, Some((&said, TEXT)), &keys) {
                Some(0) => Some(Press::Wish(wish)),
                Some(_) => anyway.map(Press::Wish),
                None => None,
            }
        }
        Doing::Nothing => {
            let on_screen = live.then(app::on_screen_words);
            let keys = [
                (cancel, t("safety.cancel.hint", "Leave everything as it is."), Flat::Plain, true),
                (words, hint, Flat::Amber, !live),
            ];
            match foot(ui, on_screen.as_deref().map(|said| (said, TEXT)), &keys) {
                Some(0) => Some(if matches!(wish, Wish::PutBack(_)) { Press::Back } else { Press::Close }),
                Some(_) => Some(Press::Wish(wish)),
                None => None,
            }
        }
    }
}

/// The window's foot: what is to be said, then the keys at the right in their order. The one
/// clicked, if any.
fn foot(
    ui: &mut egui::Ui,
    said: Option<(&str, Color32)>,
    keys: &[(&'static str, &'static str, Flat, bool)],
) -> Option<usize> {
    ui.add_space(6.0);
    if let Some((words, ink)) = said {
        ui.add(egui::Label::new(egui::RichText::new(words).font(semibold(13.0)).color(ink)).wrap());
        ui.add_space(10.0);
    }
    let mut clicked = None;
    ui.allocate_ui_with_layout(vec2(INSIDE, 30.0), Layout::right_to_left(Align::Center), |ui| {
        for (at, (words, hint, look, enabled)) in keys.iter().enumerate().rev() {
            let (place, _) = ui.allocate_exact_size(parts::key_size(ui, words), Sense::hover());
            let id = ui.scope_id().with(("safety key", *words));
            let response = flat_button(ui, place, id, words, FontId::proportional(12.5), *look, *enabled).hint(*hint);
            if crate::studio::press_taken(ui, id, *words, response.clicked()) {
                clicked = Some(at);
            }
            ui.add_space(8.0);
        }
    });
    clicked
}
