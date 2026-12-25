//! Canva Sync: keeps the church's announcements video fresh from its Canva presentation, through
//! Canva's Connect API (`https://api.canva.com/rest/v1`), with an integration the church makes in
//! Canva's developer portal (its own client ID and secret: an open-source app can't ship one).
//!
//! - **Sign-in** is OAuth with PKCE in the system's browser, its answer coming back to a listener
//!   on `127.0.0.1` only, which takes one answer carrying the `state` it sent and closes.
//! - **What is kept where.** The client ID and secret and the tokens are one item in the
//!   system's store for secrets (`secrets`: the Keychain on a Mac, Credential Manager on Windows,
//!   the keyring on Linux; a test copy, started with `SOFTPRESENTER_DATA`, keeps its own in its
//!   own folder and never reads the system's); the design and its divider page are in
//!   `canva-sync.json`. No
//!   secret, token, sign-in answer or download address goes into a settings file, the log, a
//!   notice, a command's reply or an error: errors are written here in plain words.
//! - **Tokens rotate.** Canva's refresh tokens work once: each refresh gives a new one, which is
//!   stored (and read back) before anything else is asked of Canva, under a lock no other copy
//!   of the app refreshes past; the access token is kept with its expiry and refreshed only when
//!   it is due. A refresh, once sent, is never cancelled before its answer is stored. A sign-in
//!   Canva no longer takes stops the asking until the operator signs in again.
//! - **A sync** lists the design's pages, exports those above the divider page as a 1080p video,
//!   polls the export until it gives an address (a render takes minutes), downloads it outside
//!   the library, checks it (size, and an MP4 header), and only then puts it in the library's
//!   `Media/Canva Sync` folder under a name volunteers can read. Anything that goes wrong
//!   leaves the video there as it was. The app puts the new file in place of the old in the
//!   media bin, and a video playing takes it over at the end of its pass.
//! - Every request runs on a thread of its own, one at a time, and only while the app is open.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::i18n::{t, tf, tn};
use crate::secrets::Access;

/// Canva's Connect API, and where its sign-in page is.
pub const LIVE_API: &str = "https://api.canva.com/rest/v1";
pub const LIVE_AUTHORIZE: &str = "https://www.canva.com/api/oauth/authorize";

/// Where Canva sends the sign-in's answer: a fixed address, which the church adds to its
/// integration's redirect URLs (Canva matches it exactly).
pub const REDIRECT_PORT: u16 = 51793;
pub const REDIRECT_PATH: &str = "/canva-sync";

/// What the integration is asked for: reading a design's pages and exporting it.
pub const SCOPE: &str = "design:content:read";

/// The folder in the library's `Media` the video goes in, and the media playlist that follows it.
pub const FOLDER: &str = "Canva Sync";
/// The name the media playlist that follows the folder is made with, in the language set then.
fn playlist() -> &'static str {
    t("integrations.canva.playlist", "Announcements")
}

/// The folder Canva Sync puts the video in, in a data folder.
fn folder_in(data: &Path) -> PathBuf {
    data.join("Media").join(FOLDER)
}

/// The folder Canva Sync puts the video in, which its media playlist follows.
pub fn folder() -> PathBuf {
    folder_in(&crate::bible_store::data_dir().unwrap_or_else(std::env::temp_dir))
}

/// A downloaded video smaller than this is not one.
const SMALLEST_VIDEO: u64 = 1_000_000;
/// Nor larger than this.
const LARGEST_VIDEO: u64 = 4 * 1024 * 1024 * 1024;
/// The most an answer from the API may be, in bytes.
const LARGEST_REPLY: u64 = 4 * 1024 * 1024;
/// How long a sign-in waits for its answer from the browser.
const SIGN_IN_WAIT: Duration = Duration::from_secs(5 * 60);
/// How long before an access token runs out it is refreshed.
const REFRESH_AHEAD: i64 = 5 * 60;

/// Where everything is, and how long things wait: Canva's, or a stand-in's for tests.
#[derive(Clone, Debug)]
pub struct Places {
    pub api: String,
    pub authorize: String,
    /// The port the sign-in's answer comes to (0 in tests: any free one).
    pub redirect_port: u16,
    pub store: Store,
    /// The old sync script's folder (its `creds.env` and `tokens.json`).
    pub old_script: PathBuf,
    /// Folders the old script's background jobs and menu bar plugin may be in.
    pub old_jobs: Vec<(OldKind, PathBuf)>,
    /// Where a download is put while it comes, outside the library.
    pub staging: PathBuf,
    /// The file two copies of the app lock while one refreshes or keeps the sign-in.
    pub lock: PathBuf,
    /// True when the API is a stand-in on this computer (a test copy's), where plain http is
    /// allowed.
    pub stand_in: bool,
    /// True while a refresh is between being sent and its new tokens kept: quitting waits for it.
    pub refreshing: Arc<AtomicBool>,
    /// The settings file (design, divider page, last video).
    pub settings: PathBuf,
    /// The folder the video goes in.
    pub folder: PathBuf,
    pub poll_every: Duration,
    pub export_for: Duration,
}

impl Places {
    /// Canva's own, for the app. A test copy (one started with `SOFTPRESENTER_DATA`) keeps
    /// everything in its own folder. Testing aid: in a test copy only, `SOFTPRESENTER_CANVA_API`
    /// points at a stand-in for Canva on this computer (plain http to 127.0.0.1 only, so nothing
    /// secret can go elsewhere); the stand-in serves the API under `/rest/v1` and the sign-in page
    /// at `/api/oauth/authorize`. The owner's app never takes it, so it can't reach the sign-in
    /// the system keeps or the old script's real folder.
    pub fn for_app() -> Places {
        let data = crate::bible_store::data_dir().unwrap_or_else(std::env::temp_dir);
        let test = crate::testing_aids::test_copy();
        let stand_in = crate::testing_aids::var("SOFTPRESENTER_CANVA_API").filter(|base| is_stand_in(base));
        let (api, authorize) = match &stand_in {
            Some(base) => {
                let base = base.trim().trim_end_matches('/');
                (format!("{base}/rest/v1"), format!("{base}/api/oauth/authorize"))
            }
            None => (LIVE_API.to_owned(), LIVE_AUTHORIZE.to_owned()),
        };
        // The account's home folder from the system's records, not from `HOME`; without it the
        // old script isn't looked for.
        let home = sp_video::home_folder();
        let (old_script, old_jobs, local) = if test {
            let jobs = data.join("old-canva-sync-jobs");
            (
                data.join("old-canva-sync"),
                vec![
                    (OldKind::Daemon, jobs.join("LaunchDaemons")),
                    (OldKind::Agent, jobs.join("LaunchAgents")),
                    (OldKind::Plugin, jobs.join("Plugins")),
                ],
                data.join("Canva staging"),
            )
        } else {
            let local = local_cache(home.as_deref(), &data);
            match &home {
                Some(home) => (
                    home.join("Library/Application Support/canva-sync"),
                    vec![
                        (OldKind::Daemon, PathBuf::from("/Library/LaunchDaemons")),
                        (OldKind::Agent, home.join("Library/LaunchAgents")),
                        (OldKind::Plugin, home.join("Library/Application Support/SwiftBar/Plugins")),
                    ],
                    local,
                ),
                None => (PathBuf::new(), Vec::new(), local),
            }
        };
        Places {
            api,
            authorize,
            redirect_port: REDIRECT_PORT,
            // A test copy's own file in its own folder; otherwise the system's store.
            store: Store(crate::secrets::Store::for_app()),
            old_script,
            old_jobs,
            // In the data folder, which every copy of the app using this library shares.
            lock: data.join(".canva-sync.lock"),
            stand_in: stand_in.is_some(),
            refreshing: Arc::default(),
            staging: local,
            settings: data.join("canva-sync.json"),
            folder: folder_in(&data),
            poll_every: Duration::from_secs(5),
            export_for: Duration::from_secs(25 * 60),
        }
    }

    /// The address the sign-in's answer comes back to.
    pub fn redirect(&self, port: u16) -> String {
        format!("http://127.0.0.1:{port}{REDIRECT_PATH}")
    }
}

/// True for plain http to 127.0.0.1 and a port, the only place a stand-in may be: after the
/// colon, one to five digits, then the end or a `/` (nothing that could make it another host).
fn is_stand_in(base: &str) -> bool {
    let Some(rest) = base.trim().strip_prefix("http://127.0.0.1:") else { return false };
    let port = rest.split_once('/').map_or(rest, |(port, _)| port);
    (1..=5).contains(&port.len())
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u32>().is_ok_and(|port| (1..=65535).contains(&port))
}

/// A folder of the computer's own (not the library, which may be synced to the cloud) for a
/// download while it comes, on the same disk as the library as a rule; the library's own hidden
/// folder where there is no such place.
fn local_cache(home: Option<&Path>, data: &Path) -> PathBuf {
    if cfg!(target_os = "macos")
        && let Some(home) = home
    {
        return home.join("Library/Caches/SoftPresenter/Canva Sync");
    }
    if cfg!(windows)
        && let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|local| local.is_absolute())
    {
        return local.join("SoftPresenter").join("Canva Sync");
    }
    data.join(".canva-staging")
}

// ---------------------------------------------------------------------------------------------
// The sign-in, kept.

/// The church's integration and its sign-in. Never printed: its `Debug` shows only the client
/// ID's first characters.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secrets {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    #[serde(default)]
    pub access_token: Option<String>,
    /// When the access token runs out, in seconds since 1970.
    #[serde(default)]
    pub access_until: Option<i64>,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secrets {{ client: {}, .. }}", hint_of(&self.client_id))
    }
}

impl Secrets {
    /// The access token, if it has more than `needed` seconds left.
    fn fresh_access(&self, needed: i64) -> Option<&str> {
        let until = self.access_until?;
        (until - now_seconds() > needed).then_some(self.access_token.as_deref()).flatten()
    }
}

/// A client ID's first characters, to show which integration it is.
pub fn hint_of(client_id: &str) -> String {
    format!("{}…", client_id.chars().take(6).collect::<String>())
}

fn now_seconds() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

/// Where the sign-in is kept: the system's store for secrets (`secrets`): the Keychain on a
/// Mac, Credential Manager on Windows, the keyring on Linux, or, for a test copy, a file in its
/// own folder. The client ID and secret and the tokens are one item there, as JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store(pub crate::secrets::Store);

/// The item's names, which are the ones the Keychain item has always had.
const KEPT_SERVICE: &str = "SoftPresenter Canva Sync";
const KEPT_ACCOUNT: &str = "church sign-in";

impl Store {
    /// The sign-in kept, if there is one. The error is a sentence.
    pub fn load(&self) -> Result<Option<Secrets>, String> {
        let Some(kept) = self.0.get(KEPT_SERVICE, KEPT_ACCOUNT)? else { return Ok(None) };
        Self::parse(&kept).map(Some)
    }

    fn read(&self, access: Access) -> Result<Option<Secrets>, crate::secrets::Unread> {
        self.0
            .read_with_access(KEPT_SERVICE, KEPT_ACCOUNT, access)?
            .map(|kept| Self::parse(&kept).map_err(crate::secrets::Unread::Failed))
            .transpose()
    }

    fn parse(kept: &str) -> Result<Secrets, String> {
        serde_json::from_str(kept).map_err(|_| {
            t("integrations.canva.damaged", "The Canva sign-in kept is damaged; sign in again.").to_owned()
        })
    }

    /// Keeps the sign-in, as one write, and reads it back to be sure it is there. The error is a
    /// sentence.
    pub fn save(&self, secrets: &Secrets) -> Result<(), String> {
        self.save_with_access(secrets, Access::UserRequested)
    }

    fn save_with_access(&self, secrets: &Secrets, access: Access) -> Result<(), String> {
        self.write(secrets, access)?;
        match self.load() {
            Ok(Some(kept)) if kept == *secrets => Ok(()),
            _ => Err(t("integrations.canva.not_read_back", "The Canva sign-in was written but couldn't be read back.")
                .to_owned()),
        }
    }

    fn write(&self, secrets: &Secrets, access: Access) -> Result<(), String> {
        let written = serde_json::to_string(secrets)
            .map_err(|_| t("integrations.canva.not_written", "The Canva sign-in could not be written.").to_owned())?;
        self.0.set_with_access(KEPT_SERVICE, KEPT_ACCOUNT, &written, access)
    }

    fn is_keychain(&self) -> bool {
        cfg!(target_os = "macos") && self.0 == crate::secrets::Store::System
    }

    /// Forgets the sign-in on this computer. The error is a sentence.
    pub fn forget(&self) -> Result<(), String> {
        self.0.delete(KEPT_SERVICE, KEPT_ACCOUNT)
    }
}

/// The choices kept in `canva-sync.json`: nothing secret.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The design, by its id.
    pub design: Option<String>,
    /// The divider page, by its id (which stays as pages move), and its number when chosen.
    pub divider: Option<String>,
    pub divider_number: Option<u32>,
    /// The last video put in place: when, and its name.
    pub updated_at: Option<String>,
    pub updated_file: Option<String>,
    /// True from bringing in the old sync script's sign-in until the operator says it is off.
    pub old_script_warning: bool,
    /// True when the old script's token file couldn't be taken away, so it could still refresh
    /// the sign-in: nothing is synced until the operator says it is off.
    pub hold_syncs: bool,
    /// The videos Canva Sync put in its folder, by name: the only files it ever deletes there.
    pub made: Vec<String>,
}

impl Settings {
    /// The settings as kept. The design's id is checked as a typed one is (it goes into an
    /// address), and only plain file names are taken as videos the app made.
    pub fn load(path: &Path) -> Settings {
        let mut settings: Settings =
            std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        settings.design = settings.design.and_then(|design| design_id(&design).filter(|id| *id == design));
        settings.made.retain(|name| is_plain_name(name));
        settings
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let partial = path.with_extension("json.part");
        std::fs::write(&partial, serde_json::to_string_pretty(self).unwrap_or_default())
            .and_then(|()| std::fs::rename(&partial, path))
            .map_err(|e| {
                tf(
                    "integrations.canva.settings_not_saved",
                    "Canva Sync's settings could not be saved: {error}",
                    &[("error", &e.to_string())],
                )
            })
    }
}

// ---------------------------------------------------------------------------------------------
// Talking to Canva.

/// What went wrong, in words for the operator; `SignInGone` stops the asking until the
/// operator signs in again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    SignInGone(String),
    KeychainDenied(String),
    /// Canva answered a refresh but its answer couldn't be read: the sign-in may be used up.
    Doubtful(String),
    Cancelled,
    Other(String),
}

impl Failure {
    pub fn words(&self) -> String {
        match self {
            Failure::SignInGone(why) | Failure::KeychainDenied(why) | Failure::Doubtful(why) | Failure::Other(why) => {
                why.clone()
            }
            Failure::Cancelled => t("integrations.canva.stopped", "Stopped.").to_owned(),
        }
    }
}

/// What a refresh answered but couldn't be read says.
fn maybe_used_up() -> &'static str {
    t(
        "integrations.canva.maybe_used_up",
        "Canva may have used up the sign-in (its answer couldn't be read): sign in again if the next sync fails.",
    )
}

fn other(words: impl Into<String>) -> Failure {
    Failure::Other(words.into())
}

/// An HTTP request's failure in words, without the address (a download's address is a key).
fn plain(e: &ureq::Error) -> &'static str {
    match e {
        ureq::Error::Timeout(_) => t("integrations.canva.net.timeout", "it took too long"),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) => {
            t("integrations.canva.net.unreachable", "it couldn't be reached (is this computer online?)")
        }
        ureq::Error::Tls(_) => t("integrations.canva.net.tls", "the secure connection failed"),
        _ => t("integrations.canva.net.failed", "the request failed"),
    }
}

/// A client for the API: no redirects (a token never follows one elsewhere), https unless the
/// API is a stand-in on this computer.
fn api_agent(places: &Places, timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .https_only(!places.stand_in)
        .timeout_global(Some(timeout))
        .build()
        .into()
}

/// An API call with the access token: its status and its answer as JSON (Canva's error bodies
/// are never shown as they are).
fn call(
    places: &Places,
    token: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<(u16, serde_json::Value), Failure> {
    let agent = api_agent(places, Duration::from_secs(30));
    let url = format!("{}{path}", places.api);
    let auth = format!("Bearer {token}");
    let sent = match body {
        Some(body) => agent
            .post(&url)
            .header("Authorization", &auth)
            .header("Content-Type", "application/json")
            .send(body.to_string()),
        None => agent.get(&url).header("Authorization", &auth).header("Accept", "application/json").call(),
    };
    let mut response = sent.map_err(|e| {
        other(tf("integrations.canva.not_asked", "Canva couldn't be asked: {why}.", &[("why", plain(&e))]))
    })?;
    let status = response.status().as_u16();
    let text = response.body_mut().with_config().limit(LARGEST_REPLY).read_to_string().map_err(|_| {
        other(t("integrations.canva.broke_off", "Canva's answer broke off; the video stays as it was."))
    })?;
    Ok((status, serde_json::from_str(&text).unwrap_or_default()))
}

/// The error code Canva gave, if one of the few it documents; nothing else of its answer.
fn canva_code(reply: &serde_json::Value) -> &str {
    reply.get("code").or_else(|| reply.get("error")).and_then(serde_json::Value::as_str).unwrap_or("")
}

/// The token endpoint, with the integration's ID and secret as HTTP Basic: the new tokens, or
/// why not.
fn token_request(places: &Places, secrets: &Secrets, form: &[(&str, &str)]) -> Result<serde_json::Value, Failure> {
    // Longer than other calls: a refresh given up on here may have used the token up there.
    let agent = api_agent(places, TOKEN_WAIT);
    let basic =
        format!("Basic {}", base64(format!("{}:{}", secrets.client_id, secrets.client_secret).as_bytes(), STANDARD));
    let sent = agent
        .post(&format!("{}/oauth/token", places.api))
        .header("Authorization", &basic)
        .send_form(form.iter().copied());
    let mut response = sent.map_err(|e| {
        other(tf(
            "integrations.canva.sign_in_unreachable",
            "Canva's sign-in couldn't be reached: {why}.",
            &[("why", plain(&e))],
        ))
    })?;
    let status = response.status().as_u16();
    let text = response.body_mut().with_config().limit(LARGEST_REPLY).read_to_string();
    // A refresh Canva answered may have used the token up: an answer that can't be read isn't a
    // passing problem.
    let reply: serde_json::Value = match (&text, status) {
        (Ok(text), _) => match serde_json::from_str(text) {
            Ok(reply) => reply,
            Err(_) if status == 200 => return Err(Failure::Doubtful(maybe_used_up().to_owned())),
            Err(_) => serde_json::Value::Null,
        },
        (Err(_), 200) => return Err(Failure::Doubtful(maybe_used_up().to_owned())),
        (Err(_), code) => {
            return Err(other(tf(
                "integrations.canva.sign_in_broke_off",
                "Canva's sign-in answer broke off ({code}).",
                &[("code", &code.to_string())],
            )));
        }
    };
    match (status, canva_code(&reply)) {
        (200, _) => Ok(reply),
        (_, "invalid_grant") => Err(Failure::SignInGone(
            t("integrations.canva.sign_in_gone", "Canva no longer takes this sign-in (it was used elsewhere, or taken back). Sign in again (Settings › Integrations › Canva Sync).")
                .to_owned(),
        )),
        (_, "invalid_client" | "unauthorized_client" | "invalid_field") | (401, _) => Err(Failure::SignInGone(
            t("integrations.canva.client_unknown", "Canva doesn't know that client ID and secret: check them in Canva's developer portal and sign in again.")
                .to_owned(),
        )),
        (429, _) => Err(other(t("integrations.canva.sign_in_wait", "Canva asked to wait a moment before signing in again; try again shortly."))),
        (code, _) => Err(other(tf("integrations.canva.sign_in_problem", "Canva's sign-in answered with a problem ({code}).", &[("code", &code.to_string())]))),
    }
}

/// Takes a token answer into the sign-in: the new refresh token (each works once), the access
/// token and when it runs out.
fn take_tokens(secrets: &mut Secrets, reply: &serde_json::Value) -> Result<(), Failure> {
    let field = |name: &str| reply.get(name).and_then(serde_json::Value::as_str).filter(|v| !v.is_empty());
    let (Some(access), Some(refresh)) = (field("access_token"), field("refresh_token")) else {
        return Err(Failure::Doubtful(maybe_used_up().to_owned()));
    };
    let lasts = reply.get("expires_in").and_then(serde_json::Value::as_i64).unwrap_or(4 * 60 * 60);
    secrets.access_token = Some(access.to_owned());
    secrets.refresh_token = refresh.to_owned();
    secrets.access_until = Some(now_seconds() + lasts.clamp(60, 24 * 60 * 60));
    Ok(())
}

/// The newest sign-in and an access token with time left: the one kept if it has, otherwise a
/// refreshed one. The refresh happens under a lock (no other copy of the app refreshes the same
/// token meanwhile), from the sign-in as it is kept now (another copy may have refreshed it), and
/// its new tokens are stored and read back before this returns: a refresh token works once, so
/// losing the new one would lose the sign-in. `secrets` is the sign-in as this copy knows it,
/// updated with whatever is newest, kept or not. `unsaved` says the sign-in in `secrets` is
/// newer than the one kept (a store that failed before), and is cleared once it is kept.
fn access_token(
    places: &Places,
    secrets: &mut Option<Secrets>,
    unsaved: &mut bool,
    force: bool,
) -> Result<String, Failure> {
    let lock = take_lock(&places.lock).map_err(other)?;
    // A sign-in this copy couldn't store before is stored first; otherwise the kept one is newest.
    if *unsaved && let Some(mine) = secrets.as_ref() {
        places.store.save_with_access(mine, Access::Silent).map_err(|why| {
            other(tf(
                "integrations.canva.held",
                "{why} The sign-in is held until SoftPresenter quits.",
                &[("why", &why)],
            ))
        })?;
        *unsaved = false;
    } else {
        take_saved_sign_in(secrets, places.store.read(Access::Silent), places.store.is_keychain())?;
    }
    let Some(current) = secrets.as_mut() else {
        return Err(Failure::SignInGone(
            t("integrations.canva.not_signed_in", "Canva Sync isn't signed in.").to_owned(),
        ));
    };
    // It must last as long as a sync can (an export is polled for up to `export_for`).
    let needed = REFRESH_AHEAD + places.export_for.as_secs() as i64;
    if !force && let Some(access) = current.fresh_access(needed) {
        return Ok(access.to_owned());
    }
    let refresh = current.refresh_token.clone();
    // From here until it is kept, quitting waits (see `Client::shut_down`).
    let _refreshing = Refreshing::begin(&places.refreshing);
    let reply = token_request(places, current, &[("grant_type", "refresh_token"), ("refresh_token", &refresh)])?;
    take_tokens(current, &reply)?;
    if let Err(why) = places.store.save_with_access(current, Access::Silent) {
        *unsaved = true;
        return Err(other(tf(
            "integrations.canva.unsaved",
            "{why} Canva gave a new sign-in, which works only here until SoftPresenter quits: put that right, then Sync Now keeps it.",
            &[("why", &why)],
        )));
    }
    crate::applog::event("canva", "refreshed the sign-in and kept it");
    let access = current.access_token.clone().unwrap_or_default();
    drop(lock);
    Ok(access)
}

fn take_saved_sign_in(
    current: &mut Option<Secrets>,
    kept: Result<Option<Secrets>, crate::secrets::Unread>,
    keychain: bool,
) -> Result<(), Failure> {
    match kept {
        Ok(Some(kept)) => *current = Some(kept),
        Err(why) if why.denied() => return Err(Failure::KeychainDenied(why.words())),
        Err(why) if keychain && current.is_none() => return Err(other(why.words())),
        _ => {}
    }
    Ok(())
}

/// How long a token request may take: longer than other calls, since a refresh given up on here
/// may have used the token up at Canva's end.
const TOKEN_WAIT: Duration = Duration::from_secs(90);

/// Takes the lock two copies of the app share for refreshing and keeping the sign-in, waiting a
/// while for another copy that holds it. The error is a sentence: nothing is refreshed or kept
/// without the lock.
fn take_lock(path: &Path) -> Result<std::fs::File, String> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let file =
        std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).map_err(|_| {
            t(
                "integrations.canva.lock",
                "Canva Sync's lock in the library folder couldn't be opened, so nothing was done.",
            )
            .to_owned()
        })?;
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => {
                return Err(t(
                    "integrations.canva.other_copy",
                    "Another copy of SoftPresenter is using the Canva sign-in; try again in a moment.",
                )
                .to_owned());
            }
        }
    }
}

/// Marks a refresh in flight, until dropped (however the refresh ends).
struct Refreshing(Arc<AtomicBool>);

impl Refreshing {
    fn begin(flag: &Arc<AtomicBool>) -> Refreshing {
        flag.store(true, Ordering::SeqCst);
        Refreshing(flag.clone())
    }
}

impl Drop for Refreshing {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Takes the shared lock if no other copy of the app holds it now, without waiting: for keeping
/// a sign-in while quitting, which mustn't hold the window up.
fn lock_now(path: &Path) -> Option<std::fs::File> {
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).ok()?;
    file.try_lock().ok().map(|()| file)
}

/// One page of the design.
#[derive(Clone, PartialEq, Eq)]
pub struct Page {
    pub number: u32,
    pub id: Option<String>,
    /// Its small picture's address (signed for a few minutes: never logged or printed).
    pub thumbnail: Option<String>,
}

impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let picture = if self.thumbnail.is_some() { "…" } else { "none" };
        write!(f, "Page {{ number: {}, id: {:?}, thumbnail: {picture} }}", self.number, self.id)
    }
}

/// What Canva refusing the sign-in for a design says: an access token it took back early, which
/// is refreshed once (see `sync_steps`).
fn design_refused() -> &'static str {
    t("integrations.canva.design_refused", "Canva refused the sign-in for that design.")
}

/// Every page of the design, in order.
fn pages(places: &Places, token: &str, design: &str) -> Result<Vec<Page>, Failure> {
    let mut all = Vec::new();
    let mut offset = 1;
    loop {
        let (status, reply) = call(places, token, &format!("/designs/{design}/pages?offset={offset}&limit=200"), None)?;
        match status {
            200 => {}
            401 => return Err(other(design_refused())),
            403 => {
                return Err(other(t(
                    "integrations.canva.design_hidden",
                    "Canva says this sign-in can't see that design (it isn't shared with it).",
                )));
            }
            404 => {
                return Err(other(t(
                    "integrations.canva.design_unknown",
                    "Canva doesn't know that design: check its link.",
                )));
            }
            400 if canva_code(&reply) == "page_not_found" => {
                return Err(other(t(
                    "integrations.canva.design_no_pages",
                    "That design has no pages (a Canva doc?): use a presentation.",
                )));
            }
            code => {
                return Err(other(tf(
                    "integrations.canva.pages_problem",
                    "Canva answered with a problem listing the pages ({code}).",
                    &[("code", &code.to_string())],
                )));
            }
        }
        let items = reply.get("items").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
        let count = items.len();
        for item in items {
            let number = item.get("page_number").or_else(|| item.get("index")).and_then(serde_json::Value::as_u64);
            let Some(number) = number.and_then(|n| u32::try_from(n).ok()) else { continue };
            fn text(value: Option<&serde_json::Value>) -> Option<&str> {
                value.and_then(serde_json::Value::as_str).filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
            }
            all.push(Page {
                number,
                id: text(item.get("id")).map(str::to_owned),
                thumbnail: text(item.get("thumbnail").and_then(|t| t.get("url"))).map(str::to_owned),
            });
        }
        if count < 200 || offset + count > 500 {
            break;
        }
        offset += count;
    }
    Ok(all)
}

/// The page numbers above the divider page, or why there are none to export.
pub fn pages_above(pages: &[Page], divider: &str) -> Result<Vec<u32>, String> {
    let Some(at) = pages.iter().find(|page| page.id.as_deref() == Some(divider)) else {
        return Err(t("integrations.canva.divider_gone", "The divider page isn't in the design any more, so the video wasn't made (it would take in the pages below it). The video in the media bin stays as it was. Choose the divider again in Settings › Integrations › Canva Sync.")
            .to_owned());
    };
    if at.number <= 1 {
        return Err(t(
            "integrations.canva.nothing_above",
            "There are no pages above the divider page; the video in the media bin stays as it was.",
        )
        .to_owned());
    }
    Ok((1..at.number).collect())
}

/// Exports the pages as a 1080p video and waits for the export, polling: the address to
/// download it from.
fn export(places: &Places, token: &str, design: &str, pages: &[u32], cancel: &AtomicBool) -> Result<String, Failure> {
    let body = serde_json::json!({
        "design_id": design,
        "format": {"type": "mp4", "quality": "horizontal_1080p", "pages": pages},
    });
    let (status, reply) = call(places, token, "/exports", Some(body))?;
    if status != 200 {
        return Err(other(match status {
            429 => t(
                "integrations.canva.export_wait",
                "Canva asked to wait before another export; try again in a few minutes.",
            )
            .to_owned(),
            code => tf(
                "integrations.canva.export_refused",
                "Canva wouldn't start the export ({code}).",
                &[("code", &code.to_string())],
            ),
        }));
    }
    let job = reply
        .pointer("/job/id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .ok_or_else(|| {
            other(t("integrations.canva.export_unnamed", "Canva's answer didn't say which export it started."))
        })?
        .to_owned();
    crate::applog::event("canva", &format!("exporting {} pages", pages.len()));
    let started = Instant::now();
    loop {
        if wait_or_cancel(places.poll_every, cancel) {
            return Err(Failure::Cancelled);
        }
        if started.elapsed() > places.export_for {
            return Err(other(t(
                "integrations.canva.export_slow",
                "Canva's export didn't finish in time; the video stays as it was.",
            )));
        }
        let (status, reply) = call(places, token, &format!("/exports/{job}"), None)?;
        if status == 429 {
            continue;
        }
        if status != 200 {
            return Err(other(tf(
                "integrations.canva.export_problem",
                "Canva answered with a problem about the export ({code}).",
                &[("code", &status.to_string())],
            )));
        }
        match reply.pointer("/job/status").and_then(serde_json::Value::as_str) {
            Some("success") => {
                return reply.pointer("/job/urls/0").and_then(serde_json::Value::as_str).map(str::to_owned).ok_or_else(
                    || {
                        other(t(
                            "integrations.canva.export_no_address",
                            "Canva's finished export had no address to download it from.",
                        ))
                    },
                );
            }
            Some("failed") => {
                let why = match reply.pointer("/job/error/code").and_then(serde_json::Value::as_str) {
                    Some("license_required") => t(
                        "integrations.canva.export.license",
                        "a page uses something the church's Canva plan doesn't include",
                    ),
                    Some("approval_required") => {
                        t("integrations.canva.export.approval", "the design is waiting for approval in Canva")
                    }
                    _ => t("integrations.canva.export.failed_why", "Canva couldn't make the video"),
                };
                return Err(other(tf(
                    "integrations.canva.export_failed",
                    "The export failed: {why}. The video stays as it was.",
                    &[("why", why)],
                )));
            }
            _ => {}
        }
    }
}

/// Waits, waking often to see whether to stop. True when stopped.
fn wait_or_cancel(time: Duration, cancel: &AtomicBool) -> bool {
    let until = Instant::now() + time;
    while Instant::now() < until {
        if cancel.load(Ordering::Relaxed) {
            return true;
        }
        std::thread::sleep((until - Instant::now()).min(Duration::from_millis(100)));
    }
    cancel.load(Ordering::Relaxed)
}

/// Downloads the export into `into` (no token goes with it: the address is its own key),
/// saying how far it has got. The error never names the address.
fn download(
    places: &Places,
    url: &str,
    into: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, Failure> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(5)
        .https_only(!places.stand_in)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        // A download that stalls for a minute has failed; a slow one has up to an hour.
        .timeout_per_read(Some(Duration::from_secs(60)))
        .timeout_recv_body(Some(Duration::from_secs(60 * 60)))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| {
        other(tf(
            "integrations.canva.not_downloaded",
            "The video couldn't be downloaded: {why}.",
            &[("why", plain(&e))],
        ))
    })?;
    if response.status().as_u16() != 200 {
        return Err(other(tf(
            "integrations.canva.not_downloaded.code",
            "The video couldn't be downloaded ({code}).",
            &[("code", &response.status().as_u16().to_string())],
        )));
    }
    let total = response.body().content_length();
    let mut reader = response.body_mut().with_config().limit(LARGEST_VIDEO).reader();
    // A new file (never through something already at that name).
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(into).map_err(|e| {
        other(tf(
            "integrations.canva.video_not_saved",
            "The video couldn't be saved ({error}).",
            &[("error", &e.to_string())],
        ))
    })?;
    let (mut done, mut buffer) = (0u64, vec![0u8; 256 * 1024]);
    progress(0, total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
        let read = reader.read(&mut buffer).map_err(|_| {
            other(t("integrations.canva.download_broke_off", "The download broke off; the video stays as it was."))
        })?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read]).map_err(|e| {
            other(tf(
                "integrations.canva.video_not_saved",
                "The video couldn't be saved ({error}).",
                &[("error", &e.to_string())],
            ))
        })?;
        done += read as u64;
        progress(done, total);
    }
    file.sync_all().map_err(|e| {
        other(tf(
            "integrations.canva.video_not_saved",
            "The video couldn't be saved ({error}).",
            &[("error", &e.to_string())],
        ))
    })?;
    Ok(done)
}

/// True for a file that is a video worth putting in place: large enough, with an MP4 header.
pub fn looks_like_video(path: &Path) -> Result<u64, String> {
    let size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let mut head = [0u8; 64];
    let read = std::fs::File::open(path).and_then(|mut file| file.read(&mut head)).unwrap_or(0);
    let mp4 = head[..read].windows(4).any(|four| four == b"ftyp");
    if size < SMALLEST_VIDEO || !mp4 {
        return Err(t(
            "integrations.canva.not_a_video",
            "What Canva sent isn't a whole video, so it wasn't used; the video stays as it was.",
        )
        .to_owned());
    }
    Ok(size)
}

/// The video's name, which volunteers read: the weekday and time first ("Friday 6.00 AM -
/// Announcements 11-20-26.mp4"; a colon can't be in a Mac file's name).
pub fn video_name(now: &jiff::ZonedDateTime) -> String {
    format!("{} - Announcements {}.mp4", now.strftime("%A %-I.%M %p"), crate::when::written("%m-%d-%y", now))
}

/// Puts the checked download in the folder under its name (another name if one is there),
/// without ever showing a part-written file there: a rename, or on another disk a copy into a
/// hidden file there first.
fn put_in_place(from: &Path, folder: &Path, name: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| {
        tf(
            "integrations.canva.folder_not_made",
            "The Canva Sync folder couldn't be made ({error}).",
            &[("error", &e.to_string())],
        )
    })?;
    let stem = name.strip_suffix(".mp4").unwrap_or(name);
    let to = std::iter::once(folder.join(name))
        .chain((2..100).map(|n| folder.join(format!("{stem} ({n}).mp4"))))
        .find(|path| !path.exists())
        .ok_or(t("integrations.canva.folder_full", "The Canva Sync folder has too many videos of that name."))?;
    if std::fs::rename(from, &to).is_ok() {
        return Ok(to);
    }
    // On another disk: copied into a new hidden file there (a name of its own, made new, so
    // nothing already there is written through), then renamed.
    let hidden = folder.join(format!(".canva-sync-{}.part", base64(&random_bytes(9), URL_SAFE)));
    let copied = std::fs::File::open(from).and_then(|mut source| {
        let mut made = std::fs::OpenOptions::new().write(true).create_new(true).open(&hidden)?;
        std::io::copy(&mut source, &mut made)?;
        made.sync_all()
    });
    copied.and_then(|()| std::fs::rename(&hidden, &to)).map_err(|e| {
        let _ = std::fs::remove_file(&hidden);
        tf(
            "integrations.canva.not_put_in_place",
            "The new video couldn't be put in the Canva Sync folder ({error}).",
            &[("error", &e.to_string())],
        )
    })?;
    let _ = std::fs::remove_file(from);
    Ok(to)
}

/// True for a plain file name: no folder in it, not hidden, nothing odd.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
        && Path::new(name).file_name().is_some_and(|only| only == name)
}

/// The videos Canva Sync made before (by the names it kept) that are still in the folder, which
/// the new one replaces. A file anyone else put there is never one of them.
fn others_in(folder: &Path, kept: &Path, made: &[String]) -> Vec<PathBuf> {
    let mut others: Vec<PathBuf> = made
        .iter()
        .filter(|name| is_plain_name(name))
        .map(|name| folder.join(name))
        .filter(|path| path != kept && path.is_file())
        .collect();
    others.sort();
    others.dedup();
    others
}

/// What a sync made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Synced {
    /// The new video, in the folder.
    pub path: PathBuf,
    pub bytes: u64,
    /// The videos it replaces, to go once nothing plays them.
    pub others: Vec<PathBuf>,
    /// How many pages it has.
    pub pages: usize,
}

/// How far a sync has got.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    SigningIn,
    /// Bringing in the old sync script's sign-in.
    Importing,
    ReadingPages,
    Starting,
    Exporting {
        since: Instant,
    },
    Downloading {
        done: u64,
        total: Option<u64>,
    },
}

impl Phase {
    pub fn busy(&self) -> bool {
        *self != Phase::Idle
    }

    /// In a few words: "Exporting… 1:23", "Downloading… 45%".
    pub fn words(&self) -> String {
        match self {
            Phase::Idle => String::new(),
            Phase::SigningIn => {
                t("integrations.canva.phase.signing_in", "Waiting for the sign-in in the browser…").to_owned()
            }
            Phase::Importing => {
                t("integrations.canva.phase.importing", "Bringing in the old script's sign-in…").to_owned()
            }
            Phase::ReadingPages => t("integrations.canva.phase.reading", "Reading the design's pages…").to_owned(),
            Phase::Starting => t("integrations.canva.phase.starting", "Starting…").to_owned(),
            Phase::Exporting { since } => {
                let seconds = since.elapsed().as_secs();
                tf(
                    "integrations.canva.phase.exporting",
                    "Exporting… {time}",
                    &[("time", &format!("{}:{:02}", seconds / 60, seconds % 60))],
                )
            }
            Phase::Downloading { done, total: Some(total) } if *total > 0 => {
                let percent = crate::i18n::count((done * 100 / total).min(100));
                tf("integrations.canva.phase.percent", "Downloading… {percent}%", &[("percent", &percent)])
            }
            Phase::Downloading { done, .. } => {
                let size = crate::i18n::number(*done as f64 / 1_000_000.0, 1);
                tf("integrations.canva.phase.size", "Downloading… {size} MB", &[("size", &size)])
            }
        }
    }
}

/// A sync: everything it needs on its thread.
struct SyncJob {
    places: Places,
    secrets: Option<Secrets>,
    unsaved: bool,
    design: String,
    divider: String,
    /// The videos the app made before, by name (see `Settings::made`).
    made: Vec<String>,
    cancel: Arc<AtomicBool>,
    progress: Sender<Event>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Runs a sync to its end: the video put in place, or why not (the video there stays as it
/// was). Hands back the sign-in as it now is.
fn run_sync(mut job: SyncJob) -> (Option<Secrets>, bool, Result<Synced, Failure>) {
    let outcome = sync_steps(&mut job);
    (job.secrets, job.unsaved, outcome)
}

fn sync_steps(job: &mut SyncJob) -> Result<Synced, Failure> {
    let say = |job: &SyncJob, phase: Phase| {
        let _ = job.progress.send(Event::Progress(phase));
        if let Some(wake) = &job.wake {
            wake();
        }
    };
    say(job, Phase::Starting);
    let mut token = access_token(&job.places, &mut job.secrets, &mut job.unsaved, false)?;
    // An access token Canva refuses (taken back early) is refreshed once.
    let listed = match pages(&job.places, &token, &job.design) {
        Err(Failure::Other(why)) if why == design_refused() => {
            token = access_token(&job.places, &mut job.secrets, &mut job.unsaved, true)?;
            pages(&job.places, &token, &job.design)
        }
        listed => listed,
    }?;
    let above = pages_above(&listed, &job.divider).map_err(Failure::Other)?;
    if job.cancel.load(Ordering::Relaxed) {
        return Err(Failure::Cancelled);
    }
    say(job, Phase::Exporting { since: Instant::now() });
    let url = export(&job.places, &token, &job.design, &above, &job.cancel)?;
    let staging = job.places.staging.join(format!("{DOWNLOADING}{}.mp4.part", base64(&random_bytes(9), URL_SAFE)));
    std::fs::create_dir_all(&job.places.staging).map_err(|e| {
        other(tf("integrations.canva.no_room", "No room for the download ({error}).", &[("error", &e.to_string())]))
    })?;
    let mut last_said = Instant::now() - Duration::from_secs(1);
    let mut progress = |done: u64, total: Option<u64>| {
        if last_said.elapsed() >= Duration::from_millis(250) || total == Some(done) {
            last_said = Instant::now();
            say(job, Phase::Downloading { done, total });
        }
    };
    let downloaded = download(&job.places, &url, &staging, &job.cancel, &mut progress);
    let checked = downloaded.and_then(|_| looks_like_video(&staging).map_err(Failure::Other));
    let bytes = match checked {
        Ok(bytes) => bytes,
        Err(failure) => {
            let _ = std::fs::remove_file(&staging);
            return Err(failure);
        }
    };
    let name = video_name(&jiff::ZonedDateTime::now());
    let path = put_in_place(&staging, &job.places.folder, &name).map_err(|why| {
        let _ = std::fs::remove_file(&staging);
        other(why)
    })?;
    let others = others_in(&job.places.folder, &path, &job.made);
    Ok(Synced { path, bytes, others, pages: above.len() })
}

/// How a download in the staging folder is named, before its random part.
const DOWNLOADING: &str = "download-";

/// Removes downloads left in the staging folder (by a quit or a crash part way through).
fn clear_staging(staging: &Path) {
    let Ok(entries) = std::fs::read_dir(staging) else { return };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(DOWNLOADING) && name.ends_with(".part") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Signing in.

/// URL-safe base64 with no padding, and the usual kind.
const URL_SAFE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8], alphabet: &[u8; 64]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        let digits = chunk.len() + 1;
        for at in 0..4 {
            if at < digits {
                out.push(char::from(alphabet[(n >> (18 - 6 * at) & 63) as usize]));
            } else if alphabet == STANDARD {
                out.push('=');
            }
        }
    }
    out
}

/// Random bytes from the system's secure source (each version-4 id is 122 random bits from it).
fn random_bytes(count: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(count + 16);
    while bytes.len() < count {
        bytes.extend_from_slice(sp_model::Uuid::new_v4().as_bytes());
    }
    bytes.truncate(count);
    bytes
}

/// A sign-in's proof: the verifier (kept here), its challenge (sent), and the state.
#[derive(Clone, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

impl Pkce {
    pub fn new() -> Pkce {
        let verifier = base64(&random_bytes(48), URL_SAFE);
        Pkce { challenge: challenge_of(&verifier), verifier, state: base64(&random_bytes(24), URL_SAFE) }
    }
}

/// The S256 challenge for a verifier.
pub fn challenge_of(verifier: &str) -> String {
    use sha2::Digest;
    base64(&sha2::Sha256::digest(verifier.as_bytes()), URL_SAFE)
}

/// Percent-encodes a value for an address's query.
fn encoded(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Undoes percent-encoding (and `+` for a space).
fn decoded(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' if at + 2 < bytes.len() => {
                match u8::from_str_radix(std::str::from_utf8(&bytes[at + 1..at + 3]).unwrap_or(""), 16) {
                    Ok(b) => {
                        out.push(b);
                        at += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The address of Canva's sign-in page for this integration.
pub fn authorize_url(places: &Places, client_id: &str, pkce: &Pkce, redirect: &str) -> String {
    format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}",
        places.authorize,
        encoded(client_id),
        encoded(redirect),
        encoded(SCOPE),
        encoded(&pkce.challenge),
        encoded(&pkce.state)
    )
}

/// The query of a request line `GET /path?query HTTP/1.1`, if it is for `path`.
fn query_for<'a>(request_line: &'a str, path: &str) -> Option<&'a str> {
    let target = request_line.strip_prefix("GET ")?.split(' ').next()?;
    let (at, query) = target.split_once('?').unwrap_or((target, ""));
    (at == path).then_some(query)
}

/// One value of a query.
fn query_value(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        (decoded(key) == name).then(|| decoded(value))
    })
}

/// The first line of a request (up to its line end), read in as many pieces as it comes in,
/// within a few seconds and 8 KB.
fn request_line(stream: &mut std::net::TcpStream) -> String {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let (until, mut head, mut piece) = (Instant::now() + Duration::from_secs(5), Vec::new(), [0u8; 1024]);
    while head.len() < 8192 && Instant::now() < until && !head.windows(2).any(|two| two == b"\r\n") {
        match stream.read(&mut piece) {
            Ok(0) | Err(_) => break,
            Ok(read) => head.extend_from_slice(&piece[..read]),
        }
    }
    let line_end = head.windows(2).position(|two| two == b"\r\n").unwrap_or(head.len());
    String::from_utf8_lossy(&head[..line_end]).into_owned()
}

/// Waits for the browser to come back with the sign-in's answer: the one request to the
/// redirect path carrying our `state`. One with another state, or none, is told so and passed
/// over (it can't end the sign-in for anyone else); anything else asked of the listener is told
/// it isn't there. The listener is let go when this returns. The code, if the operator agreed.
fn wait_for_answer(listener: std::net::TcpListener, state: &str, cancel: &AtomicBool) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|_| {
        t("integrations.canva.cant_listen", "The sign-in couldn't listen for Canva's answer.").to_owned()
    })?;
    let until = Instant::now() + SIGN_IN_WAIT;
    // Said in the log once a sign-in, however many such answers come.
    let mut told_wrong_state = false;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(t("integrations.canva.sign_in_stopped", "The sign-in was stopped.").to_owned());
        }
        if Instant::now() > until {
            return Err(t(
                "integrations.canva.sign_in_timeout",
                "No answer came from the browser in five minutes; try Sign In again.",
            )
            .to_owned());
        }
        let (mut stream, from) = match listener.accept() {
            Ok(accepted) => accepted,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            // Out of files, say: a pause, not a spin.
            Err(_) => {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
        };
        if !from.ip().is_loopback() {
            continue;
        }
        let line = request_line(&mut stream);
        let Some(query) = query_for(&line, REDIRECT_PATH) else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        };
        let reply = |stream: &mut std::net::TcpStream, status: &str, words: &str| {
            let page = format!(
                "<!doctype html><meta charset=utf-8><title>SoftPresenter</title>\
                 <body style=\"font:16px system-ui;margin:3em\"><p>{words}</p></body>"
            );
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
                     Cache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
                    page.len()
                )
                .as_bytes(),
            );
        };
        // Compared without stopping at the first difference.
        let given = query_value(query, "state").unwrap_or_default();
        let same =
            given.len() == state.len() && given.bytes().zip(state.bytes()).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0;
        if !same {
            reply(
                &mut stream,
                "400 Bad Request",
                t(
                    "integrations.canva.page.wrong_state",
                    "This answer isn't for SoftPresenter's sign-in. Nothing was changed.",
                ),
            );
            if !std::mem::replace(&mut told_wrong_state, true) {
                crate::applog::problem(
                    "canva",
                    "an answer to the sign-in came with the wrong state; it was passed over",
                );
            }
            continue;
        }
        if let Some(error) = query_value(query, "error") {
            reply(
                &mut stream,
                "200 OK",
                t("integrations.canva.page.not_signed_in", "Canva Sync wasn't signed in. You can close this tab."),
            );
            return Err(match error.as_str() {
                "access_denied" => {
                    t("integrations.canva.denied", "Canva Sync wasn't allowed in Canva; nothing was changed.")
                        .to_owned()
                }
                _ => t("integrations.canva.not_signed_in.why", "Canva didn't sign Canva Sync in; nothing was changed.")
                    .to_owned(),
            });
        }
        let Some(code) = query_value(query, "code").filter(|code| !code.is_empty()) else {
            reply(
                &mut stream,
                "400 Bad Request",
                t("integrations.canva.page.no_code", "Canva's answer had no sign-in in it."),
            );
            return Err(t("integrations.canva.no_code", "Canva's answer had no sign-in in it; try again.").to_owned());
        };
        reply(
            &mut stream,
            "200 OK",
            t(
                "integrations.canva.page.signed_in",
                "Signed in to Canva. You can close this tab and go back to SoftPresenter.",
            ),
        );
        return Ok(code);
    }
}

/// Opens an address in the computer's own browser (the Help menu's pages, and Canva's sign-in).
pub(crate) fn open_page(url: &str) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut command = std::process::Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        std::process::Command::new("xdg-open")
    };
    command.arg(url).spawn().map(|_| ())
}

fn open_in_browser(url: &str) -> Result<(), String> {
    open_page(url)
        .map_err(|_| t("integrations.canva.no_browser", "The browser couldn't be opened for the sign-in.").to_owned())
}

/// Testing aid: follows a stand-in's sign-in page as a browser would (its answer is a redirect
/// back to the listener), on a thread of its own so the sign-in can wait for it.
fn follow_like_a_browser(url: &str) -> Result<(), String> {
    let url = url.to_owned();
    std::thread::spawn(move || {
        let agent: ureq::Agent =
            ureq::Agent::config_builder().max_redirects(3).timeout_global(Some(Duration::from_secs(10))).build().into();
        let _ = agent.get(&url).call();
    });
    Ok(())
}

/// Signs in with the integration's ID and secret: Canva's sign-in page in the browser (`open`
/// opens it), the answer taken on 127.0.0.1, exchanged for tokens with the proof, and the whole
/// sign-in kept (and read back) before it counts. The error is a sentence.
fn sign_in(
    places: &Places,
    client_id: &str,
    client_secret: &str,
    open: impl FnOnce(&str) -> Result<(), String>,
    cancel: &AtomicBool,
) -> Result<Secrets, String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", places.redirect_port)).map_err(|_| {
        tf(
            "integrations.canva.port_busy",
            "Port {port} on this computer is in use, so the sign-in can't hear Canva's answer. Quit what uses it, then try again.",
            &[("port", &places.redirect_port.to_string())],
        )
    })?;
    let port = listener.local_addr().map(|at| at.port()).unwrap_or(places.redirect_port);
    let redirect = places.redirect(port);
    let pkce = Pkce::new();
    open(&authorize_url(places, client_id, &pkce, &redirect))?;
    let code = wait_for_answer(listener, &pkce.state, cancel)?;
    let mut secrets =
        Secrets { client_id: client_id.to_owned(), client_secret: client_secret.to_owned(), ..Secrets::default() };
    let reply = token_request(
        places,
        &secrets,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &pkce.verifier),
            ("redirect_uri", &redirect),
        ],
    )
    .map_err(|failure| failure.words())?;
    take_tokens(&mut secrets, &reply).map_err(|failure| failure.words())?;
    let _lock = take_lock(&places.lock)?;
    places.store.save(&secrets)?;
    crate::applog::event("canva", "signed in, and the sign-in was kept");
    Ok(secrets)
}

// ---------------------------------------------------------------------------------------------
// The old sync script.

/// What runs the old script, or shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OldKind {
    /// A system background job (a LaunchDaemon).
    Daemon,
    /// A job in the user's session (a LaunchAgent).
    Agent,
    /// A menu bar plugin.
    Plugin,
}

/// One of the old script's jobs or plugins found on this computer, and a background job's
/// label as its file gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OldJob {
    pub kind: OldKind,
    pub path: PathBuf,
    pub label: Option<String>,
}

/// A background job's label, as its property list gives it (`<key>Label</key><string>…`), if
/// it is one launchd takes: letters, digits, dots, dashes and underscores.
fn plist_label(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let after = &text[text.find("<key>Label</key>")? + "<key>Label</key>".len()..];
    let value = after.trim_start().strip_prefix("<string>")?;
    let label = value[..value.find("</string>")?].trim();
    (!label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)))
        .then(|| label.to_owned())
}

/// True when the old sync script's sign-in is on this computer.
pub fn old_script_here(places: &Places) -> bool {
    places.old_script.join("creds.env").is_file() && places.old_script.join("tokens.json").is_file()
}

/// The old script's jobs and plugin: the files in their folders that name its script or folder.
pub fn old_jobs(places: &Places) -> Vec<OldJob> {
    let mut found = Vec::new();
    for (kind, dir) in &places.old_jobs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            let Ok(bytes) = crate::whole_file::read_most(&path, 256 * 1024) else { continue };
            if bytes.windows(10).any(|w| w == b"canva_sync" || w == b"canva-sync") {
                let label = if *kind == OldKind::Plugin { None } else { plist_label(&bytes) };
                found.push(OldJob { kind: *kind, path, label });
            }
        }
    }
    found
}

/// A word as the Terminal takes it whatever is in it: in single quotes, a quote in it written
/// `'\''`. (These lines are pasted with sudo.)
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// A path for a line to paste in the Terminal: whole, and quoted.
fn for_terminal(path: &Path) -> String {
    quoted(&path.to_string_lossy())
}

/// How to switch the old script off, a line each, from what was found on this computer, to be
/// pasted in the Terminal as one block: commands, and `#` comments with no quote in them, so
/// nothing in one line can change how the next is read. A job whose label can't
/// be read from its file is left to be unloaded by hand, not guessed from the file's name.
pub fn switch_off_steps(places: &Places, jobs: &[OldJob]) -> Vec<String> {
    let mut steps = Vec::new();
    for job in jobs {
        let file = for_terminal(&job.path);
        match (job.kind, &job.label) {
            (OldKind::Daemon, Some(label)) => {
                steps.push(format!("sudo launchctl bootout {}", quoted(&format!("system/{label}"))));
                steps.push(format!("sudo rm {file}"));
            }
            (OldKind::Agent, Some(label)) => {
                steps.push(format!("launchctl bootout \"gui/$(id -u)/\"{}", quoted(label)));
                steps.push(format!("rm {file}"));
            }
            (OldKind::Daemon | OldKind::Agent, None) => {
                steps.push(
                    t(
                        "integrations.canva.step.unreadable",
                        "# the label of the next job could not be read: unload it by hand first",
                    )
                    .to_owned(),
                );
                steps.push(format!("# rm {file}").replace('\'', ""));
            }
            (OldKind::Plugin, _) => steps.push(format!("rm {file}")),
        }
    }
    if jobs.is_empty() {
        steps.push(
            t(
                "integrations.canva.step.switch_off",
                "# switch off whatever starts the old sync script: its LaunchDaemon or LaunchAgent",
            )
            .to_owned(),
        );
        steps.push(t("integrations.canva.step.plugin", "# and any menu bar plugin that runs it").to_owned());
    }
    steps.push(
        t(
            "integrations.canva.step.delete",
            "# when Canva Sync has made a video, delete the old script folder, which still holds",
        )
        .to_owned(),
    );
    steps.push(t("integrations.canva.step.secret", "# the secret of the integration:").to_owned());
    steps.push(format!("# rm -r {}", for_terminal(&places.old_script)).replace('\'', ""));
    steps
}

/// What bringing in the old script's sign-in did.
pub struct Imported {
    pub secrets: Secrets,
    /// True when its token file couldn't be taken away: the old script could still refresh the
    /// sign-in, so nothing is synced until it is switched off.
    pub token_file_left: bool,
    /// Anything the operator should know, in words.
    pub notes: Vec<String>,
}

/// Brings in the old sync script's sign-in: read here (nobody pastes it anywhere), kept and read
/// back, and only then its token file taken away, so the old script can't refresh the token
/// (which would break this one's). All of it is done holding the lock the old script takes while
/// it runs (as the same user), so it can't refresh meanwhile. The client ID and secret file is
/// left for the operator.
fn import_old(places: &Places) -> Result<Imported, String> {
    // The old script locks this file (making it if need be) for as long as it runs. It is made
    // here if it isn't there, so the script can't start part way through.
    let lock_path = places.old_script.join("lock");
    let opened = if lock_path.exists() {
        std::fs::OpenOptions::new().read(true).open(&lock_path)
    } else {
        std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock_path)
    };
    let script_lock = opened.map_err(|_| {
        t("integrations.canva.old.lock", "The old sync script's lock couldn't be opened, so its sign-in wasn't brought in (the script may be running): try again in a few minutes.")
            .to_owned()
    })?;
    if script_lock.try_lock().is_err() {
        return Err(t(
            "integrations.canva.old.running",
            "The old sync script is running right now; try again in a few minutes.",
        )
        .to_owned());
    }
    let mut notes = Vec::new();
    // A file it was writing when it stopped is left alone (its token may be the one that works).
    if places.old_script.join("tokens.json.tmp").exists() {
        notes.push(
            t("integrations.canva.old.half_saved", "The old script left a half-saved tokens.json.tmp behind; it was left alone. If Canva refuses the sign-in, sign in again.")
                .to_owned(),
        );
    }
    let creds =
        crate::whole_file::read_text_most(&places.old_script.join("creds.env"), LARGEST_REPLY).map_err(|_| {
            t("integrations.canva.old.creds_unreadable", "The old script's creds.env couldn't be read.").to_owned()
        })?;
    let value = |name: &str| {
        creds.lines().map(str::trim).filter(|line| !line.starts_with('#')).find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == name).then(|| value.trim().trim_matches('"').to_owned())
        })
    };
    let (Some(client_id), Some(client_secret)) = (value("CANVA_CLIENT_ID"), value("CANVA_CLIENT_SECRET")) else {
        return Err(t(
            "integrations.canva.old.creds_empty",
            "The old script's creds.env doesn't have a client ID and secret.",
        )
        .to_owned());
    };
    let tokens: serde_json::Value = crate::whole_file::read_most(&places.old_script.join("tokens.json"), LARGEST_REPLY)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or(t("integrations.canva.old.tokens_unreadable", "The old script's tokens.json couldn't be read."))?;
    let refresh = tokens.get("refresh_token").and_then(serde_json::Value::as_str).filter(|t| !t.is_empty());
    let Some(refresh) = refresh else {
        return Err(
            t("integrations.canva.old.no_refresh", "The old script's tokens.json has no refresh token.").to_owned()
        );
    };
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(t(
            "integrations.canva.old.creds_empty",
            "The old script's creds.env doesn't have a client ID and secret.",
        )
        .to_owned());
    }
    let secrets = Secrets { client_id, client_secret, refresh_token: refresh.to_owned(), ..Secrets::default() };
    {
        let _lock = take_lock(&places.lock)?;
        places.store.save(&secrets)?;
    }
    let token_file_left = match std::fs::remove_file(places.old_script.join("tokens.json")) {
        Ok(()) => false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            crate::applog::problem("canva", &format!("the old script's token file couldn't be taken away ({e})"));
            notes.push(tf(
                "integrations.canva.old.token_file_left",
                "Its token file couldn't be taken away ({error}), so the old script could still refresh the sign-in: nothing is synced until you switch it off and click It's Switched Off.",
                &[("error", &e.to_string())],
            ));
            true
        }
    };
    drop(script_lock);
    crate::applog::event("canva", "brought in the old sync script's sign-in, and kept it");
    Ok(Imported { secrets, token_file_left, notes })
}

// ---------------------------------------------------------------------------------------------
// The design's link.

/// A design's id from its link (`https://www.canva.com/design/DAF…/…/edit`) or the id itself.
pub fn design_id(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let id = match typed.find("/design/") {
        Some(at) => typed[at + "/design/".len()..].split(['/', '?', '#']).next().unwrap_or(""),
        None => typed,
    };
    (id.len() >= 6 && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .then(|| id.to_owned())
}

// ---------------------------------------------------------------------------------------------
// The connection, on the main thread.

/// A page as the window shows it, to choose the divider: its number, id and small picture.
#[derive(Clone, Debug, PartialEq)]
pub struct PageView {
    pub number: u32,
    pub id: Option<String>,
    pub picture: Option<Arc<sp_video::Frame>>,
}

/// What a thread hands back.
enum Event {
    SecretsRead(u64, Result<Option<Secrets>, crate::secrets::Unread>),
    OldScript(bool, Vec<OldJob>),
    SignedIn(Result<Secrets, String>),
    Imported(Result<Imported, String>),
    /// A job's thread stopped without finishing (it panicked).
    Broke,
    Pages(Option<Secrets>, bool, Result<Vec<PageView>, Failure>),
    Progress(Phase),
    Synced(Option<Secrets>, bool, Result<Synced, Failure>),
}

/// How Canva Sync stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// The kept sign-in is being read.
    #[default]
    Reading,
    NotConnected,
    Connected,
    /// Canva answered a refresh in a way that couldn't be read: the sign-in may be used up. Syncs
    /// are still tried; one that works puts it back to Connected, one Canva refuses to Refused.
    Doubtful(String),
    /// Canva no longer takes the sign-in; nothing is asked until the operator signs in again.
    Refused(String),
}

type Reader = Arc<dyn Fn(Access) -> Result<Option<Secrets>, crate::secrets::Unread> + Send + Sync>;

/// The connection to Canva, its choices, and the job under way (one at a time).
pub struct Client {
    pub places: Places,
    secrets: Option<Secrets>,
    /// The sign-in held here is newer than the one kept (keeping it failed).
    unsaved: bool,
    pub status: Status,
    pub phase: Phase,
    pub settings: Settings,
    pub pages: Vec<PageView>,
    /// The old script's sign-in is on this computer, and what runs it.
    pub old_here: bool,
    pub old_jobs: Vec<OldJob>,
    /// The last thing that went wrong, or was done, in words, and when.
    pub said: Option<(String, bool, jiff::ZonedDateTime)>,
    /// A sync asked for before the kept sign-in was read: it starts once it has been.
    sync_waiting: bool,
    read_generation: u64,
    read: Reader,
    pub(crate) keychain: crate::notices::keychain::ReadDenial,
    /// A finished sync, for the app to take in (the media bin, the playing video).
    pub finished: Option<Result<Synced, String>>,
    /// The `sp canva sync` job waiting on the sync under way, and old videos to go once nothing
    /// plays them.
    pub job: Option<u64>,
    pub old_files: Vec<PathBuf>,
    /// Counts changes, so the window copies what it shows only when something changed.
    pub version: u64,
    cancel: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Client {
    /// The kept sign-in is read silently on a thread of its own, and the old script looked for.
    pub fn new(places: Places, wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Client {
        let store = places.store.clone();
        Self::opening(places, wake, Arc::new(move |access| store.read(access)))
    }

    fn opening(places: Places, wake: Option<Arc<dyn Fn() + Send + Sync>>, read: Reader) -> Client {
        let (tx, rx) = channel();
        let settings = Settings::load(&places.settings);
        // Videos it made that a quit or a crash left behind beside the newest go once nothing
        // uses them (see `remove_replaced_canva_videos`).
        let old_files = settings
            .made
            .iter()
            .filter(|name| Some(*name) != settings.updated_file.as_ref())
            .map(|name| places.folder.join(name))
            .filter(|path| path.is_file())
            .collect();
        let mut client = Client {
            places,
            secrets: None,
            unsaved: false,
            status: Status::NotConnected,
            phase: Phase::Idle,
            settings,
            pages: Vec::new(),
            old_here: false,
            old_jobs: Vec::new(),
            said: None,
            sync_waiting: false,
            read_generation: 0,
            read,
            keychain: Default::default(),
            finished: None,
            job: None,
            old_files,
            version: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            thread: None,
            tx,
            rx,
            wake,
        };
        client.start_reading(Access::Silent, true);
        client
    }

    fn start_reading(&mut self, access: Access, look_for_old_script: bool) -> bool {
        let (tx, read, wake) = (self.tx.clone(), self.read.clone(), self.wake.clone());
        let look = look_for_old_script.then(|| self.places.clone());
        let generation = self.read_generation;
        let started = std::thread::Builder::new().name("canva sign-in".to_owned()).spawn(move || {
            let _ = tx.send(Event::SecretsRead(generation, read(access)));
            if let Some(wake) = &wake {
                wake();
            }
            if let Some(look) = look {
                let _ = tx.send(Event::OldScript(old_script_here(&look), old_jobs(&look)));
                if let Some(wake) = wake {
                    wake();
                }
            }
        });
        if started.is_ok() {
            self.status = Status::Reading;
            self.version += 1;
        }
        started.is_ok()
    }

    pub(crate) fn reading_sign_in(&self) -> bool {
        self.status == Status::Reading
    }

    /// A denied read is tried again only when asked.
    pub(crate) fn read_sign_in_again(&mut self) -> bool {
        self.keychain.denied
            && self.status == Status::NotConnected
            && !self.phase.busy()
            && self.start_reading(Access::UserRequested, false)
    }

    /// The client ID's first characters, while signed in.
    pub fn client_hint(&self) -> Option<String> {
        self.secrets.as_ref().map(|secrets| hint_of(&secrets.client_id))
    }

    fn say(&mut self, words: impl Into<String>, good: bool) {
        let words = words.into();
        if good {
            crate::applog::event("canva", &words);
        } else {
            crate::applog::problem("canva", &words);
        }
        self.said = Some((words, good, jiff::ZonedDateTime::now()));
        self.version += 1;
    }

    /// Says something that went wrong, on the page and in the log.
    pub fn say_problem(&mut self, words: String) {
        self.say(words, false);
    }

    /// Starts a job on a thread of its own, unless one is under way. The error is a sentence.
    fn start(
        &mut self,
        phase: Phase,
        work: impl FnOnce(Sender<Event>, Arc<AtomicBool>) + Send + 'static,
    ) -> Result<(), String> {
        if self.phase.busy() {
            return Err(tf(
                "integrations.canva.busy",
                "Canva Sync is busy: {doing}",
                &[("doing", &self.phase.words())],
            ));
        }
        self.cancel = Arc::new(AtomicBool::new(false));
        let (tx, cancel, wake) = (self.tx.clone(), self.cancel.clone(), self.wake.clone());
        let started = std::thread::Builder::new().name("canva sync".to_owned()).spawn(move || {
            // A job that panics still ends: Canva Sync isn't left busy for good.
            let broke = tx.clone();
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(tx, cancel))).is_err() {
                let _ = broke.send(Event::Broke);
            }
            if let Some(wake) = wake {
                wake();
            }
        });
        match started {
            Ok(thread) => {
                self.thread = Some(thread);
                self.phase = phase;
                self.version += 1;
                Ok(())
            }
            Err(_) => Err(t("integrations.canva.not_started", "Canva Sync couldn't start.").to_owned()),
        }
    }

    /// Signs in in the browser with the integration's client ID and secret.
    pub fn sign_in(&mut self, client_id: &str, client_secret: &str) -> Result<(), String> {
        let (id, secret) = (client_id.trim().to_owned(), client_secret.trim().to_owned());
        if id.is_empty()
            || secret.is_empty()
            || id.chars().any(char::is_whitespace)
            || secret.chars().any(char::is_whitespace)
        {
            return Err(t(
                "integrations.canva.give_client",
                "Give the integration's client ID and its secret, from Canva's developer portal.",
            )
            .to_owned());
        }
        let places = self.places.clone();
        // Testing aid: SOFTPRESENTER_CANVA_BROWSER=fetch, with a stand-in for Canva on this
        // computer, has the app follow the sign-in page itself, as a browser would, so a test copy
        // signs in without opening the computer's browser.
        let fetch =
            places.stand_in && crate::testing_aids::var("SOFTPRESENTER_CANVA_BROWSER").as_deref() == Some("fetch");
        self.start(Phase::SigningIn, move |tx, cancel| {
            let signed = if fetch {
                sign_in(&places, &id, &secret, follow_like_a_browser, &cancel)
            } else {
                sign_in(&places, &id, &secret, open_in_browser, &cancel)
            };
            let _ = tx.send(Event::SignedIn(signed));
        })
    }

    /// Brings in the old sync script's sign-in.
    pub fn import_old(&mut self) -> Result<(), String> {
        let places = self.places.clone();
        self.start(Phase::Importing, move |tx, _| {
            let _ = tx.send(Event::Imported(import_old(&places)));
        })
    }

    /// Stops what is under way (a sign-in waiting for the browser, a sync).
    pub fn stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Forgets the sign-in on this computer (it stays in Canva until taken back there). Not
    /// while a job runs: it may be keeping a refreshed sign-in, which would come back.
    pub fn disconnect(&mut self) -> Result<(), String> {
        if self.phase.busy() {
            return Err(tf(
                "integrations.canva.busy_disconnect",
                "Canva Sync is busy ({doing}): stop it first, then disconnect.",
                &[("doing", &self.phase.words())],
            ));
        }
        self.places.store.forget()?;
        self.read_generation += 1;
        self.keychain.record(false);
        self.secrets = None;
        self.unsaved = false;
        self.status = Status::NotConnected;
        self.pages.clear();
        self.say(t("integrations.canva.forgotten", "Canva Sync's sign-in was forgotten on this computer."), true);
        Ok(())
    }

    /// The operator says the old script is switched off: the warning goes, and syncs held back
    /// because its token file couldn't be taken away may run.
    pub fn old_script_off(&mut self) {
        self.settings.old_script_warning = false;
        self.settings.hold_syncs = false;
        let _ = self.settings.save(&self.places.settings);
        self.version += 1;
    }

    /// Takes a design's link (or id), and reads its pages to choose the divider from.
    pub fn set_design(&mut self, typed: &str) -> Result<(), String> {
        let design = design_id(typed).ok_or(t(
            "integrations.canva.not_a_link",
            "That isn't a Canva design's link: copy it from the design's Share menu.",
        ))?;
        if self.settings.design.as_deref() != Some(design.as_str()) {
            self.settings.design = Some(design);
            self.settings.divider = None;
            self.settings.divider_number = None;
            self.settings.save(&self.places.settings)?;
        }
        self.read_pages()
    }

    /// Reads the design's pages, with their small pictures.
    pub fn read_pages(&mut self) -> Result<(), String> {
        let design =
            self.settings.design.clone().ok_or(t("integrations.canva.give_link", "Give the design's link first."))?;
        self.signed_in()?;
        let (places, mut secrets, mut unsaved) = (self.places.clone(), self.secrets.clone(), self.unsaved);
        self.start(Phase::ReadingPages, move |tx, cancel| {
            let listed = access_token(&places, &mut secrets, &mut unsaved, false)
                .and_then(|token| pages(&places, &token, &design))
                .and_then(|pages| {
                    if pages.iter().any(|page| page.id.is_none()) {
                        return Err(other(t(
                            "integrations.canva.no_page_ids",
                            "Canva doesn't give this design's pages ids, so a divider page can't be kept track of.",
                        )));
                    }
                    // Stopped (quitting, say) between two pictures, it stops there.
                    let mut views = Vec::with_capacity(pages.len());
                    for page in pages {
                        if cancel.load(Ordering::Relaxed) {
                            return Err(Failure::Cancelled);
                        }
                        views.push(PageView {
                            number: page.number,
                            id: page.id.clone(),
                            picture: thumbnail(&places, &page),
                        });
                    }
                    Ok(views)
                });
            let _ = tx.send(Event::Pages(secrets, unsaved, listed));
        })
    }

    /// Makes a page the divider: the pages above it are exported.
    pub fn choose_divider(&mut self, id: &str) -> Result<(), String> {
        let page = self
            .pages
            .iter()
            .find(|page| page.id.as_deref() == Some(id))
            .ok_or(t("integrations.canva.page_not_in_design", "That page isn't in the design."))?;
        self.settings.divider = page.id.clone();
        self.settings.divider_number = Some(page.number);
        self.settings.save(&self.places.settings)?;
        self.version += 1;
        Ok(())
    }

    /// The error when not signed in, or the sign-in was refused, or syncs are held back until
    /// the old script is switched off.
    fn signed_in(&self) -> Result<(), String> {
        if self.settings.hold_syncs {
            return Err(
                t("integrations.canva.held_for_old", "The old sync script could still refresh the sign-in (its token file couldn't be taken away): switch it off, then click It's Switched Off in Settings › Integrations › Canva Sync.")
                    .to_owned(),
            );
        }
        match &self.status {
            Status::Connected | Status::Doubtful(_) => Ok(()),
            Status::Refused(why) => Err(why.clone()),
            Status::Reading => {
                Err(t("integrations.canva.still_reading", "Canva Sync's sign-in is still being read.").to_owned())
            }
            Status::NotConnected => Err(t(
                "integrations.canva.not_signed_in.where",
                "Canva Sync isn't signed in: Settings › Integrations › Canva Sync.",
            )
            .to_owned()),
        }
    }

    /// Starts a sync, unless one is under way. One asked for while the kept sign-in is still
    /// being read starts once it has been. The error is a sentence.
    pub fn sync_now(&mut self) -> Result<(), String> {
        if self.status == Status::Reading {
            self.sync_waiting = true;
            return Ok(());
        }
        self.signed_in()?;
        let (Some(design), Some(divider)) = (self.settings.design.clone(), self.settings.divider.clone()) else {
            return Err(t(
                "integrations.canva.choose_first",
                "Choose the design and its divider page first: Settings › Integrations › Canva Sync.",
            )
            .to_owned());
        };
        let job = SyncJob {
            places: self.places.clone(),
            secrets: self.secrets.clone(),
            unsaved: self.unsaved,
            design,
            divider,
            made: self.settings.made.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            progress: self.tx.clone(),
            wake: self.wake.clone(),
        };
        self.start(Phase::Starting, move |tx, cancel| {
            let job = SyncJob { cancel, ..job };
            let (secrets, unsaved, outcome) = run_sync(job);
            let _ = tx.send(Event::Synced(secrets, unsaved, outcome));
        })?;
        crate::applog::event("canva", "sync started");
        Ok(())
    }

    /// Takes in what the threads found. Says when to look again.
    pub fn tick(&mut self) -> Option<Instant> {
        // Whether the job's thread had ended before its words were taken in. Its last words are
        // sent before it ends, so if none come now, it broke. (Looked at before taking them in, so
        // a job that sends its result and ends just after is never taken for broken.)
        let ended = self.phase.busy() && self.thread.as_ref().is_some_and(std::thread::JoinHandle::is_finished);
        while let Ok(event) = self.rx.try_recv() {
            self.version += 1;
            match event {
                Event::SecretsRead(generation, read) => {
                    // A sign-in made or forgotten meanwhile wins over the one still being read.
                    if generation != self.read_generation || self.secrets.is_some() {
                        continue;
                    }
                    if self.keychain.denied {
                        self.said = None;
                    }
                    self.keychain.record(read.as_ref().is_err_and(|unread| unread.denied()));
                    match read {
                        Ok(Some(secrets)) => {
                            self.secrets = Some(secrets);
                            self.status = Status::Connected;
                        }
                        Ok(None) => self.status = Status::NotConnected,
                        // A church that set Canva Sync up is told its sign-in couldn't be read.
                        // One that never did isn't told at every start that the computer's
                        // store can't be read (a Linux computer with no keyring): that goes
                        // in the log, and is said when it tries to connect.
                        Err(why) if self.settings.design.is_some() => {
                            let denied = why.denied();
                            let words = why.words();
                            self.status = if self.places.store.is_keychain() && !denied {
                                Status::Doubtful(words.clone())
                            } else {
                                Status::NotConnected
                            };
                            self.say(words, false);
                        }
                        Err(why) => {
                            self.status = Status::NotConnected;
                            crate::applog::event(
                                "canva",
                                &format!("the sign-in kept could not be read: {}", why.words()),
                            );
                        }
                    }
                    if std::mem::take(&mut self.sync_waiting)
                        && let Err(why) = self.sync_now()
                    {
                        self.say(why.clone(), false);
                        self.finished = Some(Err(why));
                    }
                }
                Event::OldScript(here, jobs) => {
                    self.old_here = here;
                    self.old_jobs = jobs;
                }
                Event::SignedIn(result) => {
                    self.thread = None;
                    self.phase = Phase::Idle;
                    match result {
                        Ok(secrets) => {
                            self.secrets = Some(secrets);
                            self.keychain.record(false);
                            self.unsaved = false;
                            self.status = Status::Connected;
                            self.say(t("integrations.canva.signed_in.said", "Signed in to Canva."), true);
                        }
                        Err(why) => self.say(why, false),
                    }
                }
                Event::Imported(result) => {
                    self.thread = None;
                    self.phase = Phase::Idle;
                    match result {
                        Ok(imported) => {
                            self.secrets = Some(imported.secrets);
                            self.keychain.record(false);
                            self.unsaved = false;
                            self.status = Status::Connected;
                            self.old_here = false;
                            self.settings.old_script_warning = true;
                            self.settings.hold_syncs = imported.token_file_left;
                            let _ = self.settings.save(&self.places.settings);
                            let mut said = t(
                                "integrations.canva.imported",
                                "Brought in the old sync script's sign-in. Switch the old script off now.",
                            )
                            .to_owned();
                            for note in &imported.notes {
                                said.push(' ');
                                said.push_str(note);
                            }
                            self.say(said, !imported.token_file_left);
                        }
                        Err(why) => self.say(why, false),
                    }
                }
                // Only while a job runs: a late one never undoes a result already taken in.
                Event::Broke if !self.phase.busy() => {}
                Event::Broke => self.broke(),
                Event::Pages(secrets, unsaved, listed) => {
                    self.thread = None;
                    self.phase = Phase::Idle;
                    self.take_secrets(secrets, unsaved);
                    match listed {
                        Ok(pages) => {
                            self.signed_in_again();
                            self.pages = pages;
                            // The divider's number follows the page as it moves.
                            if let Some(page) = self.pages.iter().find(|p| p.id == self.settings.divider) {
                                self.settings.divider_number = Some(page.number);
                                let _ = self.settings.save(&self.places.settings);
                            }
                        }
                        Err(failure) => self.failed(failure),
                    }
                }
                Event::Progress(phase) => {
                    if self.phase.busy() {
                        self.phase = phase;
                    }
                }
                Event::Synced(secrets, unsaved, outcome) => {
                    self.thread = None;
                    self.phase = Phase::Idle;
                    self.take_secrets(secrets, unsaved);
                    match outcome {
                        Ok(synced) => {
                            self.signed_in_again();
                            let name = crate::file_name(&synced.path);
                            self.settings.updated_at = Some(crate::when::rfc3339(&jiff::ZonedDateTime::now()));
                            self.settings.updated_file = Some(name.clone());
                            // Only the videos it made are ever deleted from its folder.
                            let folder = self.places.folder.clone();
                            self.settings.made.retain(|made| folder.join(made).is_file());
                            if !self.settings.made.contains(&name) {
                                self.settings.made.push(name.clone());
                            }
                            let _ = self.settings.save(&self.places.settings);
                            let size = crate::i18n::number(synced.bytes as f64 / 1_000_000.0, 1);
                            let pages = synced.pages as u64;
                            // The English says "1 pages" today; it stays so (only the Spanish has two forms).
                            self.say(
                                tn(
                                    "integrations.canva.updated_video",
                                    pages,
                                    "Updated: {name} ({n} pages, {size} MB).",
                                    "Updated: {name} ({n} pages, {size} MB).",
                                    &[("name", &name), ("size", &size)],
                                ),
                                true,
                            );
                            self.finished = Some(Ok(synced));
                        }
                        Err(failure) => {
                            let words = failure.words();
                            self.failed(failure);
                            self.finished = Some(Err(words));
                        }
                    }
                }
            }
        }
        // A job's thread that ended without a word (it couldn't even say it broke) frees Canva
        // Sync all the same.
        if ended && self.phase.busy() {
            self.broke();
        }
        match self.phase {
            Phase::Idle => None,
            // The elapsed time is shown by the second.
            _ => Some(Instant::now() + Duration::from_millis(500)),
        }
    }

    /// The job under way stopped without finishing (it panicked): Canva Sync is free again, and
    /// a sync waited for is told so.
    fn broke(&mut self) {
        self.thread = None;
        self.phase = Phase::Idle;
        self.say(
            t("integrations.canva.broke", "Canva Sync stopped part way through; the video stays as it was. Try again."),
            false,
        );
        if self.job.is_some() || self.sync_waiting {
            self.finished =
                Some(Err(t("integrations.canva.broke.short", "Canva Sync stopped part way through.").to_owned()));
        }
    }

    /// A sign-in in doubt that has just worked is trusted again.
    fn signed_in_again(&mut self) {
        if matches!(self.status, Status::Doubtful(_)) {
            self.status = Status::Connected;
        }
    }

    /// A video it made has been deleted: it is no longer one of its own.
    pub fn forget_made(&mut self, name: &str) {
        let before = self.settings.made.len();
        self.settings.made.retain(|made| made != name);
        if self.settings.made.len() != before {
            let _ = self.settings.save(&self.places.settings);
        }
    }

    /// Takes the sign-in as a thread left it (refreshed, perhaps not kept).
    fn take_secrets(&mut self, secrets: Option<Secrets>, unsaved: bool) {
        if secrets.is_some() && self.status != Status::NotConnected {
            self.secrets = secrets;
            self.unsaved = unsaved;
        }
    }

    fn failed(&mut self, failure: Failure) {
        match &failure {
            Failure::SignInGone(why) => self.status = Status::Refused(why.clone()),
            Failure::KeychainDenied(_) => {
                self.secrets = None;
                self.status = Status::NotConnected;
                self.keychain.record(true);
            }
            Failure::Doubtful(why) => self.status = Status::Doubtful(why.clone()),
            Failure::Cancelled | Failure::Other(_) => {}
        }
        if failure != Failure::Cancelled {
            self.say(failure.words(), false);
        }
    }

    /// Whether quitting may go on now (it began at `since`, and has stopped what was under way):
    /// no job running; one that isn't refreshing the sign-in, after a few seconds to stop; or,
    /// one refreshing it, once its new token is kept or as long as a token request may take has
    /// passed. The app waits for this in its event loop, the window still answering.
    pub fn may_close(&self, since: Instant) -> bool {
        let Some(thread) = &self.thread else { return true };
        let waited = since.elapsed();
        thread.is_finished()
            || waited > TOKEN_WAIT + Duration::from_secs(5)
            || (!self.places.refreshing.load(Ordering::SeqCst) && waited > Duration::from_secs(5))
    }

    /// True while a refresh of the sign-in is between being sent and its new tokens kept.
    pub fn refreshing(&self) -> bool {
        self.places.refreshing.load(Ordering::SeqCst)
    }

    /// The last of quitting, once `may_close` says so: takes in what the job left, and keeps a
    /// sign-in held here that couldn't be kept before (only if no other copy of the app holds the
    /// lock this moment). A Mac can wait up to one second for its Keychain turn.
    pub fn shut_down(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take()
            && thread.is_finished()
        {
            let _ = thread.join();
        }
        while let Ok(event) = self.rx.try_recv() {
            if let Event::Synced(secrets, unsaved, _) | Event::Pages(secrets, unsaved, _) = event {
                self.take_secrets(secrets, unsaved);
            }
        }
        if self.unsaved
            && let Some(secrets) = &self.secrets
            && lock_now(&self.places.lock).is_some_and(|_lock| {
                let store = &self.places.store;
                if store.is_keychain() {
                    store.write(secrets, Access::Silent).is_ok()
                } else {
                    store.save_with_access(secrets, Access::Silent).is_ok()
                }
            })
        {
            self.unsaved = false;
        }
        clear_staging(&self.places.staging);
    }

    /// One line for the window's top bar while a sync is under way: what it is doing (an
    /// export, with the time so far; a download, with how far). How it ended goes in the
    /// notices: the video put in place, or why it failed.
    pub fn quiet_line(&self) -> Option<String> {
        (self.phase.busy() && self.phase != Phase::SigningIn && self.phase != Phase::Importing).then(|| {
            let doing = self.phase.words().trim_end_matches('…').replace("… ", " ");
            tf("integrations.canva.quiet", "Canva: {doing}", &[("doing", &doing)])
        })
    }
}

/// A page's small picture, read on the thread listing the pages (no token goes with it: its
/// address is its own key). Small, so the list of pages costs little.
fn thumbnail(places: &Places, page: &Page) -> Option<Arc<sp_video::Frame>> {
    let url = page.thumbnail.as_deref()?;
    if !(url.starts_with("https://") || places.stand_in) {
        return None;
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(3)
        .https_only(!places.stand_in)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let mut response = agent.get(url).call().ok()?;
    let bytes = response.body_mut().with_config().limit(8 * 1024 * 1024).read_to_vec().ok()?;
    // A picture claiming to be huge isn't unpacked: a page's picture is a few hundred pixels.
    use crate::picture_reading::{Bounds, Way, pixels};
    let bounds = Bounds { side: 4096, ..Bounds::default() };
    let picture = pixels(std::io::Cursor::new(bytes), 320, Way::Up, &bounds).ok()?;
    let picture = if picture.height() > 180 { picture.thumbnail(320, 180) } else { picture };
    let picture = picture.into_rgba8();
    let (width, height) = picture.dimensions();
    Some(Arc::new(sp_video::Frame { width, height, rgba: picture.into_raw() }))
}

// ---------------------------------------------------------------------------------------------
// The window's part.

/// What Canva Sync's page asks of the app. (Not `Debug`: Sign In carries the secret.)
#[derive(Clone, PartialEq, Eq)]
pub enum Request {
    /// Sign in in the browser with the integration's client ID and secret.
    SignIn(String, String),
    ReadSignIn,
    /// Bring in the old sync script's sign-in.
    Import,
    /// Stop the sign-in waiting for the browser, or the sync under way.
    Stop,
    Disconnect,
    /// The design's link (or id): its pages are read.
    Design(String),
    ReadPages,
    /// The divider page, by its id.
    Divider(String),
    SyncNow,
    /// The operator says the old script is switched off.
    OldScriptOff,
}

/// What the page shows (copied from the connection when it changes) and asks for. What is
/// typed into the ID and secret is let go once Sign In takes it.
#[derive(Default)]
pub struct View {
    pub open: bool,
    pub typed_id: String,
    pub typed_secret: String,
    pub typed_link: String,
    pub request: Option<Request>,
    /// A macro's Sync from Canva step asked for a sync.
    pub sync_request: bool,
    pub version: u64,
    pub status: Status,
    pub sign_in_denied: bool,
    pub phase: Phase,
    /// The phase in words, as the window last drew it (see [`View::take_phase`]).
    pub doing: String,
    pub client_hint: Option<String>,
    pub settings: Settings,
    pub pages: Vec<PageView>,
    /// The pages' pictures, made into textures as they are first drawn, by page id.
    pub textures: Vec<(String, egui::TextureHandle)>,
    pub old_here: bool,
    pub old_steps: Vec<String>,
    pub said: Option<(String, bool)>,
    /// What the top bar says while a sync is under way.
    pub quiet: Option<String>,
    pub redirect: String,
}

impl View {
    /// Takes in how far a job has got: true when what the window says of it has changed, so the
    /// window is to be drawn. Only then: the app's loop comes here at each pass, and a drawing is
    /// followed by a pass, so one asked for at each made the window draw without a stop while a
    /// sync ran (over a thousand times a second where it was covered and no display paced it).
    fn take_phase(&mut self, phase: &Phase) -> bool {
        let doing = phase.words();
        let changed = self.doing != doing || self.phase.busy() != phase.busy();
        (self.phase, self.doing) = (phase.clone(), doing);
        changed
    }
}

impl crate::App {
    /// Carries out what Canva Sync's page or a macro asked, takes in what its thread found (a
    /// finished sync goes into the media bin), and keeps the page up to date. Says when to look
    /// again.
    pub(crate) fn tick_canva(&mut self) -> Option<Instant> {
        let (request, sync_asked) = match self.running.as_mut() {
            Some(running) => {
                let view = &mut running.home_state.canva;
                (view.request.take(), std::mem::take(&mut view.sync_request))
            }
            None => (None, false),
        };
        if sync_asked && let Err(why) = self.canva.sync_now() {
            self.canva.say_problem(why);
        }
        if let Some(request) = request {
            let done = match request {
                Request::SignIn(id, secret) => self.canva.sign_in(&id, &secret),
                Request::ReadSignIn => {
                    self.canva.read_sign_in_again();
                    Ok(())
                }
                Request::Import => self.canva.import_old(),
                Request::Stop => {
                    self.canva.stop();
                    Ok(())
                }
                Request::Disconnect => self.canva.disconnect(),
                Request::Design(typed) => self.canva.set_design(&typed),
                Request::ReadPages => self.canva.read_pages(),
                Request::Divider(id) => self.canva.choose_divider(&id).map(|()| self.follow_canva_folder()),
                Request::SyncNow => self.canva.sync_now(),
                Request::OldScriptOff => {
                    self.canva.old_script_off();
                    Ok(())
                }
            };
            if let Err(why) = done {
                self.canva.say_problem(why);
            }
        }
        let at = self.canva.tick();
        if let Some(finished) = self.canva.finished.take() {
            self.canva_finished(finished);
        }
        self.remove_replaced_canva_videos();
        let quiet = self.canva.quiet_line();
        let client = &self.canva;
        if let Some(running) = self.running.as_mut() {
            let view = &mut running.home_state.canva;
            let changed = view.version != client.version || view.quiet != quiet;
            if view.version != client.version {
                view.version = client.version;
                view.status = client.status.clone();
                view.sign_in_denied = client.keychain.denied;
                view.client_hint = client.client_hint();
                view.settings = client.settings.clone();
                if view.pages != client.pages {
                    view.pages = client.pages.clone();
                    view.textures.clear();
                }
                view.old_here = client.old_here;
                view.old_steps = switch_off_steps(&client.places, &client.old_jobs);
                view.said = client.said.as_ref().map(|(words, good, _)| (words.clone(), *good));
                view.redirect = client.places.redirect(client.places.redirect_port);
            }
            view.quiet = quiet;
            if view.take_phase(&client.phase) || changed {
                running.home_window.request_redraw();
            }
        }
        let files_at = (!self.canva.old_files.is_empty()).then(|| Instant::now() + Duration::from_secs(1));
        [at, files_at].into_iter().flatten().min()
    }

    /// Takes in a finished sync: the new video goes in place of the old in the media bin (the
    /// same item, so playlists, macros and the screens keep finding it), a video playing takes
    /// it over at the end of its pass, and the old file goes once nothing plays it. A
    /// `sp canva sync` waiting is told how it went.
    fn canva_finished(&mut self, finished: Result<Synced, String>) {
        let said = match &finished {
            Ok(synced) => tf(
                "integrations.canva.put_in_place",
                "Canva Sync put {name} in place.",
                &[("name", &crate::file_name(&synced.path))],
            ),
            Err(why) => why.clone(),
        };
        if let Some(job) = self.canva.job.take()
            && let Some((_, outcome)) = self.jobs.iter_mut().find(|(have, _)| *have == job)
        {
            *outcome = Some(finished.clone().map(|_| said.clone()));
        }
        // How it went goes in the notices: the new video put in place out of sight, or why not.
        let Ok(synced) = finished else {
            if let Some(running) = self.running.as_mut() {
                running.home_state.notices.trouble(tf(
                    "integrations.canva.trouble",
                    "Canva Sync: {said}",
                    &[("said", &said)],
                ));
            }
            return;
        };
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.info(said);
        }
        self.follow_canva_folder();
        let name = crate::file_name(&synced.path);
        let old = self.show.media().iter().position(|item| synced.others.contains(&item.path));
        if let Some(index) = old {
            let (id, was) = (self.show.media()[index].id, self.show.media()[index].path.clone());
            self.show.set_media_file(index, name, synced.path.clone());
            // Each media playlist names the new file where it named the old, with what it kept of
            // it (switched off, its time), as for an item located.
            if let Some(running) = self.running.as_mut() {
                crate::media::relocated_in_playlists(&mut running.home_state.media_playlists, &was, &synced.path);
            }
            // The followed folder sees the new file as the one it knows, not a new one.
            self.folder_notes.seen.remove(&was);
            if let Ok(changed) = std::fs::metadata(&synced.path).and_then(|meta| meta.modified()) {
                self.folder_notes.seen.insert(synced.path.clone(), changed);
            }
            self.bin_pictures.read(id, &synced.path);
            self.forget_thumbs_showing(id);
            if let Err(problem) = self.play_new_file_next(id, &synced.path) {
                // It can't be lined up: the screens go on with the old one until it is shown again.
                crate::applog::problem("canva", &format!("the new video couldn't be lined up: {problem}"));
            }
            self.save_media_list();
        }
        self.check_folders(true);
        self.canva.old_files.extend(synced.others);
        if let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
    }

    /// The media playlist that follows the Canva Sync folder: made (named Announcements, or
    /// another name if that is taken by a playlist of the church's own) if none follows it.
    fn follow_canva_folder(&mut self) {
        let folder = self.canva.places.folder.clone();
        let _ = std::fs::create_dir_all(&folder);
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        if state.media_playlists.iter().any(|playlist| playlist.folder.as_deref() == Some(folder.as_path())) {
            return;
        }
        let taken = |name: &str| state.media_playlists.iter().any(|playlist| playlist.name == name);
        let base = playlist();
        let name = [base.to_owned(), format!("{base} (Canva)")]
            .into_iter()
            .chain((2..).map(|n| format!("{base} (Canva {n})")))
            .find(|name| !taken(name))
            .unwrap_or_default();
        let mut playlist = crate::media::Playlist::new(name.clone());
        playlist.folder = Some(folder);
        state.media_playlists.push(playlist);
        state.media_playlists_changed = true;
        crate::applog::event("canva", &format!("made the media playlist {name}, following the Canva Sync folder"));
        self.check_folders(true);
    }

    /// Deletes the Canva videos a new one replaced (only videos Canva Sync made), once nothing
    /// plays them: every player (the media layer, the Announcements layer, videos in boxes on the
    /// slide and on the stage screens, and a file lined up to follow in any of them). One still
    /// named by something that can play it later (a media bin item, a media playlist, a slide,
    /// a theme, a prop) is the church's now and is kept.
    pub(crate) fn remove_replaced_canva_videos(&mut self) {
        // Not before the window's state (props, media playlists) has been read: until then it
        // can't be told what still names a file.
        if self.canva.old_files.is_empty() || self.running.is_none() {
            return;
        }
        let mut playing: Vec<PathBuf> = Vec::new();
        let players = self
            .video
            .iter()
            .map(|(_, player)| player)
            .chain(self.announcing.as_ref().and_then(|on| on.video.as_ref()))
            .chain(self.slide_videos.iter().map(|video| &video.player));
        for player in players {
            playing.push(player.path().to_owned());
            playing.extend(player.next_file().map(Path::to_path_buf));
        }
        let old = std::mem::take(&mut self.canva.old_files);
        for path in old {
            if playing.contains(&path) {
                self.canva.old_files.push(path);
                continue;
            }
            let name = crate::file_name(&path);
            if let Some(user) = self.canva_video_named(&path) {
                crate::applog::event("canva", &format!("kept the old video {name}: {user} still names it"));
                self.canva.forget_made(&name);
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    crate::applog::event("canva", &format!("removed the old video {name}"));
                    self.canva.forget_made(&name);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.canva.forget_made(&name),
                Err(e) => crate::applog::problem(
                    "canva",
                    &format!("the old video {name} couldn't be removed ({e}); it is tried again at the next start"),
                ),
            }
        }
    }

    /// What still names a file and could play it later, in words, if anything does: a media bin
    /// item, a media playlist, a picture or video box on a slide, a theme's layout or a prop.
    fn canva_video_named(&self, path: &Path) -> Option<&'static str> {
        let names = |file: &str| crate::images::resolve(file).is_some_and(|resolved| resolved == path);
        let in_objects = |objects: &[sp_model::Object]| {
            objects.iter().any(|object| matches!(&object.kind, sp_model::ObjectKind::Image { file, .. } if names(file)))
        };
        if self.show.media().iter().any(|item| item.path == path) {
            return Some("a media bin item");
        }
        if self.show.presentations().iter().any(|song| song.slides().any(|(_, slide)| in_objects(&slide.objects))) {
            return Some("a slide");
        }
        if self.themes.iter().any(|theme| theme.all_templates().any(|template| in_objects(&template.objects))) {
            return Some("a theme");
        }
        let Some(running) = self.running.as_ref() else { return Some("the app, still starting") };
        let state = &running.home_state;
        if state.media_playlists.iter().any(|playlist| playlist.has(path)) {
            return Some("a media playlist");
        }
        if state.props.iter().any(|prop| in_objects(&prop.slide.objects)) {
            return Some("a prop");
        }
        None
    }
}

#[cfg(test)]
pub(crate) mod tests;
