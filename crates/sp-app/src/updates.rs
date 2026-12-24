//! Check for Updates: the app menu's item on a Mac, the Updates row of Settings › About on every
//! system, and `sp update check`; and the check a public copy makes by itself once a day
//! ([`daily`], on unless Settings › About turns it off, never while anything is on the screens).
//! One check at a time: asking again while one runs joins it.
//!
//! A build from the public source asks GitHub for this repository's releases (pre-releases
//! too, as the app is still 0.x), takes the highest version among them (a release whose tag
//! isn't a version, such as the Bibles' `bibles-4`, is passed over) and compares it with its own.
//! Nothing that tells who is asking is sent, only "SoftPresenter/<version>" as the User-Agent
//! GitHub requires. A copy that can replace itself (a Mac app or a Windows program in a folder it
//! can write to) fetches a newer version itself, checks it against the release's signed manifest
//! and the system's own signature, and puts it in only when the operator says so, never while
//! anything is on the screens ([`fetch`] has the whole chain of checks). What is on the screens
//! is the window's one answer ([`crate::on_screen`]), kept here each time its loop comes round
//! for every updater to read ([`on_screen_now`]). Any other copy, or a
//! release without a manifest, is offered the release's page, with why it can't update itself.
//!
//! A development build answers from its own updater instead, through [`set_hook`]: the hook is
//! one function that blocks until it knows, and returns what it found. An updater that fetches
//! a newer version itself (a development build's, or the public one) says how far it is with
//! [`report`] (so much of so much, ready, or why it failed, as a [`Trouble`], which [`trouble_of`]
//! makes from a network error), from any thread and at any time, and gives the key that puts a
//! ready version in what it does with [`set_install`], and stops when the row's Cancel asks
//! ([`cancel_asked`]). The thread, the one-at-a-time rule, the Updates row ([`row`]), what is
//! shown ([`view`]) and every sentence are this module's: an updater never writes words.
//!
//! Nothing here is the window's: a check and a download go on with Settings closed, and
//! [`take_notice`] has what the notices are to say once a version is ready.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::i18n::{t, tf};
use crate::quick_help::Hint;

mod cli;
pub mod daily;
pub mod fetch;
// The install step every updater shares (a development build's uses it too).
pub mod install;
pub mod manifest;
pub mod previous;

/// What a key says while a testing aid shows its state: nothing is done.
pub(crate) use cli::STAGED as SHOWN_ONLY;

/// A development build's own version ("0.9.0-dev.15"), set when it is built (an empty one counts
/// as none).
pub const DEV_VERSION: Option<&str> = match option_env!("SOFTPRESENTER_DEV_VERSION") {
    Some(version) if !version.is_empty() => Some(version),
    _ => None,
};

/// A pre-release's own version ("0.9.0-dev.16"), set when a build from the public source is made
/// for GitHub's releases (`SOFTPRESENTER_RELEASE_VERSION`; an empty one counts as none). Unlike a
/// development build's, it changes nothing but the version: without it a pre-release would call
/// itself 0.9.0, which comes after every 0.9.0-dev.N, and never be told of a newer one.
pub const RELEASE_VERSION: Option<&str> = match option_env!("SOFTPRESENTER_RELEASE_VERSION") {
    Some(version) if !version.is_empty() => Some(version),
    _ => None,
};

/// The version this build is, as it shows it everywhere (the About panel, Settings › About, the
/// log, a new issue's text, the MCP server's name) and compares with GitHub's releases: a
/// development build's own, else a pre-release's, else the package's ("0.9.0"). Values other
/// programs or files read as a plain version (a song pack's manifest, what TimelyChurch is told)
/// keep the package's.
pub const VERSION: &str = match (DEV_VERSION, RELEASE_VERSION) {
    (Some(version), _) | (None, Some(version)) => version,
    (None, None) => env!("CARGO_PKG_VERSION"),
};

/// Whether `version` is a pre-release (`0.9.0-dev.16`, `1.0.0-beta.1`): a version with a
/// pre-release part after its three numbers. A release (`0.9.0`, `1.0.0`) isn't, nor is anything
/// that isn't a version.
pub fn is_pre_release(version: &str) -> bool {
    Version::parse(version).is_some_and(|version| !version.pre.is_empty())
}

/// What a pre-release says of itself where people see its version (the setup's first step,
/// Settings › About): that it is one, with its version, and what that means. `None` for a
/// release, so from 1.0 on nothing is said, with nothing to change here.
pub fn pre_release_words(version: &str) -> Option<(String, &'static str)> {
    is_pre_release(version).then(|| {
        (
            tf("settings.about.prerelease.title", "This is a pre-release ({version})", &[("version", version)]),
            t(
                "settings.about.prerelease.about",
                "Things may still change: the core of how SoftPresenter works and looks will stay, and bugs will be fixed in the versions that come next.",
            ),
        )
    })
}

/// Where the releases are listed (100 to a page: the Bibles' releases come between the app's).
const RELEASES: &str = "https://api.github.com/repos/esraell/SoftPresenter/releases?per_page=100";
/// Where a release's page must be, to be opened.
const PAGES: &str = "https://github.com/esraell/SoftPresenter/releases/";
/// The most of GitHub's answer that is read.
const MOST_BYTES: u64 = 8 * 1024 * 1024;
/// How long a check may take before it says it couldn't.
const WITHIN: Duration = Duration::from_secs(10);

// ---------------------------------------------------------------------------------------------
// Versions

/// A version as releases are tagged: `0.9.0`, `v0.9.0-dev.16` (semantic versioning: three
/// numbers, then pre-release parts; build metadata after `+` is ignored).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<Part>,
}

/// One dot-separated part of a pre-release: a number sorts before a word, numbers by their value
/// and words by their letters.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Number(u64),
    Word(String),
}

impl Version {
    /// Reads a version or a release's tag; `None` for anything else (`bibles-4`).
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let text = text.split_once('+').map_or(text, |(version, _)| version);
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (text, None),
        };
        let mut numbers = core.split('.');
        let mut triple = [0u64; 3];
        for slot in &mut triple {
            *slot = number(numbers.next()?)?;
        }
        if numbers.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(pre) => pre
                .split('.')
                .map(|part| {
                    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                        None
                    } else if let Some(number) = number(part) {
                        Some(Part::Number(number))
                    } else {
                        Some(Part::Word(part.to_owned()))
                    }
                })
                .collect::<Option<Vec<_>>>()?,
        };
        Some(Version { core: triple, pre })
    }
}

fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl Ord for Version {
    /// Semantic versioning's order: by the three numbers, then a pre-release before its release
    /// (0.9.0-dev.16 before 0.9.0), then pre-releases part by part (dev.9 before dev.10), more
    /// parts after fewer when the rest are the same.
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => self.pre.cmp(&other.pre),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// ---------------------------------------------------------------------------------------------
// GitHub's releases

/// What is read of a release.
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    draft: bool,
    /// Marked as a pre-release on GitHub, whatever its tag says.
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

/// One of a release's files, as GitHub lists it (nothing in the list is believed for an update
/// but where to download from: what a file must be, the signed manifest says).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(default)]
    pub browser_download_url: String,
}

/// The newest release: its version as its tag writes it (without the `v`), its page, and its
/// files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newest {
    pub version: String,
    pub page: String,
    pub assets: Vec<Asset>,
}

/// The highest version among GitHub's list of releases, with its page (the release's own when it
/// is this repository's, else the page its tag would have) and its files. `None` when no release
/// is a version. Pre-releases count only `with_pre_releases`: one is known by its version or by
/// GitHub's mark, so that neither forgotten offers a test build to a church on a release.
pub fn newest(json: &str, with_pre_releases: bool) -> Result<Option<Newest>, String> {
    let releases: Vec<Release> = serde_json::from_str(json)
        .map_err(|_| t("settings.updates.net.not_releases", "GitHub's answer wasn't a list of releases").to_owned())?;
    let newest = releases
        .into_iter()
        .filter(|release| !release.draft)
        .filter(|release| with_pre_releases || !(release.prerelease || is_pre_release(&release.tag_name)))
        .filter_map(|release| Version::parse(&release.tag_name).map(|version| (version, release)))
        .max_by(|a, b| a.0.cmp(&b.0));
    Ok(newest.map(|(_, release)| {
        let tag = release.tag_name.trim();
        // The version as the tag says it, without its `v` and without anything after a `+`,
        // which `Version::parse` passed over unread: what is left, it checked.
        let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
        let version = version.split_once('+').map_or(version, |(version, _)| version).to_owned();
        let safe = release.html_url.starts_with(PAGES)
            && release.html_url.chars().all(|c| c.is_ascii_graphic())
            && !release.html_url.contains("/../");
        let page = if safe { release.html_url } else { format!("{PAGES}tag/{tag}") };
        Newest { version, page, assets: release.assets }
    }))
}

/// [`newest`]'s version and page.
#[cfg(test)]
pub fn newest_release(json: &str) -> Result<Option<(String, String)>, String> {
    Ok(newest(json, true)?.map(|newest| (newest.version, newest.page)))
}

/// What GitHub's list of releases says to a build of version `own`: a release is told of newer
/// releases only, a pre-release of newer pre-releases too.
#[cfg(test)]
pub fn verdict(own: &str, json: &str) -> Found {
    verdict_with(own, json).0
}

/// The same, with the newer release when there is one (its files, for the public updater).
fn verdict_with(own: &str, json: &str) -> (Found, Option<Newest>) {
    match newest(json, is_pre_release(own)) {
        Err(why) => (Found::Failed(why), None),
        Ok(Some(newest))
            if Version::parse(own)
                .is_some_and(|own| Version::parse(&newest.version).is_some_and(|version| version > own)) =>
        {
            (Found::Newer { version: newest.version.clone(), page: newest.page.clone() }, Some(newest))
        }
        Ok(_) => (Found::Newest, None),
    }
}

/// A server on this computer, for a test: `http` to 127.0.0.1 or localhost only.
fn on_this_computer(address: &str) -> bool {
    ["http://127.0.0.1:", "http://127.0.0.1/", "http://localhost:", "http://localhost/"]
        .iter()
        .any(|start| address.to_ascii_lowercase().starts_with(start))
}

/// Testing aid: SOFTPRESENTER_RELEASES_URL=http://127.0.0.1:<port>/<path> asks a server on this
/// computer for the list of releases instead of GitHub (any other address is ignored), to see a
/// newer version offered, or a broken answer, without a release being made. A release listed
/// there may then be downloaded from that server too, and is checked as one from GitHub is:
/// against the release key built into the app and the system's signature.
fn local_releases() -> Option<String> {
    crate::testing_aids::var("SOFTPRESENTER_RELEASES_URL").filter(|address| on_this_computer(address))
}

/// Asks GitHub, and says what its answer means for this build, with the newer release.
fn ask_github() -> (Found, Option<Newest>) {
    match releases() {
        Ok(json) => verdict_with(VERSION, &json),
        Err(found) => (found, None),
    }
}

/// The release of `version`, exactly, with its files.
fn release_named(version: &str) -> Result<Newest, Trouble> {
    let json = releases().map_err(|found| match found {
        Found::Unreached(why) => why,
        Found::Failed(why) => Trouble::Other(why),
        _ => Trouble::Unreached,
    })?;
    release_in(&json, version).ok_or(Trouble::Unreached)
}

/// The release of `version`, exactly, in GitHub's list.
fn release_in(json: &str, version: &str) -> Option<Newest> {
    let releases: Vec<Release> = serde_json::from_str(json).ok()?;
    let release = releases.into_iter().find(|release| {
        let tag = release.tag_name.trim();
        !release.draft && tag.strip_prefix(['v', 'V']).unwrap_or(tag) == version
    })?;
    Some(Newest { version: version.to_owned(), page: page_of(version), assets: release.assets })
}

/// The page of `version`'s release.
pub(crate) fn page_of(version: &str) -> String {
    format!("{PAGES}tag/v{version}")
}

/// GitHub's list of releases, or why there is none.
fn releases() -> Result<String, Found> {
    let local = local_releases();
    let address = local.as_deref().unwrap_or(RELEASES);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(WITHIN))
        .https_only(local.is_none())
        .max_redirects(2)
        .http_status_as_error(false)
        .user_agent(format!("SoftPresenter/{VERSION}"))
        .build()
        .into();
    let mut response = match agent
        .get(address)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
    {
        Ok(response) => response,
        Err(error) => return Err(Found::Unreached(trouble_of(&error))),
    };
    match response.status().as_u16() {
        200 => {}
        403 | 429 => {
            return Err(Found::Failed(
                t("settings.updates.net.busy", "GitHub is taking fewer checks just now; try again later").to_owned(),
            ));
        }
        code => {
            return Err(Found::Failed(tf(
                "settings.updates.net.answered",
                "GitHub answered {code}",
                &[("code", &code.to_string())],
            )));
        }
    }
    response
        .body_mut()
        .with_config()
        .limit(MOST_BYTES)
        .read_to_string()
        .map_err(|error| Found::Unreached(trouble_of(&error)))
}

// ---------------------------------------------------------------------------------------------
// Why it couldn't

/// Why a check couldn't be made, or a newer version couldn't be fetched or was refused: a kind,
/// so that the sentences stay here whoever found it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// No connection to the internet (no network, no route, the name not found, refused).
    NoNetwork,
    /// The network stands in the middle of secure connections with a certificate of its own
    /// (a school's, an office's or a hotel's filter), which is never trusted: nothing was
    /// fetched over it.
    Blocked,
    /// It took too long.
    Timeout,
    /// The secure connection failed some other way.
    Insecure,
    /// The server couldn't be reached, or the connection broke off.
    Unreached,
    /// What was fetched isn't signed as it must be. Nothing was changed.
    NotSigned,
    /// What was fetched isn't the file it should be. Nothing was changed.
    Damaged,
    /// What was fetched says it is a version that isn't newer than the one running (or another
    /// release's). Nothing was changed.
    NotNewer,
    /// Something else, in a few plain words ("the disk is full").
    Other(String),
}

impl Trouble {
    /// Why, in a few words, after "couldn't be downloaded: " (or, for a `check`, "Couldn't
    /// check: ", where it is GitHub that was asked).
    pub(crate) fn why(&self, check: bool) -> String {
        match (self, check) {
            (Trouble::NoNetwork, _) => t("settings.updates.why.no_network", "there is no internet connection"),
            (Trouble::Blocked, _) => {
                t("settings.updates.why.blocked", "this network checks secure connections and blocked it")
            }
            (Trouble::Timeout, true) => t("settings.updates.net.timeout", "GitHub took too long to answer"),
            (Trouble::Timeout, false) => t("settings.updates.why.timeout", "it took too long"),
            (Trouble::Insecure, true) => t("settings.updates.net.tls", "the secure connection to GitHub failed"),
            (Trouble::Insecure, false) => t("settings.updates.why.insecure", "the secure connection failed"),
            (Trouble::Unreached, true) => t("settings.updates.net.other", "GitHub could not be reached"),
            (Trouble::Unreached, false) => t("settings.updates.why.unreached", "the server could not be reached"),
            (Trouble::NotSigned, _) => t("settings.updates.why.not_signed", "it isn\u{2019}t signed by SoftPresenter"),
            (Trouble::Damaged, _) => t("settings.updates.why.damaged", "the download was damaged"),
            (Trouble::NotNewer, _) => {
                t("settings.updates.why.not_newer", "it isn\u{2019}t newer than the version you have")
            }
            (Trouble::Other(why), _) => why,
        }
        .to_owned()
    }

    /// What was fetched was refused (nothing was changed), rather than not fetched.
    fn refused(&self) -> bool {
        matches!(self, Trouble::NotSigned | Trouble::Damaged | Trouble::NotNewer)
    }
}

/// What kind of trouble a network error is, for a check or an updater's download. A
/// certificate nobody vouches for (rustls's `UnknownIssuer`, which reaches here inside an I/O
/// error from the handshake) is a network that checks secure connections ([`Trouble::Blocked`]),
/// not a missing connection: the connection was there, and was refused on purpose. The
/// connection is never retried with less checking.
pub fn trouble_of(error: &ureq::Error) -> Trouble {
    use std::io::ErrorKind as Kind;
    use tokio_rustls::rustls;
    let secure = |error: &rustls::Error| match error {
        rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer) => Trouble::Blocked,
        _ => Trouble::Insecure,
    };
    match error {
        ureq::Error::Timeout(_) => Trouble::Timeout,
        ureq::Error::HostNotFound => Trouble::NoNetwork,
        ureq::Error::Rustls(error) => secure(error),
        ureq::Error::Tls(_) => Trouble::Insecure,
        ureq::Error::Io(error) => match error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()) {
            Some(error) => secure(error),
            None => match error.kind() {
                Kind::TimedOut => Trouble::Timeout,
                Kind::ConnectionRefused
                | Kind::NetworkUnreachable
                | Kind::HostUnreachable
                | Kind::NetworkDown
                | Kind::AddrNotAvailable
                | Kind::NotConnected => Trouble::NoNetwork,
                _ => Trouble::Unreached,
            },
        },
        _ => Trouble::Unreached,
    }
}

// ---------------------------------------------------------------------------------------------
// What a check found

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// This build is the newest there is.
    Newest,
    /// A newer version on GitHub, and its release page.
    Newer { version: String, page: String },
    /// A development build's updater found a newer development build and is downloading it
    /// (how far it is comes through [`report`]).
    #[allow(dead_code)] // Made by a development build's updater only.
    DevFetching { version: String },
    /// A development build's updater has a newer development build ready to put in.
    #[allow(dead_code)] // Made by a development build's updater only.
    DevReady { version: String },
    /// The check couldn't be made: why, in a few words.
    Failed(String),
    /// The check couldn't be made: whoever was asked couldn't be reached, and what kind of
    /// trouble that was.
    Unreached(Trouble),
}

impl Found {
    /// What it says, in the language set: the Updates row's sentence.
    pub fn words(&self) -> String {
        let status = Status { last: Some((self.clone(), 0)), ..Status::default() };
        view(&status, &crate::clock::TimeForm::default(), Build::now()).sentence
    }

    /// What the notices say: the same, and for a newer version where its download page is.
    pub fn notice(&self) -> String {
        match self {
            Found::Newer { .. } => format!(
                "{} {}",
                self.words(),
                t("settings.updates.newer_notice", "Settings \u{203a} About opens its download page.")
            ),
            _ => self.words(),
        }
    }

    /// What `sp update check` answers: the same, and for a newer version its page.
    pub fn reply(&self) -> String {
        match self {
            Found::Newer { page, .. } => format!("{} {page}", self.words()),
            _ => self.words(),
        }
    }

    /// Whether it is trouble (the check couldn't be made).
    pub fn trouble(&self) -> bool {
        matches!(self, Found::Failed(_) | Found::Unreached(_))
    }

    /// The release page to open, when a newer version was found on GitHub.
    pub fn page(&self) -> Option<&str> {
        match self {
            Found::Newer { page, .. } => Some(page),
            _ => None,
        }
    }

    /// The newer version it found, whoever fetches it.
    pub fn newer(&self) -> Option<&str> {
        match self {
            Found::Newer { version, .. } | Found::DevFetching { version } | Found::DevReady { version } => {
                Some(version)
            }
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// A newer version being fetched

/// Where an updater that fetches a newer version itself has got to with it: a development
/// build's, or the public one ([`fetch`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    /// Coming down: so many bytes of so many (`total` 0 while that isn't known).
    Downloading { version: String, done: u64, total: u64 },
    /// Fetched and checked: it goes in at quit, or now with the row's key (for the public
    /// updater, only once the operator has said yes: [`Fetch::Agreed`]).
    Ready { version: String },
    /// Fetched and checked, and the operator has said yes: it goes in at quit (the public
    /// updater's).
    Agreed { version: String },
    /// Not fetched, or fetched and refused: why, and whether the updater tries again by itself.
    Failed { version: String, why: Trouble, retries: bool },
    /// The download was cancelled with the row's Cancel ([`cancel_asked`]), and what had come
    /// down has been deleted.
    Cancelled { version: String },
}

/// Bytes as whole megabytes, to the nearest, as a download's size is said.
fn megabytes(bytes: u64) -> u64 {
    bytes / 1_000_000 + u64::from(bytes % 1_000_000 >= 500_000)
}

impl Fetch {
    /// How much of a download is done, in whole percent (rounded down, so 100 is all of it);
    /// none while its size isn't known.
    fn percent(&self) -> Option<u64> {
        match self {
            Fetch::Downloading { done, total, .. } if *total > 0 => {
                Some((u128::from(*done) * 100 / u128::from(*total)).min(100) as u64)
            }
            _ => None,
        }
    }

    /// What of it the row shows: a download by its whole percent and megabytes, so that a
    /// report that changes nothing to see wakes nothing.
    fn shown(&self) -> Fetch {
        match self {
            Fetch::Downloading { version, done, total } => Fetch::Downloading {
                version: version.clone(),
                done: megabytes(*done).saturating_mul(1000).saturating_add(self.percent().unwrap_or(0)),
                total: megabytes(*total),
            },
            other => other.clone(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// What the Updates row shows

/// What the row's key does.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    /// Check now (Check Now, Try Again): what the Mac's Check for Updates… does.
    Check,
    /// Open a newer version's release page in the browser.
    Open(String),
    /// Put the version that is ready in now: the updater's own doing ([`set_install`]). With
    /// something on screen it asks first, in the row (Clear and Restart, Cancel).
    Install,
    /// The yes to that: the window's Clear All, then the version in, once the screens are clear.
    ClearAndInstall,
    /// The no to it: the screens stay as they are, and nothing restarts.
    KeepScreens,
    /// Stop the download and delete what came down: asked of the updater ([`cancel_asked`]).
    Cancel,
    /// Say yes to the version ready: it goes in at quit (the public updater's Update When I
    /// Quit).
    Agree,
    /// Take that yes back (Don't Update).
    Disagree,
    /// Put the version in without the copy of the songs and settings that couldn't be made
    /// (Update Anyway).
    InstallAnyway,
}

/// The row's key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub words: &'static str,
    pub act: Act,
    /// Greyed when not.
    pub enabled: bool,
    /// The amber key, which brings a newer version in (Update and Restart, Open the Download
    /// Page).
    pub amber: bool,
}

/// What the Updates row shows in one state: its sentence, the line under it, its key, the bar
/// along the foot of its words while a version comes down, and the quiet key under the key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub sentence: String,
    pub under: String,
    pub key: Option<Key>,
    /// The bar's part filled, 0 to 1, while a version comes down.
    pub bar: Option<f32>,
    /// A quiet key in the line under the key: Check Now when the key does something else than
    /// check (it opens the download page, cancels, or puts a version in), so checking again is
    /// never out of reach; Don't Update under Update and Restart once the operator has said
    /// yes; or Cancel under Clear and Restart, while the row asks.
    pub quiet: Option<Key>,
}

fn check_key() -> &'static str {
    t("settings.updates.check", "Check Now")
}

fn again_key() -> &'static str {
    t("settings.updates.again", "Try Again")
}

fn open_key() -> &'static str {
    t("settings.updates.open", "Open the Download Page")
}

fn cancel_key() -> &'static str {
    t("settings.updates.cancel", "Cancel")
}

fn install_key() -> &'static str {
    t("settings.updates.install", "Update and Restart")
}

fn agree_key() -> &'static str {
    t("settings.updates.agree", "Update When I Quit")
}

fn disagree_key() -> &'static str {
    t("settings.updates.disagree", "Don\u{2019}t Update")
}

fn anyway_key() -> &'static str {
    t("settings.updates.anyway", "Update Anyway")
}

fn clear_and_restart_key() -> &'static str {
    t("settings.updates.clear_restart", "Clear and Restart")
}

/// Update and Restart pressed with something on screen: what the row asks.
fn ask_sentence() -> &'static str {
    t("settings.updates.ask", "Clear the screens and restart?")
}

/// The row's key and its quiet key where a ready version can go in now: Update and Restart
/// (live whatever is on screen; Check Now, or Don't Update, `otherwise`, under it); or, while
/// the row asks, Clear and Restart with Cancel under it.
fn install_keys(asking: bool, otherwise: Option<Key>) -> (Option<Key>, Option<Key>) {
    if asking {
        let clear = Key { words: clear_and_restart_key(), act: Act::ClearAndInstall, enabled: true, amber: true };
        (Some(clear), key(cancel_key(), Act::KeepScreens))
    } else {
        (Some(Key { words: install_key(), act: Act::Install, enabled: true, amber: true }), otherwise)
    }
}

/// The quiet Check Now under a key that does something else.
fn check_quietly() -> Option<Key> {
    key(check_key(), Act::Check)
}

fn key(words: &'static str, act: Act) -> Option<Key> {
    Some(Key { words, act, enabled: true, amber: false })
}

/// The line under a failure: what else to do about it. A build whose own updater fetches its
/// versions (`fetches`) is never sent to the public download page, which hasn't got them.
fn advice(why: &Trouble, retries: bool, fetches: bool) -> String {
    match why {
        Trouble::Blocked if fetches => t("settings.updates.advice.network", "Try another network.").to_owned(),
        Trouble::Blocked => t(
            "settings.updates.advice.blocked",
            "Try another network, or get it from the download page: softpresenter.com.",
        )
        .to_owned(),
        Trouble::NotSigned | Trouble::Damaged | Trouble::NotNewer => {
            t("settings.updates.advice.refused", "Nothing was changed.").to_owned()
        }
        Trouble::NoNetwork if retries => {
            t("settings.updates.advice.retries", "SoftPresenter tries again by itself.").to_owned()
        }
        Trouble::NoNetwork => String::new(),
        _ if fetches => String::new(),
        _ => t("settings.updates.advice.page", "Or get it from the download page: softpresenter.com.").to_owned(),
    }
}

/// The row while the songs and settings are copied before a version goes in, and when they
/// couldn't be: the person chooses.
fn copy_view(version: &str, copy: Copying, build: Build) -> Option<View> {
    match copy {
        Copying::No => None,
        Copying::Now => Some(View {
            sentence: t("settings.updates.copying", "Copying your songs and settings first\u{2026}").to_owned(),
            under: tf(
                "settings.updates.copying.under",
                "Then {version} goes in and SoftPresenter starts again.",
                &[("version", version)],
            ),
            key: Some(Key { words: install_key(), act: Act::Install, enabled: false, amber: true }),
            ..View::default()
        }),
        // Pressed again with something on screen: the row asks as it does before any copy.
        Copying::Failed(_) if build.asking() => None,
        Copying::Failed(why) => Some(View {
            sentence: tf(
                "settings.updates.not_copied",
                "Your songs and settings couldn\u{2019}t be copied first: {why}.",
                &[("why", why.words())],
            ),
            under: t(
                "settings.updates.not_copied.under",
                "Nothing was changed. Try again, or update without a copy to go back to.",
            )
            .to_owned(),
            key: key(again_key(), Act::Install),
            quiet: key(anyway_key(), Act::InstallAnyway),
            ..View::default()
        }),
    }
}

/// The row while an updater fetches a newer version: coming down, ready, failed or cancelled.
fn fetch_view(fetch: &Fetch, build: Build) -> View {
    if let Fetch::Ready { version } | Fetch::Agreed { version } = fetch
        && let Some(view) = copy_view(version, build.copying, build)
    {
        return view;
    }
    match fetch {
        Fetch::Downloading { version, done, total } => {
            let nothing = t("settings.updates.downloading.under", "Nothing changes until it is ready.");
            let (sentence, under) = match fetch.percent() {
                Some(percent) => (
                    tf(
                        "settings.updates.downloading",
                        "Downloading {version}\u{2026} {percent}%",
                        &[("version", version), ("percent", &percent.to_string())],
                    ),
                    tf(
                        "settings.updates.downloading.of",
                        "{done} of {total} MB. {nothing}",
                        &[
                            ("done", &megabytes(*done).to_string()),
                            ("total", &megabytes(*total).to_string()),
                            ("nothing", nothing),
                        ],
                    ),
                ),
                None => (
                    tf("settings.updates.downloading.none", "Downloading {version}\u{2026}", &[("version", version)]),
                    if *done > 0 {
                        tf(
                            "settings.updates.downloading.some",
                            "{done} MB. {nothing}",
                            &[("done", &megabytes(*done).to_string()), ("nothing", nothing)],
                        )
                    } else {
                        nothing.to_owned()
                    },
                ),
            };
            View {
                sentence,
                under,
                // Greyed once asked, until the updater has stopped.
                key: build.keys.then(|| Key {
                    words: cancel_key(),
                    act: Act::Cancel,
                    enabled: !build.cancelling,
                    amber: false,
                }),
                bar: Some(fetch.percent().unwrap_or(0) as f32 / 100.0),
                quiet: if build.keys { check_quietly() } else { None },
            }
        }
        // With no key of the updater's to put it in now, it goes in at quit; the row says only
        // that, and its key checks again.
        Fetch::Ready { version } if !build.keys => View {
            sentence: tf(
                "settings.updates.ready_at_quit",
                "{version} is ready. It goes in when you quit.",
                &[("version", version)],
            ),
            key: key(check_key(), Act::Check),
            ..View::default()
        },
        // The public updater's: it goes in only once the operator says so.
        Fetch::Ready { version } if build.asks => View {
            sentence: tf(
                "settings.updates.ready_ask",
                "Update ready: SoftPresenter {version}.",
                &[("version", version)],
            ),
            under: if build.went_back {
                t("settings.updates.went_back", "You went back from this version. It goes in only when you say so.")
            } else {
                t("settings.updates.ready_ask.under", "It goes in only when you say so.")
            }
            .to_owned(),
            key: Some(Key { words: agree_key(), act: Act::Agree, enabled: true, amber: true }),
            quiet: check_quietly(),
            ..View::default()
        },
        // Update and Restart is never greyed for what is on screen: the line under says what
        // is, and pressing it then asks first (Clear and Restart, or Cancel).
        Fetch::Ready { version } => {
            let (key, quiet) = install_keys(build.asking(), check_quietly());
            View {
                sentence: if build.asking() {
                    ask_sentence().to_owned()
                } else {
                    tf(
                        "settings.updates.ready",
                        "{version} is ready. It goes in when you quit, or now.",
                        &[("version", version)],
                    )
                },
                under: build.up.words(),
                key,
                quiet,
                ..View::default()
            }
        }
        Fetch::Agreed { version } => {
            let (key, quiet) = install_keys(build.asking(), key(disagree_key(), Act::Disagree));
            View {
                sentence: if build.asking() {
                    ask_sentence().to_owned()
                } else {
                    tf(
                        "settings.updates.agreed",
                        "SoftPresenter {version} goes in when you quit.",
                        &[("version", version)],
                    )
                },
                under: if build.up.is_empty() {
                    t("settings.updates.agreed.under", "Never while anything is on the screens.").to_owned()
                } else {
                    build.up.words()
                },
                key,
                quiet,
                ..View::default()
            }
        }
        Fetch::Failed { version, why, retries } => View {
            sentence: if why.refused() {
                tf(
                    "settings.updates.refused",
                    "{version} was refused: {why}.",
                    &[("version", version), ("why", &why.why(false))],
                )
            } else {
                tf(
                    "settings.updates.not_downloaded",
                    "{version} couldn\u{2019}t be downloaded: {why}.",
                    &[("version", version), ("why", &why.why(false))],
                )
            },
            under: advice(why, *retries, build.fetches),
            key: key(again_key(), Act::Check),
            ..View::default()
        },
        Fetch::Cancelled { .. } => View {
            sentence: t("settings.updates.cancelled", "The update was cancelled.").to_owned(),
            under: t("settings.updates.cancelled.under", "What was downloaded has been deleted.").to_owned(),
            key: key(check_key(), Act::Check),
            ..View::default()
        },
    }
}

/// Where the copy of the songs and settings made before a version goes in has got to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Copying {
    #[default]
    No,
    Now,
    Failed(crate::safety_copy::Problem),
}

/// What the row's words depend on besides where the checks stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Build {
    /// An updater that fetches versions answers the checks (a development build's), rather
    /// than GitHub's releases.
    pub fetches: bool,
    /// The public updater fetches newer versions here ([`fetch`]): one that is ready goes in
    /// only once the operator says yes.
    pub asks: bool,
    /// Why this copy can't update itself, when it can't: what a newer version's row says.
    pub cant: Option<install::Cant>,
    /// What is on the screens ([`on_screen_now`]): said under Update and Restart, which asks
    /// first while anything is.
    pub up: crate::on_screen::OnScreen,
    /// Update and Restart was pressed with something on screen, and the row asks (Clear and
    /// Restart, or Cancel) until it is answered, the screens clear, or [`ASK_FOR`] has gone by.
    pub asking: bool,
    /// The updater answers the row's own keys (Cancel, Update and Restart: [`set_install`]).
    pub keys: bool,
    /// Cancel was pressed, and the updater hasn't stopped yet.
    pub cancelling: bool,
    /// The songs and settings are being copied first, or couldn't be.
    pub copying: Copying,
    /// The person went back from the version ready ([`previous`]).
    pub went_back: bool,
}

impl Build {
    /// This build, now (whether the row asks is the window's: [`draw_row_of`]).
    fn now() -> Build {
        let staged = staged();
        Build {
            fetches: updater_set(),
            asks: staged.map_or_else(fetch::on, |staged| staged.asks),
            cant: staged.map_or_else(|| fetch::itself().err(), |staged| staged.cant),
            up: staged.map_or_else(on_screen_now, |staged| staged.up),
            asking: staged.is_some_and(|staged| staged.asking),
            keys: CHECKS.install.get().is_some() || staged.is_some(),
            cancelling: cancel_asked(),
            copying: staged.map_or_else(crate::safety_copy::app::copying, |staged| staged.copying),
            went_back: staged.map_or_else(
                || fetch::ready_version().is_some_and(|version| previous::went_back_from(&version)),
                |staged| staged.went_back,
            ),
        }
    }

    /// The row asks: Update and Restart was pressed, and something is still on screen.
    fn asking(self) -> bool {
        self.asking && !self.up.is_empty()
    }
}

/// How long the row asks before it lets the question go by itself, untouched.
const ASK_FOR: Duration = Duration::from_secs(30);

/// What the Updates row's keys left for the window's loop to do ([`App::updates_tick`]), which
/// puts the version in with what is on the screens just then, never with what the row saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    /// Update and Restart, pressed with nothing on screen as the row last looked.
    Pressed,
    /// Clear and Restart: once the window's Clear All is done.
    Cleared,
}

/// What the Updates row shows for where Check for Updates stands: checking; else what an
/// updater is fetching; else what the last check found; else that none has been made.
pub fn view(status: &Status, form: &crate::clock::TimeForm, build: Build) -> View {
    if status.checking {
        return View {
            sentence: t("settings.updates.checking", "Checking\u{2026}").to_owned(),
            key: Some(Key { words: check_key(), act: Act::Check, enabled: false, amber: false }),
            ..View::default()
        };
    }
    if let Some(fetch) = &status.fetch {
        return fetch_view(fetch, build);
    }
    let failed = |why: String, advice: String| View {
        sentence: tf("settings.updates.failed", "Couldn\u{2019}t check: {why}.", &[("why", &why)]),
        under: advice,
        key: key(again_key(), Act::Check),
        ..View::default()
    };
    match &status.last {
        // A Linux package whose updates are turned off says so whatever a check found: no newer
        // version will reach it until they are on again.
        None => View {
            sentence: tf("settings.updates.this_is", "This is version {version}.", &[("version", VERSION)]),
            under: if build.cant == Some(install::Cant::PackageOff) {
                cant_words(build.cant)
            } else {
                t("settings.updates.never", "Not checked yet").to_owned()
            },
            key: key(check_key(), Act::Check),
            ..View::default()
        },
        Some((Found::Newest, time)) => View {
            sentence: tf("settings.updates.newest", "SoftPresenter {version} is the newest.", &[("version", VERSION)]),
            under: if build.cant == Some(install::Cant::PackageOff) {
                cant_words(build.cant)
            } else {
                tf(
                    "settings.updates.checked",
                    "Checked at {time}",
                    &[("time", &crate::notices::time_of_day(*time, form))],
                )
            },
            key: key(check_key(), Act::Check),
            ..View::default()
        },
        Some((Found::Newer { version, page }, _)) => View {
            sentence: tf("settings.updates.out", "SoftPresenter {version} is out.", &[("version", version)]),
            under: cant_words(build.cant),
            key: Some(Key { words: open_key(), act: Act::Open(page.clone()), enabled: true, amber: true }),
            quiet: check_quietly(),
            ..View::default()
        },
        // An updater that answered a check and has reported nothing since (it may never report):
        // what it said then, with no bar, since how far it is isn't known, and Check Now to ask
        // it again, which is what moves this on.
        Some((Found::DevFetching { version }, _)) => View {
            sentence: tf("settings.updates.downloading.none", "Downloading {version}\u{2026}", &[("version", version)]),
            under: t("settings.updates.downloading.under", "Nothing changes until it is ready.").to_owned(),
            key: key(check_key(), Act::Check),
            ..View::default()
        },
        Some((Found::DevReady { version }, _)) => fetch_view(&Fetch::Ready { version: version.clone() }, build),
        Some((Found::Failed(why), _)) => failed(why.clone(), String::new()),
        Some((Found::Unreached(why), _)) => failed(why.why(true), advice(why, false, build.fetches)),
    }
}

/// Under a newer version offered as its page: why this copy doesn't fetch it itself (`None`: it
/// could, but the release has nothing it can check, as releases before this updater haven't).
fn cant_words(cant: Option<install::Cant>) -> String {
    use install::Cant;
    match cant {
        None => t("settings.updates.page_only", "This version is downloaded from its page.").to_owned(),
        Some(Cant::DiskImage | Cant::Translocated | Cant::Downloads) => {
            t("settings.updates.cant.move", "Move SoftPresenter to Applications, and it can update itself.").to_owned()
        }
        Some(Cant::NotWritable) => {
            t("settings.updates.cant.admin", "An administrator must update this copy.").to_owned()
        }
        Some(Cant::SystemPackage) => {
            t("settings.updates.cant.package", "This copy is updated through the system\u{2019}s updates.").to_owned()
        }
        // The command is the system's own, never translated.
        Some(Cant::PackageOff) => tf(
            "settings.updates.cant.package_off",
            "SoftPresenter\u{2019}s updates are turned off on this computer. An administrator can turn them back on with: {command}",
            &[("command", install::APT_TURN_ON)],
        ),
        Some(Cant::SourceBuild | Cant::NotAnApp) => {
            t("settings.updates.cant.source", "This copy can\u{2019}t update itself.").to_owned()
        }
    }
}

// ---------------------------------------------------------------------------------------------
// One check at a time

/// A check made some other way than asking GitHub: it blocks until it knows, on the check's own
/// thread, and returns what it found. A development build's updater sets one.
pub type Hook = fn() -> Found;

/// Where Check for Updates stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// A check is running.
    pub checking: bool,
    /// What the last check found, and when (seconds since 1970).
    pub last: Option<(Found, i64)>,
    /// Where an updater that fetches a newer version has got to with it ([`report`]).
    pub fetch: Option<Fetch>,
    /// The check running, or the last one, was made by itself (the daily check), and nobody has
    /// asked for one since it began: only a newer version is said in the notices.
    pub auto: bool,
}

/// What an updater that fetches versions sets for the key that puts a ready one in: what the
/// key does.
type Install = fn();

/// What the notices are told, once: the words, and whether it is trouble.
pub type Notice = (String, bool);

/// The checks: where they stand, and what an updater set, if there is one.
struct Checks {
    status: Mutex<Status>,
    hook: OnceLock<Hook>,
    /// What the key that puts a ready version in does.
    install: OnceLock<Install>,
    /// What the notices have been told already (each thing once for each version).
    said: Mutex<Vec<String>>,
    /// Cancel was pressed: the updater is to stop, delete what came down and say so.
    cancel: AtomicBool,
    /// A download was cancelled, and the notices haven't said so yet.
    cancelled: AtomicBool,
}

impl Checks {
    const fn new() -> Checks {
        Checks {
            status: Mutex::new(Status { checking: false, last: None, fetch: None, auto: false }),
            hook: OnceLock::new(),
            install: OnceLock::new(),
            said: Mutex::new(Vec::new()),
            cancel: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Marks a check begun, unless one is running: whether this call began it (`auto`: by
    /// itself). A failure to fetch is let go, since this is Try Again; a download going on, or a
    /// version ready, stays. Asking joins a check running by itself and makes it an asked one.
    fn begin(&self, auto: bool) -> bool {
        let mut status = self.lock();
        let began = !std::mem::replace(&mut status.checking, true);
        if began {
            status.auto = auto;
            if matches!(status.fetch, Some(Fetch::Failed { .. } | Fetch::Cancelled { .. })) {
                status.fetch = None;
            }
        } else if !auto {
            status.auto = false;
        }
        began
    }

    /// Keeps what a check found, and when, and marks it over.
    fn finish(&self, found: Found, time: i64) {
        let mut status = self.lock();
        status.checking = false;
        status.last = Some((found, time));
    }

    fn status(&self) -> Status {
        self.lock().clone()
    }

    /// Makes the check: through the hook when one is set, else by `ask` (with the newer
    /// release, for the public updater).
    fn run(&self, ask: impl FnOnce() -> (Found, Option<Newest>)) -> (Found, Option<Newest>) {
        match self.hook.get() {
            Some(hook) => (hook(), None),
            None => ask(),
        }
    }

    /// Whether `what` hasn't been said in the notices yet (and now has).
    fn first_time(&self, what: String) -> bool {
        let mut said = self.said.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let first = !said.contains(&what);
        if first {
            said.push(what);
        }
        first
    }

    /// Keeps where an updater has got to (`None`: it has nothing in hand any more): whether
    /// what the row shows changed with it.
    fn report(&self, fetch: Option<Fetch>) -> bool {
        // Only a download can be cancelled: once it is anything else, nothing is asked any more,
        // and the row is drawn again for it.
        if !matches!(fetch, Some(Fetch::Downloading { .. })) {
            let asked = self.cancel.swap(false, Relaxed);
            let cancelled = matches!(fetch, Some(Fetch::Cancelled { .. }));
            if cancelled {
                self.cancelled.store(true, Relaxed);
            }
            if asked || cancelled {
                self.lock().fetch = fetch;
                return true;
            }
        }
        let mut status = self.lock();
        // A download beginning (none was under way, or it was another version's) has not been
        // cancelled, whatever was asked of the one before it.
        let version_of = |fetch: &Option<Fetch>| match fetch {
            Some(Fetch::Downloading { version, .. }) => Some(version.clone()),
            _ => None,
        };
        if version_of(&fetch).is_some() && version_of(&status.fetch) != version_of(&fetch) {
            self.cancel.store(false, Relaxed);
        }
        let changed = status.fetch.as_ref().map(Fetch::shown) != fetch.as_ref().map(Fetch::shown);
        status.fetch = fetch;
        changed
    }

    /// The row's Cancel: asks the updater to stop the download under way. With none under way
    /// (it ended, or failed, between the key being drawn and pressed) nothing is asked, so
    /// nothing is left to cancel a later download.
    fn ask_cancel(&self) {
        let status = self.lock();
        if matches!(status.fetch, Some(Fetch::Downloading { .. })) {
            self.cancel.store(true, Relaxed);
        }
    }

    /// What the notices are to be told now, if they haven't been: that a version is ready, or
    /// that one was refused (never that there is no network: only the row carries that).
    fn take_notice(&self) -> Option<Notice> {
        if self.cancelled.swap(false, Relaxed) {
            let view = fetch_view(&Fetch::Cancelled { version: String::new() }, Build::default());
            return Some((format!("{} {}", view.sentence, view.under), false));
        }
        // Only what an updater reported: its bare answer to a check is said as the check's
        // answer, and an updater that reports nothing says its own things itself.
        let fetch = self.lock().fetch.clone()?;
        let asks = fetch::on() || staged().is_some_and(|staged| staged.asks);
        let (once, notice) = match &fetch {
            Fetch::Ready { version } if asks => (
                format!("ready {version}"),
                (
                    tf(
                        "settings.updates.ready_ask_notice",
                        "Update ready: SoftPresenter {version}. It goes in when you say so, in Settings \u{203a} About.",
                        &[("version", version)],
                    ),
                    false,
                ),
            ),
            // Said yes to before it was ever said to be ready here: in an earlier run, which ended
            // without putting it in.
            Fetch::Agreed { version } => (
                format!("ready {version}"),
                (
                    tf(
                        "settings.updates.ready_agreed_notice",
                        "Update ready: SoftPresenter {version}. It goes in when you quit, as you chose. To change that, see Settings \u{203a} About.",
                        &[("version", version)],
                    ),
                    false,
                ),
            ),
            Fetch::Ready { version } => (
                format!("ready {version}"),
                (tf("settings.updates.ready_notice", "Version {version} is ready.", &[("version", version)]), false),
            ),
            Fetch::Failed { version, why, .. } if why.refused() => {
                let view = fetch_view(&fetch, Build::default());
                (format!("refused {version} {why:?}"), (format!("{} {}", view.sentence, view.under), true))
            }
            _ => return None,
        };
        self.first_time(once).then_some(notice)
    }
}

static CHECKS: Checks = Checks::new();

/// Tells the window that what the row shows changed (set by the app once it runs).
static WAKER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Sets the hook that makes checks instead of asking GitHub (a development build's updater). The
/// first one set stays.
#[allow(dead_code)] // Set by a development build's updater only.
pub fn set_hook(hook: Hook) {
    let _ = CHECKS.hook.set(hook);
}

/// An updater that fetches versions answers the row's own keys: it sets what Update and Restart
/// does (`install`: asked on the window's thread, it must not block; never from the key's press,
/// only from the window's loop, in a pass that has just found nothing on the screens and kept
/// that for [`on_screen_now`]), and by setting it promises to look
/// at [`cancel_asked`] between the pieces of a download. Without this the row shows neither
/// Cancel nor Update and Restart. The first set stays. The second, whether to wait, is no longer
/// asked: what is on screen is the window's one answer for every updater ([`on_screen_now`]),
/// not each one's own.
pub fn set_install(install: fn(), _waits: fn() -> bool) {
    let _ = CHECKS.install.set(install);
}

/// An updater says where it has got to with a newer version: so much of so much, ready, or
/// failed and why. From any thread, at any time, as often as it likes: the window is woken only
/// when what the row shows changes (a whole percent, a whole megabyte, another state), and the
/// notices say once when a version is ready.
pub fn report(fetch: Fetch) {
    if CHECKS.report(Some(fetch))
        && let Some(wake) = WAKER.get()
    {
        wake();
    }
}

/// Wakes the window, from any thread: something it shows about updates or copies changed.
pub(crate) fn wake() {
    if let Some(wake) = WAKER.get() {
        wake();
    }
}

/// Whether the row's Cancel was pressed while a version comes down. The updater looks between
/// the pieces of its download; once it is so, it stops, deletes what came down and reports
/// [`Fetch::Cancelled`] (which lets the asking go, as any report but a download's does).
pub fn cancel_asked() -> bool {
    CHECKS.cancel.load(Relaxed)
}

/// An updater has nothing in hand any more (what it fetched went in, or was dropped): the row
/// goes back to what the last check found.
#[allow(dead_code)] // Called by a development build's updater only.
pub fn forget() {
    if CHECKS.report(None)
        && let Some(wake) = WAKER.get()
    {
        wake();
    }
}

/// Whether an updater that fetches versions answers the checks here (a development build's),
/// rather than GitHub's releases: the states the row can reach differ.
fn updater_set() -> bool {
    CHECKS.hook.get().is_some() || staged().is_some_and(|staged| staged.status.fetch.is_some() && !staged.asks)
}

/// What is on the screens, as the window's loop last looked: kept for every reader on any
/// thread.
struct Seen(AtomicU16);

impl Seen {
    const fn new() -> Seen {
        Seen(AtomicU16::new(0))
    }

    fn get(&self) -> crate::on_screen::OnScreen {
        crate::on_screen::OnScreen::from_bits(self.0.load(Relaxed))
    }

    /// Keeps what is on screen `now`: true when that differs from what was kept.
    fn keep(&self, now: crate::on_screen::OnScreen) -> bool {
        self.0.swap(now.bits(), Relaxed) != now.bits()
    }
}

static ON_SCREEN: Seen = Seen::new();

/// What is on the screens, by kind, as the window's loop last looked (each time it comes round,
/// and as a quit begins): the one answer every updater reads, the public one and a development
/// build's alike. Empty when nothing is.
pub fn on_screen_now() -> crate::on_screen::OnScreen {
    ON_SCREEN.get()
}

/// Whether anything is on the screens, as the window last looked.
fn on_screen() -> bool {
    !on_screen_now().is_empty()
}

/// A state of the row a testing aid shows: where the checks stand, what is on screen, whether
/// the row asks, and what kind of build it is shown for.
struct Staged {
    status: Status,
    up: crate::on_screen::OnScreen,
    asking: bool,
    asks: bool,
    cant: Option<install::Cant>,
    copying: Copying,
    went_back: bool,
}

/// What a testing aid's state shows on screen: a song and a picture.
fn made_up_screens() -> crate::on_screen::OnScreen {
    use crate::on_screen::{OnScreen, Up};
    OnScreen::NOTHING.with(Up::Song).with(Up::Picture)
}

/// Testing aid: SOFTPRESENTER_UPDATES_SHOW=<state> shows the Updates row in that state, in a test
/// copy (one with `SOFTPRESENTER_DATA`) only, for pictures of states no check on this computer
/// reaches: `never`, `checking`, `newest`, `found`, `check-failed`, `check-blocked`; a newer
/// version offered as its page to a copy that can't update itself: `found-move` (a Mac copy
/// in Downloads), `found-admin`, `found-package`, `found-package-off` (its updates turned off),
/// `found-source`; the public updater's
/// `public-downloading`, `public-ready`, `public-agreed`, `public-agreed-live` (a song and a
/// picture on screen), `public-agreed-ask` (and Update and Restart pressed: the row asks),
/// `public-refused`, `public-older`, `public-copying` (the songs and settings being copied first),
/// `public-not-copied` (they couldn't be), `public-went-back` (the person went back from it); and a development build's updater's `downloading`,
/// `ready`, `ready-live`, `ready-ask`, `failed`, `blocked`, `refused`, `cancelled`. Nothing is
/// asked of the network for it; Cancel, Update and Restart, Clear and Restart, Update When I
/// Quit and Don't Update do nothing.
fn staged() -> Option<&'static Staged> {
    static STAGED: OnceLock<Option<Staged>> = OnceLock::new();
    STAGED.get_or_init(|| stage(&crate::testing_aids::var("SOFTPRESENTER_UPDATES_SHOW")?)).as_ref()
}

/// The row's state a testing aid's word names.
fn stage(word: &str) -> Option<Staged> {
    use install::Cant;
    if let Some(cant) = match word {
        "found-move" => Some(Cant::Downloads),
        "found-admin" => Some(Cant::NotWritable),
        "found-package" => Some(Cant::SystemPackage),
        "found-package-off" => Some(Cant::PackageOff),
        "found-source" => Some(Cant::SourceBuild),
        _ => None,
    } {
        let mut staged = stage("found")?;
        staged.cant = Some(cant);
        return Some(staged);
    }
    if let Some(word) = word.strip_prefix("public-") {
        let mut staged = stage(match word {
            "downloading" | "ready" | "refused" | "cancelled" => word,
            "copying" | "not-copied" | "went-back" => "ready",
            "agreed" | "agreed-live" | "agreed-ask" => "ready",
            "older" => "refused",
            _ => return None,
        })?;
        match word {
            "agreed" | "agreed-live" | "agreed-ask" => {
                staged.status.fetch = Some(Fetch::Agreed { version: "0.9.1".to_owned() });
                if word != "agreed" {
                    staged.up = made_up_screens();
                }
                staged.asking = word == "agreed-ask";
            }
            "copying" => staged.copying = Copying::Now,
            "not-copied" => staged.copying = Copying::Failed(crate::safety_copy::Problem::Full),
            "went-back" => staged.went_back = true,
            "older" => {
                staged.status.fetch =
                    Some(Fetch::Failed { version: "0.9.1".to_owned(), why: Trouble::NotNewer, retries: false });
            }
            _ => {}
        }
        staged.asks = true;
        return Some(staged);
    }
    // 2:07 in the afternoon of the day this was written, wherever the computer is.
    let at = jiff::civil::date(2026, 11, 28)
        .at(14, 7, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .map_or(0, |time| time.timestamp().as_second());
    let newer = "0.9.1".to_owned();
    let found = |found: Found| Status { last: Some((found, at)), ..Status::default() };
    let fetch = |fetch: Fetch| Status { fetch: Some(fetch), ..Status::default() };
    let failed = |why: Trouble| fetch(Fetch::Failed { version: newer.clone(), why, retries: false });
    let status = match word {
        "never" => Status::default(),
        "checking" => Status { checking: true, ..Status::default() },
        "newest" => found(Found::Newest),
        "found" => found(Found::Newer { version: newer.clone(), page: format!("{PAGES}tag/v{newer}") }),
        "check-failed" => found(Found::Unreached(Trouble::NoNetwork)),
        "check-blocked" => found(Found::Unreached(Trouble::Blocked)),
        "downloading" => fetch(Fetch::Downloading { version: newer.clone(), done: 22_680_000, total: 54_000_000 }),
        "ready" | "ready-live" | "ready-ask" => fetch(Fetch::Ready { version: newer.clone() }),
        "cancelled" => fetch(Fetch::Cancelled { version: newer.clone() }),
        "failed" => failed(Trouble::NoNetwork),
        "blocked" => failed(Trouble::Blocked),
        "refused" => failed(Trouble::NotSigned),
        _ => return None,
    };
    let up = if matches!(word, "ready-live" | "ready-ask") { made_up_screens() } else { Default::default() };
    Some(Staged {
        status,
        up,
        asking: word == "ready-ask",
        asks: false,
        cant: None,
        copying: Copying::No,
        went_back: false,
    })
}

/// Where Check for Updates stands now. Never waits on a check.
pub fn status() -> Status {
    match staged() {
        Some(staged) => staged.status.clone(),
        None => CHECKS.status(),
    }
}

/// What the notices are to be told now about a version an updater fetched, once each.
pub fn take_notice() -> Option<Notice> {
    CHECKS.take_notice()
}

/// Starts a check on a thread of its own (`auto`: by itself), unless one is running; `done` is
/// called on that thread once it has found something ([`status`] then has it). The public
/// updater then fetches a newer version on the same thread ([`fetch`]). Returns whether this
/// call started one (false: it joins the one running, whose `done` says when it is over).
pub fn start(auto: bool, done: impl FnOnce() + Send + 'static) -> bool {
    if !CHECKS.begin(auto) {
        return false;
    }
    let spawned = std::thread::Builder::new().name("check for updates".to_owned()).spawn(move || {
        let (found, newer) = CHECKS.run(ask_github);
        // The manifest is fetched and checked before the answer is given, so the notices say
        // either that a version is coming down or where its page is, not both.
        let fetching = newer.is_some_and(|newer| fetch::begin(&newer));
        CHECKS.finish(found, crate::when::unix_now());
        done();
        if fetching {
            fetch::run();
        }
    });
    if let Err(error) = spawned {
        CHECKS.finish(
            Found::Failed(tf(
                "settings.updates.no_thread",
                "it could not be started ({error})",
                &[("error", &error.to_string())],
            )),
            crate::when::unix_now(),
        );
    }
    true
}

// ---------------------------------------------------------------------------------------------
// The Updates row of Settings › About

/// The row's sizes: its words' lines, the key, the gap under it and the line under the key, the
/// bar along the foot of the words (and how far under them), and the room above and below.
const LABEL_LINE: f32 = 18.0;
const SENTENCE_LINE: f32 = 19.0;
const UNDER_LINE: f32 = 18.0;
const KEY_HIGH: f32 = 30.0;
const UNDER_KEY_GAP: f32 = 3.0;
const UNDER_KEY_LINE: f32 = 16.0;
const BAR_HIGH: f32 = 4.0;
const BAR_UNDER_WORDS: f32 = 4.0;
const ROOM: f32 = 12.0;

/// A version's name as long as this project's are likely to get (three numbers of two digits, and
/// a pre-release word with a number of three), which the row keeps room for before a check: a
/// newer version's name isn't known until it turns up, and the row must not grow then. A name
/// longer than this (than the build's own, when that is longer) may still make the row taller.
const LONG_VERSION: &str = "10.10.10-beta.100";

/// Every state the row can be in for this build, to size it by: a build from the public source
/// checks, finds and fails; one whose updater fetches (a development build's, or the public
/// one) also downloads, has one ready (and agreed to) and fails to fetch. With the version in
/// hand, this one's and [`LONG_VERSION`] in their sentences.
fn reachable(now: &Status, build: Build, own: &str) -> Vec<Status> {
    let in_hand = now
        .fetch
        .as_ref()
        .map(|fetch| match fetch {
            Fetch::Downloading { version, .. }
            | Fetch::Ready { version }
            | Fetch::Agreed { version }
            | Fetch::Failed { version, .. }
            | Fetch::Cancelled { version } => version.clone(),
        })
        .or_else(|| now.last.as_ref().and_then(|(found, _)| found.newer().map(str::to_owned)));
    // Sized for this build's own version in every state, for a long name a newer version may
    // have, and for the one in hand as well when there is one: with only the one in hand, a row
    // whose sentences wrap for this version's length would change height the moment a
    // shorter-named version turned up (a development build, "0.9.0-dev.30", finding "0.9.1"),
    // and with only this one's, the moment a longer-named one did (0.9.0 finding 0.10.0-dev.12).
    let mut versions = vec![own.to_owned()];
    for other in [Some(LONG_VERSION.to_owned()), in_hand].into_iter().flatten() {
        if !versions.contains(&other) {
            versions.push(other);
        }
    }
    let found = |found: Found| Status { last: Some((found, 0)), ..Status::default() };
    let mut all = vec![
        Status::default(),
        Status { checking: true, ..Status::default() },
        found(Found::Newest),
        found(Found::Unreached(Trouble::Blocked)),
        found(Found::Unreached(Trouble::Timeout)),
    ];
    for version in versions {
        let fetch = |fetch: Fetch| Status { fetch: Some(fetch), ..Status::default() };
        if build.fetches || build.asks {
            all.push(fetch(Fetch::Downloading { version: version.clone(), done: 999_000_000, total: 999_000_000 }));
            all.push(fetch(Fetch::Ready { version: version.clone() }));
            all.push(fetch(Fetch::Cancelled { version: version.clone() }));
            for why in [Trouble::NoNetwork, Trouble::Blocked, Trouble::NotSigned, Trouble::NotNewer, Trouble::Timeout] {
                all.push(fetch(Fetch::Failed { version: version.clone(), why, retries: true }));
            }
        }
        if build.fetches {
            all.push(found(Found::DevFetching { version: version.clone() }));
        } else {
            if build.asks {
                all.push(fetch(Fetch::Agreed { version: version.clone() }));
            }
            all.push(found(Found::Newer { version, page: String::new() }));
        }
    }
    all
}

/// Settings › About's Updates row: one height and one key width in every state, so nothing on
/// the page moves as a check and a download go on. Its name, then the sentence and the line
/// under it (as tall as the tallest of the states this build can reach, laid out at the row's
/// width), with a thin bar along their foot while a version comes down, in the room under
/// them; at the right the key (as wide as its longest wording, amber when it brings a newer
/// version in) and a quiet key under it. Update and Restart is never greyed for what is on
/// screen: the line under the sentence says what is, and pressing it then asks, in the row
/// itself (Clear and Restart, which does the window's Clear All and then restarts once the
/// screens are clear; or Cancel), until it is answered, the screens clear or [`ASK_FOR`] has
/// gone by. The same check as the Mac's app menu item, which opens this page; on Windows and
/// Linux, which have no menu bar, this is its place.
pub fn row(ui: &mut egui::Ui, state: &mut crate::home::HomeState) {
    draw_row(ui, state, &status(), Build::now());
}

/// The row for where the checks stand (`now`) in a build like `build`; where it was drawn.
fn draw_row(ui: &mut egui::Ui, state: &mut crate::home::HomeState, now: &Status, build: Build) -> egui::Rect {
    draw_row_of(ui, state, now, build, VERSION)
}

/// As [`draw_row`], in a build whose own version is `own` (the row is sized for it).
fn draw_row_of(
    ui: &mut egui::Ui,
    state: &mut crate::home::HomeState,
    now: &Status,
    build: Build,
    own: &str,
) -> egui::Rect {
    use crate::home::settings::parts;
    use crate::on_screen::OnScreen;
    use crate::studio::{BUTTON, Flat, LINE, TEXT, TEXT_DIM, TEXT_FAINT, flat_button, semibold, widest};
    use egui::{FontId, Rect, Sense, Stroke, pos2, vec2};
    let form = state.clock.known().clone();
    // The question lasts until it is answered, the screens clear, or a while untouched.
    let asked_at = state.updates_asked.filter(|at| !build.up.is_empty() && at.elapsed() < ASK_FOR);
    state.updates_asked = asked_at;
    if let Some(at) = asked_at {
        ui.ctx().request_repaint_after(ASK_FOR.saturating_sub(at.elapsed()));
    }
    let build = Build { asking: build.asking || asked_at.is_some(), ..build };
    let shown = view(now, &form, build);
    // Every state, with nothing on screen, with something (said in a few words: the longest
    // saying is measured on its own, below) and asking.
    let reached = reachable(now, build, own);
    let some = OnScreen::NOTHING.with(crate::on_screen::Up::Picture);
    // While the copy is made, and when it couldn't be, for the reason said now (the longest else).
    let why = match build.copying {
        Copying::Failed(why) => why,
        _ => crate::safety_copy::Problem::Other,
    };
    let copying = [Copying::Now, Copying::Failed(why)]
        .map(|copying| Build { up: OnScreen::NOTHING, asking: false, copying, ..build })
        .into_iter()
        .filter(|_| build.asks);
    let build = Build { copying: Copying::No, ..build };
    let all: Vec<View> = [
        Build { up: OnScreen::NOTHING, asking: false, ..build },
        Build { up: some, asking: false, ..build },
        Build { up: some, asking: true, ..build },
    ]
    .into_iter()
    .chain(copying)
    .flat_map(|build| reached.iter().map(|status| view(status, &form, build)).collect::<Vec<_>>())
    .collect();
    // The sentences said with something on screen, which any saying of it may be under.
    let with_up: Vec<&str> =
        all.iter().filter(|view| view.under == some.words()).map(|view| view.sentence.as_str()).collect();
    let key_font = FontId::proportional(12.5);
    let mut wordings: Vec<&str> = all.iter().filter_map(|view| view.key.as_ref().map(|key| key.words)).collect();
    wordings.extend(shown.key.as_ref().map(|key| key.words));
    let key_wide = widest(ui, &wordings, &key_font) + 26.0;
    let width = ui.available_width();
    let room = (width - key_wide - 16.0).max(80.0);
    let sentence =
        |ui: &egui::Ui, words: &str| parts::lines(ui, words, FontId::proportional(13.0), TEXT_DIM, room, SENTENCE_LINE);
    let under =
        |ui: &egui::Ui, words: &str| parts::lines(ui, words, FontId::proportional(12.5), TEXT_FAINT, room, UNDER_LINE);
    // As tall as the tallest state's words, the line under kept even when it is empty; with
    // something on screen, the tallest of those sentences over the longest saying of it.
    let high = |ui: &egui::Ui, words: &str| sentence(ui, words).size().y.max(SENTENCE_LINE);
    let low = |ui: &egui::Ui, words: &str| under(ui, words).size().y.max(UNDER_LINE);
    let up_high = if with_up.is_empty() {
        0.0
    } else {
        with_up.iter().map(|words| high(ui, words)).fold(0.0, f32::max)
            + 1.0
            + OnScreen::every_wording().iter().map(|up| low(ui, &up.words())).fold(0.0, f32::max)
    };
    let words_high = all
        .iter()
        .chain(std::iter::once(&shown))
        .map(|view| high(ui, &view.sentence) + 1.0 + low(ui, &view.under))
        .fold(up_high, f32::max);
    let text_high = LABEL_LINE + words_high;
    let control_high = KEY_HIGH + UNDER_KEY_GAP + UNDER_KEY_LINE;
    let inner = text_high.max(control_high);
    let (place, _) = ui.allocate_exact_size(vec2(width, inner + 2.0 * ROOM), Sense::hover());
    let painter = ui.painter();
    painter.hline(place.x_range(), place.min.y + 0.5, Stroke::new(1.0, LINE));
    let top = place.min.y + ROOM + (inner - text_high) / 2.0;
    let label = parts::lines(ui, t("settings.updates.label", "Updates"), semibold(13.0), TEXT, room, LABEL_LINE);
    painter.galley(pos2(place.min.x, top), label, TEXT);
    let line = sentence(ui, &shown.sentence);
    let line_high = line.size().y.max(SENTENCE_LINE);
    painter.galley(pos2(place.min.x, top + LABEL_LINE), line, TEXT_DIM);
    painter.galley(pos2(place.min.x, top + LABEL_LINE + line_high + 1.0), under(ui, &shown.under), TEXT_FAINT);
    // The key, the bar in its place, and the line under it.
    let key_at = pos2(place.max.x - key_wide, place.min.y + ROOM + (inner - control_high) / 2.0);
    let key_place = Rect::from_min_size(key_at, vec2(key_wide, KEY_HIGH));
    state.updates_key = Some(key_place);
    if let Some(filled) = shown.bar {
        let at = pos2(place.min.x, top + text_high + BAR_UNDER_WORDS);
        let bar = Rect::from_min_size(at, vec2(room, BAR_HIGH));
        painter.rect_filled(bar, BAR_HIGH / 2.0, BUTTON);
        let done = Rect::from_min_size(bar.min, vec2(room * filled.clamp(0.0, 1.0), BAR_HIGH));
        painter.rect_filled(done, BAR_HIGH / 2.0, TEXT);
        state.updates_bar = Some(bar);
    } else {
        state.updates_bar = None;
    }
    // Each key takes a press only on its own ([`crate::studio::press_taken`]): Update and
    // Restart's second click never answers the question its first one asked, nor Cancel's
    // presses Don't Update.
    let mut pressed = None;
    if let Some(quiet) = shown.quiet.as_ref() {
        let under =
            Rect::from_min_size(pos2(key_place.min.x, key_place.max.y + UNDER_KEY_GAP), vec2(key_wide, UNDER_KEY_LINE));
        let id = ui.scope_id().with("updates quiet key");
        let clicked = parts::key(ui, under, id, quiet.words, quiet.enabled).hint(hint_of(&quiet.act)).clicked();
        if crate::studio::press_taken(ui, id, (quiet.words, &quiet.act), clicked) {
            pressed = Some(quiet.act.clone());
        }
    }
    if let Some(key) = shown.key {
        let look = if key.amber { Flat::Amber } else { Flat::Plain };
        let id = ui.scope_id().with("updates key");
        let clicked =
            flat_button(ui, key_place, id, key.words, key_font, look, key.enabled).hint(hint_of(&key.act)).clicked();
        if crate::studio::press_taken(ui, id, (key.words, &key.act), clicked) {
            pressed = Some(key.act);
        }
    }
    let Some(act) = pressed else { return place };
    // A state a testing aid shows does nothing.
    let staged = staged().is_some();
    match act {
        Act::Check => state.menu_asked = Some(crate::menubar::Action::CheckForUpdates),
        Act::Agree | Act::Disagree | Act::ClearAndInstall | Act::InstallAnyway if staged => {}
        Act::Agree => fetch::agree(true),
        Act::Disagree => fetch::agree(false),
        Act::Open(page) => {
            if let Err(e) = crate::canva::open_page(&page) {
                state.notices.trouble(tf(
                    "settings.about.not_opened",
                    "Could not open the web page: {error}",
                    &[("error", &e.to_string())],
                ));
            }
        }
        // With something on screen, it asks first; with nothing, the window's loop puts the
        // version in at its next pass, if the screens are still clear then ([`restart_now`]).
        Act::InstallAnyway => {
            crate::safety_copy::app::go_without();
            if build.up.is_empty() {
                state.restart_asked = Some(Restart::Pressed);
            } else {
                state.updates_asked = Some(Instant::now());
            }
        }
        Act::Install if !build.up.is_empty() => state.updates_asked = Some(Instant::now()),
        Act::Install => state.restart_asked = Some(Restart::Pressed),
        // The yes: the window's own Clear All, and the restart once it is done.
        Act::ClearAndInstall => {
            state.updates_asked = None;
            state.clear_all_asked = true;
            state.restart_asked = Some(Restart::Cleared);
        }
        Act::KeepScreens => state.updates_asked = None,
        Act::Cancel => CHECKS.ask_cancel(),
    }
    ui.ctx().request_repaint();
    place
}

/// Each pass of the window's loop, with what is on the screens just then (`up`): the row's
/// question lasts [`ASK_FOR`], and never past the screens clearing (Settings open or not, so a
/// Settings opened again never shows an old one); and a restart the row's keys asked for
/// ([`Restart`]) is made now, by `install` (the updater's), only with nothing on screen, once
/// any Clear All asked for with it is done. Something put on screen after Update and Restart
/// was pressed makes the row ask; after Clear and Restart's Clear All, nothing restarts, and
/// the operator is told. Nothing waits to restart later. The restart made, if any.
fn restart_now(
    state: &mut crate::home::HomeState,
    up: crate::on_screen::OnScreen,
    install: Option<Install>,
) -> Option<Restart> {
    state.updates_asked = state.updates_asked.filter(|at| !up.is_empty() && at.elapsed() < ASK_FOR);
    if state.clear_all_asked {
        return None;
    }
    let restart = state.restart_asked.take()?;
    if up.is_empty() {
        if let Some(install) = install {
            crate::applog::event("update", "Update and Restart: the screens are clear, so the version goes in");
            install();
        }
        return Some(restart);
    }
    match restart {
        Restart::Pressed => state.updates_asked = Some(Instant::now()),
        Restart::Cleared => {
            crate::applog::event("update", "Clear and Restart: something went on screen again, so nothing restarted");
            state.notices.trouble(t(
                "settings.updates.clear_first",
                "Clear the screens first, then press Update and Restart again.",
            ));
        }
    }
    None
}

/// Keeps what is on the screens for every reader (`seen`); when it changed, `redraw` draws the
/// windows that say it again.
fn keep_on_screen(seen: &Seen, up: crate::on_screen::OnScreen, redraw: impl FnOnce()) {
    if seen.keep(up) {
        redraw();
    }
}

/// What the notices say when the screens were cleared for Clear and Restart and the version
/// didn't go in all the same.
fn not_started_cleared() -> &'static str {
    t("settings.updates.not_started_cleared", "The screens were cleared, but the update couldn\u{2019}t be started.")
}

/// What a key of the row does, in Quick Help.
fn hint_of(act: &Act) -> &'static str {
    match act {
        Act::Check => t("quickhelp.about.check", "Look for a newer SoftPresenter now."),
        Act::Open(_) => t("quickhelp.about.open", "Open the newer version\u{2019}s page, where it is downloaded from."),
        Act::Install => t("quickhelp.about.install", "Put the new version in and start SoftPresenter again."),
        Act::ClearAndInstall => t(
            "quickhelp.about.clear_install",
            "Clear the screens, then put the new version in and start SoftPresenter again.",
        ),
        Act::KeepScreens => t("quickhelp.about.keep_screens", "Leave the screens as they are. Nothing restarts."),
        Act::Cancel => t("quickhelp.about.cancel", "Stop the download and delete what came down."),
        Act::Agree => {
            t("quickhelp.about.agree", "Put the new version in when SoftPresenter quits. Nothing changes until then.")
        }
        Act::InstallAnyway => t(
            "quickhelp.about.install_anyway",
            "Put the new version in without a copy of your songs and settings to go back to.",
        ),
        Act::Disagree => t("quickhelp.about.disagree", "Keep this version: the new one doesn\u{2019}t go in at quit."),
    }
}

impl crate::App {
    /// Check for Updates, from the menu, Settings › About or `sp update check` (`job`): starts a
    /// check, or joins the one running. Its answer comes as `AppEvent::UpdateChecked`.
    pub(crate) fn check_for_updates(&mut self, job: Option<u64>) {
        if let Some(job) = job {
            self.update_jobs.push(job);
        }
        self.start_update_check(false);
    }

    /// Starts a check (`auto`: the daily one, by itself), or joins the one running.
    fn start_update_check(&mut self, auto: bool) {
        let waker = self.waker.clone();
        start(auto, move || {
            if let Some(waker) = waker {
                let _ = waker.send_event(crate::AppEvent::UpdateChecked);
            }
        });
        self.redraw_for_updates();
    }

    /// A check has its answer: said in the notices (trouble when it couldn't be made), given to
    /// the `sp update check`s waiting for it, and shown in Settings › About. A check made by
    /// itself says only that a newer version is out, once for each version, and nothing when
    /// the public updater fetches it (that it is ready is said then).
    pub(crate) fn finish_update_check(&mut self) {
        let now = status();
        let Some((found, _)) = now.last else { return };
        daily::checked(crate::when::unix_now(), !found.trouble());
        let reply = found.reply();
        for job in std::mem::take(&mut self.update_jobs) {
            if let Some((_, kept)) = self.jobs.iter_mut().find(|(have, _)| *have == job) {
                *kept = Some(if found.trouble() { Err(reply.clone()) } else { Ok(reply.clone()) });
            }
        }
        // The answer goes in the notices, as every check's does; but not an updater's answer
        // about a version it reports on ([`report`]), which is said once when it is ready.
        let reported = now.fetch.is_some() && found.newer().is_some();
        let quiet = now.auto
            && match &found {
                Found::Newer { version, .. } => !CHECKS.first_time(format!("out {version}")),
                _ => true,
            };
        if let Some(running) = self.running.as_mut().filter(|_| !reported && !quiet) {
            if found.trouble() {
                running.home_state.notices.trouble(found.notice());
            } else if found.page().is_some() {
                // A newer version is out: the Notices key's blue lamp.
                running.home_state.notices.update(found.notice());
            } else {
                running.home_state.notices.info(found.notice());
            }
        }
        self.update_stepped();
    }

    /// Lets an updater's reports ([`report`]) wake the window, from whatever thread they come.
    pub(crate) fn wake_for_updates(&self) {
        let Some(waker) = self.waker.clone() else { return };
        let waker = Mutex::new(waker);
        let _ = WAKER.set(Box::new(move || {
            if let Ok(waker) = waker.lock() {
                let _ = waker.send_event(crate::AppEvent::UpdateStepped);
            }
        }));
    }

    /// What the Updates row shows changed (an updater got further with a newer version): the
    /// windows are drawn again, Settings open or not, and the notices say once when a version
    /// is ready or was refused.
    pub(crate) fn update_stepped(&mut self) {
        if let Some((words, trouble)) = take_notice()
            && let Some(running) = self.running.as_mut()
        {
            if trouble {
                running.home_state.notices.trouble(words);
            } else if matches!(status().fetch, Some(Fetch::Ready { .. })) {
                // A version is ready to go in: the Notices key's blue lamp.
                running.home_state.notices.update(words);
            } else {
                running.home_state.notices.info(words);
            }
        }
        self.redraw_for_updates();
    }

    /// At the start: the public updater answers the row's keys, and the notices are to say how
    /// the last update went (once the window is open: [`App::updates_tick`]).
    pub(crate) fn start_updates(&mut self) {
        if !fetch::on() {
            return;
        }
        set_install(fetch::ask_restart, on_screen);
        if let Some(outcome) = fetch::start_up() {
            crate::applog::event(
                "update",
                &format!(
                    "the update from {} to {} {}",
                    outcome.from,
                    outcome.to,
                    if outcome.ok { "went in".to_owned() } else { format!("did not go in: {}", outcome.why) }
                ),
            );
            self.update_outcome = Some(outcome);
        }
    }

    /// Whether anything is on the screens ([`crate::on_screen`]: a slide, media, an announcement,
    /// a prop, a message, the stage message, a web page). Nothing that restarts SoftPresenter
    /// happens then, and the daily check waits.
    pub(crate) fn screens_in_use(&self) -> bool {
        !self.on_screen().is_empty()
    }

    /// As the quit begins, before anything is let go: what is on the screens then, which keeps
    /// a newer version from going in at this quit (`install_update_at_quit`). Never later in
    /// the quit, which takes the screens' pages down.
    pub(crate) fn updates_at_quit_begin(&self) {
        ON_SCREEN.keep(self.on_screen());
    }

    /// Each time the window's loop comes round: what is on the screens is kept for every
    /// updater ([`on_screen_now`]), and the windows that say it are drawn again when it
    /// changes; a version goes in when Update and Restart (or Clear and Restart, its Clear All
    /// done) was pressed, if the screens are clear; and the daily check begins when it is due.
    /// The notices say how the last update went, once the window is open.
    pub(crate) fn updates_tick(&mut self, el: &dyn crate::host::Host) {
        let up = self.on_screen();
        keep_on_screen(&ON_SCREEN, up, || self.redraw_for_updates());
        let live = !up.is_empty();
        // Update and Restart, or Clear and Restart with its Clear All done: the version goes in
        // now if the screens are clear (the public updater's below, in this same pass).
        // (A state a testing aid shows goes by its own made-up screens too, as the row does.)
        let row_up = staged().map_or(up, |staged| crate::on_screen::OnScreen::from_bits(up.bits() | staged.up.bits()));
        let updater = CHECKS.install.get().copied();
        let restart = self.running.as_mut().and_then(|running| restart_now(&mut running.home_state, row_up, updater));
        let cleared = restart == Some(Restart::Cleared);
        if self.running.is_some()
            && let Some(outcome) = self.update_outcome.take()
            && let Some(running) = self.running.as_mut()
        {
            let back = Version::parse(&outcome.to) < Version::parse(&outcome.from);
            if back {
                let version = [("version", outcome.to.as_str())];
                if outcome.ok && outcome.to == VERSION {
                    running.home_state.notices.info(tf(
                        "settings.updates.is_back",
                        "SoftPresenter is back at version {version}.",
                        &version,
                    ));
                } else {
                    running.home_state.notices.trouble(tf(
                        "settings.updates.not_back",
                        "SoftPresenter couldn\u{2019}t go back to version {version}. The program wasn\u{2019}t changed.",
                        &version,
                    ));
                }
            } else if outcome.ok && outcome.to == VERSION {
                running.home_state.notices.info(tf(
                    "settings.updates.went_in",
                    "SoftPresenter was updated to {version}.",
                    &[("version", VERSION)],
                ));
            } else {
                running.home_state.notices.trouble(tf(
                    "settings.updates.not_in",
                    "The update to {version} didn\u{2019}t go in. Nothing was changed.",
                    &[("version", &outcome.to)],
                ));
            }
        }
        // The public updater's restart; after Clear and Restart, never a silent one: the screens
        // were cleared for it, so the notices say when it doesn't come.
        let asked = fetch::take_restart();
        if asked || (cleared && fetch::on()) {
            let started = if !asked {
                Ok(false)
            } else if !live && self.safety_copy_first() {
                // The songs and settings are copied first (`safety_copy::app`), and this is
                // asked again once they are.
                return;
            } else if live {
                Err(t("settings.updates.clear_first", "Clear the screens first, then press Update and Restart again.")
                    .to_owned())
            } else {
                fetch::start_install(install::Then::StartAgain, true).map_err(|why| {
                    crate::applog::problem("update", &format!("the update could not be started: {why}"));
                    t("settings.updates.not_started", "The update couldn\u{2019}t be started. Nothing was changed.")
                        .to_owned()
                })
            };
            let words = match started {
                Ok(true) => {
                    self.quit(el);
                    None
                }
                Ok(false) if cleared => Some(not_started_cleared().to_owned()),
                Ok(false) => None,
                Err(_) if cleared => Some(not_started_cleared().to_owned()),
                Err(words) => Some(words),
            };
            if let Some(words) = words
                && let Some(running) = self.running.as_mut()
            {
                running.home_state.notices.trouble(words);
            }
        }
        self.safety_tick(el, live);
        let daily_on = self.running.as_ref().is_some_and(|running| running.home_state.updates_daily);
        if daily_on && self.checks_by_itself() && daily::tick(crate::when::unix_now(), live) {
            crate::applog::event("update", "checking for a newer version by itself (once a day)");
            self.start_update_check(true);
        }
    }

    /// Whether this copy makes the daily check: a build from the public source, not a test,
    /// quiet or picture-taking copy (unless its list of releases is a server on this computer).
    fn checks_by_itself(&self) -> bool {
        DEV_VERSION.is_none()
            && !updater_set()
            && staged().is_none()
            && (local_releases().is_some() || !(crate::testing_aids::test_copy() || self.quiet()))
    }

    /// The app's own Quit is ending it: a version the operator said yes to is put in once it
    /// has gone (never when the system ends the app, at a log-off or a shut-down: the next run
    /// has the yes, see `fetch`). In a restart asked for something else (the camera's permission,
    /// `Safety::open_again`) its helper starts SoftPresenter again; when no version goes in, this
    /// copy does.
    pub(crate) fn install_update_at_quit(&mut self) {
        let goes_in = self.update_goes_in_at_quit();
        if self.safety.open_again && !goes_in {
            self.moved_to =
                crate::move_app::running_app().map(|app| crate::move_app::Moved { app, eject: None, trash: None });
        }
    }

    fn update_goes_in_at_quit(&self) -> bool {
        // Not after a quit made with something on the screens (a restart in the middle of a
        // service, say): the version waits for a quit with the screens clear.
        if on_screen() {
            if let Some(version) = fetch::agreed() {
                crate::applog::event(
                    "update",
                    &format!("{version} didn't go in: something was on the screens as the app quit"),
                );
            }
            return false;
        }
        // Not without the copy of the songs and settings.
        let copied = self.safety.may_install_at_quit();
        let then = if self.safety.open_again { install::Then::StartAgain } else { install::Then::Nothing };
        match fetch::start_install(then, copied) {
            Ok(true) => return true,
            // Said yes to in an earlier run, and not fetched and checked in this one; or not copied
            // for.
            Ok(false) => {
                if let Some(version) = fetch::yes_waiting().filter(|_| DEV_VERSION.is_none()) {
                    let why = if copied {
                        "isn't ready as the app quits"
                    } else {
                        "doesn't go in at this quit, with no copy made for it"
                    };
                    crate::applog::event("update", &format!("{version} {why}: its yes is kept"));
                }
            }
            Err(why) => {
                crate::applog::problem("update", &format!("the update could not be started at quit: {why}"));
            }
        }
        false
    }

    /// The main window and Settings drawn again, for the key and the line that follow a check.
    fn redraw_for_updates(&self) {
        if let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
    }

    /// `update [status]`: what the last check found and when; `update check`: checks now (or
    /// joins the check running), and the command line waits for the answer; `update install`
    /// (`cli`). The row's other keys are carried out by plan and apply (`commands::updates`).
    pub(crate) fn ctl_update(&mut self, args: &[String]) -> Result<crate::control::Reply, String> {
        match args.get(1).map(|word| word.to_lowercase()).as_deref() {
            None | Some("status") if args.len() <= 2 => {
                let now = status();
                let form = self.running.as_ref().map(|r| r.home_state.clock.known().clone()).unwrap_or_default();
                // As the Updates row says it, with a newer version's page and when it was checked.
                let said = match (&now.last, now.checking || now.fetch.is_some()) {
                    (Some((found, _)), false) => found.reply(),
                    _ => view(&now, &form, Build::now()).sentence,
                };
                let when = match &now.last {
                    Some((_, time)) => tf(
                        "settings.updates.checked",
                        "Checked at {time}",
                        &[("time", &crate::notices::time_of_day(*time, &form))],
                    ),
                    None => t("settings.updates.never", "Not checked yet").to_owned(),
                };
                let said = format!("{said} {when}").trim().to_owned();
                Ok(crate::control::Reply::with(
                    said,
                    serde_json::json!({
                        "version": VERSION,
                        "checking": now.checking,
                        "checked": now.last.as_ref().map(|(_, time)| time),
                        "newer": now.last.as_ref().and_then(|(found, _)| found.newer()),
                        "page": now.last.as_ref().and_then(|(found, _)| found.page()),
                        "daily": self.running.as_ref().is_some_and(|r| r.home_state.updates_daily),
                        // What keeps Update and Restart from going straight in (it asks first).
                        "on_screen": self.on_screen().codes(),
                    }),
                ))
            }
            Some("check") if args.len() == 2 => {
                let job = self.start_job();
                self.check_for_updates(Some(job));
                Ok(crate::control::Reply::with(
                    t("settings.updates.checking", "Checking\u{2026}"),
                    serde_json::json!({ "wait": true }),
                ))
            }
            // Words no row takes (`update daily maybe`): how it is used. Were they ever a key's,
            // it is done, never dropped.
            Some("agree" | "cancel" | "daily") => {
                let planned = self.update_key_plan(&args[1..])?;
                self.update_key(planned)
            }
            Some("install") if args.len() == 2 => self.update_install(),
            Some("copies" | "put-back" | "go-back") => self.ctl_safety(&args[1..]),
            _ => Err(USAGE.to_owned()),
        }
    }
}

/// How `update` is used.
const USAGE: &str = "update [status] | update check | update install | update agree [on|off] | update cancel | update daily on|off | update copies | update put-back N --yes | update go-back --yes";

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap_or_else(|| panic!("{text} is a version"))
    }

    #[test]
    fn versions_are_ordered_as_semantic_versioning_orders_them() {
        // Development builds of one version, by their number (not their letters: dev.10 is
        // after dev.9).
        assert!(v("0.9.0-dev.15") > v("0.9.0-dev.14"));
        assert!(v("0.9.0-dev.10") > v("0.9.0-dev.9"));
        assert_eq!(v("v0.9.0-dev.14"), v("0.9.0-dev.14"));
        // Plain versions.
        assert!(v("0.9.1") > v("0.9.0"));
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        // A pre-release comes before its release, and after the version before.
        assert!(v("0.9.0") > v("0.9.0-dev.16"));
        assert!(v("0.9.1-dev.1") > v("0.9.0"));
        // More parts after fewer; a number before a word.
        assert!(v("0.9.0-dev.1.1") > v("0.9.0-dev.1"));
        assert!(v("0.9.0-rc.1") > v("0.9.0-dev.1"));
        assert!(v("0.9.0-dev") > v("0.9.0-1"));
        // Build metadata is no part of the order.
        assert_eq!(v("0.9.0+mac").cmp(&v("0.9.0")), Ordering::Equal);
    }

    #[test]
    fn only_a_pre_release_says_it_is_one() {
        for version in ["0.9.0-dev.16", "0.9.0-dev.15", "v0.9.1-dev.2", "1.0.0-beta.1", "1.0.0-rc.1", "0.9.0-dev+mac"] {
            assert!(is_pre_release(version), "{version}");
            let words = crate::i18n::with_language(crate::i18n::Language::English, || pre_release_words(version));
            let (title, _) = words.unwrap_or_else(|| panic!("{version} says nothing"));
            assert_eq!(title, format!("This is a pre-release ({version})"));
        }
        for version in ["0.9.0", "1.0.0", "1.0.0+mac", "2.3.4", "", "bibles-4", "0.9"] {
            assert!(!is_pre_release(version), "{version}");
            assert_eq!(pre_release_words(version), None, "{version}");
        }
    }

    #[test]
    fn a_tag_that_isnt_a_version_is_none() {
        for tag in
            ["bibles-4", "bibles", "", "v", "0.9", "0.9.0.1", "0.9.x", "0.9.0-", "0.9.0-dev..1", "0.9.0-dé.1", "latest"]
        {
            assert_eq!(Version::parse(tag), None, "{tag:?}");
        }
    }

    /// GitHub's list as it is now: only the Bibles' releases, newest first.
    const ONLY_BIBLES: &str = include_str!("testdata/releases-bibles.json");
    /// The same with the app's own releases among them, not in version order.
    const WITH_VERSIONS: &str = include_str!("testdata/releases-versions.json");

    #[test]
    fn the_releases_list_is_read_for_its_highest_version() {
        assert_eq!(newest_release(ONLY_BIBLES), Ok(None), "the Bibles' releases are passed over");
        assert_eq!(verdict("0.9.0", ONLY_BIBLES), Found::Newest);
        assert_eq!(verdict("0.9.0-dev.14", ONLY_BIBLES), Found::Newest);
        let newest = newest_release(WITH_VERSIONS).unwrap();
        assert_eq!(
            newest,
            Some((
                "0.9.0-dev.16".to_owned(),
                "https://github.com/esraell/SoftPresenter/releases/tag/v0.9.0-dev.16".to_owned()
            )),
            "the highest version, not the first listed, and never the draft"
        );
        assert_eq!(
            verdict("0.9.0-dev.14", WITH_VERSIONS),
            Found::Newer {
                version: "0.9.0-dev.16".to_owned(),
                page: "https://github.com/esraell/SoftPresenter/releases/tag/v0.9.0-dev.16".to_owned()
            }
        );
        assert_eq!(verdict("0.9.0-dev.16", WITH_VERSIONS), Found::Newest, "the same is not newer");
        assert_eq!(verdict("0.9.0", WITH_VERSIONS), Found::Newest, "a release is newer than its pre-releases");
        assert!(matches!(verdict("0.9.0", "{\"message\": \"Not Found\"}"), Found::Failed(_)));
        assert!(matches!(verdict("0.9.0", "<html>"), Found::Failed(_)));
    }

    #[test]
    fn a_release_is_never_offered_a_pre_release() {
        let json = r#"[{"tag_name": "v1.1.0-dev.2", "prerelease": true},
                      {"tag_name": "v1.1.0-dev.1"},
                      {"tag_name": "v1.2.0", "prerelease": true},
                      {"tag_name": "v1.0.1"},
                      {"tag_name": "v1.0.0"}]"#;
        let offered = |own| match verdict(own, json) {
            Found::Newer { version, .. } => Some(version),
            _ => None,
        };
        assert_eq!(offered("1.0.0").as_deref(), Some("1.0.1"), "neither by its version nor by GitHub's mark");
        assert_eq!(offered("1.0.1"), None, "only pre-releases are newer");
        assert_eq!(offered("1.1.0-dev.1").as_deref(), Some("1.2.0"), "a pre-release hears of them all");
        let released = r#"[{"tag_name": "v1.0.0"}, {"tag_name": "v0.9.0-dev.39", "prerelease": true}]"#;
        assert!(
            matches!(verdict("0.9.0-dev.39", released), Found::Newer { version, .. } if version == "1.0.0"),
            "a pre-release moves on to the release"
        );
    }

    #[test]
    fn a_tags_text_after_a_plus_is_never_taken_as_its_version() {
        let json = r#"[{"tag_name": "v0.9.1+<b>x</b>\"", "html_url": "https://github.com/esraell/SoftPresenter/releases/tag/v0.9.1"}]"#;
        let found = newest(json, true).unwrap().unwrap();
        assert_eq!(found.version, "0.9.1");
    }

    #[test]
    fn a_page_elsewhere_is_never_opened() {
        let json = r#"[{"tag_name": "v0.9.1", "html_url": "https://example.org/SoftPresenter/releases/tag/v0.9.1"},
                      {"tag_name": "v0.9.0", "html_url": "https://github.com/esraell/SoftPresenter/releases/tag/v0.9.0"}]"#;
        assert_eq!(
            newest_release(json),
            Ok(Some(("0.9.1".to_owned(), "https://github.com/esraell/SoftPresenter/releases/tag/v0.9.1".to_owned())))
        );
        let json =
            r#"[{"tag_name": "v1.0.0", "html_url": "https://github.com/esraell/SoftPresenter/releases/../../other"}]"#;
        assert_eq!(
            newest_release(json).unwrap().unwrap().1,
            "https://github.com/esraell/SoftPresenter/releases/tag/v1.0.0"
        );
    }

    #[test]
    fn only_a_server_on_this_computer_stands_in_for_github() {
        assert!(on_this_computer("http://127.0.0.1:4330/releases"));
        assert!(on_this_computer("http://localhost/releases"));
        for address in
            ["http://localhost.example.org/releases", "http://127.0.0.10/", "https://example.org/", "ftp://127.0.0.1/"]
        {
            assert!(!on_this_computer(address), "{address}");
        }
    }

    #[test]
    fn one_check_at_a_time_and_its_answer_is_kept() {
        let checks = Checks::new();
        assert!(checks.begin(false), "the first begins");
        assert!(!checks.begin(false), "a second joins it");
        assert!(checks.status().checking);
        checks.finish(Found::Newest, 1_764_000_000);
        assert_eq!(
            checks.status(),
            Status { checking: false, last: Some((Found::Newest, 1_764_000_000)), fetch: None, auto: false }
        );
        assert!(checks.begin(false), "once it is over, another can begin");
        assert_eq!(checks.status().last, Some((Found::Newest, 1_764_000_000)), "the last answer stays meanwhile");
    }

    #[test]
    fn a_check_by_itself_stays_quiet_until_someone_asks() {
        let checks = Checks::new();
        assert!(checks.begin(true));
        assert!(checks.status().auto, "made by itself");
        assert!(!checks.begin(true));
        assert!(checks.status().auto, "another by itself joins it, still by itself");
        assert!(!checks.begin(false));
        assert!(!checks.status().auto, "someone asked: their answer is said");
        checks.finish(Found::Newest, 1);
        assert!(checks.begin(false) && !checks.status().auto);
        checks.finish(Found::Newest, 2);
        // Each thing is said once.
        assert!(checks.first_time("out 0.9.1".to_owned()));
        assert!(!checks.first_time("out 0.9.1".to_owned()));
        assert!(checks.first_time("out 0.9.2".to_owned()));
    }

    #[test]
    fn github_is_asked_unless_a_hook_is_set() {
        let checks = Checks::new();
        let asked = || (Found::Failed("asked GitHub".to_owned()), None);
        assert_eq!(checks.run(asked).0, Found::Failed("asked GitHub".to_owned()), "the default asks GitHub");
        fn hook() -> Found {
            Found::DevReady { version: "0.9.0-dev.15".to_owned() }
        }
        let _ = checks.hook.set(hook);
        assert_eq!(checks.run(asked), (hook(), None), "a hook answers instead, and nothing is fetched for it");
    }

    #[test]
    fn a_newer_release_comes_with_its_files() {
        let json = r#"[
            {"tag_name": "v0.9.2", "html_url": "https://github.com/esraell/SoftPresenter/releases/tag/v0.9.2",
             "assets": [{"name": "softpresenter-update.txt", "browser_download_url": "https://github.com/esraell/SoftPresenter/releases/download/v0.9.2/softpresenter-update.txt", "size": 400}]},
            {"tag_name": "v0.9.1", "html_url": "https://github.com/esraell/SoftPresenter/releases/tag/v0.9.1"}
        ]"#;
        let (found, newer) = verdict_with("0.9.1", json);
        assert_eq!(found.newer(), Some("0.9.2"));
        let newer = newer.expect("the newer release");
        assert_eq!(newer.assets.len(), 1);
        assert_eq!(newer.assets[0].name, manifest::NAME);
        // Nothing newer: no release to fetch from.
        assert_eq!(verdict_with("0.9.2", json), (Found::Newest, None));
    }

    #[test]
    fn the_version_shown_is_a_development_builds_own_or_the_packages() {
        match DEV_VERSION {
            // A build from the public source (a pre-release's version, or the package's).
            None => assert_eq!(VERSION, RELEASE_VERSION.unwrap_or(env!("CARGO_PKG_VERSION"))),
            // Tests built as a development build (SOFTPRESENTER_DEV_VERSION set).
            Some(dev) => assert_eq!(VERSION, dev),
        }
        assert_eq!(Found::Newest.words(), format!("SoftPresenter {VERSION} is the newest."));
        assert!(Version::parse(VERSION).is_some(), "{VERSION} is a version the check can compare");
    }

    #[test]
    fn each_answer_has_its_words() {
        let newer = Found::Newer {
            version: "0.9.0-dev.16".to_owned(),
            page: "https://github.com/esraell/SoftPresenter/releases/tag/v0.9.0-dev.16".to_owned(),
        };
        assert_eq!(newer.words(), "SoftPresenter 0.9.0-dev.16 is out.");
        assert_eq!(
            newer.reply(),
            "SoftPresenter 0.9.0-dev.16 is out. https://github.com/esraell/SoftPresenter/releases/tag/v0.9.0-dev.16"
        );
        assert!(newer.notice().contains("download page"));
        assert_eq!(newer.page(), Some("https://github.com/esraell/SoftPresenter/releases/tag/v0.9.0-dev.16"));
        let failed = Found::Failed("GitHub took too long to answer".to_owned());
        assert_eq!(failed.words(), "Couldn\u{2019}t check: GitHub took too long to answer.");
        let blocked = Found::Unreached(Trouble::Blocked);
        assert_eq!(blocked.words(), "Couldn\u{2019}t check: this network checks secure connections and blocked it.");
        assert!(failed.trouble() && blocked.trouble() && !newer.trouble() && !Found::Newest.trouble());
        assert_eq!(Found::Newest.page(), None);
        assert_eq!((newer.newer(), Found::Newest.newer()), (Some("0.9.0-dev.16"), None));
    }

    /// 2:07 in the afternoon, on this computer.
    fn at_2_07() -> i64 {
        let local = jiff::civil::date(2026, 11, 28).at(14, 7, 0, 0).to_zoned_datetime(jiff::tz::TimeZone::system());
        local.expect("a time").timestamp().as_second()
    }

    use crate::on_screen::{OnScreen, Up};

    /// A build from the public source that can't update itself (built from source).
    const PUBLIC: Build = Build {
        fetches: false,
        asks: false,
        cant: Some(install::Cant::SourceBuild),
        up: OnScreen::NOTHING,
        asking: false,
        keys: false,
        cancelling: false,
        copying: Copying::No,
        went_back: false,
    };
    /// A development build, whose updater fetches its versions.
    const FETCHES: Build = Build {
        fetches: true,
        asks: false,
        cant: None,
        up: OnScreen::NOTHING,
        asking: false,
        keys: true,
        cancelling: false,
        copying: Copying::No,
        went_back: false,
    };
    /// A picture on screen.
    const PICTURE: OnScreen = OnScreen::NOTHING.with(Up::Picture);
    const LIVE: Build = Build { up: PICTURE, ..FETCHES };
    /// A public copy that updates itself.
    const ASKS: Build = Build {
        fetches: false,
        asks: true,
        cant: None,
        up: OnScreen::NOTHING,
        asking: false,
        keys: true,
        cancelling: false,
        copying: Copying::No,
        went_back: false,
    };
    const ASKS_LIVE: Build = Build { up: PICTURE, ..ASKS };

    fn found(found: Found) -> Status {
        Status { last: Some((found, at_2_07())), ..Status::default() }
    }

    fn fetching(fetch: Fetch) -> Status {
        Status { fetch: Some(fetch), ..Status::default() }
    }

    fn failed(why: Trouble, retries: bool) -> Status {
        fetching(Fetch::Failed { version: "0.9.1".to_owned(), why, retries })
    }

    /// Whether two builds of the table are one build, whatever is on screen and whether the row
    /// asks (the row is sized for all of those, so its height doesn't follow the screens).
    fn same_build(one: Build, other: Build) -> bool {
        let plain = |build: Build| Build { up: OnScreen::NOTHING, asking: false, cancelling: false, ..build };
        plain(one) == plain(other)
    }

    /// The builds of the table, each once.
    fn builds() -> Vec<Build> {
        let mut builds: Vec<Build> = Vec::new();
        for (_, build, _) in states() {
            if !builds.iter().any(|have| same_build(*have, build)) {
                builds.push(build);
            }
        }
        builds
    }

    const OFF: &str = "SoftPresenter\u{2019}s updates are turned off on this computer. An administrator can turn \
        them back on with: sudo rm -f /etc/apt/sources.list.d/softpresenter.sources && sudo dpkg-reconfigure softpresenter";

    /// Every state of the row with the build it is reached in: its sentence, the line under
    /// it, its key and the quiet key under that.
    fn states() -> Vec<(Status, Build, [&'static str; 4])> {
        let newest: &'static str = Box::leak(format!("SoftPresenter {VERSION} is the newest.").into_boxed_str());
        let this_is: &'static str = Box::leak(format!("This is version {VERSION}.").into_boxed_str());
        let page = format!("{PAGES}tag/v0.9.1");
        let downloading = Fetch::Downloading { version: "0.9.1".to_owned(), done: 22_680_000, total: 54_000_000 };
        let ready = Fetch::Ready { version: "0.9.1".to_owned() };
        let out = "SoftPresenter 0.9.1 is out.";
        let newer = || found(Found::Newer { version: "0.9.1".to_owned(), page: page.clone() });
        let agreed = Fetch::Agreed { version: "0.9.1".to_owned() };
        let check = "Check Now";
        let dev_ready = "0.9.1 is ready. It goes in when you quit, or now.";
        let picture = "A picture is on screen.";
        let ask = "Clear the screens and restart?";
        vec![
            // A build from the public source: it checks, finds, and fails to check.
            (Status::default(), PUBLIC, [this_is, "Not checked yet", "Check Now", ""]),
            (Status { checking: true, ..Status::default() }, PUBLIC, ["Checking\u{2026}", "", "Check Now", ""]),
            (found(Found::Newest), PUBLIC, [newest, "Checked at 2:07", "Check Now", ""]),
            (newer(), PUBLIC, [out, "This copy can\u{2019}t update itself.", "Open the Download Page", check]),
            // A newer version, to a copy that can't update itself, says why.
            (
                newer(),
                Build { cant: Some(install::Cant::Downloads), ..PUBLIC },
                [out, "Move SoftPresenter to Applications, and it can update itself.", "Open the Download Page", check],
            ),
            (
                newer(),
                Build { cant: Some(install::Cant::NotWritable), ..PUBLIC },
                [out, "An administrator must update this copy.", "Open the Download Page", check],
            ),
            (
                newer(),
                Build { cant: Some(install::Cant::SystemPackage), ..PUBLIC },
                [out, "This copy is updated through the system\u{2019}s updates.", "Open the Download Page", check],
            ),
            // A Linux package whose updates are turned off says so, and how to turn them on,
            // whatever a check found.
            (
                Status::default(),
                Build { cant: Some(install::Cant::PackageOff), ..PUBLIC },
                [this_is, OFF, "Check Now", ""],
            ),
            (
                found(Found::Newest),
                Build { cant: Some(install::Cant::PackageOff), ..PUBLIC },
                [newest, OFF, "Check Now", ""],
            ),
            (
                newer(),
                Build { cant: Some(install::Cant::PackageOff), ..PUBLIC },
                [out, OFF, "Open the Download Page", check],
            ),
            // One that could, from a release with nothing it can check: its page.
            (newer(), ASKS, [out, "This version is downloaded from its page.", "Open the Download Page", check]),
            // The public updater: it fetches, and a version goes in only on the operator's yes.
            (
                fetching(downloading.clone()),
                ASKS,
                ["Downloading 0.9.1\u{2026} 42%", "23 of 54 MB. Nothing changes until it is ready.", "Cancel", check],
            ),
            (
                fetching(ready.clone()),
                ASKS,
                ["Update ready: SoftPresenter 0.9.1.", "It goes in only when you say so.", "Update When I Quit", check],
            ),
            (
                fetching(ready.clone()),
                ASKS_LIVE,
                ["Update ready: SoftPresenter 0.9.1.", "It goes in only when you say so.", "Update When I Quit", check],
            ),
            (
                fetching(agreed.clone()),
                ASKS,
                [
                    "SoftPresenter 0.9.1 goes in when you quit.",
                    "Never while anything is on the screens.",
                    "Update and Restart",
                    "Don\u{2019}t Update",
                ],
            ),
            // Something on screen: the key stays live, and the line under says what is up.
            (
                fetching(agreed.clone()),
                ASKS_LIVE,
                ["SoftPresenter 0.9.1 goes in when you quit.", picture, "Update and Restart", "Don\u{2019}t Update"],
            ),
            // Update and Restart pressed: the songs and settings are copied first, or couldn't be.
            (
                fetching(agreed.clone()),
                Build { copying: Copying::Now, ..ASKS },
                [
                    "Copying your songs and settings first\u{2026}",
                    "Then 0.9.1 goes in and SoftPresenter starts again.",
                    "Update and Restart",
                    "",
                ],
            ),
            (
                fetching(agreed.clone()),
                Build { copying: Copying::Failed(crate::safety_copy::Problem::Full), ..ASKS },
                [
                    "Your songs and settings couldn\u{2019}t be copied first: the disk is full.",
                    "Nothing was changed. Try again, or update without a copy to go back to.",
                    "Try Again",
                    "Update Anyway",
                ],
            ),
            // The person went back from it: it goes in only when they say so.
            (
                fetching(ready.clone()),
                Build { went_back: true, ..ASKS },
                [
                    "Update ready: SoftPresenter 0.9.1.",
                    "You went back from this version. It goes in only when you say so.",
                    "Update When I Quit",
                    check,
                ],
            ),
            // Pressed then, the row asks.
            (fetching(agreed), Build { asking: true, ..ASKS_LIVE }, [ask, picture, "Clear and Restart", "Cancel"]),
            (
                fetching(Fetch::Failed { version: "0.9.1".to_owned(), why: Trouble::NotNewer, retries: false }),
                ASKS,
                [
                    "0.9.1 was refused: it isn\u{2019}t newer than the version you have.",
                    "Nothing was changed.",
                    "Try Again",
                    "",
                ],
            ),
            (
                fetching(Fetch::Failed { version: "0.9.1".to_owned(), why: Trouble::Timeout, retries: false }),
                ASKS,
                [
                    "0.9.1 couldn\u{2019}t be downloaded: it took too long.",
                    "Or get it from the download page: softpresenter.com.",
                    "Try Again",
                    "",
                ],
            ),
            (
                found(Found::Unreached(Trouble::NoNetwork)),
                PUBLIC,
                ["Couldn\u{2019}t check: there is no internet connection.", "", "Try Again", ""],
            ),
            (
                found(Found::Unreached(Trouble::Blocked)),
                PUBLIC,
                [
                    "Couldn\u{2019}t check: this network checks secure connections and blocked it.",
                    "Try another network, or get it from the download page: softpresenter.com.",
                    "Try Again",
                    "",
                ],
            ),
            (
                found(Found::Unreached(Trouble::Timeout)),
                PUBLIC,
                [
                    "Couldn\u{2019}t check: GitHub took too long to answer.",
                    "Or get it from the download page: softpresenter.com.",
                    "Try Again",
                    "",
                ],
            ),
            // A build whose updater fetches the version itself.
            (Status::default(), FETCHES, [this_is, "Not checked yet", "Check Now", ""]),
            (
                fetching(downloading),
                FETCHES,
                ["Downloading 0.9.1\u{2026} 42%", "23 of 54 MB. Nothing changes until it is ready.", "Cancel", check],
            ),
            (
                found(Found::DevFetching { version: "0.9.1".to_owned() }),
                FETCHES,
                ["Downloading 0.9.1\u{2026}", "Nothing changes until it is ready.", "Check Now", ""],
            ),
            (fetching(ready.clone()), FETCHES, [dev_ready, "", "Update and Restart", check]),
            (
                found(Found::DevReady { version: "0.9.1".to_owned() }),
                FETCHES,
                [dev_ready, "", "Update and Restart", check],
            ),
            (fetching(ready.clone()), LIVE, [dev_ready, picture, "Update and Restart", check]),
            (fetching(ready), Build { asking: true, ..LIVE }, [ask, picture, "Clear and Restart", "Cancel"]),
            (
                fetching(Fetch::Cancelled { version: "0.9.1".to_owned() }),
                FETCHES,
                ["The update was cancelled.", "What was downloaded has been deleted.", "Check Now", ""],
            ),
            (
                failed(Trouble::NoNetwork, true),
                FETCHES,
                [
                    "0.9.1 couldn\u{2019}t be downloaded: there is no internet connection.",
                    "SoftPresenter tries again by itself.",
                    "Try Again",
                    "",
                ],
            ),
            (
                failed(Trouble::NoNetwork, false),
                FETCHES,
                ["0.9.1 couldn\u{2019}t be downloaded: there is no internet connection.", "", "Try Again", ""],
            ),
            (
                failed(Trouble::Blocked, true),
                FETCHES,
                [
                    "0.9.1 couldn\u{2019}t be downloaded: this network checks secure connections and blocked it.",
                    "Try another network.",
                    "Try Again",
                    "",
                ],
            ),
            (
                failed(Trouble::Other("the disk is full".to_owned()), false),
                FETCHES,
                ["0.9.1 couldn\u{2019}t be downloaded: the disk is full.", "", "Try Again", ""],
            ),
            (
                failed(Trouble::NotSigned, false),
                FETCHES,
                [
                    "0.9.1 was refused: it isn\u{2019}t signed by SoftPresenter.",
                    "Nothing was changed.",
                    "Try Again",
                    "",
                ],
            ),
            (
                failed(Trouble::Damaged, false),
                FETCHES,
                ["0.9.1 was refused: the download was damaged.", "Nothing was changed.", "Try Again", ""],
            ),
        ]
    }

    #[test]
    fn every_state_has_its_words_and_its_key() {
        let form = crate::clock::TimeForm::default();
        for (status, build, [sentence, under, key, quiet]) in states() {
            let shown = view(&status, &form, build);
            assert_eq!(shown.sentence, sentence, "{status:?}");
            assert_eq!(shown.under.replace("14:07", "2:07"), under, "{status:?}");
            assert_eq!(shown.key.as_ref().map_or("", |key| key.words), key, "{status:?}");
            assert_eq!(shown.quiet.as_ref().map_or("", |key| key.words), quiet, "{status:?}");
            // A bar only while a version comes down.
            assert_eq!(shown.bar.is_some(), matches!(status.fetch, Some(Fetch::Downloading { .. })), "{status:?}");
        }
        // Checking greys the key; nothing on screen ever does.
        let key = |status: &Status, build| view(status, &form, build).key.expect("a key");
        assert!(!key(&Status { checking: true, ..Status::default() }, PUBLIC).enabled);
        let ready = fetching(Fetch::Ready { version: "0.9.1".to_owned() });
        // The keys that bring a newer version in are amber, and no other.
        let install = Key { words: "Update and Restart", act: Act::Install, enabled: true, amber: true };
        assert_eq!(key(&ready, FETCHES), install);
        assert_eq!(key(&ready, LIVE), install, "live with something on screen: it asks first");
        // The public updater's yes is amber too, and Update and Restart after it.
        let agree = Key { words: "Update When I Quit", act: Act::Agree, enabled: true, amber: true };
        assert_eq!(key(&ready, ASKS), agree);
        assert_eq!(key(&ready, ASKS_LIVE), agree, "a yes for later can be given with something on screen");
        let agreed = fetching(Fetch::Agreed { version: "0.9.1".to_owned() });
        assert_eq!(key(&agreed, ASKS), install);
        assert_eq!(key(&agreed, ASKS_LIVE), install);
        // Asking: Clear and Restart, amber, with Cancel under it; and only with something up.
        let clear = Key { words: "Clear and Restart", act: Act::ClearAndInstall, enabled: true, amber: true };
        let asking = Build { asking: true, ..ASKS_LIVE };
        assert_eq!(key(&agreed, asking), clear);
        let no = view(&agreed, &form, asking).quiet.expect("Cancel");
        assert_eq!((no.words, no.act), ("Cancel", Act::KeepScreens));
        assert_eq!(key(&agreed, Build { asking: true, ..ASKS }), install, "nothing on screen: no question");
        assert_eq!(key(&ready, Build { asking: true, ..LIVE }), clear);
        // The yes can be taken back, under the key.
        let back = view(&agreed, &form, ASKS).quiet.expect("Don't Update");
        assert_eq!((back.words, back.act), ("Don\u{2019}t Update", Act::Disagree));
        // A newer version's key opens its release page, and nothing else.
        let page = format!("{PAGES}tag/v0.9.1");
        let newer = found(Found::Newer { version: "0.9.1".to_owned(), page: page.clone() });
        let open = Key { words: "Open the Download Page", act: Act::Open(page), enabled: true, amber: true };
        assert_eq!(key(&newer, PUBLIC), open);
        // Try Again checks, as Check Now does, and neither is amber.
        let again = key(&failed(Trouble::Blocked, false), FETCHES);
        assert_eq!((again.act, again.amber), (Act::Check, false));
        // Cancel asks the updater to stop, and is greyed once it has been pressed.
        let downloading = fetching(Fetch::Downloading { version: "0.9.1".to_owned(), done: 1, total: 2 });
        let cancel = Key { words: "Cancel", act: Act::Cancel, enabled: true, amber: false };
        assert_eq!(key(&downloading, FETCHES), cancel);
        assert_eq!(key(&downloading, Build { cancelling: true, ..FETCHES }), Key { enabled: false, ..cancel });
        // While a check runs, the row says so whatever was found or fetched before.
        let checking = Status { checking: true, ..ready.clone() };
        assert_eq!(view(&checking, &form, FETCHES).sentence, "Checking\u{2026}");
        // An updater that hasn't said what its keys do gets none: no key that does nothing.
        let unset = Build { keys: false, ..FETCHES };
        let waiting = view(&ready, &form, unset);
        assert_eq!(waiting.sentence, "0.9.1 is ready. It goes in when you quit.");
        assert_eq!(waiting.key.map(|key| (key.words, key.act)), Some(("Check Now", Act::Check)));
        assert_eq!(view(&downloading, &form, unset).key, None);
    }

    #[test]
    fn an_updater_that_only_answers_checks_is_shown_as_it_answered_and_can_be_asked_again() {
        let form = crate::clock::TimeForm::default();
        // It sets a hook and nothing else, and never reports: no keys of its own.
        let hook_only = Build { keys: false, ..FETCHES };
        // Before any check the row says something.
        let never = view(&Status::default(), &form, hook_only);
        assert_eq!(never.sentence, format!("This is version {VERSION}."));
        // It answered "downloading": the row says so with no bar (how far isn't known, and
        // nothing would ever move one), and Check Now asks it again, which is what moves it on.
        let coming = view(&found(Found::DevFetching { version: "0.9.1".to_owned() }), &form, hook_only);
        assert_eq!(coming.sentence, "Downloading 0.9.1\u{2026}");
        assert_eq!(coming.bar, None);
        assert_eq!(coming.key.map(|key| (key.words, key.act, key.enabled)), Some(("Check Now", Act::Check, true)));
        // Asked again, it answered "ready": it goes in at quit, and the key still checks.
        let ready = view(&found(Found::DevReady { version: "0.9.1".to_owned() }), &form, hook_only);
        assert_eq!(ready.sentence, "0.9.1 is ready. It goes in when you quit.");
        assert_eq!(ready.key.map(|key| key.act), Some(Act::Check));
        // Its own notices are its own: nothing is said for it here, so nothing is said twice.
        let checks = Checks::new();
        checks.finish(Found::DevReady { version: "0.9.1".to_owned() }, 1);
        assert_eq!(checks.take_notice(), None);
        // Once it reports, the report is what is said, once.
        checks.report(Some(Fetch::Ready { version: "0.9.1".to_owned() }));
        assert_eq!(checks.take_notice(), ready_notice("0.9.1"));
        assert_eq!(checks.take_notice(), None);
    }

    /// What the notices say of a ready version an updater reported: "Version 0.9.1 is ready.",
    /// or, where this program's own updater is the public one (a test program that could replace
    /// itself counts as one: on Windows), that it goes in on the yes.
    fn ready_notice(version: &str) -> Option<Notice> {
        let words = if fetch::on() {
            format!("Update ready: SoftPresenter {version}. It goes in when you say so, in Settings \u{203a} About.")
        } else {
            format!("Version {version} is ready.")
        };
        Some((words, false))
    }

    #[test]
    fn checking_again_is_always_in_reach() {
        let form = crate::clock::TimeForm::default();
        // Every state has a key that checks, or a quiet Check Now under its key; only once a
        // version is agreed to (the quiet key takes the yes back), and while the row asks
        // (Cancel), is there neither.
        for (status, build, _) in states() {
            let shown = view(&status, &form, build);
            let checks = shown.key.as_ref().is_some_and(|key| key.act == Act::Check);
            let quietly = shown.quiet.as_ref().is_some_and(|key| key.act == Act::Check);
            let agreed = matches!(status.fetch, Some(Fetch::Agreed { .. }));
            assert!(checks || quietly || agreed || build.asking(), "no way to check again: {status:?}");
            assert!(!(checks && quietly), "two keys that check: {status:?}");
        }
        // A newer version found: its key opens the page, and Check Now is under it.
        let newer = found(Found::Newer { version: "0.9.1".to_owned(), page: format!("{PAGES}tag/v0.9.1") });
        assert_eq!(view(&newer, &form, PUBLIC).quiet.map(|key| key.act), Some(Act::Check));
        // Drawn in the row, and a click on it checks.
        use crate::studio::tests::{drawn, place_of};
        let ctx = crate::studio::tests::styled();
        let mut state = crate::home::HomeState::default();
        let output = drawn(&ctx, vec![], |ui| {
            draw_row(ui, &mut state, &newer, PUBLIC);
        });
        let at = place_of(&output, "Check Now").expect("Check Now is under the key");
        let key = state.updates_key.expect("the key");
        assert!(at.y > key.max.y && key.x_range().contains(at.x), "{at:?} under {key:?}");
        output.drop_without_applying_deltas();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
            drawn(&ctx, events, |ui| {
                draw_row(ui, &mut state, &newer, PUBLIC);
            })
            .drop_without_applying_deltas();
        }
        assert_eq!(state.menu_asked.take(), Some(crate::menubar::Action::CheckForUpdates));
    }

    #[test]
    fn a_build_that_fetches_its_own_versions_is_never_sent_to_the_public_download_page() {
        let form = crate::clock::TimeForm::default();
        let page = "softpresenter.com";
        for why in [Trouble::Blocked, Trouble::Timeout, Trouble::Insecure, Trouble::Unreached, Trouble::NoNetwork] {
            // Its downloads, and its checks.
            for status in [failed(why.clone(), false), found(Found::Unreached(why.clone()))] {
                let shown = view(&status, &form, FETCHES);
                assert!(!shown.under.contains(page), "{status:?}: {}", shown.under);
            }
        }
        assert_eq!(view(&failed(Trouble::Blocked, false), &form, FETCHES).under, "Try another network.");
        // A build from the public source is: that page is where its versions are.
        assert!(view(&found(Found::Unreached(Trouble::Blocked)), &form, PUBLIC).under.contains(page));
    }

    #[test]
    fn the_row_shows_each_states_words_at_one_height_with_one_key_width() {
        use crate::studio::tests::{drawn, place_of};
        for build in builds() {
            let mut places = Vec::new();
            for (status, of, [sentence, under, key, quiet]) in states() {
                if !same_build(of, build) {
                    continue;
                }
                let ctx = crate::studio::tests::styled();
                let mut state = crate::home::HomeState::default();
                let mut row = None;
                let output = drawn(&ctx, vec![], |ui| {
                    ui.set_width(700.0);
                    row = Some(draw_row(ui, &mut state, &status, of));
                });
                let under = under.replace("2:07", &crate::notices::time_of_day(at_2_07(), state.clock.known()));
                for words in [sentence, under.as_str(), key, quiet, "Updates"] {
                    assert!(
                        words.is_empty() || place_of(&output, words).is_some(),
                        "{words:?} is in the row: {status:?}"
                    );
                }
                let row = row.expect("drawn");
                // The bar runs along the foot of the words, in the row, left of the key.
                let key_place = state.updates_key.expect("the key's place");
                let coming = matches!(status.fetch, Some(Fetch::Downloading { .. }));
                assert_eq!(state.updates_bar.is_some(), coming, "{status:?}");
                if let Some(bar) = state.updates_bar {
                    assert!(row.contains_rect(bar) && bar.max.x < key_place.min.x, "{bar:?} in {row:?}");
                    assert_eq!(bar.height(), 4.0);
                    let words = place_of(&output, under.as_str()).expect("the line under");
                    assert!(bar.min.y > words.y, "under the words");
                }
                output.drop_without_applying_deltas();
                places.push((row, key_place, status));
            }
            let (row, key, _) = &places[0];
            for (other_row, other_key, status) in &places {
                assert_eq!(other_row.height(), row.height(), "the row keeps its height: {status:?}");
                assert_eq!(other_key, key, "the key, or the bar in its place, stays where it is: {status:?}");
            }
            assert!(key.max.x <= row.max.x && key.min.y >= row.min.y && key.max.y <= row.max.y);
        }
    }

    #[test]
    fn in_every_language_the_row_is_one_height_whatever_its_state() {
        use crate::studio::tests::drawn;
        // No heights are named: only that, within a language and a width, no state's row is
        // taller or shorter than another's, so nothing on the page moves as the state changes.
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                for width in [700.0, 440.0] {
                    for build in builds() {
                        let rows: Vec<(egui::Rect, egui::Rect, Status)> = states()
                            .into_iter()
                            .filter(|(_, of, _)| same_build(*of, build))
                            .map(|(status, of, _)| {
                                let ctx = crate::studio::tests::styled();
                                let mut state = crate::home::HomeState::default();
                                let mut row = None;
                                drawn(&ctx, vec![], |ui| {
                                    ui.set_width(width);
                                    row = Some(draw_row(ui, &mut state, &status, of));
                                })
                                .drop_without_applying_deltas();
                                (row.expect("drawn"), state.updates_key.expect("the key's place"), status)
                            })
                            .collect();
                        let (first, key, _) = &rows[0];
                        for (row, other_key, status) in &rows {
                            assert_eq!(
                                row.height(),
                                first.height(),
                                "{language:?} at {width}: the row changes height in {status:?}"
                            );
                            assert_eq!(other_key, key, "{language:?} at {width}: the key moves in {status:?}");
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn whatever_is_on_screen_and_while_it_asks_the_row_keeps_its_height() {
        use crate::studio::tests::drawn;
        // The longest saying of what is up, in each language, under each sentence that says
        // it, and asking: as tall as the row with nothing on screen.
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                let longest = OnScreen::every_wording()
                    .into_iter()
                    .max_by_key(|up| up.words().chars().count())
                    .expect("a wording");
                let agreed = fetching(Fetch::Agreed { version: "0.9.1".to_owned() });
                let ready = fetching(Fetch::Ready { version: "0.9.1".to_owned() });
                for width in [700.0, 440.0] {
                    for (status, build) in [(&agreed, ASKS), (&ready, FETCHES)] {
                        let heights: Vec<(f32, OnScreen, bool)> = [
                            (OnScreen::NOTHING, false),
                            (PICTURE, false),
                            (longest, false),
                            (PICTURE, true),
                            (longest, true),
                        ]
                        .into_iter()
                        .map(|(up, asking)| {
                            let ctx = crate::studio::tests::styled();
                            let mut state = crate::home::HomeState::default();
                            let mut row = None;
                            drawn(&ctx, vec![], |ui| {
                                ui.set_width(width);
                                row = Some(draw_row(ui, &mut state, status, Build { up, asking, ..build }));
                            })
                            .drop_without_applying_deltas();
                            (row.expect("drawn").height(), up, asking)
                        })
                        .collect();
                        for (height, up, asking) in &heights {
                            assert_eq!(
                                *height, heights[0].0,
                                "{language:?} at {width}: {up:?}, asking {asking}, in {status:?}"
                            );
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn the_row_keeps_its_height_when_a_version_with_a_shorter_name_turns_up() {
        use crate::studio::tests::drawn;
        // A development build's own version is long ("0.9.0-dev.30"), and sentences that name a
        // version wrap sooner for it than for a short one. The row is sized for its own version
        // in every state, so it is as tall before a check as while "0.9.1" comes down. (A version
        // whose name is longer than this build's own: the next test.)
        for own in ["0.9.0-dev.30", "0.9.0-development.300000", "0.9.0"] {
            for width in [700.0, 560.0, 440.0] {
                for build in builds() {
                    let heights: Vec<(f32, Status)> = states()
                        .into_iter()
                        .filter(|(_, of, _)| same_build(*of, build))
                        .map(|(status, of, _)| {
                            let ctx = crate::studio::tests::styled();
                            let mut state = crate::home::HomeState::default();
                            let mut row = None;
                            drawn(&ctx, vec![], |ui| {
                                ui.set_width(width);
                                row = Some(draw_row_of(ui, &mut state, &status, of, own));
                            })
                            .drop_without_applying_deltas();
                            (row.expect("drawn").height(), status)
                        })
                        .collect();
                    for (height, status) in &heights {
                        assert_eq!(*height, heights[0].0, "as {own} at {width}: the row changes height in {status:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_row_keeps_its_height_when_a_version_with_a_longer_name_turns_up() {
        use crate::studio::tests::drawn;
        // A version found may have a longer name than this build's own (dev.9 finding dev.10, a
        // release finding the next one's pre-release), and its name isn't known before it turns
        // up. The row is as tall before any check as once it is found, coming down, ready, failed
        // or cancelled, in every language. No heights are named.
        let pairs = [
            ("0.9.0-dev.9", "0.9.0-dev.10"),
            ("0.9.0-dev.30", "0.9.0-dev.100"),
            ("0.9.0", "0.10.0-dev.12"),
            ("0.9.0", "1.0.0-beta.12"),
            ("0.9.0-dev.30", "10.10.10-beta.100"),
        ];
        let height = |status: &Status, build: Build, own: &str, width: f32| -> f32 {
            let ctx = crate::studio::tests::styled();
            let mut state = crate::home::HomeState::default();
            let mut row = None;
            drawn(&ctx, vec![], |ui| {
                ui.set_width(width);
                row = Some(draw_row_of(ui, &mut state, status, build, own));
            })
            .drop_without_applying_deltas();
            row.expect("drawn").height()
        };
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                for width in [700.0, 560.0, 440.0] {
                    for (own, newer) in pairs {
                        let version = newer.to_owned();
                        let mut turned_up = vec![(
                            PUBLIC,
                            found(Found::Newer { version: version.clone(), page: format!("{PAGES}tag/v{newer}") }),
                        )];
                        for status in [
                            fetching(Fetch::Downloading {
                                version: version.clone(),
                                done: 999_000_000,
                                total: 999_000_000,
                            }),
                            fetching(Fetch::Ready { version: version.clone() }),
                            fetching(Fetch::Cancelled { version: version.clone() }),
                            found(Found::DevFetching { version: version.clone() }),
                        ] {
                            turned_up.push((FETCHES, status));
                        }
                        for why in [Trouble::NoNetwork, Trouble::Blocked, Trouble::NotSigned, Trouble::Timeout] {
                            let failed = Fetch::Failed { version: version.clone(), why, retries: true };
                            turned_up.push((FETCHES, fetching(failed)));
                        }
                        for (build, status) in turned_up {
                            let before = height(&Status::default(), build, own, width);
                            assert_eq!(
                                height(&status, build, own, width),
                                before,
                                "{language:?} at {width}, as {own}: the row grows when {newer} turns up: {status:?}"
                            );
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn a_download_says_how_much_of_how_much() {
        let form = crate::clock::TimeForm::default();
        let say = |done: u64, total: u64| {
            let shown =
                view(&fetching(Fetch::Downloading { version: "0.9.1".to_owned(), done, total }), &form, FETCHES);
            (shown.sentence, shown.under, shown.bar)
        };
        let part = |percent: &str, amounts: &str, bar: f32| {
            (
                format!("Downloading 0.9.1\u{2026}{percent}"),
                format!("{amounts}Nothing changes until it is ready."),
                Some(bar),
            )
        };
        assert_eq!(say(22_680_000, 54_000_000), part(" 42%", "23 of 54 MB. ", 0.42));
        assert_eq!(say(0, 54_000_000), part(" 0%", "0 of 54 MB. ", 0.0));
        // Never 100% before all of it is there, and never more than all of it.
        assert_eq!(say(53_999_999, 54_000_000), part(" 99%", "54 of 54 MB. ", 0.99));
        assert_eq!(say(54_000_000, 54_000_000), part(" 100%", "54 of 54 MB. ", 1.0));
        assert_eq!(say(60_000_000, 54_000_000), part(" 100%", "60 of 54 MB. ", 1.0));
        // Its size not known (yet): no percent, and an empty bar.
        assert_eq!(say(0, 0), part("", "", 0.0));
        assert_eq!(say(7_400_000, 0), part("", "7 MB. ", 0.0));
        // A very big one doesn't overflow.
        assert_eq!(say(u64::MAX / 2, u64::MAX).2, Some(0.49));
    }

    #[test]
    fn cancel_asks_the_updater_to_stop_and_the_notices_say_it_once() {
        let checks = Checks::new();
        let downloading = |done| Fetch::Downloading { version: "0.9.1".to_owned(), done, total: 54_000_000 };
        checks.report(Some(downloading(1_000_000)));
        assert!(!checks.cancel.load(Relaxed));
        // The row's Cancel: asked, and still asked while the updater reports more of it.
        checks.ask_cancel();
        checks.report(Some(downloading(2_000_000)));
        assert!(checks.cancel.load(Relaxed), "the updater hasn't stopped yet");
        assert_eq!(checks.take_notice(), None);
        // The updater stopped and deleted what came down: the row and the notices say so, once.
        assert!(checks.report(Some(Fetch::Cancelled { version: "0.9.1".to_owned() })));
        assert!(!checks.cancel.load(Relaxed), "nothing is asked any more");
        let said = "The update was cancelled. What was downloaded has been deleted.";
        assert_eq!(checks.take_notice(), Some((said.to_owned(), false)));
        assert_eq!(checks.take_notice(), None);
        let shown = view(&checks.status(), &crate::clock::TimeForm::default(), FETCHES);
        assert_eq!(format!("{} {}", shown.sentence, shown.under), said);
        // Check Now lets it go; a download cancelled again is said again.
        assert!(checks.begin(false));
        assert_eq!(checks.status().fetch, None);
        checks.finish(Found::Newest, 1);
        checks.report(Some(Fetch::Cancelled { version: "0.9.1".to_owned() }));
        assert_eq!(checks.take_notice(), Some((said.to_owned(), false)));
        // Cancel pressed just as the download ended: it is ready, and nothing is left asked.
        checks.report(Some(downloading(3_000_000)));
        checks.ask_cancel();
        assert!(checks.report(Some(Fetch::Ready { version: "0.9.1".to_owned() })));
        assert!(!checks.cancel.load(Relaxed));
    }

    #[test]
    fn a_report_goes_on_with_settings_closed_and_wakes_the_window_only_for_something_to_see() {
        // No window is part of this: the checks stand where they stand whoever looks.
        let checks = Checks::new();
        let downloading = |done| Fetch::Downloading { version: "0.9.1".to_owned(), done, total: 54_000_000 };
        assert!(checks.report(Some(downloading(0))), "the first report shows");
        assert!(!checks.report(Some(downloading(100_000))), "a tenth of a megabyte more changes nothing to see");
        assert!(checks.report(Some(downloading(600_000))), "another megabyte, to the nearest");
        assert!(checks.report(Some(downloading(22_680_000))));
        assert_eq!(checks.status().fetch, Some(downloading(22_680_000)), "what was reported is what is kept");
        assert_eq!(checks.take_notice(), None, "nothing is said while it comes down");
        // A check meanwhile leaves the download alone.
        assert!(checks.begin(false));
        checks.finish(Found::Newest, 1);
        assert_eq!(checks.status().fetch, Some(downloading(22_680_000)));
        let ready = Fetch::Ready { version: "0.9.1".to_owned() };
        assert!(checks.report(Some(ready.clone())));
        assert!(!checks.report(Some(ready.clone())), "said again, nothing changes");
        // Ready: the notices say so once, however often it is asked or reported.
        assert_eq!(checks.take_notice(), ready_notice("0.9.1"));
        assert_eq!(checks.take_notice(), None);
        checks.report(Some(ready));
        assert_eq!(checks.take_notice(), None);
        // The next version is said too.
        checks.report(Some(Fetch::Ready { version: "0.9.2".to_owned() }));
        assert_eq!(checks.take_notice(), ready_notice("0.9.2"));
        // Nothing in hand any more: back to what the last check found.
        assert!(checks.report(None));
        assert_eq!(
            checks.status(),
            Status { checking: false, last: Some((Found::Newest, 1)), fetch: None, auto: false }
        );
    }

    #[test]
    fn a_yes_kept_from_an_earlier_run_has_a_notice_of_its_own_and_one_given_now_has_none() {
        let ready = Fetch::Ready { version: "1.0.2".to_owned() };
        let agreed = Fetch::Agreed { version: "1.0.2".to_owned() };
        // Kept: the version is agreed to without ever having been said to be ready.
        let checks = Checks::new();
        checks.report(Some(agreed.clone()));
        let said = "Update ready: SoftPresenter 1.0.2. It goes in when you quit, as you chose. To change that, see Settings \u{203a} About.";
        assert_eq!(checks.take_notice(), Some((said.to_owned(), false)));
        // Taken back in the row: nothing more is said of that version.
        checks.report(Some(ready.clone()));
        assert_eq!(checks.take_notice(), None);
        // Given now: the notice that it is ready was the one.
        let checks = Checks::new();
        checks.report(Some(ready));
        assert_eq!(checks.take_notice(), ready_notice("1.0.2"));
        checks.report(Some(agreed));
        assert_eq!(checks.take_notice(), None);
    }

    #[test]
    fn a_cancel_never_reaches_the_next_download() {
        let checks = Checks::new();
        let downloading = |version: &str, done| Fetch::Downloading { version: version.to_owned(), done, total: 9 };
        // Nothing coming down: Cancel asks nothing.
        checks.ask_cancel();
        assert!(!checks.cancel.load(Relaxed));
        checks.report(Some(Fetch::Ready { version: "0.9.1".to_owned() }));
        checks.ask_cancel();
        assert!(!checks.cancel.load(Relaxed), "a version ready is not a download to cancel");
        // One coming down: asked, and still asked as more of the same download is reported.
        checks.report(Some(downloading("0.9.2", 1)));
        checks.ask_cancel();
        checks.report(Some(downloading("0.9.2", 2)));
        assert!(checks.cancel.load(Relaxed));
        // An updater that never looked, and went on to the next version: that download begins
        // with nothing asked of it.
        checks.report(Some(downloading("0.9.3", 0)));
        assert!(!checks.cancel.load(Relaxed), "the next version's download isn't cancelled");
        // The same when the one before ended some other way, with the asking set behind its back.
        checks.ask_cancel();
        checks.report(None);
        assert!(!checks.cancel.load(Relaxed));
        checks.cancel.store(true, Relaxed);
        checks.report(Some(downloading("0.9.3", 0)));
        assert!(!checks.cancel.load(Relaxed), "a download beginning is never cancelled already");
        // A check meanwhile leaves a cancel that was asked standing: the download is still
        // under way, and still to be stopped.
        checks.ask_cancel();
        assert!(checks.begin(false));
        assert!(checks.cancel.load(Relaxed));
    }

    #[test]
    fn a_refusal_is_said_in_the_notices_and_no_network_only_in_the_row() {
        let checks = Checks::new();
        let failed = |why| Fetch::Failed { version: "0.9.1".to_owned(), why, retries: true };
        for quiet in [Trouble::NoNetwork, Trouble::Blocked, Trouble::Timeout] {
            checks.report(Some(failed(quiet)));
            assert_eq!(checks.take_notice(), None);
        }
        checks.report(Some(failed(Trouble::NotSigned)));
        let said = "0.9.1 was refused: it isn\u{2019}t signed by SoftPresenter. Nothing was changed.";
        assert_eq!(checks.take_notice(), Some((said.to_owned(), true)));
        assert_eq!(checks.take_notice(), None, "once");
        // Try Again lets the failure go, so the row says Checking… and then what comes.
        assert!(checks.begin(false));
        assert_eq!(checks.status().fetch, None);
    }

    /// A request to `address` with the app's own client settings: the error it ends in.
    fn asked(address: &str) -> ureq::Error {
        let agent: ureq::Agent =
            ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
        agent.get(address).call().expect_err("nothing answers there properly")
    }

    #[test]
    fn a_certificate_nobody_vouches_for_is_a_network_that_blocked_it_not_no_network() {
        use std::sync::Arc;
        use tokio_rustls::rustls;
        // A server on this computer with a certificate it signed itself, as a network's filter
        // answers for GitHub with a certificate of its own.
        let folder = crate::test_folder::folder().join(format!("sp-updates-blocked-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let names = crate::remote::cert::Names { names: vec!["localhost".to_owned()], until: 0 };
        let cert = crate::remote::cert::make(&folder, &names, true).expect("a certificate");
        let _ = std::fs::remove_dir_all(&folder);
        let config =
            rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                .with_safe_default_protocol_versions()
                .expect("protocols")
                .with_no_client_auth()
                .with_single_cert(cert.chain.clone(), cert.key.clone_key())
                .expect("the pair");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("its address").port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a caller");
            let mut connection = rustls::ServerConnection::new(Arc::new(config)).expect("a connection");
            // The handshake, until the caller turns the certificate down.
            while connection.is_handshaking() {
                if connection.complete_io(&mut stream).is_err() {
                    break;
                }
            }
        });
        let error = asked(&format!("https://localhost:{port}/releases"));
        let _ = server.join();
        // As ureq hands it over today: an I/O error with rustls's inside, which used to be
        // taken for "no connection".
        assert!(format!("{error:?}").contains("UnknownIssuer"), "{error:?}");
        assert_eq!(trouble_of(&error), Trouble::Blocked, "{error:?}");
    }

    #[test]
    fn nothing_listening_is_no_network_and_other_errors_keep_their_kind() {
        // A port nothing listens on (taken, then let go).
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
        let error = asked(&format!("http://127.0.0.1:{port}/releases"));
        assert_eq!(trouble_of(&error), Trouble::NoNetwork, "{error:?}");
        let io = |kind| ureq::Error::Io(std::io::Error::new(kind, "x"));
        assert_eq!(trouble_of(&io(std::io::ErrorKind::TimedOut)), Trouble::Timeout);
        assert_eq!(trouble_of(&io(std::io::ErrorKind::ConnectionReset)), Trouble::Unreached);
        assert_eq!(trouble_of(&ureq::Error::HostNotFound), Trouble::NoNetwork);
        assert_eq!(trouble_of(&ureq::Error::Tls("x")), Trouble::Insecure);
        // Another fault in a certificate is a secure connection that failed, not a filter.
        use tokio_rustls::rustls;
        let expired = rustls::Error::InvalidCertificate(rustls::CertificateError::Expired);
        assert_eq!(trouble_of(&ureq::Error::Rustls(expired.clone())), Trouble::Insecure);
        let inside = ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, expired));
        assert_eq!(trouble_of(&inside), Trouble::Insecure);
    }

    #[test]
    fn a_testing_aids_word_names_a_state() {
        for word in [
            "never",
            "checking",
            "newest",
            "found",
            "check-failed",
            "check-blocked",
            "downloading",
            "ready",
            "ready-live",
            "ready-ask",
            "failed",
            "blocked",
            "refused",
            "cancelled",
            "found-move",
            "found-admin",
            "found-package",
            "found-package-off",
            "found-source",
            "public-downloading",
            "public-ready",
            "public-agreed",
            "public-agreed-live",
            "public-agreed-ask",
            "public-refused",
            "public-older",
            "public-copying",
            "public-not-copied",
            "public-went-back",
        ] {
            assert!(stage(word).is_some(), "{word}");
        }
        let both = OnScreen::NOTHING.with(Up::Song).with(Up::Picture);
        assert!(stage("ready-live").is_some_and(|staged| staged.up == both && !staged.asking && !staged.asks));
        assert!(stage("ready-ask").is_some_and(|staged| staged.up == both && staged.asking && !staged.asks));
        assert!(stage("public-agreed-live").is_some_and(|staged| staged.up == both && !staged.asking && staged.asks));
        assert!(stage("public-agreed-ask").is_some_and(|staged| staged.up == both && staged.asking && staged.asks));
        assert!(stage("public-agreed").is_some_and(|staged| staged.up.is_empty() && !staged.asking));
        assert!(stage("ready").is_some_and(|staged| staged.up.is_empty() && !staged.asking));
        assert_eq!(stage("found-admin").and_then(|staged| staged.cant), Some(install::Cant::NotWritable));
        assert!(stage("nonsense").is_none());
        assert!(stage("public-nonsense").is_none());
    }

    #[test]
    fn what_is_on_screen_is_kept_for_every_reader_and_a_change_says_so() {
        let seen = Seen::new();
        assert!(seen.get().is_empty());
        assert!(!seen.keep(OnScreen::NOTHING), "nothing changed");
        assert!(seen.keep(PICTURE), "a picture went up: the windows that say it are drawn again");
        assert_eq!(seen.get(), PICTURE);
        assert!(!seen.keep(PICTURE), "the same again is no change");
        assert!(seen.keep(PICTURE.with(Up::Song)), "another kind is");
        assert!(seen.keep(OnScreen::NOTHING), "and the screens clearing is");
    }

    /// Draws the row, then presses the words `words` in it (a key, or the quiet key under it).
    fn press_in_row(state: &mut crate::home::HomeState, status: &Status, build: Build, words: &str) {
        use crate::studio::tests::{drawn, place_of};
        let ctx = crate::studio::tests::styled();
        let output = drawn(&ctx, vec![], |ui| {
            draw_row(ui, state, status, build);
        });
        let at = place_of(&output, words).unwrap_or_else(|| panic!("{words:?} is in the row"));
        output.drop_without_applying_deltas();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
            drawn(&ctx, events, |ui| {
                draw_row(ui, state, status, build);
            })
            .drop_without_applying_deltas();
        }
    }

    /// The row's words as drawn: whether each of `words` is in it.
    fn row_says(state: &mut crate::home::HomeState, status: &Status, build: Build, words: &str) -> bool {
        use crate::studio::tests::{drawn, place_of};
        let ctx = crate::studio::tests::styled();
        let output = drawn(&ctx, vec![], |ui| {
            draw_row(ui, state, status, build);
        });
        let found = place_of(&output, words).is_some();
        output.drop_without_applying_deltas();
        found
    }

    #[test]
    fn update_and_restart_with_something_on_screen_asks_once_and_clears_only_on_the_yes() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let agreed = fetching(Fetch::Agreed { version: "0.9.1".to_owned() });
            let mut state = crate::home::HomeState::default();
            // The key is live, and the line under says what is up.
            assert!(row_says(&mut state, &agreed, ASKS_LIVE, "A picture is on screen."));
            assert!(row_says(&mut state, &agreed, ASKS_LIVE, "Update and Restart"));
            // Pressed: it asks, in the row, and nothing is cleared or restarted yet.
            press_in_row(&mut state, &agreed, ASKS_LIVE, "Update and Restart");
            assert!(state.updates_asked.is_some(), "it asks");
            assert!(!state.clear_all_asked && state.restart_asked.is_none());
            assert!(row_says(&mut state, &agreed, ASKS_LIVE, "Clear the screens and restart?"));
            assert!(row_says(&mut state, &agreed, ASKS_LIVE, "Clear and Restart"));
            assert!(row_says(&mut state, &agreed, ASKS_LIVE, "A picture is on screen."));
            // Cancel leaves everything as it was.
            press_in_row(&mut state, &agreed, ASKS_LIVE, "Cancel");
            assert_eq!(state.updates_asked, None);
            assert!(!state.clear_all_asked && state.restart_asked.is_none(), "the screens are left as they are");
            assert!(row_says(&mut state, &agreed, ASKS_LIVE, "Update and Restart"));
            // Asked again, and the yes: the window's Clear All, and the restart after it.
            press_in_row(&mut state, &agreed, ASKS_LIVE, "Update and Restart");
            press_in_row(&mut state, &agreed, ASKS_LIVE, "Clear and Restart");
            assert_eq!(state.updates_asked, None);
            assert!(state.clear_all_asked && state.restart_asked == Some(Restart::Cleared));
            // A development build's row asks the same way.
            let ready = fetching(Fetch::Ready { version: "0.9.1".to_owned() });
            let mut state = crate::home::HomeState::default();
            press_in_row(&mut state, &ready, LIVE, "Update and Restart");
            assert!(state.updates_asked.is_some());
            assert!(row_says(&mut state, &ready, LIVE, "Clear and Restart"));
        });
    }

    #[test]
    fn the_question_goes_by_itself_when_the_screens_clear_or_after_a_while() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let agreed = fetching(Fetch::Agreed { version: "0.9.1".to_owned() });
            // The screens clear: the row says the plain state again, and the question is gone.
            let mut state = crate::home::HomeState { updates_asked: Some(Instant::now()), ..Default::default() };
            assert!(row_says(&mut state, &agreed, ASKS_LIVE, "Clear and Restart"));
            assert!(row_says(&mut state, &agreed, ASKS, "Update and Restart"));
            assert_eq!(state.updates_asked, None);
            assert!(!row_says(&mut state, &agreed, ASKS_LIVE, "Clear and Restart"), "it doesn't come back");
            // Untouched for a while.
            let long_ago = Instant::now().checked_sub(ASK_FOR + Duration::from_secs(1));
            let mut state = crate::home::HomeState { updates_asked: long_ago, ..Default::default() };
            assert!(row_says(&mut state, &agreed, ASKS_LIVE, "Update and Restart"));
            assert_eq!(state.updates_asked, None);
        });
    }

    /// Counts the version going in, for one test each (an updater's `install`).
    static INSTALLED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    fn installed() {
        INSTALLED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    static PUT_IN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    fn put_in() {
        PUT_IN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// A song on screen with a picture behind it, as the window has it: the show, the window's
    /// state, and what is on screen by [`crate::on_screen::of`].
    fn song_and_picture_up() -> (sp_engine::Show, crate::home::HomeState) {
        use sp_engine::{Command, Show, SlideRef};
        let song = sp_model::parse_song_text("Hill Road", "[Verse 1]\nMorning light on the hill\n");
        let mut show = Show::new(vec![std::sync::Arc::new(song)]);
        show.add_media(sp_model::MediaItem::new("Blue".to_owned(), "Blue.png".into()));
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        show.apply(Command::ShowMedia(0));
        (show, crate::home::HomeState::default())
    }

    fn what_is_up(show: &sp_engine::Show, state: &crate::home::HomeState) -> OnScreen {
        crate::on_screen::of(show, |_| "song", Some(state), false, false)
    }

    #[test]
    fn the_yes_clears_the_screens_then_the_version_goes_in_once_and_never_after_something_goes_up_again() {
        use sp_engine::{Command, SlideRef};
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let agreed = fetching(Fetch::Agreed { version: "0.9.1".to_owned() });
            let (mut show, mut state) = song_and_picture_up();
            let build = Build { up: what_is_up(&show, &state), ..ASKS };
            press_in_row(&mut state, &agreed, build, "Update and Restart");
            press_in_row(&mut state, &agreed, build, "Clear and Restart");
            // Before its Clear All is done, the loop's pass puts nothing in, and keeps the restart.
            let now = what_is_up(&show, &state);
            assert_eq!(restart_now(&mut state, now, Some(installed)), None);
            assert_eq!(state.restart_asked, Some(Restart::Cleared));
            // The window's Clear All, as it does it once the drawing is over.
            assert!(crate::on_screen::clear_asked(&mut state), "the window does its Clear All");
            assert!(!crate::on_screen::clear_asked(&mut state), "once");
            let _ = crate::clear_overlays(&mut state, &Command::ClearAll);
            show.apply(Command::ClearAll);
            // Then the loop's pass, with what is on screen just then: the version goes in, once.
            assert!(what_is_up(&show, &state).is_empty());
            let now = what_is_up(&show, &state);
            assert_eq!(restart_now(&mut state, now, Some(installed)), Some(Restart::Cleared));
            assert_eq!(INSTALLED.load(std::sync::atomic::Ordering::SeqCst), 1);
            let now = what_is_up(&show, &state);
            assert_eq!(restart_now(&mut state, now, Some(installed)), None, "once");
            assert_eq!(INSTALLED.load(std::sync::atomic::Ordering::SeqCst), 1);
            // Something put on screen between the Clear All and the loop's pass: nothing goes in,
            // now or when the screens clear later, and the operator is told.
            let (mut show, mut state) = song_and_picture_up();
            let build = Build { up: what_is_up(&show, &state), ..ASKS };
            press_in_row(&mut state, &agreed, build, "Update and Restart");
            press_in_row(&mut state, &agreed, build, "Clear and Restart");
            assert!(crate::on_screen::clear_asked(&mut state));
            let _ = crate::clear_overlays(&mut state, &Command::ClearAll);
            show.apply(Command::ClearAll);
            show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
            let said = state.notices.mark();
            let now = what_is_up(&show, &state);
            assert_eq!(restart_now(&mut state, now, Some(installed)), None);
            assert_ne!(state.notices.mark(), said, "the notices say so");
            show.apply(Command::ClearAll);
            let now = what_is_up(&show, &state);
            assert_eq!(restart_now(&mut state, now, Some(installed)), None, "nothing waits");
            assert_eq!(INSTALLED.load(std::sync::atomic::Ordering::SeqCst), 1);
        });
    }

    #[test]
    fn update_and_restart_puts_the_version_in_only_from_the_loop_with_the_screens_clear_just_then() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            // A development build's row (its own updater), with nothing on screen: the press
            // itself puts nothing in.
            let ready = fetching(Fetch::Ready { version: "0.9.1".to_owned() });
            let mut state = crate::home::HomeState::default();
            press_in_row(&mut state, &ready, FETCHES, "Update and Restart");
            assert_eq!(state.restart_asked, Some(Restart::Pressed));
            assert_eq!(state.updates_asked, None, "nothing was up as the row looked");
            assert_eq!(PUT_IN.load(std::sync::atomic::Ordering::SeqCst), 0, "not from the press");
            // Something went up between the row's look and the loop's pass: nothing goes in, and
            // the row asks, as it would have.
            assert_eq!(restart_now(&mut state, PICTURE, Some(put_in)), None);
            assert_eq!(PUT_IN.load(std::sync::atomic::Ordering::SeqCst), 0);
            assert!(state.updates_asked.is_some(), "the row asks");
            assert!(row_says(&mut state, &ready, LIVE, "Clear and Restart"));
            // Pressed again with the screens clear: the loop's pass puts it in, once.
            let mut state = crate::home::HomeState::default();
            press_in_row(&mut state, &ready, FETCHES, "Update and Restart");
            assert_eq!(restart_now(&mut state, OnScreen::NOTHING, Some(put_in)), Some(Restart::Pressed));
            assert_eq!(restart_now(&mut state, OnScreen::NOTHING, Some(put_in)), None);
            assert_eq!(PUT_IN.load(std::sync::atomic::Ordering::SeqCst), 1);
        });
    }

    #[test]
    fn the_question_goes_after_a_while_or_with_the_screens_clearing_with_settings_closed_too() {
        // The loop's pass, Settings drawn or not.
        let mut state = crate::home::HomeState { updates_asked: Some(Instant::now()), ..Default::default() };
        assert_eq!(restart_now(&mut state, PICTURE, None), None);
        assert!(state.updates_asked.is_some(), "still asking");
        assert_eq!(restart_now(&mut state, OnScreen::NOTHING, None), None);
        assert_eq!(state.updates_asked, None, "the screens cleared");
        state.updates_asked = Instant::now().checked_sub(ASK_FOR + Duration::from_secs(1));
        assert_eq!(restart_now(&mut state, PICTURE, None), None);
        assert_eq!(state.updates_asked, None, "untouched a while");
    }

    #[test]
    fn a_change_in_what_is_on_screen_draws_the_windows_again() {
        let seen = Seen::new();
        let drawn = std::cell::Cell::new(0);
        keep_on_screen(&seen, OnScreen::NOTHING, || drawn.set(drawn.get() + 1));
        assert_eq!(drawn.get(), 0, "no change");
        keep_on_screen(&seen, PICTURE, || drawn.set(drawn.get() + 1));
        assert_eq!(drawn.get(), 1, "a picture went up");
        keep_on_screen(&seen, PICTURE, || drawn.set(drawn.get() + 1));
        assert_eq!(drawn.get(), 1);
        keep_on_screen(&seen, OnScreen::NOTHING, || drawn.set(drawn.get() + 1));
        assert_eq!(drawn.get(), 2, "the screens cleared");
        assert!(seen.get().is_empty());
    }

    /// The row, drawn in one context at `time` with `events`; the middle of `words` in it.
    fn row_at(
        ctx: &egui::Context,
        state: &mut crate::home::HomeState,
        status: &Status,
        build: Build,
        time: f64,
        events: Vec<egui::Event>,
        words: &str,
    ) -> Option<egui::Pos2> {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 800.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let output = ctx.run_ui(raw, |ui| {
            draw_row(ui, state, status, build);
        });
        let found = crate::studio::tests::place_of(&output, words);
        output.drop_without_applying_deltas();
        found
    }

    /// A click at `at` beginning at `time`, through the toolkit's own input: the pointer comes
    /// there, then a press and a release, each a frame of its own.
    fn click_row_at(
        ctx: &egui::Context,
        state: &mut crate::home::HomeState,
        status: &Status,
        build: Build,
        at: egui::Pos2,
        time: f64,
    ) {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        row_at(ctx, state, status, build, time, vec![egui::Event::PointerMoved(at)], "");
        row_at(ctx, state, status, build, time + 0.01, vec![press(true)], "");
        row_at(ctx, state, status, build, time + 0.02, vec![press(false)], "");
    }

    #[test]
    fn a_double_click_on_update_and_restart_never_answers_its_question() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let agreed = fetching(Fetch::Agreed { version: "0.9.1".to_owned() });
            let ctx = crate::studio::tests::styled();
            let mut state = crate::home::HomeState::default();
            let at = row_at(&ctx, &mut state, &agreed, ASKS_LIVE, 0.0, Vec::new(), "Update and Restart")
                .expect("the key is drawn");
            // The first click asks; the second of a double-click lands on Clear and Restart and
            // does nothing, nor does one a little slower, past the toolkit's double-click.
            click_row_at(&ctx, &mut state, &agreed, ASKS_LIVE, at, 1.0);
            assert!(state.updates_asked.is_some(), "it asks");
            click_row_at(&ctx, &mut state, &agreed, ASKS_LIVE, at, 1.1);
            click_row_at(&ctx, &mut state, &agreed, ASKS_LIVE, at, 1.45);
            assert!(!state.clear_all_asked && state.restart_asked.is_none(), "nothing cleared, nothing restarted");
            assert!(state.updates_asked.is_some(), "still asking");
            // A click of its own, later, answers.
            click_row_at(&ctx, &mut state, &agreed, ASKS_LIVE, at, 3.0);
            assert!(state.clear_all_asked && state.restart_asked == Some(Restart::Cleared));
            // Cancel, double-clicked, in a development build's row: the second click lands on
            // Check Now under it, and checks nothing.
            let ready = fetching(Fetch::Ready { version: "0.9.1".to_owned() });
            let ctx = crate::studio::tests::styled();
            let mut state = crate::home::HomeState::default();
            let at = row_at(&ctx, &mut state, &ready, LIVE, 0.0, Vec::new(), "Update and Restart")
                .expect("the key is drawn");
            click_row_at(&ctx, &mut state, &ready, LIVE, at, 1.0);
            let cancel = row_at(&ctx, &mut state, &ready, LIVE, 2.0, Vec::new(), "Cancel").expect("Cancel under it");
            click_row_at(&ctx, &mut state, &ready, LIVE, cancel, 3.0);
            assert_eq!(state.updates_asked, None, "Cancel");
            assert!(row_at(&ctx, &mut state, &ready, LIVE, 3.05, Vec::new(), "Check Now").is_some());
            click_row_at(&ctx, &mut state, &ready, LIVE, cancel, 3.1);
            assert_eq!(state.menu_asked, None, "Check Now wasn't pressed");
            // On its own, later, it is.
            click_row_at(&ctx, &mut state, &ready, LIVE, cancel, 5.0);
            assert_eq!(state.menu_asked, Some(crate::menubar::Action::CheckForUpdates));
        });
    }

    #[test]
    fn the_questions_keys_say_in_quick_help_what_they_do() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert_eq!(
                hint_of(&Act::ClearAndInstall),
                "Clear the screens, then put the new version in and start SoftPresenter again."
            );
            assert_eq!(hint_of(&Act::KeepScreens), "Leave the screens as they are. Nothing restarts.");
        });
    }
}
