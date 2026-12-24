//! A webhook: each event the output takes, as a signed JSON POST.
//!
//! **The request.** `POST` to the address, with the body `{"id", "at", "event", "data", "by"}`
//! (`id` is the same on each try of one event, and unique, so a receiver can drop a repeat) and the
//! headers `Content-Type: application/json`, `X-SoftPresenter-Event: <name>` and
//! `X-SoftPresenter-Signature: t=<seconds since 1970>,v1=<hex>`, where the hex is HMAC-SHA256,
//! keyed with the output's whole secret (`spwh_…`), of the seconds, a `.`, and the body as sent.
//! A receiver checks the HMAC, and that the seconds are recent, before it trusts the request.
//!
//! **Answers.** Any 2xx is done. A 408, 425, 429 or 5xx, or a network failure, is tried again 1,
//! 5 and 30 seconds later, then given up: counted, and said once in the window until one goes
//! through. A redirect is never followed (a 3xx is given up at once, as are other 4xx), so the
//! address checked is the one sent to. Events wait in the output's line meanwhile (at most 256;
//! the oldest left out past that, and said once). A body over 256 KB is left out.
//!
//! **Where.** The address is `https`, to anywhere, or `http`, to a host written as this
//! computer or its local network. Either way, what the name resolves to is judged as the request
//! connects, on the very addresses it connects to (`reach`): `http` must resolve to the local
//! network only, and neither may resolve to an address nothing is ever sent to (the clouds'
//! metadata addresses, unspecified, multicast or broadcast), nor, for a webhook a remote page set
//! up, to this computer. So a public name can't point `http`
//! at the local network unencrypted, nor a name on the network dodge the rule, nor a name change
//! its answer between a check and the connection. No proxy is used.
//!
//! **The secret** is read from the system's store on this thread, when the first event is sent,
//! and never logged; the request's own error words, which can hold the address, aren't kept.

use std::io;
use std::net::IpAddr;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use super::commands::SECRET_SERVICE;
use super::config::{self, OutputConfig};
use super::reach::{self, Refusal};
use super::run::{Ctx, Trouble, now_ms};

/// When an event that couldn't be sent is tried again, after the try before.
pub const RETRIES: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(5), Duration::from_secs(30)];
/// How long one try may take, all of it.
const TIMEOUT: Duration = Duration::from_secs(10);
/// The biggest body sent.
const MOST_BODY: usize = 256 * 1024;

/// HMAC-SHA256 of `t.body` keyed with the secret, as the signature header has it.
pub fn signature(secret: &str, seconds: u64, body: &[u8]) -> String {
    use aws_lc_rs::hmac;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let mut context = hmac::Context::with_key(&key);
    context.update(seconds.to_string().as_bytes());
    context.update(b".");
    context.update(body);
    let tag = context.sign();
    let hex: String = tag.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    format!("t={seconds},v1={hex}")
}

/// The body for one event, its id `run-seq`.
pub fn body(run: &str, event: &Value) -> Vec<u8> {
    let field = |key: &str| event.get(key).cloned().unwrap_or(Value::Null);
    let seq = event.get("seq").map_or_else(String::new, Value::to_string);
    json!({
        "id": format!("{run}-{seq}"),
        "at": field("at"),
        "event": field("event"),
        "data": field("data"),
        "by": field("by"),
    })
    .to_string()
    .into_bytes()
}

/// Why a request was refused before it connected: what its name resolved to.
#[derive(Debug)]
struct Refused(Refusal);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Refusal::Never => "an address nothing is sent to",
            Refusal::NotLocal => "an address outside the local network",
            Refusal::ThisComputer => "this computer, for an output set up from a remote page",
        })
    }
}

impl std::error::Error for Refused {}

/// Looks the name up, then judges every address found (see the module's notes); ureq connects
/// only to the addresses this hands back.
#[derive(Debug)]
struct Judged {
    is_local: fn(IpAddr) -> bool,
    /// Set up from a remote page: never sent to this computer (`reach::judge_from_page`).
    from_page: bool,
}

impl Resolver for Judged {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let local_only = uri.scheme_str() != Some("https");
        if local_only && !uri.host().is_some_and(crate::sources::net::local_host) {
            return Err(ureq::Error::Io(io::Error::new(io::ErrorKind::PermissionDenied, Refused(Refusal::NotLocal))));
        }
        let found = DefaultResolver::default().resolve(uri, config, timeout)?;
        let ips: Vec<IpAddr> = found.iter().map(|address| address.ip()).collect();
        reach::judge_all(&ips, local_only, self.is_local)
            .and_then(|()| if self.from_page { reach::judge_from_page(&ips, reach::is_this_computer) } else { Ok(()) })
            .map_err(|refusal| ureq::Error::Io(io::Error::new(io::ErrorKind::PermissionDenied, Refused(refusal))))?;
        Ok(found)
    }
}

/// The client: no redirects, no proxy, statuses handed back, each try within `timeout`.
fn agent(timeout: Duration, is_local: fn(IpAddr) -> bool, from_page: bool) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(false)
        .max_redirects(0)
        .timeout_global(Some(timeout))
        .max_response_header_size(64 * 1024)
        .proxy(None)
        .user_agent("SoftPresenter")
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::default(), Judged { is_local, from_page })
}

/// What kind of trouble a request's error is (its words are never kept: they can hold the
/// address), and whether trying again may help.
fn trouble_of(error: &ureq::Error) -> (Trouble, bool) {
    if let ureq::Error::Io(e) = error
        && let Some(refused) = e.get_ref().and_then(|inner| inner.downcast_ref::<Refused>())
    {
        return (refused.0.into(), false);
    }
    use crate::sources::Trouble as Source;
    match crate::sources::net::trouble_of(error) {
        Source::TimedOut => (Trouble::TimedOut, true),
        Source::HostNotFound => (Trouble::NotFound, true),
        Source::Unreached => (Trouble::Unreached, true),
        Source::Tls => (Trouble::Tls, false),
        Source::Redirect => (Trouble::Redirect, false),
        _ => (Trouble::Network, true),
    }
}

/// What one answer means: done, or the trouble and whether to try again.
fn answer(status: u16) -> Result<(), (Trouble, bool)> {
    match status {
        200..=299 => Ok(()),
        300..=399 => Err((Trouble::Redirect, false)),
        408 | 425 | 429 | 500..=599 => Err((Trouble::Status(status), true)),
        _ => Err((Trouble::Status(status), false)),
    }
}

/// Sends one event's body once, signed now.
fn post(agent: &ureq::Agent, url: &str, secret: &str, name: &str, body: &[u8]) -> Result<(), (Trouble, bool)> {
    let mut request = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("X-SoftPresenter-Signature", signature(secret, now_ms() / 1000, body));
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
        request = request.header("X-SoftPresenter-Event", name);
    }
    let response = request.send(body).map_err(|error| trouble_of(&error))?;
    answer(response.status().as_u16())
}

/// A random id for this run of the output, the start of each body's id.
fn run_id() -> String {
    use aws_lc_rs::rand::SecureRandom;
    let mut bytes = [0u8; 6];
    let _ = aws_lc_rs::rand::SystemRandom::new().fill(&mut bytes);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// How long `output test` waits for a webhook's answer.
const TEST_TIMEOUT: Duration = Duration::from_secs(5);

/// `output test` of a webhook: one signed `output.test` event now, tried once, saying what it
/// answered and how long it took (never what it sent back). `by` is who asked, as events have it.
pub fn test(config: &OutputConfig, secrets: &crate::secrets::Store, by: &str) -> Result<String, Trouble> {
    test_with(config, secrets, by, reach::is_local)
}

fn test_with(
    config: &OutputConfig,
    secrets: &crate::secrets::Store,
    by: &str,
    is_local: fn(IpAddr) -> bool,
) -> Result<String, Trouble> {
    let url = config::webhook_url(&config.target).map_err(|_| Trouble::NotLocal)?.text();
    let secret = secrets.get(SECRET_SERVICE, &config.id).ok().flatten().ok_or(Trouble::Secret)?;
    let at = now_ms();
    let event = json!({"type": "event", "seq": "test", "at": at, "event": "output.test",
        "data": {"output": config.id}, "by": {"kind": by}});
    let started = std::time::Instant::now();
    let mut request = agent(TEST_TIMEOUT, is_local, config.from_page)
        .post(url)
        .header("Content-Type", "application/json")
        .header("X-SoftPresenter-Event", "output.test");
    let body = body(&run_id(), &event);
    request = request.header("X-SoftPresenter-Signature", signature(&secret, at / 1000, &body));
    let response = request.send(&body[..]).map_err(|error| trouble_of(&error).0)?;
    let status = response.status().as_u16();
    answer(status).map_err(|(trouble, _)| trouble)?;
    Ok(crate::i18n::tf(
        "outputs.test.webhook_done",
        "{id} answered {status} in {ms} ms.",
        &[("id", &config.id), ("status", &status.to_string()), ("ms", &started.elapsed().as_millis().to_string())],
    ))
}

/// A webhook's thread: until its mailbox is stopped.
pub fn run(ctx: Ctx) {
    run_with(ctx, &RETRIES, reach::is_local);
}

fn run_with(ctx: Ctx, retries: &[Duration], is_local: fn(IpAddr) -> bool) {
    let Ok(url) = config::webhook_url(&ctx.config.target) else {
        ctx.trouble(Trouble::NotLocal);
        return;
    };
    let url = url.text();
    let agent = agent(TIMEOUT, is_local, ctx.config.from_page);
    let run = run_id();
    let mut secret: Option<String> = None;
    while let Some((event, dropped)) = ctx.inbox.next_event() {
        ctx.dropped(dropped);
        let name = event.get("event").and_then(Value::as_str).unwrap_or_default().to_owned();
        let body = body(&run, &event);
        if body.len() > MOST_BODY {
            ctx.gave_up(Trouble::TooBig);
            continue;
        }
        if secret.is_none() {
            secret = ctx.secrets.get(SECRET_SERVICE, &ctx.config.id).ok().flatten();
        }
        let Some(key) = secret.as_deref() else {
            ctx.gave_up(Trouble::Secret);
            continue;
        };
        let mut waits = retries.iter();
        loop {
            match post(&agent, &url, key, &name, &body) {
                Ok(()) => {
                    ctx.sent(1);
                    break;
                }
                Err((trouble, again)) => match waits.next().filter(|_| again) {
                    Some(wait) => {
                        crate::applog::event(
                            "outputs",
                            &format!("{}: {} ({}), trying again", ctx.config.id, name, trouble.code()),
                        );
                        if ctx.inbox.sleep(*wait) {
                            return;
                        }
                    }
                    None => {
                        ctx.gave_up(trouble);
                        break;
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs::config::Kind;
    use crate::outputs::run::{Inbox, Status};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::mpsc;

    /// Worked out apart from this code (Python's `hmac`), so the scheme is what the docs say.
    #[test]
    fn the_signature_is_hmac_sha256_of_seconds_dot_body() {
        assert_eq!(
            signature("spwh_test", 1_700_000_000, br#"{"a":1}"#),
            "t=1700000000,v1=be296ec1883eda28f7c2b33514230ae55231d51adf64be9e6416dcaad7045f2d"
        );
    }

    #[test]
    fn answers_are_read_as_done_again_or_given_up() {
        assert_eq!(answer(200), Ok(()));
        assert_eq!(answer(204), Ok(()));
        assert_eq!(answer(302), Err((Trouble::Redirect, false)));
        assert_eq!(answer(404), Err((Trouble::Status(404), false)));
        assert_eq!(answer(429), Err((Trouble::Status(429), true)));
        assert_eq!(answer(503), Err((Trouble::Status(503), true)));
    }

    #[test]
    fn the_body_keeps_the_event_and_names_it_by_run_and_seq() {
        let event = json!({"type": "event", "seq": 42, "at": 1_700_000_000_000u64, "event": "slide.changed",
            "data": {"slide": 3}, "by": {"kind": "page", "device": "d1"}});
        let body: Value = serde_json::from_slice(&body("ab12cd", &event)).expect("JSON");
        assert_eq!(
            body,
            json!({"id": "ab12cd-42", "at": 1_700_000_000_000u64, "event": "slide.changed",
                "data": {"slide": 3}, "by": {"kind": "page", "device": "d1"}})
        );
    }

    /// One request a listener got: its headers (names in lower case) and body.
    struct Got {
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl Got {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers.iter().find(|(have, _)| have == name).map(|(_, value)| value.as_str())
        }
    }

    /// A listener on this computer answering each request with the next status of `statuses`.
    fn listener(statuses: Vec<u16>) -> (u16, mpsc::Receiver<Got>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
        let port = listener.local_addr().expect("its address").port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for status in statuses {
                let Ok((stream, _)) = listener.accept() else { return };
                let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
                let mut headers = Vec::new();
                let mut line = String::new();
                reader.read_line(&mut line).expect("the request line");
                loop {
                    line.clear();
                    reader.read_line(&mut line).expect("a header");
                    let Some((name, value)) = line.trim_end().split_once(':') else { break };
                    headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
                }
                let length: usize = headers
                    .iter()
                    .find(|(name, _)| name == "content-length")
                    .and_then(|(_, value)| value.parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("the body");
                let mut stream = stream;
                let location = if status == 302 { "Location: http://127.0.0.1:9/elsewhere\r\n" } else { "" };
                let _ =
                    write!(stream, "HTTP/1.1 {status} X\r\n{location}Content-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = tx.send(Got { headers, body });
            }
        });
        (port, rx)
    }

    fn start(
        url: String,
        is_local: fn(IpAddr) -> bool,
    ) -> (Arc<Inbox>, Arc<Status>, std::thread::JoinHandle<()>, std::path::PathBuf) {
        let folder =
            crate::test_folder::folder().join(format!("sp-outputs-webhook-{}-{}", std::process::id(), run_id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let secrets = crate::secrets::Store::TestCopy(folder.clone());
        secrets.set(SECRET_SERVICE, "webhook-1", "spwh_test").expect("kept");
        let config = OutputConfig::new("webhook-1".into(), Kind::Webhook, url);
        let inbox = Arc::new(Inbox::new(&config));
        let status = Arc::new(Status::default());
        let ctx = Ctx {
            config,
            inbox: inbox.clone(),
            status: status.clone(),
            hub: crate::outputs::Hub::for_tests(),
            secrets,
        };
        let fast = [Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10)];
        let thread = std::thread::spawn(move || run_with(ctx, &fast, is_local));
        (inbox, status, thread, folder)
    }

    fn event(seq: u64) -> Arc<Value> {
        Arc::new(
            json!({"type": "event", "seq": seq, "at": 1, "event": "slide.changed", "data": {}, "by": {"kind": "computer"}}),
        )
    }

    #[test]
    fn a_webhook_signs_each_request_and_tries_again_after_a_failure() {
        let (port, got) = listener(vec![200, 503, 500, 200, 302]);
        let (inbox, status, thread, folder) = start(format!("http://127.0.0.1:{port}/hook"), reach::is_local);
        inbox.put_event(event(1));
        let first = got.recv_timeout(Duration::from_secs(5)).expect("a request");
        assert_eq!(first.header("content-type"), Some("application/json"));
        assert_eq!(first.header("x-softpresenter-event"), Some("slide.changed"));
        let signed = first.header("x-softpresenter-signature").expect("signed");
        let seconds: u64 =
            signed.strip_prefix("t=").and_then(|rest| rest.split(',').next()).and_then(|t| t.parse().ok()).expect("t=");
        assert_eq!(signed, signature("spwh_test", seconds, &first.body), "HMAC of t.body with the secret");
        assert!(seconds.abs_diff(now_ms() / 1000) < 30);
        // Two failures, then through: the same body each time.
        inbox.put_event(event(2));
        let tries: Vec<Got> = (0..3).map(|_| got.recv_timeout(Duration::from_secs(5)).expect("a try")).collect();
        assert!(tries.iter().all(|t| t.body == tries[0].body));
        let id =
            serde_json::from_slice::<Value>(&tries[0].body).expect("JSON")["id"].as_str().expect("an id").to_owned();
        assert!(id.ends_with("-2"), "{id}");
        // A redirect is given up at once, never followed.
        inbox.put_event(event(3));
        got.recv_timeout(Duration::from_secs(5)).expect("the redirect");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while status.counts().dropped == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let counts = status.counts();
        assert_eq!((counts.sent, counts.dropped, counts.trouble), (2, 1, Some(Trouble::Redirect)));
        inbox.stop();
        thread.join().expect("stops");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_test_says_what_the_webhook_answered() {
        let (port, got) = listener(vec![204, 500]);
        let folder =
            crate::test_folder::folder().join(format!("sp-outputs-webhook-test-{}-{}", std::process::id(), run_id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let secrets = crate::secrets::Store::TestCopy(folder.clone());
        let config = OutputConfig::new("webhook-1".into(), Kind::Webhook, format!("http://127.0.0.1:{port}/hook"));
        assert_eq!(test(&config, &secrets, "computer"), Err(Trouble::Secret), "no secret kept");
        secrets.set(SECRET_SERVICE, "webhook-1", "spwh_test").expect("kept");
        let said = test(&config, &secrets, "computer").expect("answered");
        assert!(said.starts_with("webhook-1 answered 204 in "), "{said}");
        let request = got.recv_timeout(Duration::from_secs(5)).expect("the request");
        assert_eq!(request.header("x-softpresenter-event"), Some("output.test"));
        let sent: Value = serde_json::from_slice(&request.body).expect("JSON");
        assert_eq!((sent["event"].as_str(), sent["data"]["output"].as_str()), (Some("output.test"), Some("webhook-1")));
        assert_eq!(sent["by"]["kind"], "computer");
        assert_eq!(test(&config, &secrets, "page"), Err(Trouble::Status(500)), "tried once");
        let refused = test_with(&config, &secrets, "computer", |_| false);
        assert_eq!(refused, Err(Trouble::NotLocal));
        // Set up from a remote page, by a name that is this computer: refused before it connects.
        let mut from_page =
            OutputConfig::new("webhook-1".into(), Kind::Webhook, format!("http://localhost:{port}/hook"));
        from_page.from_page = true;
        assert_eq!(test(&from_page, &secrets, "page"), Err(Trouble::ThisComputer));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// What the name resolves to decides, before anything connects: `http` to an address that
    /// isn't local is refused (here this computer, counted as outside for the test).
    #[test]
    fn http_to_an_address_outside_the_network_is_refused_before_it_connects() {
        let (port, got) = listener(vec![200]);
        let (inbox, status, thread, folder) = start(format!("http://127.0.0.1:{port}/hook"), |_| false);
        inbox.put_event(event(1));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while status.counts().dropped == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(status.counts().trouble, Some(Trouble::NotLocal));
        assert!(got.recv_timeout(Duration::from_millis(200)).is_err(), "nothing reached the listener");
        inbox.stop();
        thread.join().expect("stops");
        let _ = std::fs::remove_dir_all(folder);
    }
}
