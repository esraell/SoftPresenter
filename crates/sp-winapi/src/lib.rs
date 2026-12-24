//! The few Windows calls SoftPresenter makes itself. On other systems they do nothing (and the
//! ones about who may open a file exist only on Windows). And one of a Mac's and Linux's: being told
//! to stop (`stop_signal`).

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;

#[cfg(unix)]
#[allow(unsafe_code)]
pub mod stop_signal;

pub mod ended;

mod look;
pub use look::FileLook;

#[cfg(test)]
#[path = "../../sp-app/src/test_folder.rs"]
mod test_folder;
/// How a file is, with the time it last changed in any way, asked of the file itself without
/// opening its words, or of an open file; and whether a folder's files tell of every change.
#[cfg(windows)]
pub use windows::look::{look_at, look_of, tells_of_changes};

/// Up Wi-Fi and Ethernet hardware with IPv4 addresses, as (name, Wi-Fi, address).
/// Ask off the window and screens threads.
#[cfg(windows)]
pub use windows::network::network_interfaces;

/// Moves the file or folder at `path` (whole: its folder resolved) to the Recycle Bin, through
/// the Shell's own recycling, which never erases instead: an item the Bin can't take stays where
/// it is and the error says why. Windows only.
#[cfg(windows)]
pub use windows::to_recycle_bin;

/// Whether the output Windows sends sound to is muted, and its level from 0 to 1; `None` with no
/// output. Only read: nothing is opened or played. Off the window's thread. Windows only.
#[cfg(windows)]
pub use windows::speakers;

/// The app is a window program on Windows (no console opens beside it), so a command typed in
/// a console (`SoftPresenter.exe song list`) has nowhere to print. This joins the console it
/// was typed in, for whichever of the standard input, output and error is not already a pipe
/// or a file: output sent to a file or through a pipe (PowerShell, ssh) is left alone and
/// nothing is attached. Without a parent console (started from Explorer) nothing happens.
pub fn attach_parent_console() {
    #[cfg(windows)]
    windows::attach_parent_console();
}

/// Renames the file `from` to `to`, over a file there, and on Windows returns only once the
/// rename is written to the disk (MoveFileExW, written through), so a power cut just after leaves
/// the new file in place: Windows can't flush a folder as a Mac and Linux do. Elsewhere, a plain
/// rename.
pub fn move_written_through(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        windows::move_written_through(from, to)
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to)
    }
}

/// Listens on the app's window `window` (its handle as the window library gives it, on the
/// thread that made it) for Windows ending the session: a log-off, a restart or a shut-down. When
/// Windows says it is ending, [`session_ending`] turns true and the window is asked to close,
/// which the window library tells the app at once (`CloseRequested`); Windows is answered, and
/// may end the program, only once the app returns from that. False when it couldn't listen. On
/// other systems it does nothing (a Mac's terminate goes through the app's own leaving).
pub fn on_session_end(window: isize) -> bool {
    #[cfg(windows)]
    {
        windows::on_session_end(window)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        false
    }
}

/// What Windows asked of the app's window ([`on_session_end`]), handed over with a close of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsAsk {
    /// Windows asks whether the session may end (a log-off, a restart or a shut-down may
    /// follow, or be called off): hand every save over now, and stay open.
    MayEnd,
    /// The Restart Manager asks the app to close because an installer needs a file it holds (a
    /// driver or NDI update run in the room): save everything, and stay open, as the session
    /// goes on and the screens may be in use.
    CloseApp,
    /// The session is ending (a log-off, a restart, a shut-down): save and stop.
    Ending,
}

/// What the close of the app's window the window library has just told the app of was for:
/// one Windows asked for ([`on_session_end`]), each taken once (the session's end every time),
/// or `None` for the operator's own close. Always `None` on other systems.
pub fn take_windows_ask() -> Option<WindowsAsk> {
    #[cfg(windows)]
    {
        windows::take_windows_ask().map(|ask| match ask {
            windows::WindowsAsk::MayEnd => WindowsAsk::MayEnd,
            windows::WindowsAsk::CloseApp => WindowsAsk::CloseApp,
            windows::WindowsAsk::Ending => WindowsAsk::Ending,
        })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Tells Windows why the app's window `window` keeps a log-off or shut-down waiting (`reason`,
/// in the language set: "Saving…"), which Windows shows beside the app if the wait is long, on
/// the thread that made the window. True when it was given. False on other systems.
pub fn block_shutdown(window: isize, reason: &str) -> bool {
    #[cfg(windows)]
    {
        windows::block_shutdown(window, reason)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, reason);
        false
    }
}

/// Takes back the reason [`block_shutdown`] gave. Nothing on other systems.
pub fn unblock_shutdown(window: isize) {
    #[cfg(windows)]
    windows::unblock_shutdown(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// Whether Windows has said the session is ending ([`on_session_end`]). Always false on other
/// systems.
pub fn session_ending() -> bool {
    #[cfg(windows)]
    {
        windows::session_ending()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// The app has saved and stopped for the session ending.
pub fn session_end_done() {
    #[cfg(windows)]
    windows::session_end_done();
}

/// Whether Windows was answered before the app had saved and stopped (it was busy, and the
/// window library kept the close for later). Always false on other systems.
pub fn session_end_late() -> bool {
    #[cfg(windows)]
    {
        windows::session_end_late()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Testing aid: sends the app's window `window` what Windows sends at a log-off, from the thread
/// this is called on (not the window's), waiting for each answer: may the session end, then that
/// it is ending; or, `close_app`, what the Restart Manager sends when an installer needs a file
/// the app holds. Nothing on other systems.
pub fn pretend_session_end(window: isize, close_app: bool) {
    #[cfg(windows)]
    windows::pretend_session_end(window, close_app);
    #[cfg(not(windows))]
    let _ = (window, close_app);
}

/// Whether Windows is set to show no animations (Settings › Accessibility › Visual effects ›
/// Animation effects, off): `None` where it can't be asked, and on other systems.
pub fn reduce_motion() -> Option<bool> {
    #[cfg(windows)]
    {
        windows::reduce_motion()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The part of the monitor under this point that the taskbar leaves free, as `(x, y, width,
/// height)` in pixels, or `None` where it can't be asked.
pub fn work_area_at(x: i32, y: i32) -> Option<(i32, i32, u32, u32)> {
    #[cfg(windows)]
    {
        windows::work_area_at(x, y)
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        None
    }
}

/// Puts `folder` on the signed-in user's own PATH (their saved settings; no administrator
/// needed) unless it is there already, and tells running programs the settings changed, so a
/// terminal opened afterwards finds what is in the folder. `Ok(true)` when it was added,
/// `Ok(false)` when it was there. On other systems it does nothing.
pub fn add_to_user_path(folder: &str) -> Result<bool, String> {
    #[cfg(windows)]
    {
        windows::add_to_user_path(folder)
    }
    #[cfg(not(windows))]
    {
        let _ = folder;
        Ok(false)
    }
}

/// Takes `folder` off the signed-in user's own PATH, if it is there, and tells running programs
/// the settings changed. `Ok(true)` when it was taken off, `Ok(false)` when it wasn't there. On
/// other systems it does nothing.
pub fn remove_from_user_path(folder: &str) -> Result<bool, String> {
    #[cfg(windows)]
    {
        windows::remove_from_user_path(folder)
    }
    #[cfg(not(windows))]
    {
        let _ = folder;
        Ok(false)
    }
}

/// A text value under the computer's own part of the registry (`HKEY_LOCAL_MACHINE`, which only
/// an administrator can write): what an installed program noted of itself for every user. None
/// where there is no such value, and on other systems.
pub fn machine_text(key: &str, name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        windows::machine_text(key, name)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, name);
        None
    }
}

/// A text value under the signed-in user's own part of the registry (`HKEY_CURRENT_USER`), such
/// as how they write the time (`Control Panel\International`, `sTimeFormat`): read at once, with
/// no program started. None where there is no such value, and on other systems.
pub fn user_text(key: &str, name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        windows::user_text(key, name)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, name);
        None
    }
}

/// The texts of a list value (`REG_MULTI_SZ`) under the signed-in user's own part of the
/// registry, in order, such as the languages they chose (`Control Panel\International\User
/// Profile`, `Languages`): read at once, with no program started. Empty where there is no such
/// value, and on other systems.
pub fn user_texts(key: &str, name: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        windows::user_texts(key, name)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, name);
        Vec::new()
    }
}

/// Sets a text value (`REG_SZ`) in a key that is already there under the signed-in user's own part
/// of the registry, such as the version Installed apps shows for a program the user installed; a
/// key that isn't there is not made. On other systems it does nothing.
pub fn set_user_text(key: &str, name: &str, value: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::set_user_text(key, name, value)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, name, value);
        Ok(())
    }
}

/// Sets a number value (`REG_DWORD`) in a key that is already there under the signed-in user's own
/// part of the registry; a key that isn't there is not made. On other systems it does nothing.
pub fn set_user_number(key: &str, name: &str, value: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::set_user_number(key, name, value)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, name, value);
        Ok(())
    }
}

/// The bytes of a binary value (`REG_BINARY`) under the signed-in user's own part of the
/// registry, such as the mark Task Manager's Startup apps leaves on a program turned off there:
/// read at once, with no program started. None where there is no such value, and on other
/// systems.
pub fn user_bytes(key: &str, name: &str) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        windows::user_bytes(key, name)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, name);
        None
    }
}

/// Removes one value from a key under the signed-in user's own part of the registry, and nothing
/// else (the key stays): true when it was there. On other systems it does nothing.
pub fn remove_user_value(key: &str, name: &str) -> Result<bool, String> {
    #[cfg(windows)]
    {
        windows::remove_user_value(key, name)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, name);
        Ok(false)
    }
}

/// The texts in a list as Windows hands one over (`REG_MULTI_SZ`, or the languages of
/// `GetUserPreferredUILanguages`): wide characters, each text ended by a NUL, the list by one
/// more; an empty text is passed over.
pub fn texts_of(data: &[u16]) -> Vec<String> {
    data.split(|&c| c == 0).filter(|text| !text.is_empty()).map(String::from_utf16_lossy).collect()
}

/// Whether `folder` is on the signed-in user's own PATH (false where it can't be read, and on
/// other systems).
pub fn on_user_path(folder: &str) -> bool {
    #[cfg(windows)]
    {
        windows::on_user_path(folder)
    }
    #[cfg(not(windows))]
    {
        let _ = folder;
        false
    }
}

/// `path` (a PATH as Windows saves it: folders between `;`) with `folder` added at its end, or
/// `None` when it holds that folder already (with or without a last `\`, in any case).
pub fn path_with(path: &str, folder: &str) -> Option<String> {
    let bare = |entry: &str| entry.trim().trim_end_matches('\\').to_lowercase();
    let wanted = bare(folder);
    if path.split(';').any(|entry| bare(entry) == wanted) {
        return None;
    }
    let mut longer = path.trim_end_matches(';').to_owned();
    if !longer.is_empty() {
        longer.push(';');
    }
    longer.push_str(folder);
    Some(longer)
}

/// `path` without `folder` (written with or without a last `\`, in any case), or `None` when
/// it doesn't hold that folder.
pub fn path_without(path: &str, folder: &str) -> Option<String> {
    let bare = |entry: &str| entry.trim().trim_end_matches('\\').to_lowercase();
    let wanted = bare(folder);
    let entries: Vec<&str> = path.split(';').collect();
    let kept: Vec<&str> = entries.iter().copied().filter(|entry| bare(entry) != wanted).collect();
    (kept.len() < entries.len()).then(|| kept.join(";"))
}

/// The names the connected monitors give themselves ("Mi TV", "Philips FTV"), as Windows'
/// display settings show them, each with the device name of the display it shows
/// (`\\.\DISPLAY2`, the name the window library gives that display). A monitor that gives no
/// name is left out. A display shown on two monitors at once (duplicated) is listed once for
/// each, in the order Windows gives them. Empty where it can't be asked, and on other systems.
pub fn monitor_names() -> Vec<(String, String)> {
    #[cfg(windows)]
    {
        windows::monitor_names()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// The user's location as Windows names it (Settings › Time & language › Region › Country or
/// region): a country's two-letter code such as `DE`, `XX` when none is set, or a number for a
/// region that is no country. `None` where it can't be asked, and on other systems.
pub fn user_geo_name() -> Option<String> {
    #[cfg(windows)]
    {
        windows::user_geo_name()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The number Windows gives the thread this is called on, and, given that number for a thread
/// that shows a window of the app's own (a file window, shown on a thread of its own so the
/// app's window goes on meanwhile), puts that window back in front: restored if it was
/// minimised, and made the one in use when Windows allows it (it does when the app is the one
/// in use, as when the operator has just clicked in it); false when the thread shows none.
#[cfg(windows)]
pub use windows::{bring_thread_window_forward, current_thread_id};

/// OLE (what dragging and dropping and the clipboard use) set up for the calling thread while
/// the value is held, and taken down when it is dropped, on that thread. Windows asks for it on
/// any thread that drags something: a file window shown on a thread of its own is one, as a file
/// can be dragged out of it onto the app's window. Made where OLE is set up already, it is set
/// up once more and taken down once (Windows counts them).
#[cfg(windows)]
pub use windows::{OleOnThisThread, ole_on_this_thread};

/// Puts the app's window `window` (its handle as the window library gives it) in front and gives
/// it the keyboard, but only when the window in front now is another of this program's own, or
/// none: when a file window of the app's closes, Windows puts in front the next window in line,
/// which may be one of the app's screens (on the projector), and keys pressed then would go to
/// it. A window of another program in front is left alone. True when it was put in front.
#[cfg(windows)]
pub use windows::front_back_to;

/// A name this program holds in the signed-in user's session (a named mutex, `Local\...`), for as
/// long as the value is kept: Windows lets it go when the program ends, however it ends (a crash,
/// Task Manager). `hold_name` gives `Ok(None)` when another program holds that name already,
/// one this program may not open included (a copy started as administrator). What keeps the app
/// to one copy per data folder.
#[cfg(windows)]
pub use windows::{HeldName, hold_name};

/// Lets the program that asks next bring its window to the front, as this one may: Windows lets
/// only the program in front, or one the person has just started, do that. A start of the app
/// turned away by the copy running calls it before asking that copy to come to the front. It
/// does nothing on other systems.
pub fn let_others_come_forward() {
    #[cfg(windows)]
    windows::let_others_come_forward();
}

/// The languages Windows shows its own words in for the signed-in user, its first one first, as
/// tags (`es-ES`): asked at once, as the app's start can't wait for PowerShell. Empty where they
/// can't be asked, and on other systems.
pub fn ui_languages() -> Vec<String> {
    #[cfg(windows)]
    {
        windows::ui_languages()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// The number Windows gave this sign-in, the same for every program until the person signs out or
/// the computer restarts or shuts down. `None` where Windows doesn't say, and on other systems.
pub fn sign_in() -> Option<String> {
    #[cfg(windows)]
    {
        windows::security::sign_in()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// What the small window that says the program is starting shows ([`Sign`]), made for the display's
/// scale: every size is in the display's own pixels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignFace {
    /// The line of words, which is the window's name too.
    pub words: String,
    /// The picture's size, and the window's.
    pub width: u32,
    pub height: u32,
    /// The picture: its rows from the top, each pixel blue, green, red and a byte not looked at.
    pub pixels: Vec<u8>,
    /// Where the words stand, in the middle: left, top, right, bottom.
    pub words_at: [i32; 4],
    /// The height of their letters (a font's own size), and their colour (red, green, blue).
    pub letters: i32,
    pub words_colour: [u8; 3],
    /// The line around the window where Windows draws none itself.
    pub edge: [u8; 3],
}

/// Has a window come up with its picture, all at once, instead of white and fading in.
#[cfg(windows)]
pub use windows::ComesUpAtOnce;
/// A small window with a picture and a line of words while the program's own isn't up yet (see
/// [`Sign::new`]).
#[cfg(windows)]
pub use windows::Sign;

/// Windows asked to keep the display on and the computer awake for as long as the value is held:
/// a power request, which `powercfg /requests` lists under DISPLAY (and SYSTEM, when
/// `system_too` says so) with the reason given. Dropped, the request is cleared; Windows clears
/// it too when the program ends, however it ends. Nothing in Windows' settings changes. What
/// keeps the display awake while the app's screens are on.
#[cfg(windows)]
pub use windows::{DisplayKeptOn, keep_display_on};

/// What Windows answered when asked never to slow this program down ([`never_throttled`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unthrottled {
    /// Neither its speed nor its timers are held back, wherever its windows are.
    SpeedAndTimers,
    /// Its speed is not held back; this Windows doesn't know the request about timers (it came
    /// with Windows 11) and refused the two together with this error.
    SpeedOnly { timers_error: u32 },
    /// Windows refused both ways, the second with this error: nothing is changed.
    Refused { error: u32 },
}

/// The two things Windows may hold back in a program it takes for background work, as the
/// request names them (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED` and
/// `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION`).
pub const THROTTLE_SPEED: u32 = 0x1;
pub const THROTTLE_TIMERS: u32 = 0x4;

/// Asks, through `set`, that neither be held back; refused, asks for the speed alone, which an
/// older Windows knows. `set` is given what the request is about and says Windows' error when
/// it is refused.
pub fn unthrottle_with(mut set: impl FnMut(u32) -> Result<(), u32>) -> Unthrottled {
    match set(THROTTLE_SPEED | THROTTLE_TIMERS) {
        Ok(()) => Unthrottled::SpeedAndTimers,
        Err(timers_error) => match set(THROTTLE_SPEED) {
            Ok(()) => Unthrottled::SpeedOnly { timers_error },
            Err(error) => Unthrottled::Refused { error },
        },
    }
}

impl Unthrottled {
    /// The line for the log.
    pub fn words(self) -> String {
        match self {
            Unthrottled::SpeedAndTimers => "Windows is asked never to slow the program down or coarsen its timers \
                 while another program is in front."
                .to_owned(),
            Unthrottled::SpeedOnly { timers_error } => format!(
                "Windows is asked never to slow the program down while another program is in front. It would not \
                 promise the same of its timers (error {timers_error}; that came with Windows 11)."
            ),
            Unthrottled::Refused { error } => format!(
                "Windows would not promise to leave the program's speed alone while another program is in front \
                 (error {error}); nothing is changed."
            ),
        }
    }
}

/// Asks Windows never to slow this program down (its "efficiency mode", which a program gets
/// while another is in front or its windows are covered) and always to keep the timer as fine
/// as the program asked, which Windows 11 otherwise stops doing for a program
/// whose windows are all hidden: the screens go on playing while the operator works in another
/// program. For the whole run; no priority is raised. `None` on every system but Windows.
pub fn never_throttled() -> Option<Unthrottled> {
    #[cfg(windows)]
    {
        Some(unthrottle_with(windows::set_power_throttling))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// How often Windows' clock ticks: a wait with a time limit ends on a tick, so it can end this
/// much late. `coarsest` is what a computer left alone has (15.6 ms as a rule), `finest` the
/// least it can be made, `now` what it is at this moment for the whole computer (since Windows
/// 10's 2004 a program that hasn't asked for finer is promised no better than the coarsest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerResolution {
    pub now: std::time::Duration,
    pub finest: std::time::Duration,
    pub coarsest: std::time::Duration,
}

impl TimerResolution {
    /// From Windows' own counts, of a ten-millionth of a second each.
    pub fn from_100ns(now: u32, finest: u32, coarsest: u32) -> TimerResolution {
        let time = |count: u32| std::time::Duration::from_nanos(u64::from(count) * 100);
        TimerResolution { now: time(now), finest: time(finest), coarsest: time(coarsest) }
    }

    /// For the log: "15.6 ms (it can be 0.5 ms to 15.6 ms)".
    pub fn words(&self) -> String {
        let ms = |time: std::time::Duration| format!("{:.1} ms", time.as_secs_f64() * 1000.0);
        format!("{} (it can be {} to {})", ms(self.now), ms(self.finest), ms(self.coarsest))
    }
}

/// Windows' timer as it stands (`NtQueryTimerResolution`: one quick call). `None` on every
/// system but Windows, or when Windows doesn't say.
pub fn timer_resolution() -> Option<TimerResolution> {
    #[cfg(windows)]
    {
        windows::timer_resolution()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Windows' timer made fine (a tick every millisecond, `timeBeginPeriod(1)`) for this program
/// while raised, so that a wait of a few milliseconds ends when it should, not on the next of
/// the 15.6 ms ticks. Lowered again (`timeEndPeriod(1)`) by [`FineTimer::lower`] or when
/// dropped, once for each time it was raised; one that Windows refused is not asked for again
/// and is never lowered. On every other system it does nothing and is never raised.
#[derive(Debug, Default)]
pub struct FineTimer {
    raised: bool,
    refused: bool,
}

impl FineTimer {
    pub const fn new() -> FineTimer {
        FineTimer { raised: false, refused: false }
    }

    /// Raises it unless it is raised (or was refused). Whether it is raised now.
    pub fn raise(&mut self) -> bool {
        if !self.raised && !self.refused {
            self.raised = Self::begin();
            self.refused = !self.raised;
        }
        self.raised
    }

    /// Lowers it if it is raised.
    pub fn lower(&mut self) {
        if std::mem::take(&mut self.raised) {
            #[cfg(windows)]
            windows::timer_period_end();
        }
    }

    pub fn raised(&self) -> bool {
        self.raised
    }

    fn begin() -> bool {
        #[cfg(windows)]
        {
            windows::timer_period_begin()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

impl Drop for FineTimer {
    fn drop(&mut self) {
        self.lower();
    }
}

/// Who owns a file or folder and who may open it, read and set with Windows' own security
/// calls, and the user this program runs as: what keeps the control socket's folder to one
/// user. Access lists go in and out written down as Windows writes them (SDDL); what they mean
/// is for the caller to decide.
#[cfg(windows)]
pub use windows::security::{HeldFolder, Security, current_user, make_folder, security_of};

/// The signed-in user's entries in Windows' Credential Manager, where the app keeps keys and
/// tokens: bytes under a name, encrypted by Windows with the user's sign-in, for this user on
/// this computer. One entry holds at most `ROOM` bytes.
#[cfg(windows)]
pub mod credentials {
    pub use crate::windows::credentials::{ROOM, read, remove, write};
}

/// What this program, the programs it started and the whole computer have used, as Windows
/// counts it: processor time in seconds since each began (take two and divide by the time
/// between), private memory in bytes, and the memory free now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProcessStats {
    pub app_cpu_s: f64,
    pub app_private_bytes: u64,
    /// The programs this one started (FFmpeg), and theirs in turn, added up.
    pub kids_cpu_s: f64,
    pub kids_private_bytes: u64,
    /// Time every processor has spent on anything but idling, added up, in seconds.
    pub system_busy_s: Option<f64>,
    pub free_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
}

/// The process with this number, though this program started it, is not one of the programs it runs
/// for its work: [`process_stats`] leaves it out of what those use.
pub fn leave_out_of_stats(pid: u32) {
    #[cfg(windows)]
    windows::LEFT_OUT_OF_STATS.store(pid, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(windows))]
    let _ = pid;
}

/// The figures above, or `None` where they can't be asked (every system but Windows).
pub fn process_stats() -> Option<ProcessStats> {
    #[cfg(windows)]
    {
        windows::process_stats()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// When this process was made, as Windows noted it, and the processor time (kernel and user) it
/// has used since: for the command line's timing line, which says how long a run took before its
/// own code began. Windows counts both in steps of its clock's tick (about 16 ms, finer while a
/// program holds the timer finer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessStart {
    pub made: std::time::SystemTime,
    pub processor: std::time::Duration,
}

/// The figures above, or `None` where they can't be asked (every system but Windows).
pub fn process_start() -> Option<ProcessStart> {
    #[cfg(windows)]
    {
        windows::process_start()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// A moment as Windows writes it (tenths of a microsecond since 1601) by the system's clock;
/// `None` for one before 1970, which no process of ours began at.
pub fn system_time_of(filetime: u64) -> Option<std::time::SystemTime> {
    const FROM_1601_TO_1970: u64 = 116_444_736_000_000_000;
    let since_1970 = filetime.checked_sub(FROM_1601_TO_1970)?;
    let since = std::time::Duration::new(since_1970 / 10_000_000, (since_1970 % 10_000_000) as u32 * 100);
    std::time::UNIX_EPOCH.checked_add(since)
}

/// Waits up to `timeout_ms` for the process with this number to end: true once it has (or if it
/// is already gone), false if it still runs when the time is up. Only Windows asks (the app's
/// updater, waiting for the app to quit); elsewhere it answers at once that it has ended.
pub fn wait_for_process(pid: u32, timeout_ms: u32) -> bool {
    #[cfg(windows)]
    {
        windows::wait_for_process(pid, timeout_ms)
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, timeout_ms);
        true
    }
}

/// Whose an Authenticode signature Windows checked and trusts is, read from that same check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signer {
    /// The signing certificate's name as Windows shows it ("Esrael Natekin").
    pub name: String,
    /// The extended key usages the signing certificate names (OIDs, "1.3.6.1.5.5.7.3.3").
    pub usages: Vec<String>,
    /// The chain Windows built and trusted, each certificate's DER encoding: the signing
    /// certificate first, the root last.
    pub chain: Vec<Vec<u8>>,
}

/// Who signed the program or library at `path`, when it carries an Authenticode signature that
/// Windows checks and trusts (WinVerifyTrust, with every certificate but the root checked for
/// revocation, from Windows's cache when it is up to date and else from Microsoft's lists):
/// the signing certificate's name, key usages and chain, read from the same checked state, so
/// they are the ones whose signature was checked. Any other answer (no signature, a broken or
/// untrusted one, a revoked certificate, revocation that couldn't be checked, a file that can't
/// be read) is an error saying which. Only Windows checks; elsewhere it is always an error.
pub fn authenticode(path: &std::path::Path) -> Result<Signer, String> {
    #[cfg(windows)]
    {
        windows::trust::authenticode(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("only Windows checks Authenticode signatures".to_owned())
    }
}

/// A Windows program's own version, as its version resource gives it (ProductVersion);
/// `None` when it has none, or elsewhere than on Windows.
pub fn product_version(path: &std::path::Path) -> Option<String> {
    #[cfg(windows)]
    {
        windows::trust::product_version(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// From now on, a library this process loads by name alone is looked for only in Windows's own
/// System32 folder, never beside the program or on the PATH (SetDefaultDllDirectories): the
/// app's updater asks it first thing, since it runs from a folder of downloads. Whether Windows
/// took it. Elsewhere it does nothing.
pub fn load_libraries_from_system_only() -> bool {
    #[cfg(windows)]
    {
        windows::load_libraries_from_system_only()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{path_with, path_without, system_time_of, texts_of};
    use std::time::{Duration, UNIX_EPOCH};

    /// Windows' count of time (tenths of a microsecond since 1601) as the system's clock's.
    #[test]
    fn a_moment_as_windows_writes_it_is_read_by_the_systems_clock() {
        // 1970's start, and 11 December 2026 12:20:36.617 UTC (1796991636.617 s after it).
        assert_eq!(system_time_of(116_444_736_000_000_000), Some(UNIX_EPOCH));
        let moment = 116_444_736_000_000_000 + 17_969_916_366_170_000;
        assert_eq!(system_time_of(moment), Some(UNIX_EPOCH + Duration::from_millis(1_796_991_636_617)));
        // A tenth of a microsecond is 100 ns, kept.
        assert_eq!(system_time_of(116_444_736_000_000_001), Some(UNIX_EPOCH + Duration::from_nanos(100)));
        // Before 1970: nothing (no process of ours began then).
        assert_eq!(system_time_of(0), None);
        assert_eq!(system_time_of(116_444_735_999_999_999), None);
    }

    /// A list as Windows hands it over: the user's languages as the registry holds them, and
    /// the odd shapes (nothing, one NUL, no last NUL).
    #[test]
    fn a_list_of_texts_is_read_as_windows_hands_it_over() {
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(texts_of(&wide("en-US\0ru\0uk-UA\0\0")), ["en-US", "ru", "uk-UA"]);
        assert_eq!(texts_of(&wide("sr-Latn-RS\0\0")), ["sr-Latn-RS"]);
        assert_eq!(texts_of(&wide("de-DE\0en-US")), ["de-DE", "en-US"], "no last NUL");
        assert!(texts_of(&wide("\0")).is_empty());
        assert!(texts_of(&[]).is_empty());
    }

    #[test]
    fn a_folder_goes_on_the_end_of_the_path_once() {
        let bin = r"C:\Users\a\AppData\Local\SoftPresenter\bin";
        assert_eq!(path_with("", bin).as_deref(), Some(bin));
        assert_eq!(
            path_with(r"%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;", bin).as_deref(),
            Some(r"%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;C:\Users\a\AppData\Local\SoftPresenter\bin")
        );
        // Already there, however it was written.
        assert_eq!(path_with(r"C:\Tools;c:\users\A\AppData\Local\SoftPresenter\BIN\", bin), None);
        assert_eq!(path_with(&format!("{bin};C:\\Tools"), bin), None);
    }

    #[test]
    fn a_folder_comes_off_the_path_however_it_was_written() {
        let bin = r"C:\Users\a\AppData\Local\SoftPresenter\bin";
        assert_eq!(path_without(bin, bin).as_deref(), Some(""));
        assert_eq!(
            path_without(r"C:\Tools;c:\users\A\AppData\Local\SoftPresenter\BIN\;%USERPROFILE%\x", bin).as_deref(),
            Some(r"C:\Tools;%USERPROFILE%\x")
        );
        // What went on comes off, and the rest is as it was.
        let before = r"%USERPROFILE%\AppData\Local\Microsoft\WindowsApps";
        assert_eq!(path_without(&path_with(before, bin).expect("added"), bin).as_deref(), Some(before));
        assert_eq!(path_without(r"C:\Tools", bin), None);
    }

    /// The rename a save takes the place of a file by: over a file there, onto a name no file has,
    /// and refused, with the system's reason, when there is nothing to move or a name holds a NUL.
    #[test]
    fn a_file_is_moved_over_the_one_there_written_through() {
        let dir = crate::test_folder::folder().join(format!("sp-winapi-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (part, file) = (dir.join("preferences.json.part"), dir.join("preferences.json"));
        std::fs::write(&file, "before").unwrap();
        std::fs::write(&part, "after").unwrap();
        super::move_written_through(&part, &file).expect("moved over the file there");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "after");
        assert!(!part.exists(), "moved, not copied");
        let new = dir.join("timers.json");
        std::fs::write(&part, "[]").unwrap();
        super::move_written_through(&part, &new).expect("moved to a new name");
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "[]");
        let gone = super::move_written_through(&part, &file).expect_err("nothing to move");
        assert_eq!(gone.kind(), std::io::ErrorKind::NotFound, "{gone}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "after", "left as it was");
        #[cfg(windows)]
        {
            let nul = super::move_written_through(&new, &dir.join("a\0b")).expect_err("a NUL in a name");
            assert_eq!(nul.kind(), std::io::ErrorKind::InvalidInput);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_is_asked_for_speed_and_timers_then_for_speed_alone() {
        use super::{THROTTLE_SPEED, THROTTLE_TIMERS, Unthrottled, unthrottle_with};
        let mut asked = Vec::new();
        let both = unthrottle_with(|about| {
            asked.push(about);
            Ok(())
        });
        assert_eq!(both, Unthrottled::SpeedAndTimers);
        assert_eq!(asked, [THROTTLE_SPEED | THROTTLE_TIMERS], "asked once");
        // A Windows that doesn't know the request about timers refuses the two together.
        let mut asked = Vec::new();
        let older = unthrottle_with(|about| {
            asked.push(about);
            if about & THROTTLE_TIMERS != 0 { Err(87) } else { Ok(()) }
        });
        assert_eq!(older, Unthrottled::SpeedOnly { timers_error: 87 });
        assert_eq!(asked, [THROTTLE_SPEED | THROTTLE_TIMERS, THROTTLE_SPEED]);
        assert!(older.words().contains("error 87"), "{}", older.words());
        // Refused both ways: the second error is the one said, and nothing more is asked.
        let mut asked = 0;
        let refused = unthrottle_with(|about| {
            asked += 1;
            Err(if about == THROTTLE_SPEED { 5 } else { 87 })
        });
        assert_eq!(refused, Unthrottled::Refused { error: 5 });
        assert_eq!(asked, 2);
        assert!(refused.words().contains("error 5") && refused.words().ends_with("nothing is changed."));
        assert_eq!(
            both.words(),
            "Windows is asked never to slow the program down or coarsen its timers while another program is in front."
        );
        // Only Windows is asked.
        assert_eq!(super::never_throttled().is_some(), cfg!(windows));
    }

    #[test]
    fn the_timer_is_said_in_milliseconds() {
        let timer = super::TimerResolution::from_100ns(156_250, 5_000, 156_250);
        assert_eq!(timer.now, std::time::Duration::from_micros(15_625));
        assert_eq!(timer.words(), "15.6 ms (it can be 0.5 ms to 15.6 ms)");
        assert_eq!(
            super::TimerResolution::from_100ns(10_000, 5_000, 156_250).words(),
            "1.0 ms (it can be 0.5 ms to 15.6 ms)"
        );
        // Only Windows has such a timer to read.
        assert_eq!(super::timer_resolution().is_some(), cfg!(windows));
    }

    /// Off Windows there is no such timer: never raised, nothing asked. On Windows it is raised
    /// once, lowered once, and can be raised again.
    #[test]
    fn the_fine_timer_is_raised_and_lowered_in_pairs() {
        let mut timer = super::FineTimer::new();
        assert!(!timer.raised());
        assert_eq!(timer.raise(), cfg!(windows));
        assert_eq!(timer.raise(), cfg!(windows), "raised already: not asked for again");
        assert_eq!(timer.raised(), cfg!(windows));
        timer.lower();
        timer.lower();
        assert!(!timer.raised());
        assert_eq!(timer.raise(), cfg!(windows));
    }

    #[cfg(windows)]
    #[test]
    fn a_name_is_held_by_one_holder_at_a_time_and_is_free_again_once_let_go() {
        let name = format!(r"Local\SoftPresenter-test-{}", std::process::id());
        let first = super::hold_name(&name).expect("asked").expect("held");
        assert!(super::hold_name(&name).expect("asked").is_none(), "held already");
        drop(first);
        assert!(super::hold_name(&name).expect("asked").is_some(), "free again");
    }
}
