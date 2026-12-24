//! Whether SoftPresenter may use this computer's cameras, and the way out when it may not.
//!
//! A Mac asks the person once, the first time a camera is opened or added, and keeps the answer:
//! no app can bring the question up again, only open the page of the system's settings where the
//! answer is changed. Windows never asks: its settings let desktop apps use cameras, or don't.
//! So where a camera is refused, one sentence says so with a key that opens that page: in the
//! window that chooses a video input, and in one notice (never one for each camera). The answer
//! is looked at again when the window comes to the front, and the pictures come back by
//! themselves. Apple says macOS may want an app quit and opened again before it can use the
//! camera; still refused after a visit to the settings, Restart SoftPresenter is offered too,
//! never by itself, and asking first with something on the screens (`on_screen`).
//!
//! Where whoever manages the computer refuses it, that is said, with no key. (Windows gives the
//! same error for that, and its page says who decides.)

use std::time::{Duration, Instant};

use egui::{Align, Color32, FontId, Rect, pos2, vec2};
use sp_capture::{Access, Problem, State};

use crate::control::Reply;
use crate::i18n::{t, tf};
use crate::ndi_in::{NdiView, Why, is_capture};
use crate::notices::Action;
use crate::on_screen::OnScreen;
use crate::outside::Waiting;
use crate::quick_help::Hint;
use crate::studio::{Flat, TEXT, TEXT_DIM, flat_button, flat_button_width, press_taken};

/// What the answers of the notice's keys start with, for the command line.
pub(crate) const ANSWERS: &str = "camera:";
/// How long a question about restarting stands, untouched.
const ASK_FOR: Duration = Duration::from_secs(30);
/// How long after the system said a camera is allowed a receiver may still say the old answer:
/// it tries again once a second.
const OLD_NEWS: Duration = Duration::from_secs(3);

/// A key beside the sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Act {
    Settings,
    Restart,
    ClearAndRestart,
    Keep,
}

impl Act {
    const ALL: [Act; 4] = [Act::Settings, Act::Restart, Act::ClearAndRestart, Act::Keep];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Act::Settings => "camera:settings",
            Act::Restart => "camera:restart",
            Act::ClearAndRestart => "camera:clear-restart",
            Act::Keep => "camera:cancel",
        }
    }

    pub(crate) fn of(id: &str) -> Option<Act> {
        Act::ALL.into_iter().find(|act| act.id().eq_ignore_ascii_case(id))
    }

    fn label(self) -> &'static str {
        match self {
            Act::Settings => t("inputs.camera.settings", "Open Camera Settings"),
            Act::Restart => t("inputs.camera.restart", "Restart SoftPresenter"),
            Act::ClearAndRestart => t("settings.updates.clear_restart", "Clear and Restart"),
            Act::Keep => t("settings.updates.cancel", "Cancel"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Act::Settings => t(
                "inputs.camera.settings.hint",
                "Open the page of this computer\u{2019}s settings that lets apps use the camera.",
            ),
            Act::Restart => t("inputs.camera.restart.hint", "Quit SoftPresenter and start it again."),
            Act::ClearAndRestart => {
                t("inputs.camera.clear_restart.hint", "Clear the screens, then quit SoftPresenter and start it again.")
            }
            Act::Keep => t("quickhelp.about.keep_screens", "Leave the screens as they are. Nothing restarts."),
        }
    }
}

/// A restart asked for, made by the window's loop with what is on the screens just then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Restart {
    Pressed,
    /// Clear and Restart: once the window's Clear All is done.
    Cleared,
}

/// What is known of the cameras' permission, and how far the person is with changing it.
#[derive(Debug, Default)]
pub struct Help {
    access: Access,
    /// The system last said a camera is allowed then.
    allowed_at: Option<Instant>,
    /// A person clicked a camera's tile or added a camera, and hasn't been told how that stands.
    wanted: bool,
    /// The screens want a camera now, and the notice was raised for that.
    told: bool,
    used: bool,
    /// Open Camera Settings was pressed; and the person came back with the answer unchanged.
    sent: bool,
    still: bool,
    /// This copy can start itself again (an app on a Mac).
    can_restart: bool,
    /// The question about restarting is up, since then, with that on the screens.
    asking: Option<Instant>,
    up: OnScreen,
    restart: Option<Restart>,
    open: bool,
    looking: bool,
    /// Another look was asked for while one was made.
    again: bool,
    looks: Looks,
    window_was_open: bool,
}

/// The looks at the system's answer, by their numbers in `bringing`.
#[derive(Debug, Default)]
struct Looks {
    last: Option<u64>,
    /// The replies that tell what a look finds.
    replies: Vec<(u64, Reply)>,
}

/// What a receiver's state says of the permission: nothing where the state has another cause.
pub(crate) fn heard_from(state: &State) -> Access {
    match state {
        State::Failed(Problem::Refused) => Access::Refused,
        State::Failed(Problem::Restricted) => Access::Restricted,
        State::Failed(Problem::NotAnswered) => Access::Asking,
        State::Open | State::Receiving => Access::Allowed,
        _ => Access::Unknown,
    }
}

/// Of what two receivers say, what the person has to know.
pub(crate) fn worse(one: Access, other: Access) -> Access {
    let weight = |access| match access {
        Access::Unknown => 0,
        Access::NotAsked => 1,
        Access::Allowed => 2,
        Access::Asking => 3,
        Access::Restricted => 4,
        Access::Refused => 5,
    };
    if weight(other) > weight(one) { other } else { one }
}

/// The same for someone who isn't at the computer: a phone's page, an assistant, a script.
fn elsewhere(access: Access) -> Option<&'static str> {
    match access {
        Access::Refused => Some(t(
            "notices.capture.refused",
            "Camera access was denied. At the computer, allow SoftPresenter to use the camera in the privacy settings.",
        )),
        Access::Restricted => Some(restricted()),
        Access::Asking => Some(asking()),
        Access::Unknown | Access::NotAsked | Access::Allowed => None,
    }
}

/// Why a camera isn't opened, where the permission is why, as a reply says it.
pub(crate) fn reason(problem: &Problem) -> Option<&'static str> {
    elsewhere(heard_from(&State::Failed(problem.clone())))
}

pub(crate) fn restricted() -> &'static str {
    t(
        "inputs.camera.restricted",
        "The person who manages this computer doesn\u{2019}t let SoftPresenter use the camera. Only they can change that.",
    )
}

pub(crate) fn asking() -> &'static str {
    t(
        "inputs.camera.asking",
        "The computer is asking whether SoftPresenter may use the camera. The picture comes once you allow it there.",
    )
}

impl Help {
    /// What the system, or a receiver (`old_news` may be), says of the permission.
    fn heard(&mut self, access: Access, now: Instant) {
        match access {
            Access::Unknown => {}
            Access::Allowed => {
                *self = Help {
                    access,
                    allowed_at: Some(now),
                    used: self.used,
                    can_restart: self.can_restart,
                    looking: self.looking,
                    again: self.again,
                    looks: std::mem::take(&mut self.looks),
                    window_was_open: self.window_was_open,
                    ..Help::default()
                };
            }
            access => self.access = access,
        }
    }

    /// Refused, as the window is drawn then.
    #[cfg(test)]
    pub(crate) fn refused() -> Help {
        Help { access: Access::Refused, ..Help::default() }
    }

    /// Open Camera Settings was pressed.
    #[cfg(test)]
    pub(crate) fn opens(&self) -> bool {
        self.open
    }

    /// What the receivers say now, and whether the screens are what wants a camera refused.
    pub(crate) fn receivers_say(&mut self, access: Access, used: bool, now: Instant) {
        self.used = used;
        let old = self.allowed_at.is_some_and(|at| now.duration_since(at) < OLD_NEWS);
        // Already known to be allowed: heard again each look, and nothing to clear.
        if access == Access::Allowed && self.access == Access::Allowed || access != Access::Allowed && old {
            return;
        }
        self.heard(access, now);
    }

    /// A look at the system's answer is back.
    fn looked(&mut self, access: Access, front: bool, now: Instant) {
        self.heard(access, now);
        self.still |= front && self.sent && self.access == Access::Refused;
    }

    /// A person clicked a camera's tile, or added a camera: told if it is refused, or turns out
    /// to be.
    pub(crate) fn asked_for(&mut self) {
        self.wanted = true;
    }

    /// What is known of the permission now.
    pub(crate) fn access(&self) -> Access {
        self.access
    }

    /// Refused: a sentence, and mostly a key, stand in the window and the notices.
    pub(crate) fn blocked(&self) -> bool {
        self.access.blocked()
    }

    /// Says it of the cameras' tiles too (`media`: what they show), though nothing opens a camera
    /// that isn't shown, so its own receiver can't.
    pub(crate) fn mark<'a>(&self, view: &mut NdiView, media: impl Iterator<Item = &'a str>) {
        let why = match self.access {
            Access::Refused => Why::Refused,
            Access::Restricted => Why::Restricted,
            _ => return,
        };
        for source in media.filter(|source| is_capture(source)) {
            if view.why(source).is_none() {
                view.troubled.push((source.to_owned(), why));
            }
        }
    }

    /// Whether the answer is worth another look when the window comes to the front.
    fn worth_a_look(&self) -> bool {
        self.blocked() || self.access == Access::Asking || self.wanted
    }

    /// The sentence, and its keys; `None` when nothing is wrong.
    pub(crate) fn says(&self) -> Option<(String, Vec<Act>)> {
        let settings = t("inputs.camera.settings", "Open Camera Settings");
        Some(match self.access {
            Access::Unknown | Access::NotAsked | Access::Allowed => return None,
            Access::Asking => (asking().to_owned(), Vec::new()),
            Access::Restricted => (restricted().to_owned(), Vec::new()),
            Access::Refused if self.asking.is_some() => (
                tf(
                    "inputs.camera.clear_first",
                    "{up} Restarting takes everything off the screens.",
                    &[("up", &self.up.words())],
                ),
                vec![Act::ClearAndRestart, Act::Keep],
            ),
            Access::Refused if self.still && self.can_restart => (
                t(
                    "inputs.camera.still",
                    "SoftPresenter still can\u{2019}t use the camera. If you just switched it on, restart SoftPresenter.",
                )
                .to_owned(),
                vec![Act::Settings, Act::Restart],
            ),
            Access::Refused if cfg!(windows) => (
                tf(
                    "inputs.camera.refused.windows",
                    "Windows doesn\u{2019}t let SoftPresenter use the camera. Press {key} and let desktop apps use it.",
                    &[("key", settings)],
                ),
                vec![Act::Settings],
            ),
            Access::Refused => (
                tf(
                    "inputs.camera.refused",
                    "SoftPresenter isn\u{2019}t allowed to use the camera. Press {key} and switch SoftPresenter on.",
                    &[("key", settings)],
                ),
                vec![Act::Settings],
            ),
        })
    }

    /// One of the keys was pressed, in the window or by its answer.
    pub(crate) fn press(&mut self, act: Act, clear_all: &mut bool) {
        match act {
            Act::Settings => {
                self.open = true;
                self.sent = true;
            }
            Act::Restart => self.restart = Some(Restart::Pressed),
            Act::ClearAndRestart => {
                self.asking = None;
                *clear_all = true;
                self.restart = Some(Restart::Cleared);
            }
            Act::Keep => self.asking = None,
        }
    }

    /// Whether to restart now, with `up` on the screens (`clearing`: a Clear All asked for isn't
    /// done yet). Something on them makes it ask; nothing waits to restart later.
    fn restart_now(&mut self, up: OnScreen, clearing: bool, now: Instant, told: &mut dyn FnMut(&'static str)) -> bool {
        self.up = up;
        self.asking = self.asking.filter(|at| !up.is_empty() && now.duration_since(*at) < ASK_FOR);
        if clearing {
            return false;
        }
        match self.restart.take() {
            None => false,
            Some(_) if up.is_empty() => true,
            Some(Restart::Pressed) => {
                self.asking = Some(now);
                false
            }
            Some(Restart::Cleared) => {
                told(t(
                    "inputs.camera.not_restarted",
                    "Something went on screen again, so SoftPresenter didn\u{2019}t restart.",
                ));
                false
            }
        }
    }

    /// Raises the one notice, keeps its words, or takes it back.
    fn keep_notice(&mut self, notices: &mut crate::notices::Notices) {
        if self.access == Access::Allowed {
            self.wanted = false;
        }
        if !self.used {
            self.told = false;
        }
        if !self.blocked() {
            if notices.asks_about(Waiting::Camera) {
                notices.settle(Waiting::Camera);
            }
            return;
        }
        let raise = std::mem::take(&mut self.wanted) || (self.used && !self.told);
        self.told |= self.used;
        let Some((text, acts)) = self.says() else { return };
        let actions =
            acts.iter().map(|act| Action { id: act.id().to_owned(), label: act.label().to_owned() }).collect();
        notices.about_camera(raise, text, elsewhere(self.access).unwrap_or_default(), actions);
    }
}

/// `reply`, saying too that no camera can be used, where that is so; and `data.camera_access`,
/// in a word.
pub(crate) fn say_in(mut reply: Reply, help: &Help) -> Reply {
    let word = match help.access {
        Access::Unknown => "unknown",
        Access::NotAsked => "not_asked",
        Access::Asking => "asking",
        Access::Allowed => "allowed",
        Access::Refused => "denied",
        Access::Restricted => "restricted",
    };
    reply.put("camera_access", serde_json::json!(word));
    if let Some(words) = crate::i18n::with_language(crate::i18n::Language::English, || elsewhere(help.access)) {
        reply.text = format!("{}\n{words}", reply.text);
    }
    reply
}

const FONT: f32 = 12.5;
const KEY_HIGH: f32 = 26.0;
/// The line in the window that chooses an input: room for two lines of words.
pub(crate) const LINE_HIGH: f32 = 48.0;

fn key(ui: &egui::Ui, at: Rect, act: Act, place: usize, look: Flat) -> bool {
    let id = ui.scope_id().with(("camera access", place));
    let clicked =
        flat_button(ui, at, id, act.label(), crate::studio::medium(FONT), look, true).hint(act.hint()).clicked();
    press_taken(ui, id, act, clicked)
}

fn key_wide(ui: &egui::Ui, act: Act) -> f32 {
    flat_button_width(ui, &[act.label()], &crate::studio::medium(FONT), 12.0)
}

/// The sentence and its keys as a line in `line`, on its plate. The key pressed.
pub(crate) fn line(ui: &egui::Ui, help: &Help, line: Rect) -> Option<Act> {
    let (text, acts) = help.says()?;
    let mut pressed = None;
    let mut right = line.max.x - 9.0;
    for (place, act) in acts.iter().enumerate().rev() {
        let wide = key_wide(ui, *act);
        let at = Rect::from_min_size(pos2(right - wide, line.center().y - KEY_HIGH / 2.0), vec2(wide, KEY_HIGH));
        if key(ui, at, *act, place, if place == 0 { Flat::Main } else { Flat::Plain }) {
            pressed = Some(*act);
        }
        right = at.min.x - 8.0;
    }
    let left = line.min.x + 12.0;
    let galley = ui.painter().layout(text, FontId::proportional(FONT), TEXT, right - 6.0 - left);
    ui.painter().galley(pos2(left, line.center().y - galley.size().y / 2.0), galley, TEXT);
    pressed
}

/// The same in the middle of the window, where the inputs would be, with none found.
pub(crate) fn middle(ui: &egui::Ui, help: &Help, room: Rect) -> Option<Act> {
    let (text, acts) = help.says()?;
    let mut job = egui::text::LayoutJob::simple(text, FontId::proportional(14.0), TEXT_DIM, 400.0);
    job.halign = Align::Center;
    let galley = ui.painter().layout_job(job);
    let tall = galley.size().y + if acts.is_empty() { 0.0 } else { 16.0 + KEY_HIGH };
    let top = room.center().y - tall / 2.0;
    let y = top + galley.size().y + 16.0;
    ui.painter().galley(pos2(room.center().x, top), galley, Color32::WHITE);
    let wides: Vec<f32> = acts.iter().map(|act| key_wide(ui, *act)).collect();
    let mut x = room.center().x - (wides.iter().sum::<f32>() + 8.0 * acts.len().saturating_sub(1) as f32) / 2.0;
    let mut pressed = None;
    for (place, (act, wide)) in acts.iter().zip(wides).enumerate() {
        let at = Rect::from_min_size(pos2(x, y), vec2(wide, KEY_HIGH));
        if key(ui, at, *act, place, if place == 0 { Flat::Main } else { Flat::Plain }) {
            pressed = Some(*act);
        }
        x += wide + 8.0;
    }
    pressed
}

/// The page of the system's settings that lets apps use the camera. Microsoft documents its
/// own; Apple's is the one its settings have answered to since before they were called System
/// Settings.
fn settings_page() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")
    } else if cfg!(windows) {
        Some("ms-settings:privacy-webcam")
    } else {
        None
    }
}

impl crate::App {
    /// Looks at the system's answer on a thread of its own; the loop then takes it in
    /// ([`App::camera_looked`]). `ask`: the system asks the person first, where it never has.
    pub(crate) fn look_at_camera(&mut self, ask: bool, front: bool) {
        let Some(running) = self.running.as_mut() else { return };
        let help = &mut running.home_state.camera;
        if !sp_capture::possible() {
            return;
        }
        if help.looking && !ask {
            help.again = true;
            return;
        }
        help.looking = true;
        let try_one = help.blocked();
        let look = self.bringing.start(
            Vec::new(),
            move || Ok(sp_capture::access(ask, try_one)),
            move |app, look, access| app.camera_looked(look, access.unwrap_or_default(), front),
        );
        help.looks.last = Some(look);
    }

    /// A look at the system's answer is back: `front`, one made as the window came to the front.
    fn camera_looked(&mut self, look: u64, access: Access, front: bool) {
        let Some(running) = self.running.as_mut() else { return };
        let help = &mut running.home_state.camera;
        // (One that asks doesn't wait for another: the last is what counts.)
        help.looking = help.looks.last != Some(look);
        help.can_restart = crate::move_app::running_app().is_some();
        help.looked(access, front, Instant::now());
        let replies = &mut help.looks.replies;
        let reply = replies.iter().position(|(of, _)| *of == look).map(|at| replies.remove(at).1);
        let reply = reply.map(|reply| say_in(reply, help));
        let again = !help.looking && std::mem::take(&mut help.again);
        running.home_window.request_redraw();
        self.remote.stir();
        if let Some(reply) = reply {
            self.answer_brought(look, Ok(reply));
        }
        if again {
            self.look_at_camera(false, false);
        }
    }

    /// A person chose `source` for a tile: a camera's permission is asked for now, if it never
    /// was, and they are told if it is refused.
    pub(crate) fn camera_chosen(&mut self, source: &str) {
        if !is_capture(source) {
            return;
        }
        if let Some(running) = self.running.as_mut() {
            running.home_state.camera.asked_for();
        }
        self.look_at_camera(true, false);
    }

    /// A reply about `source` just chosen for a tile. For a camera it waits for the look made as it
    /// was chosen ([`App::camera_chosen`]), and says how the permission stands: the first camera
    /// has the computer ask, and somebody must answer there.
    pub(crate) fn with_camera_access(&mut self, reply: Reply, source: &str) -> Reply {
        let Some(running) = self.running.as_mut().filter(|_| is_capture(source)) else { return reply };
        let help = &mut running.home_state.camera;
        let now = say_in(reply.clone(), help);
        if let Some(job) = help.looks.last.filter(|_| help.looking) {
            help.looks.replies.push((job, reply));
            // As the app quits, the tile is made all the same.
            let (late, at_quit) = (now.clone(), now.clone());
            self.bringing.reply_due = Some(crate::bringing::Due { job, page_waits: true, late, at_quit });
        }
        now
    }

    /// The window came to the front: the person may be back from the system's settings.
    pub(crate) fn camera_window_front(&mut self) {
        let worth = self.running.as_ref().is_some_and(|running| running.home_state.camera.worth_a_look());
        if worth {
            self.look_at_camera(false, true);
        }
    }

    /// Each time the window's loop comes round: takes in a look, does what a key asked, keeps
    /// the notice, and restarts SoftPresenter if a person said so and the screens are clear.
    pub(crate) fn tick_camera(&mut self, el: &dyn crate::host::Host) -> Option<Instant> {
        let up = self.on_screen();
        let quiet = self.quiet() || crate::testing_aids::test_copy();
        let now = Instant::now();
        let running = self.running.as_mut()?;
        let state = &mut running.home_state;
        let said = (state.camera.says(), state.notices.asks_about(Waiting::Camera));
        let notices = &mut state.notices;
        let restart = state.camera.restart_now(up, state.clear_all_asked, now, &mut |words| notices.trouble(words));
        if std::mem::take(&mut state.camera.open)
            && let Some(page) = settings_page()
        {
            // A test copy never opens the settings of the computer it runs on.
            crate::applog::event("camera", &format!("{} {page}", if quiet { "would open" } else { "opening" }));
            if !quiet && let Err(e) = crate::canva::open_page(page) {
                state.notices.trouble(tf(
                    "inputs.camera.not_opened",
                    "The settings couldn\u{2019}t be opened: {error}",
                    &[("error", &e.to_string())],
                ));
            }
        }
        state.camera.keep_notice(&mut state.notices);
        if state.camera.blocked() {
            // Said once: not again as a picture that hasn't come.
            self.ndi_media_wait.hush(&mut state.notices);
        }
        let open = state.choosing_input.is_some();
        let opened = open && !std::mem::replace(&mut state.camera.window_was_open, open);
        state.camera.window_was_open = open;
        let asks_until = state.camera.asking.map(|at| at + ASK_FOR);
        if said != (state.camera.says(), state.notices.asks_about(Waiting::Camera)) {
            running.home_window.request_redraw();
            self.remote.stir();
        }
        if opened {
            self.look_at_camera(false, false);
        }
        if restart {
            self.restart_app(el);
        }
        asks_until
    }

    /// Quits as Quit does and starts this copy again once it has gone, with a newer version the
    /// operator said yes to put in on the way.
    fn restart_app(&mut self, el: &dyn crate::host::Host) {
        let Some(app) = crate::move_app::running_app() else { return };
        // Changes that can't be saved stop it, as they stop a quit, before anything is set going.
        if !self.may_quit() {
            return;
        }
        // The version goes in at the end of the quit, once the songs and settings are copied.
        if crate::updates::fetch::agreed().is_some() {
            self.safety.open_again = true;
        } else {
            self.moved_to = Some(crate::move_app::Moved { app, eject: None, trash: None });
        }
        crate::applog::event("camera", "restarting, as the operator asked, so the camera can be used");
        self.quit(el);
    }

    /// `notices answer N camera:…`: a key of the notice about the camera, pressed at the computer.
    pub(crate) fn answer_camera(&mut self, id: u64, act: Act) -> Result<Reply, String> {
        if self.outside_call() {
            return Err(at_computer().to_owned());
        }
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        let state = &mut running.home_state;
        if state.notices.answer(id, act.id()).is_none() {
            return Err(format!("Notice {id} isn't a question that takes the answer {}.", act.id()));
        }
        state.camera.press(act, &mut state.clear_all_asked);
        running.home_window.request_redraw();
        Ok(Reply::done(match act {
            Act::Settings => "Opening the camera settings.",
            Act::Restart => "Restarting SoftPresenter, unless something is on screen: the notice then asks first.",
            Act::ClearAndRestart => "Clearing the screens and restarting SoftPresenter.",
            Act::Keep => "Nothing restarts.",
        }))
    }
}

/// Why no page and no assistant may press them.
pub(crate) fn at_computer() -> &'static str {
    t(
        "remote.at_computer.camera",
        "Letting SoftPresenter use the camera is done at the computer, not from the remote page.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};
    use crate::notices::{Notice, Notices};
    use crate::on_screen::Up;

    fn english<T>(work: impl FnOnce() -> T) -> T {
        with_language(Language::English, work)
    }

    /// The notice about the camera, and that there is only one.
    fn notice(notices: &Notices) -> Option<Notice> {
        let all: Vec<Notice> =
            notices.entries().filter(|entry| entry.about == Some(Waiting::Camera)).cloned().collect();
        assert!(all.len() <= 1, "{all:?}");
        all.into_iter().next()
    }

    fn ids(notice: &Notice) -> Vec<&str> {
        notice.actions.iter().map(|action| action.id.as_str()).collect()
    }

    fn up(kinds: &[Up]) -> OnScreen {
        kinds.iter().fold(OnScreen::NOTHING, |up, kind| up.with(*kind))
    }

    /// Two cameras on the screens, refused at each try, and a click on one: one notice, with its
    /// key. Cleared, only a click brings it back; allowed, it goes.
    #[test]
    fn refused_is_said_once_with_a_key_and_goes_once_it_is_allowed() {
        english(|| {
            let (mut help, mut notices) = (Help::default(), Notices::default());
            let start = Instant::now();
            for second in 0..5 {
                let refused = worse(Access::Refused, heard_from(&State::Failed(Problem::Refused)));
                help.receivers_say(refused, true, start + Duration::from_secs(second));
                help.keep_notice(&mut notices);
            }
            help.asked_for();
            help.keep_notice(&mut notices);
            let said = notice(&notices).expect("a notice");
            assert_eq!(ids(&said), ["camera:settings"]);
            assert_eq!(said.actions[0].label, "Open Camera Settings");
            assert!(said.text.contains("camera") && said.text.contains("Open Camera Settings"), "{}", said.text);
            notices.clear_all();
            help.keep_notice(&mut notices);
            assert!(notice(&notices).is_none(), "cleared, it stays away");
            help.asked_for();
            help.keep_notice(&mut notices);
            assert!(notice(&notices).is_some(), "a click on a camera says it again");
            help.looked(Access::Allowed, true, start);
            help.keep_notice(&mut notices);
            assert!(notice(&notices).is_none() && help.says().is_none());
            // A receiver's last try is older than the answer.
            help.receivers_say(Access::Refused, true, start + Duration::from_millis(500));
            help.keep_notice(&mut notices);
            assert!(notice(&notices).is_none(), "old news");
            help.receivers_say(Access::Refused, true, start + Duration::from_secs(60));
            help.keep_notice(&mut notices);
            assert!(notice(&notices).is_some(), "refused later, it is said again");
        });
    }

    /// Added while the system asks: nothing is raised until the answer, and a refusal then is.
    #[test]
    fn while_the_computer_asks_there_is_no_notice_and_no_key() {
        english(|| {
            let (mut help, mut notices) = (Help::default(), Notices::default());
            let now = Instant::now();
            assert_eq!(help.says(), None);
            help.looked(Access::NotAsked, false, now);
            assert_eq!(help.says(), None, "not asked yet is nothing to say");
            help.asked_for();
            help.looked(Access::Asking, false, now);
            help.keep_notice(&mut notices);
            assert!(notice(&notices).is_none());
            let (words, keys) = help.says().expect("a line in the window");
            assert!(words.contains("is asking") && keys.is_empty(), "{words}");
            assert!(help.worth_a_look(), "the answer brings the window to the front");
            help.looked(Access::Refused, true, now);
            help.keep_notice(&mut notices);
            assert_eq!(ids(&notice(&notices).expect("said now")), ["camera:settings"]);
        });
    }

    #[test]
    fn restricted_says_who_can_change_it_and_offers_no_key() {
        english(|| {
            let (mut help, mut notices) = (Help::default(), Notices::default());
            help.receivers_say(heard_from(&State::Failed(Problem::Restricted)), true, Instant::now());
            help.keep_notice(&mut notices);
            let said = notice(&notices).expect("a notice");
            assert!(said.text.contains("manages this computer") && said.actions.is_empty(), "{said:?}");
        });
    }

    /// Restart is offered only to someone back from the settings with nothing changed, restarts at
    /// once with clear screens, and with something on them asks once.
    #[test]
    fn restarting_is_offered_after_the_settings_and_asks_with_something_on_screen() {
        english(|| {
            let mut help = Help { access: Access::Refused, can_restart: true, ..Help::default() };
            let (now, mut clear) = (Instant::now(), false);
            let mut told = Vec::new();
            help.looked(Access::Refused, true, now);
            assert_eq!(help.says().unwrap().1, [Act::Settings], "not been to the settings");
            help.press(Act::Settings, &mut clear);
            help.looked(Access::Refused, false, now);
            assert_eq!(help.says().unwrap().1, [Act::Settings], "not back yet");
            help.looked(Access::Refused, true, now);
            assert_eq!(help.says().unwrap().1, [Act::Settings, Act::Restart]);
            let mut now_with =
                |help: &mut Help, up, clearing, at| help.restart_now(up, clearing, at, &mut |words| told.push(words));
            assert!(!now_with(&mut help, up(&[]), false, now), "never by itself");
            help.press(Act::Restart, &mut clear);
            assert!(!clear && now_with(&mut help, up(&[]), false, now), "nothing on the screens: at once");
            // With a slide up.
            help.press(Act::Restart, &mut clear);
            assert!(!now_with(&mut help, up(&[Up::Song]), false, now));
            let (words, keys) = help.says().unwrap();
            assert!(words.starts_with(&up(&[Up::Song]).words()), "{words}");
            assert_eq!(keys, [Act::ClearAndRestart, Act::Keep]);
            help.press(Act::Keep, &mut clear);
            assert!(!clear && !now_with(&mut help, up(&[Up::Song]), false, now));
            assert_eq!(help.says().unwrap().1, [Act::Settings, Act::Restart], "Cancel");
            // Left alone, the question goes; and it goes once the screens are clear.
            help.press(Act::Restart, &mut clear);
            now_with(&mut help, up(&[Up::Song]), false, now);
            now_with(&mut help, up(&[Up::Song]), false, now + ASK_FOR);
            assert_eq!(help.says().unwrap().1, [Act::Settings, Act::Restart]);
            assert!(!now_with(&mut help, up(&[]), false, now + ASK_FOR), "and doesn't restart");
            // Clear and Restart waits for the clear, and not for anything after it.
            help.press(Act::ClearAndRestart, &mut clear);
            assert!(clear && !now_with(&mut help, up(&[Up::Song]), true, now));
            assert!(now_with(&mut help, up(&[]), false, now));
            help.press(Act::ClearAndRestart, &mut clear);
            assert!(!now_with(&mut help, up(&[Up::Song]), false, now), "something went on again");
            assert_eq!(told.len(), 1);
            // A copy that can't start itself again never offers it.
            help.can_restart = false;
            assert_eq!(help.says().unwrap().1, [Act::Settings]);
        });
    }

    /// A camera's tile says it with nothing opening the camera; one taken out says that instead.
    #[test]
    fn a_tile_of_a_camera_nothing_opens_says_it_too() {
        let (desk, far) =
            (sp_model::capture_source("usb", "Desk", "0x1"), sp_model::capture_source("usb", "Far", "0x2"));
        let mut view = NdiView { devices: vec![desk.clone()], devices_looked: true, ..NdiView::default() };
        let media = [desk.as_str(), far.as_str(), "STREAM-PC (Camera 1)"];
        Help::default().mark(&mut view, media.into_iter());
        assert_eq!(view.why(&desk), None);
        Help::refused().mark(&mut view, media.into_iter());
        assert_eq!(media.map(|source| view.why(source)), [Some(Why::Refused), Some(Why::NotConnected), None]);
    }

    /// Someone who isn't at the computer is told to do it there, and offered no answer.
    #[test]
    fn a_page_and_a_reply_say_to_do_it_at_the_computer() {
        english(|| {
            let mut help = Help::default();
            let mut notices = Notices::default();
            help.looked(Access::Refused, false, Instant::now());
            help.asked_for();
            help.keep_notice(&mut notices);
            let entry = notice(&notices).unwrap().remote_entry();
            assert!(entry["text"].as_str().unwrap().contains("At the computer"), "{entry}");
            assert!(entry["actions"].as_array().is_none_or(Vec::is_empty), "{entry}");
            let reply = say_in(Reply::done("Added."), &help);
            assert!(reply.text.starts_with("Added.\nCamera access was denied. At the computer"), "{}", reply.text);
            assert_eq!(reply.data["camera_access"], "denied");
            let fine = say_in(Reply::done("Added."), &Help { access: Access::Allowed, ..Help::default() });
            assert_eq!((fine.text.as_str(), &fine.data["camera_access"]), ("Added.", &serde_json::json!("allowed")));
        });
    }

    /// Every sentence fits its line in the window beside its keys, in every language.
    #[test]
    fn each_sentence_fits_its_line_in_every_language() {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        let still = |asking| Help {
            access: Access::Refused,
            still: true,
            can_restart: true,
            asking,
            up: up(&[Up::Song, Up::Message]),
            ..Help::default()
        };
        let plain = |access| Help { access, ..Help::default() };
        let states = [
            plain(Access::Refused),
            plain(Access::Restricted),
            plain(Access::Asking),
            still(None),
            still(Some(Instant::now())),
        ];
        for language in Language::ALL {
            with_language(language, || {
                for help in &states {
                    for wide in [720.0, 400.0] {
                        let place = Rect::from_min_size(pos2(20.0, 20.0), vec2(wide, LINE_HIGH));
                        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                            if wide > 700.0 {
                                line(ui, help, place);
                            } else {
                                middle(ui, help, place.expand2(vec2(0.0, 126.0)));
                            }
                        });
                        let room = if wide > 700.0 { place } else { place.expand2(vec2(30.0, 126.0)) };
                        let words = output.shapes.iter().filter_map(|clipped| match &clipped.shape {
                            egui::Shape::Text(text) => {
                                Some((text.visual_bounding_rect(), text.galley.text().to_owned()))
                            }
                            _ => None,
                        });
                        let words: Vec<_> = words.collect();
                        output.drop_without_applying_deltas();
                        assert!(!words.is_empty());
                        for (at, said) in words {
                            assert!(room.contains_rect(at), "{language:?} {at:?} in {room:?}: {said}");
                        }
                    }
                }
            });
        }
    }
}
