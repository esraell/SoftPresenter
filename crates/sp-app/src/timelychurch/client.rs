//! The requests to a church's TimelyChurch, each a plain function that waits for its answer:
//! they run only on threads of their own (see `sync`), never on the window's.
//!
//! - The device token goes only in the `Authorization: Bearer` header, only to the address the
//!   computer was paired at (TimelyChurch's own, `super::BUILT_IN`, or the testing aid's), with
//!   redirects off (so it never follows one elsewhere), and over HTTPS (plain http only to this
//!   computer, for the test stand-in).
//! - Each request gives up after a while, and a reply may be only so big.
//! - One request at a time for the device, and no more than [`MOST_A_MINUTE`] begun in any minute
//!   ([`Pace`]): TimelyChurch counts 60 a minute for each computer, every answer (304s too).
//! - What went wrong is one of a few [`Problem`]s the caller acts on: disconnected (a 401 or a
//!   403 that says `device_revoked`, the only answer TimelyChurch's file says means pair again),
//!   refused for now (any other 401, with no body or `unauthenticated`, and any other 403: the
//!   church, its subscription or its plan; the token is kept), asked
//!   to wait (429: its `Retry-After`, or its body's `retry_after`; the device then asks nothing
//!   until the wait is over, see `sync`), not reached (the network is down: keep working
//!   offline), the services list not there (404), or another.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::wire::{self, Id, PairReply, PairRequest, ServicesReply, Song, SongUse};

/// How long a request may take, all told.
const TIMEOUT: Duration = Duration::from_secs(20);
/// The most a reply may be, in bytes.
const LARGEST_REPLY: u64 = 8 * 1024 * 1024;

/// What went wrong with a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The computer was disconnected in TimelyChurch (`device_revoked`, in a 401 or a 403, in any
    /// place a code may be): the token is forgotten, and nothing more is asked until it is
    /// paired again.
    Disconnected,
    /// TimelyChurch turned the request down for now (any other 403: `subscription_inactive`,
    /// `plan_feature_missing`…; or a 401 that doesn't say `device_revoked`, which may pass, so the
    /// token isn't thrown away for it): paused. The token is kept, and TimelyChurch is asked again on a
    /// slow clock (`sync::paused_interval`: its `Retry-After` or `max-age` when the 403 gave one,
    /// else every 15 minutes), on Check Now and at the next start; the same token works again
    /// once the church's subscription or plan is back. Its code, if it gave one that is a code,
    /// what to say (its own words, cleaned, or a sentence of ours for the code), and the 403's
    /// `Retry-After` and `max-age`.
    Refused { code: Option<String>, words: String, retry_after: Option<Duration>, max_age: Option<Duration> },
    /// TimelyChurch asked to wait this long (429, or 503 with a Retry-After).
    Wait(Duration),
    /// TimelyChurch couldn't be reached: the network is down, or it is. The services already
    /// made work offline; it is asked again later.
    Unreachable(String),
    /// The services list isn't there (404): TimelyChurch's Worship API is switched off for the
    /// church (every request is a 404 then), or the address isn't the church's. In a sentence
    /// with its status and code (as `Server` and `Other` from an answer: never TimelyChurch's
    /// own words, as these go into the log).
    NotFound(String),
    /// TimelyChurch answered with a problem of its own (5xx): asked again on the backoff, as
    /// when it can't be reached. In a sentence.
    Server(String),
    /// Anything else, in a sentence for the log and the card.
    Other(String),
}

/// What pairing found.
#[derive(Clone, PartialEq, Eq)]
pub struct Paired {
    pub token: String,
    pub church: String,
    /// TimelyChurch's id for the church: its part of the keys (`super::church_part`).
    pub church_id: Id,
    /// What the token may do, when the reply said (see [`wire::SONG_USE_SCOPE`]).
    pub scopes: Option<Vec<String>>,
}

/// Never shows the token.
impl std::fmt::Debug for Paired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Paired")
            .field("church", &self.church)
            .field("church_id", &self.church_id)
            .field("scopes", &self.scopes)
            .finish()
    }
}

/// What the services list said, and how long the answer stays fresh (`Cache-Control: max-age`),
/// when it says.
#[derive(Clone, Debug, PartialEq)]
pub enum Services {
    /// Nothing changed since the list with this ETag (304).
    Unchanged { max_age: Option<Duration> },
    /// The list, its body as sent (kept for the next start), and its ETag if it gave one.
    Fresh { list: ServicesReply, body: String, etag: Option<String>, max_age: Option<Duration> },
}

impl Services {
    /// How long the answer stays fresh, as TimelyChurch said (30 s on a day with a service today
    /// or tomorrow, else 300 s, in December 2026).
    pub fn max_age(&self) -> Option<Duration> {
        match self {
            Services::Unchanged { max_age } | Services::Fresh { max_age, .. } => *max_age,
        }
    }
}

/// The most requests begun in any minute, for one device: TimelyChurch takes 60 a minute from
/// each computer, every answer counted (304s too), so this leaves room.
pub const MOST_A_MINUTE: usize = 50;
/// The minute it counts over.
const PACE_WINDOW: Duration = Duration::from_secs(60);

/// The device's turn to ask TimelyChurch: one request at a time (a check and the song uses' sending
/// take turns, request by request), and no more than [`MOST_A_MINUTE`] begun in any minute. Shared
/// by the connection's threads; the window's thread never waits for it.
#[derive(Debug, Default)]
pub struct Pace {
    /// When the requests of the last minute began, oldest first.
    begun: Mutex<VecDeque<Instant>>,
}

impl Pace {
    /// Waits for the device's turn (another request to end, or the minute to have room), and holds
    /// it until the guard is dropped: hold it for exactly one request.
    pub fn turn(&self) -> MutexGuard<'_, VecDeque<Instant>> {
        let mut begun = self.begun.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(wait) = wait_for_room(&begun, Instant::now(), MOST_A_MINUTE, PACE_WINDOW) {
            std::thread::sleep(wait);
        }
        let now = Instant::now();
        while begun.front().is_some_and(|at| now.saturating_duration_since(*at) >= PACE_WINDOW) {
            begun.pop_front();
        }
        begun.push_back(now);
        begun
    }
}

/// How long to wait before another request may begin, when `most` began in the `window` before
/// `now` (`begun` oldest first); `None`: at once.
pub fn wait_for_room(begun: &VecDeque<Instant>, now: Instant, most: usize, window: Duration) -> Option<Duration> {
    let recent: Vec<Instant> = begun.iter().copied().filter(|at| now.saturating_duration_since(*at) < window).collect();
    if most == 0 || recent.len() < most {
        return None;
    }
    // Room comes when the oldest of the last `most` is a whole window old.
    let oldest = recent[recent.len() - most];
    Some((oldest + window).saturating_duration_since(now)).filter(|wait| !wait.is_zero())
}

/// The `max-age` of a `Cache-Control` header, in seconds (`private, max-age=30, must-revalidate`);
/// `None` when it gives none that reads.
pub fn max_age(cache_control: &str) -> Option<Duration> {
    cache_control.split(',').find_map(|part| {
        let (name, value) = part.split_once('=')?;
        if !name.trim().eq_ignore_ascii_case("max-age") {
            return None;
        }
        value.trim().trim_matches('"').parse::<u64>().ok().map(Duration::from_secs)
    })
}

/// A request's answer: its status, its body, how long it asked to wait, its ETag and how long it
/// stays fresh.
struct Reply {
    status: u16,
    body: String,
    wait: Option<Duration>,
    etag: Option<String>,
    max_age: Option<Duration>,
}

/// The address TimelyChurch is asked at, as the app keeps it: [`super::BUILT_IN`], or the
/// testing aid's in its place, which must be https (its certificate signed by a public authority:
/// ureq checks it against the list of authorities built into the app, not the system's) or
/// plain http to this computer (`127.0.0.1`, `localhost`), where the stand-in runs; `https://`
/// is added when it gives no scheme. A path may follow the host (`/api/v1/worship`); a query, a
/// fragment, or a name or password before the host may not. The error is a sentence.
pub fn base(given: &str) -> Result<String, String> {
    let given = given.trim().trim_end_matches('/');
    let (scheme, rest) = match given.split_once("://") {
        Some((scheme, rest)) => (scheme.to_lowercase(), rest),
        None => ("https".to_owned(), given),
    };
    let (host_and_port, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    let host_and_port = host_and_port.to_lowercase();
    let host = host_and_port.rsplit_once(':').map_or(host_and_port.as_str(), |(host, port)| {
        if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) { host } else { host_and_port.as_str() }
    });
    let local = matches!(host, "127.0.0.1" | "localhost");
    let fit_host = !host.is_empty()
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        && (host.contains('.') || local);
    let fit_path = path.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '~'))
        && !path.split('/').skip(1).any(|part| matches!(part, "" | "." | ".."));
    let fit = fit_host && fit_path;
    match scheme.as_str() {
        "https" if fit => Ok(format!("https://{host_and_port}{path}")),
        "http" if fit && local => Ok(format!("http://{host_and_port}{path}")),
        _ => Err(crate::i18n::t(
            "integrations.timelychurch.testing_address",
            "SOFTPRESENTER_TIMELYCHURCH_URL can't be used: it must be an https:// address, or http:// to this computer (127.0.0.1 or localhost).",
        )
        .to_owned()),
    }
}

/// A request's whole address: the path after the address TimelyChurch is asked at.
pub fn url(base: &str, path: &str) -> String {
    format!("{base}{path}")
}

/// A request to TimelyChurch, and its answer.
fn call(
    base: &str,
    token: Option<&str>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<String>,
) -> Result<Reply, Problem> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .https_only(base.starts_with("https://"))
        .timeout_global(Some(TIMEOUT))
        .user_agent(format!("SoftPresenter/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let url = url(base, path);
    let auth = token.map(|token| format!("Bearer {token}"));
    let sent = if method == "POST" {
        let mut request =
            agent.post(&url).header("Accept", "application/json").header("Content-Type", "application/json");
        if let Some(auth) = &auth {
            request = request.header("Authorization", auth);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send(body.unwrap_or_default())
    } else {
        let mut request = agent.get(&url).header("Accept", "application/json");
        if let Some(auth) = &auth {
            request = request.header("Authorization", auth);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.call()
    };
    let mut response = sent.map_err(|error| Problem::Unreachable(unreachable_words(&error)))?;
    let status = response.status().as_u16();
    let header = |name: &str| response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
    let wait = header("retry-after").and_then(|value| retry_after(&value, jiff::Timestamp::now()));
    let etag = header("etag").filter(|etag| etag.len() <= 200 && !etag.chars().any(char::is_control));
    let max_age = header("cache-control").as_deref().and_then(max_age);
    let body = response.body_mut().with_config().limit(LARGEST_REPLY).read_to_string().unwrap_or_default();
    Ok(Reply { status, body, wait, etag, max_age })
}

/// The time a Retry-After header asks us to wait, as the app waits it: a number of seconds, or
/// the time from `now` until an HTTP date (a date already past is a wait of none).
fn retry_after(value: &str, now: jiff::Timestamp) -> Option<Duration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(seconds_to_wait(seconds));
    }
    let seconds = http_date(value)?.saturating_sub(now.as_second());
    Some(seconds_to_wait(u64::try_from(seconds).unwrap_or(0)))
}

/// An HTTP date, in seconds since 1970, in any of the three ways HTTP writes one: `Sun, 06 Nov
/// 1994 08:49:37 GMT` (RFC 2822's way, which servers send today), and the older `Sunday,
/// 06-Nov-94 08:49:37 GMT` and `Sun Nov  6 08:49:37 1994`.
fn http_date(value: &str) -> Option<i64> {
    if let Ok(date) = jiff::fmt::rfc2822::parse(value) {
        return Some(date.timestamp().as_second());
    }
    // In UTC, each read as a date and a time of day, which reach a day further than a moment does
    // (the last hours of the year 9999).
    let since_1970 = |date: jiff::civil::DateTime| date.duration_since(jiff::civil::date(1970, 1, 1).at(0, 0, 0, 0));
    ["%a, %d %b %Y %H:%M:%S GMT", "%A, %d-%b-%y %H:%M:%S GMT", "%a %b %e %H:%M:%S %Y"]
        .iter()
        .find_map(|format| jiff::civil::DateTime::strptime(format, value).ok())
        .map(|date| since_1970(date).as_secs())
}

/// A wait asked for, in seconds, as the app waits it: a second at least, an hour at most.
fn seconds_to_wait(seconds: u64) -> Duration {
    Duration::from_secs(seconds.clamp(1, 3600))
}

/// Why a request didn't get an answer, in a sentence.
fn unreachable_words(error: &ureq::Error) -> String {
    crate::i18n::tf(
        "integrations.timelychurch.unreachable",
        "TimelyChurch couldn't be reached ({error}).",
        &[("error", &error.to_string())],
    )
}

/// What an answer that isn't the one hoped for means. Only `device_revoked` disconnects (its file:
/// "Only device_revoked means the app must pair again"). Any other 401 (`unauthenticated`, or no
/// body at all, as a proxy or a passing fault may answer) and any other 403 (the church's
/// subscription or plan) pause: the token stays, and TimelyChurch is asked again slowly.
fn trouble(status: u16, body: &str, wait: Option<Duration>, max_age: Option<Duration>) -> Problem {
    match status {
        401 => {
            let refusal = wire::Refusal::read(body);
            if refusal.revoked() {
                return Problem::Disconnected;
            }
            let code = refusal.code().or_else(|| Some("unauthenticated".to_owned()));
            let words = refused_words(code.as_deref(), refusal.message());
            Problem::Refused { code, words, retry_after: wait, max_age }
        }
        403 => {
            let refusal = wire::Refusal::read(body);
            if refusal.revoked() {
                return Problem::Disconnected;
            }
            let code = refusal.code();
            let words = refused_words(code.as_deref(), refusal.message());
            Problem::Refused { code, words, retry_after: wait, max_age }
        }
        // The header says how long; else the body's `retry_after` (TimelyChurch sends both);
        // else a minute.
        429 => {
            let said = || wire::Refusal::read(body).retry_after().map(seconds_to_wait);
            Problem::Wait(wait.or_else(said).unwrap_or(Duration::from_secs(60)))
        }
        503 if wait.is_some() => Problem::Wait(wait.unwrap_or(Duration::from_secs(60))),
        // Its status and its code, never its own words: this sentence goes into the log too, and
        // the log goes into problem reports.
        _ => {
            let said = wire::Refusal::read(body).code().map(|code| format!(": {code}")).unwrap_or_default();
            let words = crate::i18n::tf(
                "integrations.timelychurch.problem",
                "TimelyChurch answered with a problem ({code}{said}).",
                &[("code", &status.to_string()), ("said", &said)],
            );
            if (500..=599).contains(&status) { Problem::Server(words) } else { Problem::Other(words) }
        }
    }
}

/// What a refusal for now (403) says: TimelyChurch's own words, said as its, when it gave any
/// (already cleaned: see `wire::shown`); else a sentence of ours for its code.
pub(super) fn refused_words(code: Option<&str>, message: Option<String>) -> String {
    use crate::i18n::{t, tf};
    if let Some(message) = message {
        return tf("integrations.timelychurch.says", "TimelyChurch says: {message}", &[("message", &message)]);
    }
    match code {
        Some("subscription_inactive") => t(
            "integrations.timelychurch.refused.subscription",
            "Your church's TimelyChurch subscription isn't active, so its services can't come in for now.",
        ),
        Some("plan_feature_missing") => t(
            "integrations.timelychurch.refused.plan",
            "Your church's TimelyChurch plan doesn't include connecting SoftPresenter.",
        ),
        Some("unauthenticated") => t(
            "integrations.timelychurch.refused.unknown",
            "TimelyChurch didn't recognise this computer's connection just now. If it keeps saying so, disconnect here and connect again with a new pairing code.",
        ),
        _ => t("integrations.timelychurch.refused.other", "TimelyChurch turned this computer's requests down for now."),
    }
    .to_owned()
}

/// Pairs this computer with the church: the pairing code an administrator made, for the
/// device's token and the church's name.
pub fn pair(base: &str, request: &PairRequest) -> Result<Paired, Problem> {
    let body = serde_json::to_string(request).unwrap_or_default();
    let Reply { status, body, wait, max_age, .. } = call(base, None, "POST", &wire::pair_path(), &[], Some(body))?;
    match status {
        200 | 201 => {
            let reply: PairReply = serde_json::from_str(&body).unwrap_or_default();
            let token = reply.token.trim().to_owned();
            // A token goes into a header: anything else in it is not a token.
            if token.is_empty() || token.len() > 4096 || !token.chars().all(|c| c.is_ascii_graphic()) {
                return Err(Problem::Other(
                    crate::i18n::t("integrations.timelychurch.no_token", "TimelyChurch's answer had no device token.")
                        .to_owned(),
                ));
            }
            // Every church's computers ask at one address: the church's id tells churches apart.
            let Some(church_id) = reply.church.id.clone().filter(Id::is_number) else {
                return Err(Problem::Other(
                    crate::i18n::t(
                        "integrations.timelychurch.no_church",
                        "TimelyChurch's answer didn't say which church this is.",
                    )
                    .to_owned(),
                ));
            };
            Ok(Paired { token, church: reply.church_name(), church_id, scopes: reply.scopes })
        }
        // The code is unknown, malformed, used or expired: one answer for all. Pairing sends no
        // token, so a 401 is the code too.
        401 | 422 => Err(code_refused()),
        // The church, its subscription or plan, or its five paired apps (`device_limit`), not
        // the code: said as TimelyChurch says it.
        403 => match trouble(status, &body, wait, max_age) {
            refused @ Problem::Refused { .. } => Err(refused),
            _ => Err(code_refused()),
        },
        // Anything else (a 404, a 429, a 5xx) in TimelyChurch's words.
        _ => Err(trouble(status, &body, wait, max_age)),
    }
}

/// TimelyChurch didn't take the pairing code.
pub(super) fn code_refused() -> Problem {
    Problem::Other(
        crate::i18n::t(
            "integrations.timelychurch.code_refused",
            "TimelyChurch didn't take that pairing code. Make a new one in TimelyChurch (Worship › Setlists › Devices) and type it here.",
        )
        .to_owned(),
    )
}

/// The services between two dates (`YYYY-MM-DD`). With `etag`, the list last seen: an
/// unchanged list is only a short answer.
pub fn services(base: &str, token: &str, from: &str, to: &str, etag: Option<&str>) -> Result<Services, Problem> {
    let headers: Vec<(&str, &str)> = etag.map(|etag| ("If-None-Match", etag)).into_iter().collect();
    let Reply { status, body, wait, etag: given, max_age } =
        call(base, Some(token), "GET", &wire::services_path(from, to), &headers, None)?;
    match status {
        304 => Ok(Services::Unchanged { max_age }),
        200 => match ServicesReply::read(&body) {
            Some(list) => Ok(Services::Fresh { list, body, etag: given, max_age }),
            None => Err(Problem::Other(
                crate::i18n::t("integrations.timelychurch.no_services", "TimelyChurch's answer didn't list services.")
                    .to_owned(),
            )),
        },
        // Switched off for the church, every request is a 404 (TimelyChurch, December 2026).
        404 => Err(match trouble(status, &body, wait, max_age) {
            Problem::Other(words) => Problem::NotFound(words),
            other => other,
        }),
        _ => Err(trouble(status, &body, wait, max_age)),
    }
}

/// A song in an arrangement (none: its default), and its body as sent (kept, so the song can
/// be made again later with no network). `None` when TimelyChurch no longer has it (404).
pub fn song(base: &str, token: &str, id: &Id, arrangement: Option<&Id>) -> Result<Option<(Song, String)>, Problem> {
    if !id.is_number() || arrangement.is_some_and(|a| !a.is_number()) {
        return Ok(None);
    }
    let Reply { status, body, wait, max_age, .. } =
        call(base, Some(token), "GET", &wire::song_path(id, arrangement), &[], None)?;
    match status {
        200 => match serde_json::from_str::<Song>(&body) {
            Ok(song) if !song.id.is_empty() => Ok(Some((song, body))),
            _ => Err(Problem::Other(
                crate::i18n::t("integrations.timelychurch.no_song", "TimelyChurch's answer wasn't a song.").to_owned(),
            )),
        },
        404 | 410 => Ok(None),
        _ => Err(trouble(status, &body, wait, max_age)),
    }
}

/// What sending a song use came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    /// TimelyChurch has it (now, or from an earlier try with the same key).
    Recorded,
    /// TimelyChurch won't ever take it as it is (400, 410, 422, or a 403 `insufficient_scope`:
    /// the device may not tell song uses): it is let go, so it isn't sent again and again.
    Refused(String),
    /// A 404: TimelyChurch doesn't know the song, or its Worship API is switched off for the
    /// church (every request is a 404 then). The caller tells them apart (see `sync`).
    NotFound(String),
}

/// Tells TimelyChurch a song was shown, once: `key` is the use's own idempotency key, the same
/// on every try, so a retry never counts twice.
pub fn song_use(base: &str, token: &str, used: &SongUse, key: &str) -> Result<Sent, Problem> {
    // A key longer than TimelyChurch takes would have the whole use refused: it is left out.
    let fits = used.key.as_deref().is_none_or(|sung| sung.chars().count() <= wire::LONGEST_KEY);
    let used = if fits { used.clone() } else { SongUse { key: None, ..used.clone() } };
    let body = serde_json::to_string(&used).unwrap_or_default();
    let headers = [("Idempotency-Key", key)];
    let Reply { status, body, wait, max_age, .. } =
        call(base, Some(token), "POST", &wire::song_uses_path(), &headers, Some(body))?;
    let words = |status: u16, body: &str| match trouble(status, body, wait, max_age) {
        Problem::Other(words) | Problem::Server(words) => words,
        _ => status.to_string(),
    };
    match status {
        // 201, or 200 for the same key and body sent again (`Idempotent-Replay`).
        200..=299 => Ok(Sent::Recorded),
        // The same key with another body. A use's key is made from its service and its song, so
        // TimelyChurch has that song in that service already.
        409 => Ok(Sent::Recorded),
        404 => Ok(Sent::NotFound(words(status, &body))),
        400 | 410 | 422 => Ok(Sent::Refused(words(status, &body))),
        // The device wasn't given the scope for song uses: never taken, and nothing to pause.
        403 if wire::Refusal::read(&body).codes().iter().any(|code| code == "insufficient_scope") => {
            Ok(Sent::Refused("403 insufficient_scope".to_owned()))
        }
        _ => Err(trouble(status, &body, wait, max_age)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_accepts_http_dates() {
        let at = jiff::civil::date(1994, 11, 6).at(8, 49, 0, 0).to_zoned_datetime(jiff::tz::TimeZone::UTC).unwrap();
        let at = at.timestamp();
        let seconds = Duration::from_secs;
        // Both ways round: a date written the way servers write it reads back as itself.
        let later = at.checked_add(jiff::SignedDuration::from_secs(37)).unwrap();
        let written = later.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string();
        assert_eq!(written, "Sun, 06 Nov 1994 08:49:37 GMT");
        assert_eq!(http_date(&written), Some(later.as_second()));
        assert_eq!(retry_after(&written, at), Some(seconds(37)));
        // The two older ways HTTP has of writing one.
        assert_eq!(http_date("Sunday, 06-Nov-94 08:49:37 GMT"), Some(later.as_second()));
        assert_eq!(http_date("Sun Nov  6 08:49:37 1994"), Some(later.as_second()));
        assert_eq!(retry_after("Sunday, 06-Nov-94 08:49:37 GMT", at), Some(seconds(37)));
        assert_eq!(retry_after("Sun Nov  6 08:49:37 1994", at), Some(seconds(37)));
        // A second at least, an hour at most, however far the date is.
        assert_eq!(retry_after("Sun, 06 Nov 1994 08:48:59 GMT", at), Some(seconds(1)));
        assert_eq!(retry_after("Sun, 06 Nov 1994 10:49:00 GMT", at), Some(seconds(3600)));
        assert_eq!(retry_after("Mon, 01 Jan 0001 00:00:00 GMT", at), Some(seconds(1)));
        assert_eq!(retry_after("Fri, 31 Dec 9999 23:59:59 GMT", at), Some(seconds(3600)));
        assert_eq!(retry_after(" 15 ", at), Some(seconds(15)));
        assert_eq!(retry_after("0", at), Some(seconds(1)));
        assert_eq!(retry_after("later", at), None);
        assert_eq!(retry_after("", at), None);
    }
}
