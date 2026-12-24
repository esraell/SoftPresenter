//! Keeping in step with TimelyChurch: the connection's state on the window's thread, and the
//! checks and sends it starts on threads of their own.
//!
//! - **Before a church pairs** nothing is asked of the network or the secure store: a token is
//!   read only when the settings say one was kept, at the address TimelyChurch is asked at now.
//!
//! - **Asking:** while connected, the services list is asked for soon after the app starts and
//!   then again once its answer is stale (its `Cache-Control: max-age`, 30 s on a day with a
//!   service today or tomorrow and 300 s otherwise, plus up to a tenth more so computers don't
//!   ask together; five minutes when it says none), for the next four weeks, with the ETag of the
//!   list last seen: an unchanged list is a short "nothing new" (304), and the list kept from
//!   before stands. One request at a time, at most [`client::MOST_A_MINUTE`] a minute
//!   ([`client::Pace`]).
//! - **Which songs are fetched:** a song is fetched when it isn't in the library yet (or was
//!   never fetched), and when its `song_updated_at` in the list moves from what the list said
//!   when it was last fetched. For an item that doesn't say when its song changed: also when a
//!   service it is in changed, and otherwise about once a day. Each at most once a check,
//!   however many services it is in. A song TimelyChurch no longer has (404) is noted as gone.
//! - **Applying** is the app's (`apply`), on the window's thread: new songs and new playlists at
//!   once; changes to songs and playlists only while nothing is on screen.
//! - **Problems:** a refused token (401, or a 403 that says `device_revoked` anywhere) means the computer
//!   was disconnected in TimelyChurch: the token is forgotten, and nothing more is asked until it
//!   is connected again. Any other 403 (the church's subscription isn't active, its plan doesn't
//!   include this) is a pause: the token is kept, TimelyChurch's words are shown, said once in
//!   the notices and the log, and TimelyChurch is asked again on a slow clock (its `Retry-After`
//!   or `max-age` when the 403 gives one, else every 15 minutes, up to a tenth more), on Try Again
//!   and at the next start; the first answer ends the pause. Songs shown are still counted, and
//!   sent once it answers.
//!   "Wait" (429) is waited out, by the whole device: until its `Retry-After` is over, no check,
//!   no song use and no Check Now asks anything; met while fetching songs, the songs fetched so
//!   far are kept. No network, or an answer that is a problem (5xx): the playlists and songs
//!   already made work as they are, and it asks again after 30 s, then 60, 120… up to 10 minutes (one clock for
//!   checks and sends, back to 30 s once TimelyChurch answers). A services list that isn't there
//!   (404) is the Worship API switched off for the church: song uses wait until a list is
//!   answered again.
//! - **Song uses** queued on disk are sent while connected, each with its own idempotency key;
//!   one is taken off the queue only when TimelyChurch has it. A 404 to a song use is either the
//!   API switched off or a song TimelyChurch doesn't know: it is kept, a check is asked for, and
//!   only a second 404, after TimelyChurch has answered that check's list, lets it go.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use super::client::{self, Pace, Paired, Problem, Sent};
use super::store::{Cached, Files, Settings, UseBook};
use super::wire::{self, Id, PairRequest, ServicesReply, Song};
use crate::notices::{Heard, Notices, Outage};

/// How long after the app starts the first check is made.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(10);
/// How often the services are asked for while connected, when the list doesn't say how long it
/// stays fresh.
const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
/// The soonest and the latest a list's `max-age` sets the next check at: whatever TimelyChurch
/// (or anything at its address) says, it is never asked more often, nor followed less often.
const SOONEST_CHECK: Duration = Duration::from_secs(30);
const LATEST_CHECK: Duration = Duration::from_secs(60 * 60);
/// How often a song whose item doesn't say when it changed, and seems unchanged, is fetched anyway.
const SONG_EVERY: i64 = 24 * 60 * 60;
/// How many days ahead services are asked for (TimelyChurch takes up to 92 days and 200 services).
pub const DAYS_AHEAD: i64 = 28;
/// A song as a check asks for it: its id, and its arrangement's (none: its default).
pub type Asked = (Id, Option<Id>);

/// The most songs one check fetches; any more wait for the next.
const MOST_SONGS_A_CHECK: usize = 300;
/// How long the first wait is after TimelyChurch couldn't be reached or answered with a problem;
/// it doubles with each failure in a row, up to the most (TimelyChurch: 30, 60, 120 s, up to 10
/// minutes).
const FIRST_BACKOFF: Duration = Duration::from_secs(30);
const MOST_BACKOFF: Duration = Duration::from_secs(10 * 60);

/// How long after a check the next is due: the list's `max-age` (kept between [`SOONEST_CHECK`]
/// and [`LATEST_CHECK`]; [`CHECK_EVERY`] when it gave none) and up to a tenth more, by `roll`
/// (any number), so many computers don't ask at the same moment. Never less: an answer is not
/// asked for again while it is fresh.
pub fn check_interval(max_age: Option<Duration>, roll: u64) -> Duration {
    let base = max_age.map_or(CHECK_EVERY, |age| age.clamp(SOONEST_CHECK, LATEST_CHECK));
    // 0 to 100 thousandths of it: 0 to 10%.
    base + base * u32::try_from(roll % 101).unwrap_or(0) / 1000
}

/// How often a paused connection (a 403 for the church's subscription or plan) asks again when
/// the 403 says nothing of when, and the longest it waits whatever it says.
const PAUSED_EVERY: Duration = Duration::from_secs(15 * 60);
const LONGEST_PAUSE: Duration = Duration::from_secs(24 * 60 * 60);

/// How long a paused connection waits before it asks again: the 403's `Retry-After` when it gave
/// one, else its `max-age` (no sooner than [`SOONEST_CHECK`]: many servers send `max-age=0` on
/// every answer), else [`PAUSED_EVERY`]; at most [`LONGEST_PAUSE`]; and up to a tenth more, by
/// `roll`, never less.
pub fn paused_interval(retry_after: Option<Duration>, max_age: Option<Duration>, roll: u64) -> Duration {
    let base = retry_after.or(max_age.map(|age| age.max(SOONEST_CHECK))).unwrap_or(PAUSED_EVERY).min(LONGEST_PAUSE);
    base + base * u32::try_from(roll % 101).unwrap_or(0) / 1000
}

/// Whether reading the system's store may put a question up each time, one whose dismissal it
/// doesn't tell apart from other failures: on Linux, the keyring's unlock prompt, which
/// `secret-tool` reports as it reports any other failure (`secrets::Unread::Denied` is never given
/// there).
const ASKS_EACH_TIME: bool = cfg!(all(unix, not(target_os = "macos")));

/// Whether the kept token is read again by itself after this many failures in a row (counting
/// this one): never once the person turned the system's question down; where a dismissed
/// question can't be told apart (`asks_each_time`), once after the first failure only; else on
/// the backoff. Otherwise only on Check Now or at the next start.
pub fn reads_again_by_itself(denied: bool, failures: u32, asks_each_time: bool) -> bool {
    !denied && (!asks_each_time || failures <= 1)
}

/// How long to wait after this many failures in a row: 30 s, 60, 120, 240, 480, then 10 minutes.
pub fn backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(5);
    (FIRST_BACKOFF * 2_u32.pow(doublings)).min(MOST_BACKOFF)
}

/// A number that differs from one call to the next, for the checks' jitter (no randomness crate:
/// the standard library's hash keys are random).
fn roll() -> u64 {
    use std::hash::BuildHasher;
    std::collections::hash_map::RandomState::new().hash_one(Instant::now())
}

/// How the connection stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// The kept token is being read.
    Reading,
    #[default]
    NotConnected,
    /// A pairing code is being exchanged.
    Pairing,
    Connected,
    /// TimelyChurch refused the token: the computer was disconnected there.
    Disconnected,
    /// TimelyChurch turned the requests down for now (403: the church's subscription or plan),
    /// in the words `trouble` holds: paused. The token is kept; the services are asked for again
    /// on a slow clock ([`paused_interval`]), on Try Again (Check Now) and at the next start, and
    /// the first answer ends it.
    Refused,
}

/// What a check found, for the app to apply.
#[derive(Clone, Debug, Default)]
pub struct Fetched {
    /// The services list: as sent now, or the one kept when nothing changed.
    pub list: ServicesReply,
    /// The list as sent and its ETag, to keep once it is applied (`None` when it was the one
    /// kept already).
    pub keep: Option<Cached>,
    /// The list was answered now (not only the one kept): services missing from it inside the
    /// dates asked for were removed in TimelyChurch.
    pub fresh: bool,
    /// The first date asked for.
    pub from: String,
    /// Songs fetched: what was asked for, and the song.
    pub songs: Vec<((Id, Option<Id>), Song)>,
    /// Songs TimelyChurch no longer has.
    pub gone: Vec<(Id, Option<Id>)>,
    /// Songs that couldn't be fetched this time (the network, or an answer that wasn't a song).
    pub failed: Vec<(Id, Option<Id>)>,
    /// Problems with single songs, for the log.
    pub problems: Vec<String>,
    /// How long the list's answer stays fresh, as it said.
    pub max_age: Option<Duration>,
    /// TimelyChurch asked to wait (429) while songs were fetched: the songs not fetched yet are
    /// in `failed`, and the next check waits this long at least.
    pub wait: Option<Duration>,
    /// When the check began.
    pub asked_at: Option<Instant>,
    /// A song couldn't be fetched because TimelyChurch couldn't be reached or answered with a
    /// problem of its own (5xx): the check stopped there, and the next waits on the backoff.
    pub backed_off: bool,
    /// For each song fetched or found gone, what the list of the check that did so said of when
    /// it last changed: kept with the song when it is applied, so a song kept from an earlier
    /// check (one a later check couldn't fetch again) is fetched again once the list says it
    /// changed since.
    pub stamps: HashMap<Asked, Option<String>>,
}

impl Fetched {
    /// What the list of the check that fetched (or found gone) this song said of when it last
    /// changed; the list's own when no check said.
    pub fn stamp(&self, song: &Id, arrangement: Option<&Id>) -> Option<String> {
        match self.stamps.get(&(song.clone(), arrangement.cloned())) {
            Some(stamp) => stamp.clone(),
            None => listed_stamp(&self.list, song, arrangement),
        }
    }

    /// Nothing to apply: the list kept stands (304), and no song was fetched, found gone or
    /// missed.
    pub fn nothing_new(&self) -> bool {
        !self.fresh && self.songs.is_empty() && self.gone.is_empty() && self.failed.is_empty()
    }
}

/// Why pairing didn't connect: for the card, how long TimelyChurch asked to wait (a 429), and
/// for the log (its status and code only, never TimelyChurch's words).
struct NotPaired {
    words: String,
    wait: Option<Duration>,
    log: String,
}

/// What a finished thread found.
enum Answer {
    /// The token kept, read at the start: none kept, or the store couldn't be read (why).
    TokenRead(u64, Result<Option<String>, super::token::Unread>),
    /// Pairing: the address it was made with and the token kept, or why not.
    Paired(u64, String, Result<Paired, NotPaired>),
    /// A check's findings (boxed: they are large beside the others).
    Checked(u64, Box<Result<Fetched, Problem>>),
    /// Song uses sent or let go (their keys), those answered with a 404 and kept, and the
    /// problem that stopped the rest, if one did.
    Sent(u64, Vec<String>, Vec<String>, Option<Problem>),
}

/// The connection to TimelyChurch, kept on the window's thread.
pub struct Connection {
    /// The address TimelyChurch is asked at (`super::base`): its own, or the testing aid's.
    base: String,
    files: Option<Files>,
    pub settings: Settings,
    token: Option<String>,
    pub status: Status,
    /// The last problem, in a sentence, for the card (cleared by the next good answer).
    pub trouble: Option<String>,
    /// The kept token couldn't be read, and hasn't been since: why, and what reads it again.
    pub unread: Option<super::view::Unread>,
    pub(crate) keychain: crate::notices::keychain::ReadDenial,
    /// When the last check failed (it counts while connected with trouble), and what the
    /// notices have said of it (`tell_outage`).
    pub failed_at: Option<Instant>,
    outage: Outage,
    next_check: Option<Instant>,
    checking: bool,
    /// A check was asked for (Check Now) while one was under way.
    check_again: bool,
    /// What the last check found, until the app has applied all of it.
    pub waiting: Option<Fetched>,
    /// When to try applying what waits again (it waited because something was on screen);
    /// `None`: as soon as the app looks.
    pub apply_at: Option<Instant>,
    /// The services list last applied (or kept from before), for what a song use says: the
    /// service and the key it was sung in.
    pub list: ServicesReply,
    /// The slide on screen when song uses were last looked for: its song, the playlist item it
    /// is from and the playlist in front (see `app`).
    pub looked: Option<(usize, Option<usize>, usize)>,
    pub uses: UseBook,
    sending: bool,
    next_send: Option<Instant>,
    /// Counts connections (each pairing or disconnection), so an answer that comes back for an
    /// earlier one is let go.
    generation: u64,
    /// The generation now, for the threads: one of an earlier connection stops asking.
    alive: Arc<AtomicU64>,
    /// The device's turn to ask: one request at a time, so many a minute.
    pace: Arc<Pace>,
    /// Checks and sends that failed in a row (no network, a problem answered), for the backoff.
    failures: u32,
    /// TimelyChurch asked to wait (a 429's `Retry-After`) until then: its limit is the
    /// device's, so no check, no song use and no Check Now asks before it, whichever was told.
    wait_until: Option<Instant>,
    /// TimelyChurch asked to wait before another pairing code is tried (a 429 to pairing; its
    /// limits are per address and per hour): Connect is refused until then, saying until when.
    pub(super) pair_wait_until: Option<Instant>,
    /// The kept token is being read on a thread of its own.
    reading: bool,
    /// Something is on screen (the app says, before each `tick`): the kept token isn't read
    /// again by itself meanwhile, as the system may put its question over the operator's window.
    pub on_screen: bool,
    /// The playlists whose remaking waits until their song is off screen (the app says), for
    /// the card.
    pub held: Vec<String>,
    /// The store for secrets couldn't be read (locked, or its question answered Deny): how many
    /// times in a row, and when it is asked again. The connection is kept meanwhile.
    read_failures: u32,
    pub(super) read_again: Option<Instant>,
    /// Since when the Worship API seems switched off (the services list, or a song use, was a
    /// 404): song uses wait until a check that began after it is answered.
    api_off: Option<Instant>,
    /// What the window should say, once each (taken by the app).
    pub said: Vec<Said>,
    /// The keys of services whose new playlist isn't in the playlists' file yet
    /// ([`Connection::hold_new_services`]).
    unwritten: HashSet<String>,
    /// The keys of songs changed by TimelyChurch whose files don't hold that yet
    /// ([`Connection::hold_song`]).
    unwritten_songs: HashSet<String>,
    unsaved: Unsaved,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

/// Something to say in the window's notices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Connected(String),
    Disconnected,
    /// Refused for now, in these words (TimelyChurch's own, cleaned, or ours).
    Refused(String),
    /// The connection kept couldn't be read from the system's store (it is kept, and read again
    /// later), in these words.
    NotRead(String),
    /// What is kept of TimelyChurch couldn't be saved, in these words; it is tried again.
    NotSaved(String),
}

/// Which of the connection's own files couldn't be saved, how many tries in a row have failed,
/// and when the next is due.
#[derive(Default)]
struct Unsaved {
    settings: bool,
    uses: bool,
    tries: u32,
    again: Option<Instant>,
}

impl Connection {
    /// The connection as it was left, asking TimelyChurch at `base` (`super::base`). The token
    /// kept is read (on a thread of its own) only when the settings say the computer was paired
    /// at this same address, with a church TimelyChurch named; with nothing paired, there is no
    /// thread, no token read and no request.
    pub fn new(base: String, files: Option<Files>) -> Connection {
        // As pairing keeps it (`https://` added, the host in lower case), so the address paired
        // at is found again; one that can't be used stays as given, and pairing says why.
        let base = client::base(&base).unwrap_or(base);
        let (tx, rx) = channel();
        let settings = files.as_ref().map(Files::settings).unwrap_or_default();
        let uses = files.as_ref().map(Files::uses).unwrap_or_default();
        let mut connection = Connection {
            base,
            files,
            settings,
            token: None,
            status: Status::NotConnected,
            trouble: None,
            unread: None,
            keychain: Default::default(),
            failed_at: None,
            outage: Outage::asked_every(MOST_BACKOFF),
            next_check: None,
            checking: false,
            check_again: false,
            waiting: None,
            apply_at: None,
            list: ServicesReply::default(),
            looked: None,
            uses,
            sending: false,
            next_send: None,
            generation: 0,
            alive: Arc::new(AtomicU64::new(0)),
            pace: Arc::new(Pace::default()),
            failures: 0,
            wait_until: None,
            pair_wait_until: None,
            reading: false,
            on_screen: false,
            held: Vec::new(),
            read_failures: 0,
            read_again: None,
            api_off: None,
            said: Vec::new(),
            unwritten: HashSet::new(),
            unwritten_songs: HashSet::new(),
            unsaved: Unsaved::default(),
            tx,
            rx,
        };
        // A song use answered with a 404 last time waits until a list is answered this time.
        if connection.uses.queued.iter().any(|queued| queued.not_found) {
            connection.api_off = Some(Instant::now());
        }
        // Paired at this address, with a church TimelyChurch named: what was kept is taken up
        // again. Paired at another (a test copy paired with a stand-in before TimelyChurch's
        // address was built in, or started without the testing aid since), or before the church's
        // id was kept: that connection is let go, as another church's would be, its token never
        // sent here, and the card asks for a new code.
        // An address `client::base` refuses (a testing aid over plain http to another computer)
        // never gets the token, even if the settings name it.
        let usable = client::base(&connection.base).is_ok();
        let here = usable && connection.settings.address == connection.base && !connection.church().is_empty();
        if !here && !connection.settings.address.is_empty() {
            let was_connected = connection.settings.connected;
            // Its token goes too, at the address it was kept under: never sent anywhere again.
            // (At this same address, a new pairing takes its place.)
            if was_connected && connection.settings.address != connection.base {
                let old = connection.settings.address.clone();
                std::thread::spawn(move || super::token::forget(&old));
            }
            connection.settings = Settings::default();
            connection.save_settings();
            if was_connected {
                connection.trouble = Some(pair_again_words());
            }
        }
        // Disconnected in TimelyChurch before the app was last closed: still said.
        connection.status =
            if connection.settings.disconnected_there && here { Status::Disconnected } else { Status::NotConnected };
        connection.list = connection
            .files
            .as_ref()
            .and_then(Files::cached)
            .and_then(|cached| ServicesReply::read(&cached.body))
            .unwrap_or_default();
        if connection.settings.connected {
            connection.read_token(crate::secrets::Access::Silent);
        }
        connection
    }

    /// Reads the token on a worker. A read asked for in the app can bring up the Keychain question.
    fn read_token(&mut self, access: crate::secrets::Access) {
        let (tx, address, generation) = (self.tx.clone(), self.settings.address.clone(), self.generation);
        let started = std::thread::Builder::new().name("timelychurch token".to_owned()).spawn(move || {
            let _ = tx.send(Answer::TokenRead(generation, super::token::load_with_access(&address, access)));
        });
        if started.is_ok() {
            self.status = Status::Reading;
            self.reading = true;
            self.read_again = None;
        }
    }

    /// The address TimelyChurch is asked at, when it isn't TimelyChurch's own (the testing
    /// aid's): the card and `sp timelychurch` say it.
    pub fn testing_address(&self) -> Option<&str> {
        (self.base != super::BUILT_IN).then_some(self.base.as_str())
    }

    /// The church paired with, as the keys hold it (`super::church_part`); empty when none is.
    pub fn church(&self) -> String {
        super::church_part(&self.settings.address, self.settings.church_id.as_ref())
    }

    pub fn connected(&self) -> bool {
        self.status == Status::Connected
    }

    /// A check is under way.
    pub fn checking(&self) -> bool {
        self.checking
    }

    /// The kept token is being read just now.
    pub fn reading(&self) -> bool {
        self.reading
    }

    pub(crate) fn retry_denied_token(&mut self) -> bool {
        if self.keychain.denied && self.status == Status::Reading && !self.reading {
            self.read_token(crate::secrets::Access::UserRequested);
            return self.reading;
        }
        false
    }

    /// What the notices say of checks that can't reach TimelyChurch (`notices::Outage`): once an
    /// outage, after a while (nothing of TimelyChurch's on screen needs it, so never at once).
    /// A pairing code given meanwhile goes on with the same outage; it ends, its entry taken
    /// away, when TimelyChurch answers, or the computer is disconnected (here or there, nothing
    /// is asked then). True when the notices changed.
    pub fn tell_outage(&mut self, notices: &mut Notices) -> bool {
        let heard = match self.status {
            Status::Connected if self.trouble.is_some() => self.failed_at.map_or(Heard::Nothing, Heard::Failed),
            Status::Connected | Status::Refused | Status::Disconnected | Status::NotConnected => Heard::Ended,
            Status::Reading | Status::Pairing => Heard::Nothing,
        };
        self.outage.follow(heard, false, || self.trouble.clone().unwrap_or_default(), notices)
    }

    /// A song as TimelyChurch last sent it, kept on this computer.
    /// `church` is the church's part of the keys (`super::church_part`): each church's songs
    /// are kept apart.
    pub fn kept_song(&self, church: &str, song: &Id, arrangement: Option<&Id>) -> Option<Song> {
        self.files.as_ref()?.song(church, song, arrangement)
    }

    /// Exchanges a pairing code for a token, at the address TimelyChurch is asked at. The error
    /// is a sentence.
    pub fn pair(&mut self, code: &str) -> Result<(), String> {
        let address = client::base(&self.base)?;
        // What can't be a code is refused here, never sent, as each wrong code sent counts
        // against the computer's 5 an hour; a code is sent as TimelyChurch writes it, however
        // it was typed (`code_to_send`).
        let Some(code) = super::code_to_send(code) else { return Err(no_code_words()) };
        if self.status == Status::Pairing {
            return Err(crate::i18n::t("integrations.timelychurch.pairing_already", "Connecting already…").to_owned());
        }
        if let Some(until) = self.pair_wait_until.filter(|until| *until > Instant::now()) {
            return Err(pair_wait_words(until));
        }
        self.new_connection();
        self.status = Status::Pairing;
        self.trouble = None;
        let (tx, generation, alive) = (self.tx.clone(), self.generation, self.alive.clone());
        std::thread::spawn(move || {
            let request = PairRequest {
                pairing_code: code,
                device_name: computer_name(),
                app_name: "SoftPresenter".to_owned(),
                app_version: env!("CARGO_PKG_VERSION").to_owned(),
            };
            // A code works once: it is sent only once the store for secrets has shown it can keep
            // the token it brings.
            let not_kept =
                |why: String| NotPaired { log: "the token couldn't be kept".to_owned(), words: why, wait: None };
            let outcome = super::token::can_keep(&address)
                .map_err(not_kept)
                .and_then(|()| {
                    client::pair(&address, &request).map_err(|problem| NotPaired {
                        log: problem_log(&problem),
                        wait: if let Problem::Wait(wait) = problem { Some(wait) } else { None },
                        words: problem_words(&problem),
                    })
                })
                .and_then(|paired| {
                    // Disconnected (or paired again) meanwhile: the token is kept nowhere, and
                    // this answer is let go. Checked in the same turn as the keeping, which
                    // Disconnect's forgetting waits for.
                    let wanted = || alive.load(Ordering::Relaxed) == generation;
                    match super::token::keep_if(&address, &paired.token, wanted) {
                        Ok(true) => Ok(paired),
                        Ok(false) => Err(NotPaired { words: String::new(), wait: None, log: String::new() }),
                        Err(why) => Err(not_kept(why)),
                    }
                });
            let _ = tx.send(Answer::Paired(generation, address, outcome));
        });
        Ok(())
    }

    /// Forgets the token here (TimelyChurch lists the computer until it is disconnected there)
    /// and stops following. The songs and playlists already made stay as they are.
    pub fn disconnect(&mut self) {
        self.held.clear();
        self.token = None;
        self.settings.connected = false;
        self.settings.disconnected_there = false;
        if let Some(files) = &self.files {
            files.forget_cached();
        }
        self.save_settings();
        self.new_connection();
        self.forget_token();
        self.status = Status::NotConnected;
        self.trouble = None;
        self.unread = None;
        self.waiting = None;
        self.wait_until = None;
    }

    /// While TimelyChurch's wait before another pairing code isn't over: the sentence that says
    /// until when.
    pub fn pair_wait(&self) -> Option<String> {
        self.pair_wait_until.filter(|until| *until > Instant::now()).map(pair_wait_words)
    }

    /// Asks for the services now (Check Now; Try Again after a refusal). Says why not, in a
    /// sentence, when it can't.
    pub fn check_now(&mut self) -> Result<(), String> {
        self.check_now_with_access(crate::secrets::Access::Silent)
    }

    /// Whether the services may be asked for now, or why not; nothing is asked.
    pub(crate) fn may_check(&self) -> Result<(), String> {
        match self.status {
            Status::Connected | Status::Refused | Status::Reading => Ok(()),
            _ => {
                Err(crate::i18n::t("integrations.timelychurch.not_connected", "TimelyChurch isn't connected.")
                    .to_owned())
            }
        }
    }

    pub(super) fn check_now_with_access(&mut self, access: crate::secrets::Access) -> Result<(), String> {
        match self.status {
            Status::Connected | Status::Refused if self.checking => {
                self.check_again = true;
                Ok(())
            }
            Status::Connected | Status::Refused => {
                self.next_check = Some(Instant::now());
                Ok(())
            }
            // The kept token couldn't be read: read again now.
            Status::Reading => {
                if !self.reading {
                    self.read_token(access);
                }
                Ok(())
            }
            _ => self.may_check(),
        }
    }

    /// Forgets the kept token on a thread of its own, unless a newer pairing has begun by the time
    /// its turn comes (it then keeps its own token at this address). Called once the connection
    /// has started afresh (`new_connection`), so a pairing still under way can't keep its token
    /// after this: see `token::keep_if`.
    fn forget_token(&self) {
        if self.settings.address.is_empty() {
            return;
        }
        let (address, alive, generation) = (self.settings.address.clone(), self.alive.clone(), self.generation);
        std::thread::spawn(move || super::token::forget_if(&address, || alive.load(Ordering::Relaxed) == generation));
    }

    /// Starts afresh: answers still to come for the connection before are let go.
    fn new_connection(&mut self) {
        self.generation += 1;
        self.alive.store(self.generation, Ordering::Relaxed);
        self.checking = false;
        self.check_again = false;
        self.sending = false;
        self.next_check = None;
        self.reading = false;
        self.keychain.record(false);
        self.read_again = None;
        self.read_failures = 0;
    }

    /// True when a check is due and may start: none under way. Checks go on while what an
    /// earlier one found waits to be applied (something on screen): what they find joins it,
    /// the newest list winning, and the songs waiting aren't fetched again unless they changed
    /// since. Refused for now, a check is due on the paused clock or when Try Again asks for one
    /// (see `trouble_with`). Never while TimelyChurch asked to wait, Check Now or not.
    pub fn check_due(&self) -> bool {
        matches!(self.status, Status::Connected | Status::Refused)
            && self.token.is_some()
            && !self.checking
            && self.next_check.is_some_and(|at| at <= Instant::now())
            && !self.asked_to_wait()
    }

    /// TimelyChurch asked to wait (429), and the wait isn't over.
    fn asked_to_wait(&self) -> bool {
        self.wait_until.is_some_and(|until| until > Instant::now())
    }

    /// Nothing is asked before the end of a wait TimelyChurch asked for: from now on, the device
    /// waits at least this long (a later wait never shortens an earlier one).
    fn wait_at_least(&mut self, wait: Duration) {
        let until = Instant::now() + wait;
        self.wait_until = Some(self.wait_until.map_or(until, |was| was.max(until)));
    }

    /// Starts a check on a thread of its own. `in_library` are the keys of the TimelyChurch
    /// songs in the library now; `today` is the computer's date, `YYYY-MM-DD`.
    pub fn start_check(&mut self, in_library: HashSet<String>, today: jiff::civil::Date, now: i64) {
        let Some(token) = self.token.clone() else { return };
        self.checking = true;
        self.next_check = None;
        let from = today.strftime("%Y-%m-%d").to_string();
        let to = crate::when::days_after(today, DAYS_AHEAD).strftime("%Y-%m-%d").to_string();
        // The songs already fetched and waiting to be applied, with what the list said of each
        // when they were: not fetched again unless that has moved.
        let held = self
            .waiting
            .as_ref()
            .map(|waiting| {
                let asked = waiting.songs.iter().map(|(asked, _)| asked).chain(&waiting.gone);
                asked.map(|asked| (asked.clone(), waiting.stamp(&asked.0, asked.1.as_ref()))).collect()
            })
            .unwrap_or_default();
        let input = CheckInput {
            base: self.settings.address.clone(),
            token,
            from,
            to,
            held,
            settings: self.settings.clone(),
            in_library,
            now,
            files: self.files.clone(),
            pace: self.pace.clone(),
            alive: self.alive.clone(),
            generation: self.generation,
        };
        let (tx, generation) = (self.tx.clone(), self.generation);
        std::thread::spawn(move || {
            let _ = tx.send(Answer::Checked(generation, Box::new(check(&input))));
        });
    }

    /// The app has applied what was waiting: the list and its ETag are kept now, with what was
    /// seen.
    pub fn applied(&mut self, fetched: &Fetched) {
        if let (Some(files), Some(keep)) = (&self.files, &fetched.keep) {
            let _ = files.save_cached(keep);
        }
        self.list = fetched.list.clone();
        self.waiting = None;
        self.save_settings();
    }

    /// Saves what is kept of the church, but for the services and songs held back
    /// ([`Connection::hold_new_services`], [`Connection::hold_song`]). A save that fails is said once and tried again.
    pub fn save_settings(&mut self) {
        let Some(files) = &self.files else { return };
        let saved = if self.unwritten.is_empty() && self.unwritten_songs.is_empty() {
            files.save_settings(&self.settings)
        } else {
            let mut settings = self.settings.clone();
            settings.services.retain(|seen| !self.unwritten.contains(&seen.key));
            for seen in settings.songs.iter_mut().filter(|seen| self.unwritten_songs.contains(&seen.key)) {
                (seen.updated_at, seen.fetched_at) = (None, 0);
            }
            files.save_settings(&settings)
        };
        self.unsaved.settings = saved.is_err();
        self.note_saved(saved);
    }

    /// Saves the songs shown, as [`Connection::save_settings`] does.
    fn save_uses(&mut self) {
        let Some(files) = &self.files else { return };
        let saved = files.save_uses(&self.uses);
        self.unsaved.uses = saved.is_err();
        self.note_saved(saved);
    }

    fn note_saved(&mut self, saved: Result<(), String>) {
        match saved {
            Err(problem) => {
                crate::applog::problem("timelychurch", &problem);
                if self.unsaved.tries == 0 {
                    self.said.push(Said::NotSaved(problem));
                }
                self.unsaved.tries += 1;
                self.unsaved.again = Some(Instant::now() + crate::writer::retry_after(self.unsaved.tries));
            }
            Ok(()) if !self.unsaved.settings && !self.unsaved.uses => self.unsaved = Unsaved::default(),
            Ok(()) => {}
        }
    }

    /// Tries again to save what couldn't be saved: once its wait is up, and at quit.
    pub fn save_again(&mut self) {
        if self.unsaved.settings {
            self.save_settings();
        }
        if self.unsaved.uses {
            self.save_uses();
        }
    }

    /// These services' playlists are new, and not in the playlists' file yet: until they are
    /// ([`Connection::playlists_written`]) the settings saved don't say the services are
    /// followed. A start that found one followed and its playlist missing would take it for one
    /// the church deleted, and never make it again.
    pub fn hold_new_services(&mut self, keys: impl IntoIterator<Item = String>) {
        self.unwritten.extend(keys);
    }

    /// The playlists' file holds every playlist there is now.
    pub fn playlists_written(&mut self) {
        if !std::mem::take(&mut self.unwritten).is_empty() {
            self.save_settings();
        }
    }

    /// This song was changed by TimelyChurch, and its file doesn't hold that yet: until it does
    /// ([`Connection::songs_written`]) the settings saved have it as never fetched, so a start
    /// that reads the old file fetches it again.
    pub fn hold_song(&mut self, key: String) {
        self.unwritten_songs.insert(key);
    }

    pub fn holds_songs(&self) -> bool {
        !self.unwritten_songs.is_empty()
    }

    /// The files of these songs hold them as they are now.
    pub fn songs_written(&mut self, keys: impl IntoIterator<Item = String>) {
        let held = self.unwritten_songs.len();
        for key in keys {
            self.unwritten_songs.remove(&key);
        }
        if self.unwritten_songs.len() != held {
            self.save_settings();
        }
    }

    /// The device may tell TimelyChurch which songs were shown: pairing gave its token the scope
    /// for it, or didn't say.
    pub fn may_tell_uses(&self) -> bool {
        self.settings.scopes.as_ref().is_none_or(|scopes| scopes.iter().any(|scope| scope == wire::SONG_USE_SCOPE))
    }

    /// Counts a song shown in a service (see [`UseBook::count`]); it is sent soon. Nothing is
    /// counted before a church pairs, nor for a device that may not tell song uses.
    pub fn count_use(&mut self, counted_as: &str, used: super::wire::SongUse) -> bool {
        if self.church().is_empty() || !self.may_tell_uses() || !self.uses.count(counted_as, used) {
            return false;
        }
        self.save_uses();
        self.next_send = Some(Instant::now());
        true
    }

    /// Takes in finished threads' answers and starts the song uses' sending when due. Says when
    /// to look again.
    pub fn tick(&mut self) -> Option<Instant> {
        if self.unsaved.again.is_some_and(|at| at <= Instant::now()) {
            self.save_again();
        }
        while let Ok(answer) = self.rx.try_recv() {
            self.take(answer);
        }
        if self.status == Status::Connected
            && !self.sending
            && self.api_off.is_none()
            && !self.uses.queued.is_empty()
            && self.next_send.is_none_or(|at| at <= Instant::now())
            && !self.asked_to_wait()
            && let Some(token) = self.token.clone()
        {
            self.sending = true;
            self.next_send = None;
            let (tx, generation, base, queued) =
                (self.tx.clone(), self.generation, self.settings.address.clone(), self.uses.queued.clone());
            let (pace, alive) = (self.pace.clone(), self.alive.clone());
            std::thread::spawn(move || {
                let mut sent = Vec::new();
                let mut not_found = Vec::new();
                let mut stopped = None;
                for one in &queued {
                    if alive.load(Ordering::Relaxed) != generation {
                        break;
                    }
                    let answer = {
                        let _turn = pace.turn();
                        client::song_use(&base, &token, &one.used, &one.key)
                    };
                    match answer {
                        Ok(Sent::Recorded) => sent.push(one.key.clone()),
                        Ok(Sent::Refused(why)) => {
                            crate::applog::problem("timelychurch", &format!("a song use was refused: {why}"));
                            sent.push(one.key.clone());
                        }
                        // A second 404, with the Worship API on (sending waits while it seems
                        // off, and a 404 before made it seem so until a list was answered):
                        // TimelyChurch doesn't know the song.
                        Ok(Sent::NotFound(why)) if one.not_found => {
                            crate::applog::problem("timelychurch", &format!("a song use was refused: {why}"));
                            sent.push(one.key.clone());
                        }
                        Ok(Sent::NotFound(why)) => {
                            not_found.push(one.key.clone());
                            stopped = Some(Problem::NotFound(why));
                            break;
                        }
                        Err(problem) => {
                            stopped = Some(problem);
                            break;
                        }
                    }
                }
                let _ = tx.send(Answer::Sent(generation, sent, not_found, stopped));
            });
        }
        // Retry after the wait, while nothing is on screen.
        if self.status == Status::Reading
            && !self.reading
            && !self.on_screen
            && self.read_again.is_some_and(|at| at <= Instant::now())
        {
            self.read_token(crate::secrets::Access::Silent);
        }
        let busy = self.checking || self.sending || self.reading || self.status == Status::Pairing;
        // Refused for now, only a check Try Again asked for is waited for, and nothing is sent.
        let asking = matches!(self.status, Status::Connected | Status::Refused);
        let sending = self.status == Status::Connected && self.api_off.is_none() && !self.uses.queued.is_empty();
        // Song uses held back only by a wait TimelyChurch asked for are due when it ends.
        let send_at = self.next_send.or(self.wait_until.filter(|_| self.asked_to_wait()));
        // While something is on screen, looked at again now and then, not read.
        let read_again = self
            .read_again
            .filter(|_| self.status == Status::Reading)
            .map(|at| if self.on_screen { at.max(Instant::now() + Duration::from_secs(5)) } else { at });
        let due = [self.next_check.filter(|_| asking), send_at.filter(|_| sending), read_again];
        // Nothing is due before a wait TimelyChurch asked for ends.
        let due = due.into_iter().flatten().min().map(|at| self.wait_until.map_or(at, |until| at.max(until)));
        // The card says a wait before another pairing code until it ends.
        let pair_wait = self.pair_wait_until.filter(|until| *until > Instant::now());
        let due = [due, pair_wait, self.unsaved.again].into_iter().flatten().min();
        if busy { Some(Instant::now() + Duration::from_millis(250)) } else { due }
    }

    fn take(&mut self, answer: Answer) {
        let generation = match &answer {
            Answer::TokenRead(g, _) | Answer::Paired(g, ..) | Answer::Checked(g, _) | Answer::Sent(g, ..) => *g,
        };
        if generation != self.generation {
            return;
        }
        match answer {
            Answer::TokenRead(_, read) => {
                self.reading = false;
                let was_denied = self.keychain.denied;
                self.keychain.record(read.as_ref().is_err_and(|unread| unread.denied()));
                match read {
                    Ok(Some(token)) => {
                        self.token = Some(token);
                        self.status = Status::Connected;
                        self.next_check = Some(Instant::now() + FIRST_CHECK_AFTER);
                        if self.read_failures > 0 {
                            self.trouble = None;
                        }
                        self.read_failures = 0;
                        self.unread = None;
                    }
                    Ok(None) => {
                        self.unread = None;
                        self.status = Status::NotConnected;
                        self.settings.connected = false;
                        self.save_settings();
                    }
                    // Not "no token": the store couldn't be read (a locked keyring, the Keychain's
                    // question answered Deny). The connection is kept and said once. Locked, it
                    // is read again later, while nothing is on screen; turned down, only on
                    // Check Now or at the next start.
                    Err(unread) => {
                        // Turned down: said plainly, not in the system's words for it (a Mac's
                        // are "The user name or passphrase you entered is not correct").
                        let denied = unread.denied();
                        let why = if denied { turned_down_words() } else { unread.words() };
                        crate::applog::problem(
                            "timelychurch",
                            if denied {
                                "the kept connection couldn't be read: the system's question was turned down"
                            } else {
                                "the kept connection couldn't be read"
                            },
                        );
                        let first = self.read_failures == 0 || (was_denied && !denied);
                        self.read_failures = self.read_failures.saturating_add(1);
                        let by_itself = reads_again_by_itself(denied, self.read_failures, ASKS_EACH_TIME);
                        self.read_again = by_itself.then(|| Instant::now() + backoff(self.read_failures));
                        let words = unread_words(&why, by_itself);
                        self.unread = Some(super::view::Unread { why, by_itself, denied });
                        self.trouble = Some(words.clone());
                        if first {
                            self.said.push(Said::NotRead(words));
                        }
                    }
                }
            }
            Answer::Paired(_, address, Ok(paired)) => {
                let same_church = super::church_part(&address, Some(&paired.church_id)) == self.church();
                if !same_church {
                    // Another church: nothing seen of the last one counts for this one, and the
                    // last one's songs shown are never told to this one (its ids are its own).
                    self.settings = Settings::default();
                    self.uses = UseBook::default();
                    self.save_uses();
                }
                if let Some(files) = &self.files {
                    files.forget_cached();
                }
                self.settings.address = address;
                self.settings.church = paired.church.clone();
                self.settings.church_id = Some(paired.church_id.clone());
                self.settings.scopes = paired.scopes.clone();
                self.settings.connected = true;
                self.settings.disconnected_there = false;
                self.save_settings();
                self.pair_wait_until = None;
                self.token = Some(paired.token);
                self.status = Status::Connected;
                self.trouble = None;
                self.failures = 0;
                // Another device now: a wait asked of the last one isn't this one's.
                self.wait_until = None;
                // A song use answered with a 404 waits until this connection's first list.
                self.api_off = self.uses.queued.iter().any(|queued| queued.not_found).then(Instant::now);
                self.next_check = Some(Instant::now());
                // The church by its id only: the log goes into problem reports.
                crate::applog::event("timelychurch", &format!("connected to church {}", paired.church_id));
                self.said.push(Said::Connected(paired.church));
            }
            Answer::Paired(_, _, Err(NotPaired { words, wait, log })) => {
                // Asked to wait: no code is sent until then, and the card says until when.
                let why = match wait {
                    Some(wait) => {
                        let until = Instant::now() + wait;
                        self.pair_wait_until = Some(self.pair_wait_until.map_or(until, |was| was.max(until)));
                        pair_wait_words(until)
                    }
                    None => words,
                };
                crate::applog::problem("timelychurch", &format!("pairing didn't connect: {log}"));
                self.status = Status::NotConnected;
                self.trouble = Some(why);
            }
            Answer::Checked(_, outcome) => {
                self.checking = false;
                match *outcome {
                    Ok(fetched) => {
                        if self.status == Status::Refused {
                            // Try Again, and TimelyChurch answered: asking and sending go on.
                            crate::applog::event("timelychurch", "TimelyChurch answered again");
                            self.status = Status::Connected;
                        }
                        self.trouble = None;
                        // A check stopped part way by TimelyChurch out of reach or failing counts
                        // as a failure: the next waits on the backoff, not the list's max-age.
                        self.failures = if fetched.backed_off { self.failures.saturating_add(1) } else { 0 };
                        // A list answered by a check that began after the API seemed off: it is
                        // on, and song uses go again.
                        if self.api_off.is_some_and(|since| fetched.asked_at.is_some_and(|asked| asked >= since)) {
                            self.api_off = None;
                            self.next_send = None;
                        }
                        self.settings.last_checked = Some(crate::when::unix_now());
                        for problem in &fetched.problems {
                            crate::applog::problem("timelychurch", problem);
                        }
                        let wait = fetched.wait;
                        if let Some(wait) = wait {
                            self.wait_at_least(wait);
                        }
                        let next = if fetched.backed_off {
                            backoff(self.failures)
                        } else {
                            check_interval(fetched.max_age, roll())
                        }
                        .max(wait.unwrap_or_default());
                        // Nothing new (most checks, every 30 s on a service day): nothing to
                        // apply, save or draw.
                        if fetched.nothing_new() && self.waiting.is_none() {
                            self.next_check = Some(Instant::now() + next);
                            if std::mem::take(&mut self.check_again) && self.status == Status::Connected {
                                self.next_check = Some(Instant::now());
                            }
                            return;
                        }
                        // What a check before found and isn't applied yet: its songs not
                        // fetched again this time are kept with this check's.
                        let mut fetched = fetched;
                        if let Some(mut before) = self.waiting.take() {
                            // Each kept with the stamp of the check that fetched it, not this
                            // check's list's: one this check failed to fetch again is fetched
                            // again by the next, if its song changed since.
                            for (asked, song) in std::mem::take(&mut before.songs) {
                                if !fetched.songs.iter().any(|(have, _)| *have == asked)
                                    && !fetched.gone.contains(&asked)
                                {
                                    let stamp = before.stamp(&asked.0, asked.1.as_ref());
                                    fetched.stamps.insert(asked.clone(), stamp);
                                    fetched.songs.push((asked, song));
                                }
                            }
                            for asked in before.gone.iter() {
                                if !fetched.gone.contains(asked) && !fetched.songs.iter().any(|(have, _)| have == asked)
                                {
                                    let stamp = before.stamp(&asked.0, asked.1.as_ref());
                                    fetched.stamps.insert(asked.clone(), stamp);
                                    fetched.gone.push(asked.clone());
                                }
                            }
                        }
                        self.waiting = Some(fetched);
                        self.apply_at = None;
                        self.save_settings();
                        self.next_check = Some(Instant::now() + next);
                        if wait.is_some() {
                            // Asked to wait part way: Check Now meanwhile doesn't ask sooner.
                            self.check_again = false;
                        }
                    }
                    Err(problem) => self.trouble_with(problem, true),
                }
                if std::mem::take(&mut self.check_again) && self.status == Status::Connected {
                    self.next_check = Some(Instant::now());
                }
            }
            Answer::Sent(_, keys, not_found, stopped) => {
                self.sending = false;
                if !keys.is_empty() || !not_found.is_empty() {
                    self.uses.sent(&keys);
                    self.uses.not_found(&not_found);
                    self.save_uses();
                }
                if !keys.is_empty() {
                    crate::applog::event("timelychurch", &format!("told TimelyChurch of {} song use(s)", keys.len()));
                }
                match stopped {
                    Some(problem) => self.trouble_with(problem, false),
                    None => {
                        self.next_send = None;
                        self.failures = 0;
                    }
                }
            }
        }
    }

    /// What a problem means for the connection.
    pub(super) fn trouble_with(&mut self, problem: Problem, checking: bool) {
        let unreachable = matches!(problem, Problem::Unreachable(_));
        let not_found = matches!(problem, Problem::NotFound(_));
        match problem {
            Problem::Disconnected => {
                crate::applog::problem("timelychurch", "the token was refused: disconnected in TimelyChurch");
                self.token = None;
                self.settings.connected = false;
                self.settings.disconnected_there = true;
                if let Some(files) = &self.files {
                    files.forget_cached();
                }
                self.save_settings();
                self.new_connection();
                self.forget_token();
                self.status = Status::Disconnected;
                self.trouble = Some(disconnected_words());
                self.said.push(Said::Disconnected);
            }
            Problem::Refused { code, words, retry_after, max_age } => {
                // Said once: answers still to come from before are let go (a check and a send
                // both refused), and Try Again refused in the same words says nothing new.
                let first = self.status != Status::Refused;
                if first || self.trouble.as_deref() != Some(words.as_str()) {
                    let code = code.unwrap_or_else(|| "403".to_owned());
                    // Its code only: TimelyChurch's words may name the church, and the log goes
                    // into problem reports.
                    crate::applog::problem(
                        "timelychurch",
                        &format!(
                            "refused for now ({code}) (paused: the connection is kept, and TimelyChurch is asked again in a while, on Try Again or at the next start)"
                        ),
                    );
                }
                self.new_connection();
                self.next_send = None;
                self.status = Status::Refused;
                self.trouble = Some(words.clone());
                // Paused: asked again by itself, slowly, so it resumes once the church's
                // subscription or plan is back (TimelyChurch, December 2026).
                self.next_check = Some(Instant::now() + paused_interval(retry_after, max_age, roll()));
                if first {
                    self.said.push(Said::Refused(words));
                }
            }
            Problem::Wait(wait) => {
                // Paused, nothing is sent, and a check asked to wait waits at least as long as
                // asked, on the paused clock. Whichever was asked to wait, nothing else asks
                // before the wait ends either (`wait_until`).
                self.wait_at_least(wait);
                let paused = self.status == Status::Refused;
                if checking {
                    let after = if paused { paused_interval(Some(wait), None, roll()) } else { wait };
                    self.next_check = Some(Instant::now() + after);
                } else {
                    self.next_send = (!paused).then(|| Instant::now() + wait);
                }
            }
            // A song use answered with a 404: kept, sending waits, and a check now says whether
            // the Worship API is on (see `tick`).
            Problem::NotFound(why) if !checking => {
                crate::applog::problem("timelychurch", &format!("a song use was answered 404, kept for now: {why}"));
                self.api_off.get_or_insert_with(Instant::now);
                self.next_send = None;
                if self.status == Status::Connected {
                    if self.checking {
                        self.check_again = true;
                    } else {
                        self.next_check = Some(Instant::now());
                    }
                }
            }
            // Paused, a check that went wrong leaves the pause as it is (its words stay in the
            // card) and the next comes on the paused clock.
            Problem::Unreachable(why) | Problem::Other(why) | Problem::NotFound(why) | Problem::Server(why)
                if checking && self.status == Status::Refused =>
            {
                crate::applog::problem("timelychurch", &why);
                self.next_check = Some(Instant::now() + paused_interval(None, None, roll()));
            }
            Problem::Unreachable(why) | Problem::Other(why) | Problem::NotFound(why) | Problem::Server(why) => {
                crate::applog::problem("timelychurch", &why);
                self.failures = self.failures.saturating_add(1);
                let again = Instant::now() + backoff(self.failures);
                if checking {
                    if not_found {
                        // The services list isn't there: the Worship API is switched off.
                        self.api_off.get_or_insert_with(Instant::now);
                    }
                    // In the card at once; in the notices once an outage, after a while
                    // (`tell_outage`). Why it couldn't be reached (a lookup that failed, a
                    // timeout) is the log's only.
                    self.trouble = Some(if unreachable { crate::notices::unreachable("TimelyChurch") } else { why });
                    self.failed_at = Some(Instant::now());
                    self.next_check = Some(again);
                } else {
                    self.next_send = Some(again);
                }
            }
        }
    }
}

/// "This computer was disconnected from TimelyChurch", as TimelyChurch asked it to be said.
pub fn disconnected_words() -> String {
    crate::i18n::t("integrations.timelychurch.disconnected", "This computer was disconnected from TimelyChurch.")
        .to_owned()
}

/// What is said of something given as a pairing code that can't be one.
pub(super) fn no_code_words() -> String {
    crate::i18n::t(
        "integrations.timelychurch.no_code",
        "Type the pairing code from TimelyChurch (Worship › Setlists › Devices).",
    )
    .to_owned()
}

/// That the system asked whether SoftPresenter may use the kept connection, and was answered
/// no. Only a Mac says so (`secrets::Unread::denied`), so its names are used.
pub(super) fn turned_down_words() -> String {
    crate::i18n::t(
        "integrations.timelychurch.read_turned_down",
        "macOS asked whether SoftPresenter may use the TimelyChurch connection kept in the Keychain, and the answer was Deny.",
    )
    .to_owned()
}

/// What is said when the kept token couldn't be read: why, that the connection is kept, and
/// when it is read again (by itself in a while, or only on Check Now or at the next start).
pub(super) fn unread_words(why: &str, by_itself: bool) -> String {
    let again = if !by_itself {
        crate::i18n::t(
            "integrations.timelychurch.read_denied",
            "The connection is kept. SoftPresenter asks for it again when you press Check Now, or at the next start.",
        )
    } else {
        crate::i18n::t(
            "integrations.timelychurch.read_again",
            "The connection is kept, and SoftPresenter tries again in a while.",
        )
    };
    let why = why.trim_end();
    let stop = if why.ends_with(['.', '!', '?', '\u{2026}']) { "" } else { "." };
    format!("{why}{stop} {again}")
}

/// TimelyChurch asked to wait before another pairing code is tried: until when, by the clock.
pub(super) fn pair_wait_words(until: Instant) -> String {
    let left = until.saturating_duration_since(Instant::now());
    // Rounded up to the minute shown, so the time said is never before the wait ends.
    let now = crate::when::now();
    let at = now.checked_add(left.saturating_add(std::time::Duration::from_secs(59))).unwrap_or(now);
    let clock =
        crate::when::written(crate::i18n::t("integrations.timelychurch.checked.today_format", "%-I:%M %p"), &at);
    crate::i18n::tf(
        "integrations.timelychurch.pair_wait",
        "TimelyChurch asked SoftPresenter to wait before another pairing code is tried. Try again after {time}.",
        &[("time", &clock)],
    )
}

/// The connection kept was made at another address than TimelyChurch is asked at now.
fn pair_again_words() -> String {
    crate::i18n::t(
        "integrations.timelychurch.pair_again",
        "This computer's earlier connection to TimelyChurch can't be used any more. Connect again with a new pairing code.",
    )
    .to_owned()
}

/// A problem for the log: its kind, status and code, never TimelyChurch's own words (the log goes
/// into problem reports). The sentences of `Other`, `NotFound` and `Server` hold only a status
/// and a code (`client::trouble`); `Unreachable`'s, the network's error.
fn problem_log(problem: &Problem) -> String {
    match problem {
        Problem::Disconnected => "device_revoked".to_owned(),
        Problem::Refused { code, .. } => format!("refused for now ({})", code.as_deref().unwrap_or("403")),
        Problem::Wait(wait) => format!("asked to wait {} s (429)", wait.as_secs()),
        Problem::Unreachable(why) | Problem::Other(why) | Problem::NotFound(why) | Problem::Server(why) => why.clone(),
    }
}

/// A problem in a sentence, for the card after connecting failed.
pub(super) fn problem_words(problem: &Problem) -> String {
    match problem {
        Problem::Disconnected => disconnected_words(),
        Problem::Refused { words, .. } => words.clone(),
        Problem::Wait(_) => {
            crate::i18n::t("integrations.timelychurch.wait", "TimelyChurch asked to wait a moment; try again shortly.")
                .to_owned()
        }
        // Why it couldn't be reached (a lookup that failed, a timeout) is the log's only.
        Problem::Unreachable(why) => {
            crate::applog::event("timelychurch", why);
            crate::notices::unreachable_try_again("TimelyChurch")
        }
        Problem::Other(why) | Problem::NotFound(why) | Problem::Server(why) => why.clone(),
    }
}

/// The computer's name, as TimelyChurch's list of devices shows it: the name its owner gave it.
fn computer_name() -> String {
    let named = if cfg!(target_os = "macos") {
        std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        std::env::var("COMPUTERNAME").ok().or_else(|| std::fs::read_to_string("/etc/hostname").ok())
    };
    let name: String = named.unwrap_or_default().chars().filter(|c| !c.is_control()).take(100).collect();
    let name = name.trim();
    if name.is_empty() { "SoftPresenter".to_owned() } else { name.to_owned() }
}

/// What a check works from.
struct CheckInput {
    base: String,
    token: String,
    from: String,
    to: String,
    /// Songs fetched by an earlier check and waiting to be applied, with what its list said of
    /// when each last changed.
    held: Vec<(Asked, Option<String>)>,
    settings: Settings,
    in_library: HashSet<String>,
    now: i64,
    files: Option<Files>,
    /// The device's turn to ask.
    pace: Arc<Pace>,
    /// The connection's generation now, and the one this check is for: once they differ (a
    /// disconnection, another pairing, a refusal), nothing more is asked.
    alive: Arc<AtomicU64>,
    generation: u64,
}

impl CheckInput {
    fn current(&self) -> bool {
        self.alive.load(Ordering::Relaxed) == self.generation
    }
}

/// One check: the services list, then each song that needs fetching. Runs on a thread of its
/// own.
fn check(input: &CheckInput) -> Result<Fetched, Problem> {
    let asked_at = Instant::now();
    let services = |etag: Option<&str>| {
        let _turn = input.pace.turn();
        client::services(&input.base, &input.token, &input.from, &input.to, etag)
    };
    // The list kept, asked about only if it was for the same dates: read and parsed here, never
    // on the window's thread.
    let cached = input.files.as_ref().and_then(Files::cached).filter(|c| c.from == input.from && c.to == input.to);
    let etag = cached.as_ref().and_then(|cached| cached.etag.as_deref());
    let answer = services(etag)?;
    let mut max_age = answer.max_age();
    let (list, keep, fresh) = match answer {
        client::Services::Unchanged { .. } => match cached.as_ref().and_then(|c| ServicesReply::read(&c.body)) {
            Some(list) => (list, None, false),
            // "Nothing changed" with nothing kept to stand for it: ask for the whole list.
            None => match services(None)? {
                client::Services::Fresh { list, body, etag, max_age: again } => {
                    max_age = again;
                    let keep = Cached { etag, from: input.from.clone(), to: input.to.clone(), body };
                    (list, Some(keep), true)
                }
                client::Services::Unchanged { .. } => (ServicesReply::default(), None, false),
            },
        },
        client::Services::Fresh { list, body, etag, .. } => {
            let keep = Cached { etag, from: input.from.clone(), to: input.to.clone(), body };
            (list, Some(keep), true)
        }
    };
    let mut wanted = songs_to_fetch(&list, &input.settings, &input.in_library, input.now);
    // Already fetched and waiting, unchanged since: not asked for again.
    wanted.retain(|asked| {
        !input.held.iter().any(|(held, said)| held == asked && *said == listed_stamp(&list, &asked.0, asked.1.as_ref()))
    });
    // So many at most in one check: the rest are asked for at the next (as songs not fetched).
    let later = if wanted.len() > MOST_SONGS_A_CHECK { wanted.split_off(MOST_SONGS_A_CHECK) } else { Vec::new() };
    let church = super::church_part(&input.settings.address, input.settings.church_id.as_ref());
    let mut fetched = Fetched {
        list,
        keep,
        fresh,
        from: input.from.clone(),
        max_age,
        asked_at: Some(asked_at),
        failed: later,
        ..Fetched::default()
    };
    let mut wanted = wanted.into_iter();
    while let Some((song, arrangement)) = wanted.next() {
        // Disconnected, paired again or refused meanwhile: nothing more is asked with this token.
        if !input.current() {
            break;
        }
        let answer = {
            let _turn = input.pace.turn();
            client::song(&input.base, &input.token, &song, arrangement.as_ref())
        };
        match answer {
            Ok(Some((made, body))) => {
                if let Some(files) = &input.files {
                    files.save_song(&church, &song, arrangement.as_ref(), &body);
                }
                let stamp = listed_stamp(&fetched.list, &song, arrangement.as_ref());
                fetched.stamps.insert((song.clone(), arrangement.clone()), stamp);
                fetched.songs.push(((song, arrangement), made));
            }
            Ok(None) => {
                let stamp = listed_stamp(&fetched.list, &song, arrangement.as_ref());
                fetched.stamps.insert((song.clone(), arrangement.clone()), stamp);
                fetched.gone.push((song, arrangement));
            }
            // Asked to wait: the songs fetched so far are kept, the rest are asked for at the
            // next check, which waits as long as it was asked to.
            Err(Problem::Wait(wait)) => {
                fetched
                    .problems
                    .push(format!("TimelyChurch asked to wait {} s while songs were fetched", wait.as_secs()));
                fetched.failed.push((song, arrangement));
                fetched.failed.extend(wanted.by_ref());
                fetched.wait = Some(wait);
            }
            // A refused token or a refusal for now stops the check: what was fetched is let go.
            Err(problem @ (Problem::Disconnected | Problem::Refused { .. })) => return Err(problem),
            // Out of reach, or failing on its side: the check stops here (each song left would
            // only fail too, up to the timeout each), and the next waits on the backoff.
            Err(Problem::Unreachable(why) | Problem::Server(why)) => {
                fetched.problems.push(why);
                fetched.failed.push((song, arrangement));
                fetched.failed.extend(wanted.by_ref());
                fetched.backed_off = true;
            }
            // One song's answer that wasn't a song (or a 4xx): the others are still asked for.
            Err(Problem::Other(why) | Problem::NotFound(why)) => {
                fetched.problems.push(why);
                fetched.failed.push((song, arrangement));
            }
        }
    }
    Ok(fetched)
}

/// The songs a check fetches (see the module's notes), each once, in the order the services ask
/// for them.
pub fn songs_to_fetch(
    list: &ServicesReply,
    settings: &Settings,
    in_library: &HashSet<String>,
    now: i64,
) -> Vec<(Id, Option<Id>)> {
    let mut wanted: Vec<(Id, Option<Id>)> = Vec::new();
    let church = super::church_part(&settings.address, settings.church_id.as_ref());
    let church = church.as_str();
    for (service, setlist) in super::to_follow(&list.services) {
        let key = super::service_key(church, &super::Made::of(service));
        let seen = settings.services.iter().find(|seen| seen.key == key);
        let service_changed = seen.is_none_or(|seen| seen.updated_at != service.updated_at)
            || setlist.is_some_and(|setlist| {
                let key = super::service_key(church, &super::Made::of(setlist));
                settings.services.iter().find(|seen| seen.key == key).is_none_or(|s| s.updated_at != setlist.updated_at)
            });
        let mut items: Vec<&super::wire::Item> = service.items.iter().filter(|item| item.is_song()).collect();
        items.sort_by_key(|item| item.position);
        let mut joined: Vec<&super::wire::Item> =
            setlist.into_iter().flat_map(|s| &s.items).filter(|item| item.is_song()).collect();
        joined.sort_by_key(|item| item.position);
        for item in items.into_iter().chain(joined) {
            let Some(song) = item.song_id.clone().filter(Id::is_number) else { continue };
            let arrangement = item.arrangement_id.clone().filter(Id::is_number);
            let asked = (song, arrangement);
            if wanted.contains(&asked) {
                continue;
            }
            let fetch = match settings.seen_song(&asked.0, asked.1.as_ref()) {
                None => true,
                Some(seen) => {
                    let missing = !seen.gone && !in_library.contains(&seen.key);
                    match &item.song_updated_at {
                        // The list says when the song last changed: fetched again only when that
                        // moves from what it said at the last fetch (TimelyChurch, December 2026).
                        Some(stamp) => missing || seen.updated_at.as_ref() != Some(stamp),
                        // It doesn't: when a service it is in changed, and about once a day.
                        None => {
                            let stale = now - seen.fetched_at >= SONG_EVERY;
                            stale || missing || (service_changed && !seen.gone)
                        }
                    }
                }
            };
            if fetch {
                wanted.push(asked);
            }
        }
    }
    wanted
}

/// When the services list says a song (in an arrangement, or its default) last changed: the
/// first item that names it and says. Kept with the song when it is fetched, so the next lists
/// are compared with what the list said, not with the song's own answer.
pub fn listed_stamp(list: &ServicesReply, song: &Id, arrangement: Option<&Id>) -> Option<String> {
    list.services.iter().flat_map(|service| &service.items).filter(|item| item.is_song()).find_map(|item| {
        let same = item.song_id.as_ref().filter(|id| id.is_number()) == Some(song)
            && item.arrangement_id.as_ref().filter(|id| id.is_number()) == arrangement;
        if same { item.song_updated_at.clone() } else { None }
    })
}
