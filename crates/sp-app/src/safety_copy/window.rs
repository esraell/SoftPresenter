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
    /// The question has just been opened: the key that restarts takes no press for a moment.
    fresh: bool,
    /// What the window asked for, done by the app's loop (`App::safety_tick`).
    pub wish: Option<Wish>,
}

impl View {
    pub fn is_open(&self) -> bool {
        self.page.is_some()
    }

    pub fn open_list(&mut self) {
        app::seen();
        app::read_again();
        self.page = Some(Page::List);
    }

    pub fn open_go_back(&mut self) {
        app::seen();
        self.with_data = false;
        self.fresh = true;
        self.page = Some(Page::GoBack);
    }

    /// Testing aid: the question before the newest copy there is is put back.
    pub fn open_put_back(&mut self) {
        if let Some(copy) = app::info().and_then(|info| info.copies.first().cloned()) {
            self.ask(copy);
        }
    }

    /// The question before `copy` is put back. How something else ended is no part of it.
    fn ask(&mut self, copy: Copy) {
        app::seen();
        self.fresh = true;
        self.page = Some(Page::PutBack(copy));
    }

    /// Testing aid: with the songs and settings put back too.
    pub fn choose_data(&mut self) {
        self.with_data = true;
    }

    pub fn close(&mut self) {
        self.page = None;
    }
}

/// What is said while the copies, and the version before, are still being read.
fn looking_words() -> &'static str {
    t("settings.find.about.looking", "Looking\u{2026}")
}

/// The two rows under Updates.
pub fn rows(ui: &mut egui::Ui, state: &mut HomeState) {
    rows_of(ui, state, app::info().as_deref());
}

/// The rows, with what there is to go back to; `None` while that is still being read.
fn rows_of(ui: &mut egui::Ui, state: &mut HomeState, info: Option<&app::Info>) {
    let label = t("safety.go_back.label", "Go back to the last version");
    let words = t("safety.go_back.key", "Go Back\u{2026}");
    let size = parts::key_size(ui, words);
    match info.and_then(|info| info.before.as_ref()) {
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
            let note = if info.is_some() { app::nothing_before_words() } else { looking_words() };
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
    let note = match info.map_or(0, |info| info.room) {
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

/// How wide the window is inside its frame, and what is said in it (the rest is a scroll bar's).
const INSIDE: f32 = 540.0;
const WORDS: f32 = INSIDE - 10.0;
/// How far above the middle it stands.
const RAISED: f32 = 20.0;
/// The least height of what is between its title and its keys.
const LEAST: f32 = 60.0;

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
    draw(ctx, state, app::info().as_deref(), &app::doing(), !app::on_screen().is_empty());
}

/// The window, with what there is to go back to (`None` while that is still being read), what is
/// under way, and whether anything is on the screens. Its title and its keys are always in sight:
/// what is between them scrolls when the operator's window is too low for it.
fn draw(ctx: &egui::Context, state: &mut HomeState, info: Option<&app::Info>, doing: &Doing, live: bool) {
    let Some(page) = state.safety.page.clone() else { return };
    let fresh = std::mem::take(&mut state.safety.fresh);
    let form = state.clock.known().clone();
    let busy = matches!(doing, Doing::Downloading { .. } | Doing::Checking | Doing::Copying | Doing::Leaving);
    let mut press = None;
    kit::sheet(ctx, egui::Id::unique("safety copies"), vec2(0.0, -RAISED), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.set_width(INSIDE);
        let title = match &page {
            Page::List => t("safety.title", "Safety copies").to_owned(),
            Page::PutBack(_) => t("safety.put_back.title", "Put this copy back?").to_owned(),
            Page::GoBack => {
                let version = info.and_then(|info| info.before.as_ref()).map_or("", |(version, _)| version);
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
        let foot = match &page {
            Page::List => None,
            Page::PutBack(copy) => Some(question(
                doing,
                live,
                t("safety.put_back.do", "Put Back and Restart"),
                t(
                    "safety.put_back.do.hint",
                    "Copy everything as it is now, put this copy back and start SoftPresenter again.",
                ),
                &Wish::PutBack(copy.name.clone()),
                None,
            )),
            Page::GoBack => info.and_then(|info| go_back_foot(info, doing, live, state.safety.with_data)),
        };
        // The window's height, less what it is raised by (twice, as it is placed by its middle), 12
        // over and under it, its frame's 30, and its title.
        let around = 2.0 * RAISED + 24.0 + 30.0 + 38.0 + foot.as_ref().map_or(0.0, |foot| foot.tall(ui));
        let most = (ui.ctx().content_rect().height() - around).max(LEAST);
        let which = match &page {
            Page::List => 0,
            Page::PutBack(_) => 1,
            Page::GoBack => 2,
        };
        // (With the least height, as the sheet gives its content the height it had last.)
        let asked = egui::ScrollArea::vertical()
            .id_salt(("safety copies", which))
            .max_height(most)
            .min_scrolled_height(most)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(WORDS);
                match (&page, info) {
                    (Page::PutBack(copy), _) => lines(ui, &app::put_back_words(copy, &form)),
                    (_, None) => paragraph(ui, looking_words(), TEXT_DIM),
                    (Page::List, Some(info)) => return list(ui, info, &form),
                    (Page::GoBack, Some(info)) => go_back(ui, info, &mut state.safety.with_data, &form),
                }
                None
            })
            .inner;
        press = press.take().or(asked).or(foot.and_then(|foot| foot.show(ui, fresh)));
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
        Some(Press::Ask(copy)) => state.safety.ask(copy),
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

/// The copy made when this version took `version`'s place.
fn its_copy<'a>(info: &'a app::Info, version: &str) -> Option<&'a Copy> {
    info.copies.iter().find(|copy| copy.record.why == Why::Update && copy.record.from == version)
}

/// What going back does, and whether the songs and settings go back too.
fn go_back(ui: &mut egui::Ui, info: &app::Info, with_data: &mut bool, form: &crate::clock::TimeForm) {
    let Some((version, way)) = &info.before else {
        paragraph(ui, app::nothing_before_words(), TEXT_DIM);
        return;
    };
    let said = app::go_back_words(version);
    let its = its_copy(info, version);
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
            ui.add_space(6.0);
        }
        Way::Page(_) => {
            lines(ui, &said[1..]);
            paragraph(
                ui,
                t(
                    "safety.go_back.page",
                    "This copy of SoftPresenter can\u{2019}t replace itself. Quit it, then put the earlier version in from its download page.",
                ),
                TEXT_DIM,
            );
        }
    }
}

/// The keys under it; none with no version to go back to.
fn go_back_foot(info: &app::Info, doing: &Doing, live: bool, with_data: bool) -> Option<Foot> {
    let (version, way) = info.before.as_ref()?;
    Some(match way {
        Way::Itself { .. } => {
            let with_data = its_copy(info, version).filter(|_| with_data).map(|copy| copy.name.clone());
            let anyway = with_data.is_none().then_some(Wish::GoBack { with_data: None, anyway: true });
            question(
                doing,
                live,
                t("safety.go_back.do", "Go Back and Restart"),
                t(
                    "safety.go_back.do.hint",
                    "Copy everything as it is now, then start SoftPresenter again as the earlier version.",
                ),
                &Wish::GoBack { with_data, anyway: false },
                anyway,
            )
        }
        Way::System(command) => Foot::of(FootKey {
            words: t("safety.go_back.copy_command", "Copy the Command"),
            hint: t("safety.go_back.copy_command.hint", "Copy it, to paste in the terminal."),
            look: Flat::Amber,
            enabled: true,
            press: Press::Copy(command.clone()),
        }),
        Way::Page(page) => Foot::of(FootKey {
            words: t("settings.updates.open", "Open the Download Page"),
            hint: t("safety.go_back.page.hint", "Open the earlier version\u{2019}s page."),
            look: Flat::Amber,
            enabled: true,
            press: Press::Open(page.clone()),
        }),
    })
}

/// How it stands (or that something is on the screens), and the keys: the one that does it and
/// Cancel; while something is under way, Cancel alone; after a failure, trying again, or going on
/// `anyway` where nothing can be lost by it.
fn question(
    doing: &Doing,
    live: bool,
    words: &'static str,
    hint: &'static str,
    wish: &Wish,
    anyway: Option<Wish>,
) -> Foot {
    let cancel = t("settings.updates.cancel", "Cancel");
    let key = |words, hint, look, enabled, press| FootKey { words, hint, look, enabled, press };
    let stop = |said: String| {
        let hint = t("safety.stop.hint", "Stop. Nothing is changed.");
        Foot { said: Some(said), keys: vec![key(cancel, hint, Flat::Plain, true, Press::Wish(Wish::Stop))] }
    };
    let again = || key(t("settings.updates.again", "Try Again"), hint, Flat::Plain, !live, Press::Wish(wish.clone()));
    match doing {
        Doing::Downloading { done, total } => {
            let megabytes = |bytes: u64| (bytes / 1_000_000).to_string();
            stop(if *total == 0 {
                t("safety.doing.asking", "Looking for the earlier version\u{2026}").to_owned()
            } else {
                tf(
                    "safety.doing.downloading",
                    "Downloading the earlier version: {done} of {total} MB",
                    &[("done", &megabytes(*done)), ("total", &megabytes(*total))],
                )
            })
        }
        Doing::Checking => stop(t("safety.doing.checking", "Checking the earlier version\u{2026}").to_owned()),
        Doing::Copying => stop(t("safety.doing.copying", "Copying your songs and settings first\u{2026}").to_owned()),
        Doing::Leaving => Foot {
            said: Some(t("safety.doing.leaving", "SoftPresenter closes now and opens again\u{2026}").to_owned()),
            keys: Vec::new(),
        },
        Doing::NoProgram(why) => Foot {
            said: Some(tf(
                "safety.doing.no_program",
                "The earlier version couldn\u{2019}t be fetched: {why}. Nothing was changed.",
                &[("why", why)],
            )),
            keys: vec![again()],
        },
        Doing::NotCopied(why) => {
            let mut keys = vec![again()];
            if let Some(anyway) = anyway {
                keys.push(key(
                    t("safety.go_back.anyway", "Go Back Anyway"),
                    t(
                        "safety.go_back.anyway.hint",
                        "Go back without a copy. Settings the earlier version doesn\u{2019}t know may be lost.",
                    ),
                    Flat::Plain,
                    !live,
                    Press::Wish(anyway),
                ));
            }
            Foot {
                said: Some(tf(
                    "safety.doing.not_copied",
                    "Your songs and settings couldn\u{2019}t be copied first: {why}. Nothing was changed.",
                    &[("why", why.words())],
                )),
                keys,
            }
        }
        Doing::Nothing => {
            let leaves = if matches!(wish, Wish::PutBack(_)) { Press::Back } else { Press::Close };
            Foot {
                said: live.then(app::on_screen_words),
                keys: vec![
                    key(cancel, t("safety.cancel.hint", "Leave everything as it is."), Flat::Plain, true, leaves),
                    key(words, hint, Flat::Amber, !live, Press::Wish(wish.clone())),
                ],
            }
        }
    }
}

/// A key of the window's foot.
struct FootKey {
    words: &'static str,
    hint: &'static str,
    look: Flat,
    enabled: bool,
    press: Press,
}

/// The window's foot: what is to be said, then the keys at the right in their order.
struct Foot {
    said: Option<String>,
    keys: Vec<FootKey>,
}

impl Foot {
    fn of(key: FootKey) -> Foot {
        Foot { said: None, keys: vec![key] }
    }

    /// How tall it is: 6 over it, what is said and 10 under that, and the keys.
    fn tall(&self, ui: &egui::Ui) -> f32 {
        let said = self.said.as_ref().map_or(0.0, |words| {
            ui.painter().layout(words.clone(), semibold(13.0), TEXT, INSIDE).size().y.ceil() + 10.0
        });
        6.0 + said + 30.0
    }

    /// Draws it; what the key clicked does, if one was. With the question just opened (`fresh`), its
    /// key that restarts is one that has just changed (`press_taken`): a slow double-click on the
    /// key that opened it never answers it.
    fn show(self, ui: &mut egui::Ui, fresh: bool) -> Option<Press> {
        ui.add_space(6.0);
        if let Some(words) = self.said {
            ui.add(egui::Label::new(egui::RichText::new(words).font(semibold(13.0)).color(TEXT)).wrap());
            ui.add_space(10.0);
        }
        let mut clicked = None;
        ui.allocate_ui_with_layout(vec2(INSIDE, 30.0), Layout::right_to_left(Align::Center), |ui| {
            for FootKey { words, hint, look, enabled, press } in self.keys.into_iter().rev() {
                let (place, _) = ui.allocate_exact_size(parts::key_size(ui, words), Sense::hover());
                let id = ui.scope_id().with(("safety key", words));
                let response = flat_button(ui, place, id, words, FontId::proportional(12.5), look, enabled).hint(hint);
                if fresh && matches!(&press, Press::Wish(wish) if *wish != Wish::Stop) {
                    crate::studio::press_taken(ui, id, "before the question", false);
                }
                if crate::studio::press_taken(ui, id, words, response.clicked()) {
                    clicked = Some(press);
                }
                ui.add_space(8.0);
            }
        });
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};
    use crate::ndi_download::testing;
    use crate::safety_copy::Problem;

    /// The window drawn as it is with nothing under way and the screens clear.
    fn shown(state: &mut HomeState, info: Option<&app::Info>) -> impl FnMut(&mut egui::Ui) {
        move |ui| draw(ui.ctx(), state, info, &Doing::Nothing, false)
    }

    /// The question's key that restarts, drawn in a few frames from `time` on, then clicked at `at`.
    fn click_at(ctx: &egui::Context, state: &mut HomeState, info: &app::Info, words: &str, time: f64, at: f64) {
        let mut texts = Vec::new();
        // (It is placed by the size it had last.)
        for frame in 0..4 {
            let time = time + 0.01 * f64::from(frame);
            texts = testing::drawn_at(ctx, Some(time), Vec::new(), &mut shown(state, Some(info)));
        }
        let (_, place) = texts.iter().find(|(text, _)| text == words).unwrap_or_else(|| panic!("no {words}"));
        testing::click_at(ctx, place.center(), at, &mut shown(state, Some(info)));
    }

    /// The second click of a slow double-click, on the key that stands there now, restarts nothing;
    /// a press after a moment does, and with the copy that was asked about.
    #[test]
    fn a_question_just_opened_takes_no_press_for_a_moment() {
        let info = app::made_up("some").unwrap().info;
        let ctx = crate::studio::tests::styled();
        let mut state = HomeState::default();
        state.safety.page = Some(Page::List);
        // (It is placed by the size it had last.)
        for _ in 0..4 {
            testing::drawn(&ctx, Vec::new(), &mut shown(&mut state, Some(&info)));
        }
        assert!(testing::click(&ctx, "Put Back\u{2026}", &mut shown(&mut state, Some(&info))));
        assert_eq!(state.safety.page, Some(Page::PutBack(info.copies[0].clone())));
        let (now, key) = (ctx.input(|input| input.time), "Put Back and Restart");
        // (Later than the toolkit's own double-click, 0.3 s.)
        click_at(&ctx, &mut state, &info, key, now + 0.01, now + 0.4);
        assert_eq!(state.safety.wish, None);
        assert!(testing::click(&ctx, key, &mut shown(&mut state, Some(&info))));
        assert_eq!(state.safety.wish.take(), Some(Wish::PutBack(info.copies[0].name.clone())));

        state.safety.open_go_back();
        let (now, key) = (ctx.input(|input| input.time) + 1.0, "Go Back and Restart");
        click_at(&ctx, &mut state, &info, key, now, now + 0.4);
        assert_eq!(state.safety.wish, None);
        assert!(testing::click(&ctx, key, &mut shown(&mut state, Some(&info))));
        assert_eq!(state.safety.wish.take(), Some(Wish::GoBack { with_data: None, anyway: false }));
    }

    /// How going back ended is not said of a copy, where Try Again would put that copy back; what is
    /// still under way stays said.
    #[test]
    fn a_question_opens_without_what_failed_before() {
        let failed = || app::set_doing(Doing::NoProgram("why".to_owned()));
        let copy = app::made_up("some").unwrap().info.copies[0].clone();
        let mut view = View::default();
        failed();
        view.open_list();
        assert_eq!(app::doing(), Doing::Nothing);
        failed();
        view.ask(copy);
        assert_eq!(app::doing(), Doing::Nothing);
        app::set_doing(Doing::Checking);
        view.open_list();
        assert_eq!(app::doing(), Doing::Checking);
        app::set_doing(Doing::Nothing);
    }

    /// While the copies are being read, nothing is said not to be there.
    #[test]
    fn still_reading_is_never_said_to_be_none() {
        let ctx = crate::studio::tests::styled();
        let mut state = HomeState::default();
        let said = |texts: Vec<(String, Rect)>| {
            let words: Vec<String> = texts.into_iter().map(|(words, _)| words).collect();
            assert!(words.iter().any(|words| words == looking_words()), "{words:?}");
            for none in [app::none_words(), app::nothing_before_words()] {
                assert!(!words.iter().any(|words| words == none), "{none}");
            }
        };
        said(testing::drawn(&ctx, Vec::new(), &mut |ui| rows_of(ui, &mut state, None)));
        state.safety.page = Some(Page::List);
        for _ in 0..2 {
            testing::drawn(&ctx, Vec::new(), &mut shown(&mut state, None));
        }
        said(testing::drawn(&ctx, Vec::new(), &mut shown(&mut state, None)));
    }

    /// The least layout the operator's window has, and one lower still: in every language the
    /// window is whole inside it, its title and each of its keys in sight, whatever it says.
    #[test]
    fn the_window_fits_the_lowest_layout_with_its_keys_in_sight() {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        for language in Language::ALL {
            with_language(language, || {
                let ctx = crate::studio::tests::styled();
                for (shown, size) in ["some", "downloading", "system", "page"]
                    .into_iter()
                    .flat_map(|shown| [vec2(1056.0, 600.0), vec2(920.0, 428.0)].map(|size| (shown, size)))
                {
                    let mut info = (*app::made_up(shown).unwrap().info).clone();
                    // The most there are: three before updates and five since.
                    let mut more = info.copies.clone();
                    more.iter_mut().for_each(|copy| copy.name.push_str(" 2"));
                    info.copies.extend(more);
                    for (page, with_data, doing, live) in [
                        (Page::List, false, Doing::Nothing, false),
                        (Page::PutBack(info.copies[0].clone()), false, Doing::Nothing, true),
                        (Page::PutBack(info.copies[0].clone()), false, Doing::NotCopied(Problem::NotAllowed), false),
                        (Page::GoBack, false, Doing::NotCopied(Problem::NotAllowed), false),
                        (Page::GoBack, true, Doing::Nothing, true),
                    ] {
                        let said = format!("{language:?} {shown} {size:?} {page:?} {doing:?}");
                        let keys: Vec<&str> = match &page {
                            Page::List => Vec::new(),
                            Page::PutBack(_) => question(&doing, live, "x", "", &Wish::Stop, None)
                                .keys
                                .iter()
                                .map(|key| key.words)
                                .filter(|words| *words != "x")
                                .collect(),
                            Page::GoBack => go_back_foot(&info, &doing, live, with_data)
                                .unwrap()
                                .keys
                                .iter()
                                .map(|key| key.words)
                                .collect(),
                        };
                        let mut state = HomeState::default();
                        state.safety.page = Some(page);
                        state.safety.with_data = with_data;
                        let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                        let mut texts = Vec::new();
                        let mut sheet = Rect::NOTHING;
                        // It is placed by the size it had last.
                        for _ in 0..4 {
                            let raw = egui::RawInput { screen_rect: Some(screen), ..egui::RawInput::default() };
                            let output = ctx.run_ui(raw, |ui| draw(ui.ctx(), &mut state, Some(&info), &doing, live));
                            texts.clear();
                            for shape in &output.shapes {
                                walk(&shape.shape, &mut texts);
                            }
                            output.drop_without_applying_deltas();
                            sheet = ctx.memory(|m| m.area_rect(egui::Id::unique("safety copies"))).unwrap();
                        }
                        assert!(screen.contains_rect(sheet), "{said}: {sheet:?}");
                        for key in keys {
                            let at = texts.iter().find(|(words, _)| words == key);
                            let (_, at) = at.unwrap_or_else(|| panic!("{said}: no {key}"));
                            assert!(sheet.contains_rect(*at), "{said}: {key} at {at:?}");
                        }
                    }
                }
            });
        }
    }
}
