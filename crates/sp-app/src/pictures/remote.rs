//! Pictures that values name, such as a testimonial's photo, which a server outside the church
//! sends as a web address or as a picture in the library's Images folder by its name. Each is
//! fetched (or read) and decoded on worker threads, shrunk to what a screen needs and kept, so
//! the thread drawing the screens only asks and never waits: it gets the picture, "not yet",
//! or why not, and is woken when that changes.
//!
//! - **Fetching:** `http` and `https` only, through ureq with the app's usual secure
//!   connection; 10 seconds for the whole of it, redirects included, three redirects at most,
//!   and no proxy (the address checked is the one connected to). At most 10 MB, after any
//!   compression of the transfer is undone, of a type this build decodes (PNG, JPEG, WebP, GIF,
//!   BMP), told by its first bytes, never by its name or what the server says, and decoded by
//!   the `image` crate alone. At most 8000 pixels a side, refused from the picture's header
//!   before its pixels are decoded; then shrunk to 1920 on its longer side.
//! - **Local addresses:** an address that came in data must not reach this computer or its
//!   local network: the rule a web page box keeps to ([`sp_video::web::is_local_host`] for the
//!   name, [`sp_video::web_proxy::is_local_address`] for every address it resolves to). It is
//!   checked when connecting, on the addresses connected to, for every redirect too, so a name
//!   that changes its answer can't slip past. A request may allow local addresses (one the
//!   operator typed, or a setting that says so); data's never do otherwise. What a request
//!   that allowed them fetched is never handed to one that doesn't, from memory or from disk.
//! - **Library names:** a plain name in the Images folder, never a whole path or one that
//!   climbs out (`..`), read by the library's own code.
//! - **Keeping:** in memory up to 64 MB of pixels, the pictures asked for longest ago let go
//!   first; on disk in the data folder's `Cache/Pictures`, named by the SHA-256 of the address,
//!   up to 256 MB with the notes kept beside them, so a picture shows after a restart even with
//!   no network. What the disk holds is counted as pictures are written; the folder is listed
//!   only when that count is past its room, or every [`RECOUNT_EVERY`] pictures. A kept picture
//!   is checked with its server (ETag, Last-Modified) when it is asked for a minute or more after
//!   the last check.
//! - **Failing:** a fetch that fails is tried again on its own, twice as long after each try,
//!   up to five minutes apart. A picture that was there stays until a new one comes.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Cursor};
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use sha2::{Digest as _, Sha256};
use sp_model::PictureRef;
use sp_render::Picture;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

/// What asking for a picture gives.
#[derive(Clone, Debug)]
pub enum PictureState {
    /// Being fetched or read; the waker is called when that changes.
    Loading,
    /// The picture, decoded, no larger than a screen needs. Cheap to clone.
    Ready(Picture),
    /// Why there is none. It is tried again later on its own. The screens need only that there
    /// is none (the reason is logged once, `settle`); the tests read why.
    #[cfg_attr(not(test), expect(dead_code, reason = "read by the tests; logged where it is found"))]
    Failed(Failure),
}

/// Why a picture couldn't be had: a closed list, so nothing of the address, or of what a server
/// sent, reaches the log or the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Not an `http` or `https` address, or one with a user name or password, or odd letters
    /// in its website's name.
    BadAddress,
    /// The address is this computer or its local network, which the request may not reach.
    LocalAddress,
    /// The server couldn't be reached: no network, a name nobody knows, a secure connection
    /// that failed, too many redirects.
    Unreachable,
    /// The server took longer than allowed.
    TimedOut,
    /// The server answered with something other than the picture: its status (404…).
    Server(u16),
    /// More bytes than allowed.
    TooBig,
    /// Not a picture of a type this build reads.
    NotAPicture,
    /// More pixels a side than allowed.
    TooManyPixels,
    /// A picture of a type this build reads that couldn't be decoded.
    Damaged,
    /// No picture of that name in the library, or a name that can't be one there.
    NotInLibrary,
}

impl Failure {
    /// The reason as a word, for the log: nothing of the address.
    pub fn code(self) -> String {
        match self {
            Failure::BadAddress => "bad_address".to_owned(),
            Failure::LocalAddress => "local_address".to_owned(),
            Failure::Unreachable => "unreachable".to_owned(),
            Failure::TimedOut => "timed_out".to_owned(),
            Failure::Server(status) => format!("status_{status}"),
            Failure::TooBig => "too_big".to_owned(),
            Failure::NotAPicture => "not_a_picture".to_owned(),
            Failure::TooManyPixels => "too_many_pixels".to_owned(),
            Failure::Damaged => "damaged".to_owned(),
            Failure::NotInLibrary => "not_in_library".to_owned(),
        }
    }
}

/// The limits a fetch keeps to, and how long a kept picture is trusted.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The whole fetch: connecting, the answer and all of its bytes, redirects included.
    pub timeout: Duration,
    /// Redirects followed at most.
    pub redirects: u32,
    /// The most bytes a picture may have, after any compression of the transfer is undone.
    pub bytes: u64,
    /// The most pixels a picture may have on either side.
    pub side: u32,
    /// A picture is shrunk to no more than this on its longer side.
    pub shrink_to: u32,
    /// Bytes of pixels kept in memory.
    pub memory: usize,
    /// Bytes of pictures kept on disk, with their notes.
    pub disk: u64,
    /// A kept picture is checked with its server when asked for this long after the last check.
    pub fresh_for: Duration,
    /// The wait before trying a failed fetch again; each later wait is twice as long, up to
    /// `longest_wait`.
    pub first_wait: Duration,
    /// The longest wait between tries.
    pub longest_wait: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            timeout: Duration::from_secs(10),
            redirects: 3,
            bytes: 10 * 1024 * 1024,
            side: 8000,
            shrink_to: 1920,
            memory: 64 * 1024 * 1024,
            disk: 256 * 1024 * 1024,
            fresh_for: Duration::from_secs(60),
            first_wait: Duration::from_secs(2),
            longest_wait: Duration::from_secs(300),
        }
    }
}

/// How a request that may not reach local addresses judges one: by its website's name (or the
/// address written in it), then by every address that name resolves to.
#[derive(Clone, Copy)]
pub struct LocalCheck {
    pub host: fn(&str) -> bool,
    pub address: fn(IpAddr) -> bool,
}

impl Default for LocalCheck {
    /// The web page boxes' own check.
    fn default() -> Self {
        LocalCheck { host: sp_video::web::is_local_host, address: sp_video::web_proxy::is_local_address }
    }
}

impl std::fmt::Debug for LocalCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalCheck")
    }
}

/// Reads a library picture by its name, no larger than a number of pixels on its longer side.
type LibraryReader = fn(&str, u32) -> Option<Picture>;

/// How many fetches run at once. Decoding is one at a time however many there are: a picture
/// 8000 pixels square takes 256 MB while it is decoded.
const WORKERS: usize = 2;
/// The most pictures remembered (each with its picture, or why it failed); past it, the ones
/// asked for longest ago are let go.
const MOST_ENTRIES: usize = 256;
/// The types asked for. What comes is judged by its bytes, whatever the server says it is.
const ACCEPT: &str = "image/png, image/jpeg, image/webp, image/gif, image/bmp;q=0.9, */*;q=0.1";
/// The longest ETag or Last-Modified kept to send back.
const LONGEST_VALIDATOR: usize = 512;
/// The folder on disk is listed again after this many pictures written, though the count kept
/// says there is room: another copy of the app, or a person, may have changed it.
const RECOUNT_EVERY: u32 = 64;

/// Pictures named by values: asked for without waiting, fetched or read on worker threads, and
/// kept. Dropping it stops its workers once they finish what they are doing.
pub struct RemotePictures {
    shared: Arc<Shared>,
}

struct Shared {
    limits: Limits,
    /// Where pictures fetched are kept on disk; `None` keeps them in memory only.
    folder: Option<PathBuf>,
    library: LibraryReader,
    wake: Box<dyn Fn() + Send + Sync>,
    /// For requests that may not reach local addresses: every address checked when connecting.
    guarded: ureq::Agent,
    /// For requests that may.
    open: ureq::Agent,
    local: LocalCheck,
    state: Mutex<State>,
    /// Told when there is work, or the pictures are let go.
    work: Condvar,
    /// Held while a picture is decoded, so only one is at a time.
    decoding: Mutex<()>,
    /// What the pictures on disk take; held while one is written, so the count follows.
    disk: Mutex<DiskCount>,
}

/// What the pictures kept on disk take, counted as they are written.
#[derive(Default)]
struct DiskCount {
    /// Bytes of the pictures and their notes: `None` until the folder is first listed, or after
    /// a write that may have left it other than counted.
    bytes: Option<u64>,
    /// Pictures written since the folder was last listed.
    writes: u32,
    /// Times the folder was listed, for the tests.
    #[cfg(test)]
    listed: u32,
}

#[derive(Default)]
struct State {
    entries: HashMap<Key, Entry>,
    queue: VecDeque<Key>,
    /// Counts requests, for which picture was asked for longest ago.
    clock: u64,
    /// Bytes of pixels kept.
    bytes: usize,
    workers: usize,
    stopped: bool,
}

/// A picture asked for, and whether that request may reach local addresses: the two are kept
/// apart, so what one that may fetched is never shown for one that may not.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    picture: PictureRef,
    allow_local: bool,
}

#[derive(Default)]
struct Entry {
    /// The last good picture.
    picture: Option<Picture>,
    /// Why the last try failed, while there is no picture.
    failure: Option<Failure>,
    /// What the server said to check the picture by.
    validators: Validators,
    /// When the server last said the picture was the one.
    checked: Option<Instant>,
    /// Queued, or being worked on.
    busy: bool,
    /// Failed tries since the last good one.
    failures: u32,
    /// Not tried again before this.
    retry_at: Option<Instant>,
    /// When it was last asked for, by the clock.
    used: u64,
}

/// What a server said to check a picture by later.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Validators {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_modified: Option<String>,
}

impl Validators {
    fn any(&self) -> bool {
        self.etag.is_some() || self.last_modified.is_some()
    }
}

/// What a fetch or a read came to.
enum Got {
    /// A new picture, with what to check it by later.
    Picture(Picture, Validators),
    /// The server says the picture kept is still the one.
    Same,
}

/// A picture kept on disk: what it was fetched from, and what to check it by.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    url: String,
    #[serde(default)]
    allow_local: bool,
    #[serde(flatten)]
    validators: Validators,
}

impl RemotePictures {
    /// Pictures kept on disk in the data folder's cache, library pictures read from its Images
    /// folder, and `wake` called (on a worker thread) whenever what asking for a picture gives
    /// changes: so the screens draw again.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> RemotePictures {
        let folder = crate::bible_store::data_dir().map(|dir| dir.join("Cache").join("Pictures"));
        RemotePictures::with(Limits::default(), folder, crate::images::load_at, LocalCheck::default(), wake)
    }

    fn with(
        limits: Limits,
        folder: Option<PathBuf>,
        library: LibraryReader,
        local: LocalCheck,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> RemotePictures {
        let config = || {
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .max_redirects(limits.redirects)
                .timeout_global(Some(limits.timeout))
                .proxy(None)
                .user_agent(format!("SoftPresenter/{}", crate::updates::VERSION))
                .build()
        };
        let guarded = ureq::Agent::with_parts(config(), DefaultConnector::default(), Guarded { local });
        let shared = Shared {
            limits,
            folder,
            library,
            wake: Box::new(wake),
            guarded,
            open: ureq::Agent::new_with_config(config()),
            local,
            state: Mutex::new(State::default()),
            work: Condvar::new(),
            decoding: Mutex::new(()),
            disk: Mutex::new(DiskCount::default()),
        };
        RemotePictures { shared: Arc::new(shared) }
    }

    /// The picture a value names, as it is now. Never waits: a picture not had yet is fetched
    /// (or read) meanwhile, and the waker is called when it comes or fails. `allow_local` lets
    /// a web address reach this computer and its local network; leave it off for an address
    /// that came in data.
    pub fn request(&self, picture: &PictureRef, allow_local: bool) -> PictureState {
        let key = Key { picture: picture.clone(), allow_local };
        let now = Instant::now();
        let mut state = self.shared.lock();
        state.clock += 1;
        let clock = state.clock;
        let new = !state.entries.contains_key(&key);
        // A line of work as long as the pictures remembered is full: a picture asked for then
        // is put in line when it is asked for again, once there is room (data could name
        // thousands, and each fetch may take seconds).
        let room = state.queue.len() < MOST_ENTRIES;
        let entry = state.entries.entry(key.clone()).or_default();
        entry.used = clock;
        let due = entry.retry_at.is_none_or(|at| now >= at);
        let mut queue = false;
        let answer = match (&entry.picture, entry.failure) {
            (Some(picture), _) => {
                let stale = entry.checked.is_none_or(|at| now.duration_since(at) >= self.shared.limits.fresh_for);
                if stale && due && !entry.busy && matches!(key.picture, PictureRef::Web(_)) {
                    queue = true;
                }
                PictureState::Ready(picture.clone())
            }
            (None, _) if entry.busy => PictureState::Loading,
            (None, Some(failure)) if !due => PictureState::Failed(failure),
            (None, _) => {
                queue = true;
                PictureState::Loading
            }
        };
        if queue && room {
            entry.busy = true;
            self.shared.queue(&mut state, key.clone());
        }
        if new {
            let State { entries, bytes, .. } = &mut *state;
            let_go(entries, bytes, &key, |entries, _| entries.len() > MOST_ENTRIES);
        }
        answer
    }
}

impl Drop for RemotePictures {
    fn drop(&mut self) {
        self.shared.lock().stopped = true;
        self.shared.work.notify_all();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts a picture in line for a worker, starting one if fewer than [`WORKERS`] run.
    fn queue(self: &Arc<Self>, state: &mut State, key: Key) {
        state.queue.push_back(key);
        if state.workers < WORKERS {
            let shared = Arc::clone(self);
            let started = std::thread::Builder::new().name("value pictures".to_owned()).spawn(move || shared.run());
            match started {
                Ok(_) => state.workers += 1,
                Err(e) => crate::applog::problem(
                    "pictures",
                    &format!("Could not start a worker for pictures values name: {e}"),
                ),
            }
        }
        self.work.notify_one();
    }

    /// A worker: takes pictures in line, and tries again those that failed with nothing to
    /// show once their wait is over, until the pictures are let go.
    fn run(self: Arc<Self>) {
        loop {
            let key = {
                let mut state = self.lock();
                loop {
                    if state.stopped {
                        state.workers -= 1;
                        return;
                    }
                    if let Some(key) = state.queue.pop_front() {
                        break key;
                    }
                    let now = Instant::now();
                    let mut due = Vec::new();
                    let mut soonest: Option<Instant> = None;
                    for (key, entry) in &state.entries {
                        let Some(at) = entry.retry_at.filter(|_| entry.picture.is_none() && !entry.busy) else {
                            continue;
                        };
                        if at <= now {
                            due.push(key.clone());
                        } else {
                            soonest = Some(soonest.map_or(at, |soonest| soonest.min(at)));
                        }
                    }
                    if !due.is_empty() {
                        for key in due {
                            if let Some(entry) = state.entries.get_mut(&key) {
                                entry.busy = true;
                            }
                            state.queue.push_back(key);
                        }
                        continue;
                    }
                    state = match soonest {
                        Some(at) => {
                            let wait = at.saturating_duration_since(now);
                            self.work.wait_timeout(state, wait).unwrap_or_else(PoisonError::into_inner).0
                        }
                        None => self.work.wait(state).unwrap_or_else(PoisonError::into_inner),
                    };
                }
            };
            let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.work_on(&key)));
            let changed = worked.unwrap_or_else(|_| self.settle(&key, Err(Failure::Damaged), true));
            if changed {
                (self.wake)();
            }
        }
    }

    /// Fetches or reads one picture and puts what came of it in its entry. True when what
    /// asking for it gives has changed.
    fn work_on(&self, key: &Key) -> bool {
        let Some((had, validators)) =
            self.lock().entries.get(key).map(|entry| (entry.picture.is_some(), entry.validators.clone()))
        else {
            return false;
        };
        match &key.picture {
            PictureRef::Image(name) => {
                let read = self.library_picture(name).map(|picture| Got::Picture(picture, Validators::default()));
                self.settle(key, read, true)
            }
            PictureRef::Web(url) => {
                let mut validators = if had { validators } else { Validators::default() };
                // Nothing in memory: the copy on disk shows at once, and is checked with the
                // server after.
                if !had && let Some((picture, kept)) = self.kept_on_disk(url, key.allow_local) {
                    if self.settle(key, Ok(Got::Picture(picture, kept.clone())), false) {
                        (self.wake)();
                    }
                    validators = kept;
                }
                let fetched = self.fetch(url, key.allow_local, &validators);
                if matches!(fetched, Ok(Got::Same)) {
                    self.touch_on_disk(url, key.allow_local);
                }
                self.settle(key, fetched, true)
            }
        }
    }

    /// Puts what a fetch or read came to in a picture's entry; `done` once nothing more follows
    /// (a copy from disk is followed by the server's word). True when what asking for it gives
    /// has changed.
    fn settle(&self, key: &Key, got: Result<Got, Failure>, done: bool) -> bool {
        let now = Instant::now();
        let mut state = self.lock();
        let State { entries, bytes, .. } = &mut *state;
        let Some(entry) = entries.get_mut(key) else { return false };
        if done {
            entry.busy = false;
        }
        let changed = match got {
            Ok(Got::Picture(picture, validators)) => {
                *bytes = bytes.saturating_sub(entry.picture.as_ref().map_or(0, size_of)) + size_of(&picture);
                entry.picture = Some(picture);
                entry.validators = validators;
                entry.failure = None;
                if done {
                    (entry.checked, entry.failures, entry.retry_at) = (Some(now), 0, None);
                }
                true
            }
            Ok(Got::Same) => {
                (entry.checked, entry.failures, entry.retry_at) = (Some(now), 0, None);
                false
            }
            Err(failure) => {
                entry.failures = entry.failures.saturating_add(1);
                // Said once for a picture that was there or never failed, not at each try after.
                if entry.failures == 1 {
                    crate::applog::event(
                        "pictures",
                        &format!("a picture a value names couldn't be had: {}", failure.code()),
                    );
                }
                let wait = self.limits.first_wait.saturating_mul(1 << (entry.failures - 1).min(16));
                entry.retry_at = Some(now + wait.min(self.limits.longest_wait));
                // The last good picture stays (asking still gives it); with none, asking gives
                // the failure from now on, not "not yet".
                if entry.picture.is_none() {
                    entry.failure = Some(failure);
                }
                entry.picture.is_none()
            }
        };
        let memory = self.limits.memory;
        let_go(entries, bytes, key, |_, bytes| bytes > memory);
        changed
    }

    /// A library picture by its name, read by the library's own code: only a plain name in its
    /// folders, never a whole path or one that climbs out of them.
    fn library_picture(&self, name: &str) -> Result<Picture, Failure> {
        let path = Path::new(name);
        let plain = !name.is_empty() && path.components().all(|part| matches!(part, Component::Normal(_)));
        if !plain {
            return Err(Failure::NotInLibrary);
        }
        (self.library)(name, self.limits.shrink_to).ok_or(Failure::NotInLibrary)
    }

    /// Fetches a picture, asking the server whether the one kept (by `validators`) is still the
    /// one.
    fn fetch(&self, url: &str, allow_local: bool, validators: &Validators) -> Result<Got, Failure> {
        let address = checked_address(url)?;
        if !allow_local && address.host().is_none_or(self.local.host) {
            return Err(Failure::LocalAddress);
        }
        let agent = if allow_local { &self.open } else { &self.guarded };
        let mut request = agent.get(url).header("Accept", ACCEPT);
        if let Some(etag) = &validators.etag {
            request = request.header("If-None-Match", etag);
        }
        if let Some(when) = &validators.last_modified {
            request = request.header("If-Modified-Since", when);
        }
        let mut response = request.call().map_err(failure_of)?;
        let status = response.status().as_u16();
        if status == 304 && validators.any() {
            return Ok(Got::Same);
        }
        if status != 200 {
            return Err(Failure::Server(status));
        }
        let said = |name: &str| {
            let value = response.headers().get(name)?.to_str().ok()?.trim();
            (!value.is_empty() && value.len() <= LONGEST_VALIDATOR).then(|| value.to_owned())
        };
        if said("content-length").and_then(|length| length.parse::<u64>().ok()).is_some_and(|n| n > self.limits.bytes) {
            return Err(Failure::TooBig);
        }
        let kept = Validators { etag: said("etag"), last_modified: said("last-modified") };
        let bytes = response.body_mut().with_config().limit(self.limits.bytes).read_to_vec().map_err(failure_of)?;
        let picture = self.decode(&bytes)?;
        self.keep_on_disk(url, allow_local, &bytes, &kept);
        Ok(Got::Picture(picture, kept))
    }

    /// Decodes a picture's bytes with the `image` crate alone, one at a time: only a type this
    /// build reads, told by its first bytes; refused from its header when it has more pixels a
    /// side than allowed; then turned as its camera held it and shrunk.
    fn decode(&self, bytes: &[u8]) -> Result<Picture, Failure> {
        use image::ImageDecoder as _;
        use image::ImageFormat::{Bmp, Gif, Jpeg, Png, WebP};
        let format = image::guess_format(bytes).map_err(|_| Failure::NotAPicture)?;
        if !matches!(format, Png | Jpeg | WebP | Gif | Bmp) {
            return Err(Failure::NotAPicture);
        }
        let side = self.limits.side;
        let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(side);
        limits.max_image_height = Some(side);
        // The picture's own pixels, and room for the decoder's.
        limits.max_alloc = Some(u64::from(side) * u64::from(side) * 4 + 64 * 1024 * 1024);
        reader.limits(limits);
        let _one_at_a_time = self.decoding.lock().unwrap_or_else(PoisonError::into_inner);
        let mut decoder = reader.into_decoder().map_err(|e| match e {
            image::ImageError::Limits(_) => Failure::TooManyPixels,
            _ => Failure::Damaged,
        })?;
        let (width, height) = decoder.dimensions();
        if width > side || height > side {
            return Err(Failure::TooManyPixels);
        }
        let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
        let decoded = image::DynamicImage::from_decoder(decoder).map_err(|e| match e {
            image::ImageError::Limits(_) => Failure::TooManyPixels,
            _ => Failure::Damaged,
        })?;
        let mut small = crate::media::shrink(decoded, self.limits.shrink_to);
        small.apply_orientation(orientation);
        let rgba = small.into_rgba8();
        let (width, height) = rgba.dimensions();
        Picture::from_rgba(width, height, rgba.into_raw()).ok_or(Failure::Damaged)
    }

    /// The files a picture fetched from `url` is kept in on disk: its bytes, and what it was
    /// fetched from with what to check it by. Named by the SHA-256 of the address (and of
    /// whether the request could reach local addresses), so nothing of it is in the name.
    fn disk_files(&self, url: &str, allow_local: bool) -> Option<(PathBuf, PathBuf)> {
        let folder = self.folder.as_ref()?;
        let mut hash = Sha256::new();
        hash.update(if allow_local { "local\n" } else { "outside\n" });
        hash.update(url.as_bytes());
        let name: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        Some((folder.join(format!("{name}.picture")), folder.join(format!("{name}.json"))))
    }

    /// The picture kept on disk for an address, decoded, with what to check it by.
    fn kept_on_disk(&self, url: &str, allow_local: bool) -> Option<(Picture, Validators)> {
        let (picture, about) = self.disk_files(url, allow_local)?;
        let about = std::fs::read(about).ok().filter(|about| about.len() <= 16 * 1024)?;
        let kept: Kept = serde_json::from_slice(&about).ok()?;
        if kept.url != url || kept.allow_local != allow_local {
            return None;
        }
        let length = std::fs::metadata(&picture).ok()?.len();
        if length > self.limits.bytes {
            return None;
        }
        let bytes = std::fs::read(&picture).ok()?;
        Some((self.decode(&bytes).ok()?, kept.validators))
    }

    /// Keeps a picture's bytes on disk, each file written whole under another name and then
    /// renamed, and lets the oldest go past the room allowed (counting each picture's note as
    /// well as its bytes). Nothing is said if it can't be.
    fn keep_on_disk(&self, url: &str, allow_local: bool, bytes: &[u8], validators: &Validators) {
        let (Some(folder), Some((picture, about))) = (self.folder.as_ref(), self.disk_files(url, allow_local)) else {
            return;
        };
        let kept = Kept { url: url.to_owned(), allow_local, validators: validators.clone() };
        let Ok(about_bytes) = serde_json::to_vec(&kept) else { return };
        let write = |path: &Path, bytes: &[u8]| {
            let writing = path.with_extension("writing");
            std::fs::write(&writing, bytes).and_then(|()| std::fs::rename(&writing, path))
        };
        let length = |path: &Path| std::fs::symlink_metadata(path).map_or(0, |about| about.len());
        let mut count = self.disk.lock().unwrap_or_else(PoisonError::into_inner);
        let replaced = length(&picture) + length(&about);
        let mut written = std::fs::create_dir_all(folder).is_ok() && write(&picture, bytes).is_ok();
        if written && write(&about, &about_bytes).is_err() {
            let _ = std::fs::remove_file(&picture);
            written = false;
        }
        count.writes += 1;
        count.bytes = match count.bytes {
            Some(total) if written => Some(total.saturating_sub(replaced) + (bytes.len() + about_bytes.len()) as u64),
            _ => None,
        };
        let room = self.limits.disk;
        if count.bytes.is_none_or(|total| total > room) || count.writes >= RECOUNT_EVERY {
            count.bytes = Some(trim_disk(folder, room));
            count.writes = 0;
            #[cfg(test)]
            {
                count.listed += 1;
            }
        }
    }

    /// Marks a picture on disk as just used, so it is let go after the others.
    fn touch_on_disk(&self, url: &str, allow_local: bool) {
        if let Some((picture, _)) = self.disk_files(url, allow_local) {
            let _ = std::fs::File::options().append(true).open(picture).and_then(|f| f.set_modified(SystemTime::now()));
        }
    }
}

/// Lets go of the pictures asked for longest ago while `over` says there are too many (never
/// `keep`, nor one being worked on).
fn let_go(
    entries: &mut HashMap<Key, Entry>,
    bytes: &mut usize,
    keep: &Key,
    over: impl Fn(&HashMap<Key, Entry>, usize) -> bool,
) {
    while over(entries, *bytes) {
        let oldest =
            entries.iter().filter(|(key, entry)| *key != keep && !entry.busy).min_by_key(|(_, entry)| entry.used);
        let Some(oldest) = oldest.map(|(key, _)| key.clone()) else { break };
        if let Some(entry) = entries.remove(&oldest) {
            *bytes = bytes.saturating_sub(entry.picture.as_ref().map_or(0, size_of));
        }
    }
}

/// Bytes of a picture's pixels.
fn size_of(picture: &Picture) -> usize {
    picture.width() as usize * picture.height() as usize * 4
}

/// The endings of the files a picture is kept in on disk: its bytes, its note, and either half
/// written.
const DISK_ENDINGS: [&str; 3] = ["picture", "json", "writing"];

/// Lists the pictures on disk, each with its note (and anything of it left half-written), and
/// lets those used longest ago go until they take no more than `room`. What they take after.
fn trim_disk(folder: &Path, room: u64) -> u64 {
    let Ok(read) = std::fs::read_dir(folder) else { return 0 };
    // By the name a picture's files share: when the picture was last used (never, for a note
    // left without its picture), and the bytes of all of them.
    let mut kept: HashMap<std::ffi::OsString, (SystemTime, u64)> = HashMap::new();
    for entry in read.flatten() {
        let path = entry.path();
        let (Some(stem), Some(ending)) = (path.file_stem(), path.extension().and_then(|ending| ending.to_str())) else {
            continue;
        };
        let Some(about) = DISK_ENDINGS.contains(&ending).then(|| entry.metadata().ok()).flatten() else { continue };
        let (used, length) = kept.entry(stem.to_owned()).or_insert((SystemTime::UNIX_EPOCH, 0));
        *length += about.len();
        if ending == "picture" {
            *used = about.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        }
    }
    let mut total: u64 = kept.values().map(|(_, length)| length).sum();
    let mut kept: Vec<_> = kept.into_iter().collect();
    kept.sort_by_key(|(_, (used, _))| *used);
    for (stem, (_, length)) in kept {
        if total <= room {
            break;
        }
        for ending in DISK_ENDINGS {
            let mut name = stem.clone();
            name.push(format!(".{ending}"));
            let _ = std::fs::remove_file(folder.join(name));
        }
        total = total.saturating_sub(length);
    }
    total
}

/// A web address as ureq reads it, when it is one a picture may be fetched from: `http` or
/// `https`, a website named in plain letters, no user name or password, no tab or line break.
fn checked_address(url: &str) -> Result<ureq::http::Uri, Failure> {
    if url.len() > 4096 || url.chars().any(char::is_control) {
        return Err(Failure::BadAddress);
    }
    let address: ureq::http::Uri = url.parse().map_err(|_| Failure::BadAddress)?;
    let web = address
        .scheme_str()
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"));
    let Some(authority) = address.authority().map(|authority| authority.as_str()) else {
        return Err(Failure::BadAddress);
    };
    if !web || authority.contains('@') || authority.contains('%') || !authority.is_ascii() {
        return Err(Failure::BadAddress);
    }
    if address.host().is_none_or(str::is_empty) {
        return Err(Failure::BadAddress);
    }
    Ok(address)
}

/// What a failed request means for the picture.
fn failure_of(error: ureq::Error) -> Failure {
    match error {
        _ if refused_as_local(&error) => Failure::LocalAddress,
        ureq::Error::Io(e) if e.kind() == io::ErrorKind::TimedOut => Failure::TimedOut,
        ureq::Error::Timeout(_) => Failure::TimedOut,
        ureq::Error::BodyExceedsLimit(_) => Failure::TooBig,
        ureq::Error::BadUri(_) => Failure::BadAddress,
        ureq::Error::StatusCode(status) => Failure::Server(status),
        _ => Failure::Unreachable,
    }
}

/// Whether a request failed because [`Guarded`] refused its address as local.
pub(crate) fn refused_as_local(error: &ureq::Error) -> bool {
    matches!(error, ureq::Error::Io(e) if e.get_ref().is_some_and(|inner| inner.is::<LocalRefused>()))
}

/// Why a guarded request didn't connect: its address is local.
#[derive(Debug)]
struct LocalRefused;

impl std::fmt::Display for LocalRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a local address")
    }
}

impl std::error::Error for LocalRefused {}

/// Resolves a website's name as usual, and refuses it when the name, or any address it
/// resolves to, is this computer or its local network. Every connection a guarded request
/// makes, the first and each redirect's, takes its addresses from here, so the addresses
/// checked are the ones connected to (with no proxy: a proxy would resolve the name itself).
/// The live values' sources connect through it too (`sources::net`).
#[derive(Debug)]
pub(crate) struct Guarded {
    pub(crate) local: LocalCheck,
}

impl Resolver for Guarded {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let refused = || ureq::Error::Io(io::Error::new(io::ErrorKind::PermissionDenied, LocalRefused));
        if uri.host().is_none_or(self.local.host) {
            return Err(refused());
        }
        let found = DefaultResolver::default().resolve(uri, config, timeout)?;
        if found.iter().any(|address| (self.local.address)(address.ip())) {
            return Err(refused());
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests;
