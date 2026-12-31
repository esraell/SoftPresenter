//! OSC out: what is on screen as OSC 1.0 messages over UDP, to a program on the local network.
//!
//! **The encoding** (OSC 1.0, no library): an address and a type tag string, each a string ended
//! by a zero byte and padded with zeros to a multiple of 4; then the arguments, big-endian: `i`
//! (int32), `f` (float32), `s` (a string, as above), `b` (a blob: its length as int32, its bytes,
//! padded to 4). A bundle is `#bundle`, a time tag (64 bits; 1 means "at once"), then each
//! message after its length as int32.
//!
//! **What is sent:**
//!
//! - `/softpresenter/now/<key>` for each key of `now` the output sends (`--keys`, all unless
//!   given), when it changes: a string as `s`, a whole number as `i` (one too big for 32 bits,
//!   such as a time in milliseconds since 1970, as `s` of its digits), a fraction as `f`, true or
//!   false as `i` 1 or 0, nothing as `s` "", a list as one argument for each entry (an empty list
//!   as `s` ""), anything else as `s` of its JSON;
//! - for each timer, `/softpresenter/timer/<id>/name s`, `…/elapsed_ms i`, `…/left_ms i` (a
//!   countdown), `…/running i`;
//! - for each live value, `/softpresenter/value/<name>`: `f` for a number, `s` for anything else;
//! - each event the output takes (`--events`) as `/softpresenter/event/<name> s`, the event's JSON.
//!
//! A part of an address that isn't a letter, a digit or one of `-._~` is written `%XX`. What one
//! change sends goes as one bundle, or several of at most 1200 bytes each; a message over 60 KB is
//! left out. A timer's times are sent at most `--rate` times a second (10 unless given, at most
//! 30), and only while one runs.
//!
//! **Where:** the target's name is looked up on this thread (again each 30 seconds), and every
//! address it gives must be on the local network (`reach`), and not this computer for an output a
//! remote page set up; the message goes to the one checked.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::config::{self, MOST_RATE, NOW_KEYS, OutputConfig};
use super::reach;
use super::run::{Ctx, Trouble, now_ms, timer_times, timers_running};

/// Where every address starts.
const ROOT: &str = "/softpresenter";
/// The time tag that means "at once".
pub const IMMEDIATELY: u64 = 1;
/// The most bytes in one datagram (well under a usual network's 1500, so nothing is split).
const MOST_DATAGRAM: usize = 1200;
/// The most bytes in one message: more doesn't fit in a UDP datagram.
const MOST_MESSAGE: usize = 60 * 1024;
/// How often a name is looked up again.
const LOOK_AGAIN: Duration = Duration::from_secs(30);
/// How long after a failed send it tries again.
const RETRY: Duration = Duration::from_secs(5);

/// One OSC argument.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Int(i32),
    Float(f32),
    Str(String),
    #[allow(dead_code, reason = "OSC 1.0's blob: encoded and tested, though nothing SoftPresenter sends is one yet")]
    Blob(Vec<u8>),
}

fn pad(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// A string as OSC has it: its bytes (a zero byte in it left out), a zero byte, padded to 4.
fn put_str(out: &mut Vec<u8>, text: &str) {
    out.extend(text.bytes().filter(|byte| *byte != 0));
    out.push(0);
    pad(out);
}

/// One message.
pub fn message(address: &str, args: &[Arg]) -> Vec<u8> {
    let mut out = Vec::with_capacity(address.len() + 8 + args.len() * 8);
    put_str(&mut out, address);
    let tags: String = std::iter::once(',')
        .chain(args.iter().map(|arg| match arg {
            Arg::Int(_) => 'i',
            Arg::Float(_) => 'f',
            Arg::Str(_) => 's',
            Arg::Blob(_) => 'b',
        }))
        .collect();
    put_str(&mut out, &tags);
    for arg in args {
        match arg {
            Arg::Int(int) => out.extend(int.to_be_bytes()),
            Arg::Float(float) => out.extend(float.to_be_bytes()),
            Arg::Str(text) => put_str(&mut out, text),
            Arg::Blob(bytes) => {
                out.extend(i32::try_from(bytes.len()).unwrap_or(i32::MAX).to_be_bytes());
                out.extend(bytes);
                pad(&mut out);
            }
        }
    }
    out
}

/// A bundle of messages (each already encoded) with time tag `time`.
pub fn bundle(time: u64, messages: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + messages.iter().map(|m| m.len() + 4).sum::<usize>());
    put_str(&mut out, "#bundle");
    out.extend(time.to_be_bytes());
    for message in messages {
        out.extend(i32::try_from(message.len()).unwrap_or(i32::MAX).to_be_bytes());
        out.extend(message);
    }
    out
}

/// Messages packed into datagrams in their order: bundles of at most [`MOST_DATAGRAM`] bytes, a
/// message too big for one alone, and none over [`MOST_MESSAGE`] (the count of those left out
/// comes back too).
fn pack(messages: Vec<Vec<u8>>) -> (Vec<Vec<u8>>, u64) {
    const HEAD: usize = 16;
    let mut datagrams = Vec::new();
    let mut current: Vec<Vec<u8>> = Vec::new();
    let mut size = HEAD;
    let mut left_out = 0;
    for message in messages {
        if message.len() > MOST_MESSAGE {
            left_out += 1;
            continue;
        }
        if HEAD + 4 + message.len() > MOST_DATAGRAM {
            if !current.is_empty() {
                datagrams.push(bundle(IMMEDIATELY, &std::mem::take(&mut current)));
                size = HEAD;
            }
            datagrams.push(message);
            continue;
        }
        if size + 4 + message.len() > MOST_DATAGRAM {
            datagrams.push(bundle(IMMEDIATELY, &std::mem::take(&mut current)));
            size = HEAD;
        }
        size += 4 + message.len();
        current.push(message);
    }
    if !current.is_empty() {
        datagrams.push(bundle(IMMEDIATELY, &current));
    }
    (datagrams, left_out)
}

/// A part of an address: letters, digits and `-._~` as they are, every other byte as `%XX` (so a
/// name can't add a part, or a pattern character, to the address).
fn segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    if out.is_empty() { "%00".to_owned() } else { out }
}

/// One entry of a list, or a value, as one argument.
fn arg_of(value: &Value) -> Arg {
    match value {
        Value::Null => Arg::Str(String::new()),
        Value::Bool(yes) => Arg::Int(i32::from(*yes)),
        Value::Number(number) => match (number.as_i64(), number.as_u64()) {
            (Some(int), _) => i32::try_from(int).map_or_else(|_| Arg::Str(int.to_string()), Arg::Int),
            (None, Some(int)) => Arg::Str(int.to_string()),
            _ => Arg::Float(number.as_f64().unwrap_or_default() as f32),
        },
        Value::String(text) => Arg::Str(text.clone()),
        other => Arg::Str(other.to_string()),
    }
}

/// A key of `now` as its arguments: a list as one for each entry.
fn args_of(value: &Value) -> Vec<Arg> {
    match value {
        Value::Array(items) if items.is_empty() => vec![Arg::Str(String::new())],
        Value::Array(items) => items.iter().map(arg_of).collect(),
        other => vec![arg_of(other)],
    }
}

/// A live value: `f` for a number, `s` for anything else.
fn value_arg(value: &Value) -> Arg {
    match value {
        Value::Number(number) => Arg::Float(number.as_f64().unwrap_or_default() as f32),
        Value::String(text) => Arg::Str(text.clone()),
        Value::Null => Arg::Str(String::new()),
        other => Arg::Str(other.to_string()),
    }
}

fn clamp_i32(ms: i64) -> i32 {
    i32::try_from(ms).unwrap_or(if ms < 0 { i32::MIN } else { i32::MAX })
}

/// Every message `now` makes for this output at `at_ms`, as addresses and arguments (what
/// changed is picked out by the sender).
pub fn now_messages(now: &Value, config: &OutputConfig, at_ms: u64) -> Vec<(String, Vec<Arg>)> {
    let mut out = Vec::new();
    for key in NOW_KEYS.iter().copied().filter(|key| config.takes_key(key)) {
        let value = now.get(key).unwrap_or(&Value::Null);
        match key {
            "timers" => {
                for (id, timer) in value.as_object().into_iter().flatten() {
                    let times = timer_times(timer, at_ms);
                    let at = format!("{ROOT}/timer/{}", segment(id));
                    out.push((format!("{at}/name"), vec![Arg::Str(times.name)]));
                    out.push((format!("{at}/elapsed_ms"), vec![Arg::Int(clamp_i32(times.elapsed_ms))]));
                    if let Some(left) = times.left_ms {
                        out.push((format!("{at}/left_ms"), vec![Arg::Int(clamp_i32(left))]));
                    }
                    out.push((format!("{at}/running"), vec![Arg::Int(i32::from(times.running))]));
                }
            }
            "values" => {
                for (name, held) in value.as_object().into_iter().flatten() {
                    out.push((format!("{ROOT}/value/{}", segment(name)), vec![value_arg(held)]));
                }
            }
            _ => out.push((format!("{ROOT}/now/{key}"), args_of(value))),
        }
    }
    out
}

/// An event as its message: `/softpresenter/event/<name>` with the event's JSON.
pub fn event_message(event: &Value) -> Option<(String, Vec<Arg>)> {
    let name = event.get("event")?.as_str()?;
    Some((format!("{ROOT}/event/{}", segment(name)), vec![Arg::Str(event.to_string())]))
}

/// The target, looked up on the sender's thread and judged by what it resolves to.
struct Target {
    host: String,
    port: u16,
    /// Set up from a remote page: never sent to this computer.
    from_page: bool,
    /// Written as an address, so never looked up again.
    literal: bool,
    found: Option<(SocketAddr, Instant)>,
}

impl Target {
    fn new(host: String, port: u16, from_page: bool) -> Target {
        Target { literal: host.parse::<IpAddr>().is_ok(), host, port, from_page, found: None }
    }

    fn addr(&mut self) -> Result<SocketAddr, Trouble> {
        if let Some((addr, at)) = self.found
            && (self.literal || at.elapsed() < LOOK_AGAIN)
        {
            return Ok(addr);
        }
        self.found = None;
        let found: Vec<SocketAddr> =
            (self.host.as_str(), self.port).to_socket_addrs().map_err(|_| Trouble::NotFound)?.collect();
        if found.is_empty() {
            return Err(Trouble::NotFound);
        }
        let ips: Vec<IpAddr> = found.iter().map(SocketAddr::ip).collect();
        reach::judge_all(&ips, true, reach::is_local)?;
        if self.from_page {
            reach::judge_from_page(&ips, reach::is_this_computer)?;
        }
        let addr = found.iter().find(|addr| addr.is_ipv4()).unwrap_or(&found[0]).to_owned();
        self.found = Some((addr, Instant::now()));
        Ok(addr)
    }
}

fn trouble_of_io(error: &std::io::Error) -> Trouble {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::ConnectionRefused => Trouble::Refused,
        ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable | ErrorKind::AddrNotAvailable => Trouble::Unreached,
        ErrorKind::TimedOut => Trouble::TimedOut,
        _ => Trouble::Network,
    }
}

/// The socket it sends from, and sending.
struct Sender {
    target: Target,
    socket: Option<UdpSocket>,
}

impl Sender {
    /// Sends `messages` (encoded) in datagrams: how many went, or why none did.
    fn send(&mut self, messages: Vec<Vec<u8>>) -> Result<(u64, u64), Trouble> {
        let addr = self.target.addr()?;
        let fits = |socket: &UdpSocket| socket.local_addr().is_ok_and(|local| local.is_ipv4() == addr.is_ipv4());
        if !self.socket.as_ref().is_some_and(fits) {
            let any: SocketAddr = if addr.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0u16; 8], 0).into() };
            self.socket = Some(UdpSocket::bind(any).map_err(|e| trouble_of_io(&e))?);
        }
        let Some(socket) = self.socket.as_ref() else { return Err(Trouble::Network) };
        let count = messages.len() as u64;
        let (datagrams, left_out) = pack(messages);
        for datagram in &datagrams {
            socket.send_to(datagram, addr).map_err(|e| trouble_of_io(&e))?;
        }
        Ok((count - left_out, left_out))
    }
}

/// `output test` of an OSC output: one `/softpresenter/test "SoftPresenter"` message now, from a
/// socket of its own, listening a moment for the refusal a computer sends back when nothing
/// listens on the port (OSC itself never answers).
pub fn test(config: &OutputConfig) -> Result<String, Trouble> {
    let (host, port) = config::osc_target(&config.target).map_err(|_| Trouble::NotLocal)?;
    let addr = Target::new(host, port, config.from_page).addr()?;
    let any: SocketAddr = if addr.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0u16; 8], 0).into() };
    let socket = UdpSocket::bind(any).map_err(|e| trouble_of_io(&e))?;
    socket.connect(addr).map_err(|e| trouble_of_io(&e))?;
    socket
        .send(&message(&format!("{ROOT}/test"), &[Arg::Str("SoftPresenter".into())]))
        .map_err(|e| trouble_of_io(&e))?;
    // (Looked for again and again, not with the system's own limit on a read: on Windows such a
    // read may still be finished after its time, into memory used for something else by then.)
    socket.set_nonblocking(true).map_err(|e| trouble_of_io(&e))?;
    let until = Instant::now() + Duration::from_millis(300);
    let mut answer = [0u8; 1500];
    let answered = loop {
        match socket.recv(&mut answer) {
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(5));
            }
            answered => break answered,
        }
    };
    let id = config.id.as_str();
    match answered {
        Ok(_) => Ok(crate::i18n::tf(
            "outputs.test.osc_answered",
            "Sent {id} a test message (/softpresenter/test), and something answered.",
            &[("id", id)],
        )),
        // Windows gives a closed port as a reset connection.
        Err(e) if matches!(e.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::ConnectionReset) => {
            Err(Trouble::Refused)
        }
        Err(_) => Ok(crate::i18n::tf(
            "outputs.test.osc_sent",
            "Sent {id} a test message (/softpresenter/test). OSC gets no answer back, so look in the program that it came.",
            &[("id", id)],
        )),
    }
}

/// Whether an address is a timer's time, which changes on its own while the timer runs and so
/// is sent at the output's rate, not each time something else changes.
fn ticks(address: &str) -> bool {
    address.starts_with(ROOT)
        && address[ROOT.len()..].starts_with("/timer/")
        && (address.ends_with("/elapsed_ms") || address.ends_with("/left_ms"))
}

/// An OSC output's thread: until its mailbox is stopped.
pub fn run(ctx: Ctx) {
    let Ok((host, port)) = config::osc_target(&ctx.config.target) else {
        ctx.trouble(Trouble::NotLocal);
        return;
    };
    let interval = Duration::from_millis(1000 / u64::from(ctx.config.rate().clamp(1, MOST_RATE)));
    let mut sender = Sender { target: Target::new(host, port, ctx.config.from_page), socket: None };
    // What each address was last sent with: only what changes is sent again.
    let mut sent: HashMap<String, Vec<Arg>> = HashMap::new();
    let mut now: Option<Arc<Value>> = None;
    // A change came that isn't sent yet; when the timers' times last went.
    let mut due = false;
    let mut last_tick: Option<Instant> = None;
    let mut retry_at: Option<Instant> = None;
    let ticking = ctx.config.takes_key("timers");
    // The time the timers' times were last sent for.
    let mut sent_ms = 0;
    loop {
        let running = ticking && now.as_deref().is_some_and(|now| timers_running(now, sent_ms));
        let next_tick = running.then(|| last_tick.map_or_else(Instant::now, |last| last + interval));
        let next = if due { Some(Instant::now()) } else { next_tick };
        let until = next.map(|next| retry_at.map_or(next, |retry| retry.max(next)));
        let Some(taken) = ctx.inbox.wait(until) else { return };
        ctx.dropped(taken.dropped);
        if taken.again {
            sent.clear();
            due = true;
        }
        if let Some(new) = taken.now {
            now = Some(new);
            due = true;
        }
        let mut out: Vec<Vec<u8>> = taken
            .events
            .iter()
            .filter_map(|event| event_message(event))
            .map(|(address, args)| message(&address, &args))
            .collect();
        let at = Instant::now();
        let can = retry_at.is_none_or(|retry| at >= retry);
        // As the `now` just taken has them: a timer that has just stopped sends its last times.
        let running = ticking && now.as_deref().is_some_and(|now| timers_running(now, sent_ms));
        // A change goes at once; a running timer's times at most `--rate` times a second.
        let tick = running && last_tick.is_none_or(|last| at >= last + interval);
        if can && (due || tick) {
            if let Some(now) = now.as_deref() {
                let at_ms = now_ms();
                if tick || !running {
                    sent_ms = at_ms;
                }
                let fresh = now_messages(now, &ctx.config, at_ms);
                let addresses: HashSet<&str> = fresh.iter().map(|(address, _)| address.as_str()).collect();
                sent.retain(|address, _| addresses.contains(address.as_str()));
                for (address, args) in fresh {
                    let held = running && !tick && ticks(&address) && sent.contains_key(&address);
                    if !held && sent.get(&address) != Some(&args) {
                        out.push(message(&address, &args));
                        sent.insert(address, args);
                    }
                }
            }
            due = false;
            if tick {
                last_tick = Some(at);
            }
        }
        if out.is_empty() {
            continue;
        }
        match sender.send(out) {
            Ok((count, left_out)) => {
                retry_at = None;
                if left_out > 0 {
                    crate::applog::event(
                        "outputs",
                        &format!("{}: {left_out} OSC messages too big to send", ctx.config.id),
                    );
                }
                ctx.sent(count);
            }
            Err(trouble) => {
                ctx.trouble(trouble);
                // Everything goes again once it can.
                sent.clear();
                due = true;
                retry_at = Some(at + RETRY);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs::config::Kind;
    use serde_json::json;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The OSC 1.0 specification's own examples, byte for byte.
    #[test]
    fn messages_are_encoded_as_the_specification_shows() {
        assert_eq!(
            hex(&message("/oscillator/4/frequency", &[Arg::Float(440.0)])),
            "2f6f7363696c6c61746f722f342f6672657175656e637900".to_owned() + "2c660000" + "43dc0000"
        );
        assert_eq!(
            hex(&message(
                "/foo",
                &[Arg::Int(1000), Arg::Int(-1), Arg::Str("hello".into()), Arg::Float(1.234), Arg::Float(5.678)]
            )),
            "2f666f6f00000000".to_owned()
                + "2c69697366660000"
                + "000003e8"
                + "ffffffff"
                + "68656c6c6f000000"
                + "3f9df3b6"
                + "40b5b22d"
        );
    }

    #[test]
    fn strings_blobs_and_bundles_are_padded_to_four() {
        // "abc" + zero is 4 already; "abcd" needs 4 more zeros.
        assert_eq!(hex(&message("/a", &[Arg::Str("abc".into())])), "2f610000".to_owned() + "2c730000" + "61626300");
        assert_eq!(
            hex(&message("/a", &[Arg::Str("abcd".into())])),
            "2f610000".to_owned() + "2c730000" + "6162636400000000"
        );
        assert_eq!(hex(&message("/a", &[])), "2f6100002c000000");
        assert_eq!(
            hex(&message("/b", &[Arg::Blob(vec![1, 2, 3, 4, 5])])),
            "2f620000".to_owned() + "2c620000" + "00000005" + "0102030405000000"
        );
        // A zero byte in a string would end it early: left out.
        assert_eq!(message("/a", &[Arg::Str("a\0b".into())]), message("/a", &[Arg::Str("ab".into())]));
        let one = message("/a", &[Arg::Int(1)]);
        assert_eq!(
            hex(&bundle(IMMEDIATELY, std::slice::from_ref(&one))),
            "2362756e646c6500".to_owned() + "0000000000000001" + "0000000c" + &hex(&one)
        );
    }

    #[test]
    fn big_sends_are_packed_into_several_bundles_in_order() {
        let messages: Vec<Vec<u8>> =
            (0..100).map(|n| message(&format!("/softpresenter/now/key{n}"), &[Arg::Str("x".repeat(40))])).collect();
        let (datagrams, left_out) = pack(messages.clone());
        assert_eq!(left_out, 0);
        assert!(datagrams.len() > 1);
        assert!(datagrams.iter().all(|datagram| datagram.len() <= MOST_DATAGRAM));
        let mut found = Vec::new();
        for datagram in &datagrams {
            found.extend(decode::bundle(datagram));
        }
        assert_eq!(found, messages, "every message once, in order");
        // One too big for a bundle goes alone, in its place; one too big for UDP is left out.
        let big = message("/big", &[Arg::Str("y".repeat(5000))]);
        let huge = message("/huge", &[Arg::Str("z".repeat(70_000))]);
        let (datagrams, left_out) = pack(vec![messages[0].clone(), big.clone(), huge, messages[1].clone()]);
        assert_eq!(left_out, 1);
        assert_eq!(datagrams.len(), 3);
        assert_eq!(decode::bundle(&datagrams[0]), vec![messages[0].clone()]);
        assert_eq!(datagrams[1], big);
        assert_eq!(decode::bundle(&datagrams[2]), vec![messages[1].clone()]);
    }

    #[test]
    fn address_parts_are_escaped() {
        assert_eq!(segment("slide.changed"), "slide.changed");
        assert_eq!(segment("Offering total"), "Offering%20total");
        assert_eq!(segment("a/b*c?"), "a%2Fb%2Ac%3F");
        assert_eq!(segment("Сбор"), "%D0%A1%D0%B1%D0%BE%D1%80");
        assert_eq!(segment(""), "%00");
    }

    fn osc(keys: &[&str]) -> OutputConfig {
        let mut config = OutputConfig::new("osc-1".into(), Kind::Osc, "127.0.0.1:9000".into());
        config.keys = keys.iter().map(|key| (*key).to_owned()).collect();
        config
    }

    fn now_fixture(at: u64) -> Value {
        json!({
            "song": "Amazing Grace",
            "song_id": "6f1c",
            "slide": 3,
            "slides": 12,
            "words": "Amazing grace\nhow sweet the sound",
            "lines": ["Amazing grace", "how sweet the sound"],
            "words_hidden": false,
            "media_started_at": 1_700_000_000_123u64,
            "props": [],
            "message": null,
            "stage_message": {"text": "Wrap up", "on": true},
            "timers": {
                "t1": {"name": "Sermon", "started_at": at - 4_000, "counted_ms": 6_000, "total_ms": 30_000},
                "t2": {"name": "Up", "started_at": null, "counted_ms": 1_500, "total_ms": null}
            },
            "values": {"Offering total": 1234.5, "Prayer case": "Healing", "Flag": true}
        })
    }

    #[test]
    fn now_is_sent_key_by_key_with_plain_arguments() {
        let at = 1_700_000_010_000;
        let messages: HashMap<String, Vec<Arg>> = now_messages(&now_fixture(at), &osc(&[]), at).into_iter().collect();
        let get = |address: &str| messages.get(address).unwrap_or_else(|| panic!("{address}")).clone();
        assert_eq!(get("/softpresenter/now/song"), vec![Arg::Str("Amazing Grace".into())]);
        assert_eq!(get("/softpresenter/now/slide"), vec![Arg::Int(3)]);
        assert_eq!(get("/softpresenter/now/words_hidden"), vec![Arg::Int(0)]);
        assert_eq!(
            get("/softpresenter/now/lines"),
            vec![Arg::Str("Amazing grace".into()), Arg::Str("how sweet the sound".into())]
        );
        assert_eq!(get("/softpresenter/now/media_started_at"), vec![Arg::Str("1700000000123".into())]);
        assert_eq!(get("/softpresenter/now/props"), vec![Arg::Str(String::new())]);
        assert_eq!(get("/softpresenter/now/message"), vec![Arg::Str(String::new())]);
        assert_eq!(get("/softpresenter/now/group"), vec![Arg::Str(String::new())], "a key not in now is empty");
        assert_eq!(get("/softpresenter/now/stage_message"), vec![Arg::Str(r#"{"on":true,"text":"Wrap up"}"#.into())]);
        assert_eq!(get("/softpresenter/timer/t1/name"), vec![Arg::Str("Sermon".into())]);
        assert_eq!(get("/softpresenter/timer/t1/elapsed_ms"), vec![Arg::Int(10_000)]);
        assert_eq!(get("/softpresenter/timer/t1/left_ms"), vec![Arg::Int(20_000)]);
        assert_eq!(get("/softpresenter/timer/t1/running"), vec![Arg::Int(1)]);
        assert_eq!(get("/softpresenter/timer/t2/elapsed_ms"), vec![Arg::Int(1_500)]);
        assert!(!messages.contains_key("/softpresenter/timer/t2/left_ms"), "counting up has no end");
        assert_eq!(get("/softpresenter/value/Offering%20total"), vec![Arg::Float(1234.5)]);
        assert_eq!(get("/softpresenter/value/Prayer%20case"), vec![Arg::Str("Healing".into())]);
        assert_eq!(get("/softpresenter/value/Flag"), vec![Arg::Str("true".into())]);
        assert!(
            !messages.contains_key("/softpresenter/now/timers") && !messages.contains_key("/softpresenter/now/values")
        );
        // --keys picks the keys.
        let some = now_messages(&now_fixture(at), &osc(&["song", "timers"]), at);
        assert!(
            some.iter().all(
                |(address, _)| address == "/softpresenter/now/song" || address.starts_with("/softpresenter/timer/")
            )
        );
        let event = json!({"type": "event", "seq": 7, "at": at, "event": "slide.changed", "data": {"slide": 3}, "by": {"kind": "computer"}});
        let (address, args) = event_message(&event).expect("a message");
        assert_eq!(address, "/softpresenter/event/slide.changed");
        assert_eq!(args, vec![Arg::Str(event.to_string())]);
        assert!(event_message(&json!({"seq": 1})).is_none());
    }

    /// A small reader of what is sent, for the tests.
    mod decode {
        fn take_str(bytes: &[u8], at: &mut usize) -> String {
            let end = *at + bytes[*at..].iter().position(|b| *b == 0).expect("a zero byte");
            let text = String::from_utf8(bytes[*at..end].to_vec()).expect("UTF-8");
            *at = (end + 4) & !3;
            text
        }

        /// The messages in a bundle.
        pub fn bundle(bytes: &[u8]) -> Vec<Vec<u8>> {
            let mut at = 0;
            assert_eq!(take_str(bytes, &mut at), "#bundle");
            assert_eq!(&bytes[at..at + 8], &1u64.to_be_bytes());
            at += 8;
            let mut out = Vec::new();
            while at < bytes.len() {
                let size = i32::from_be_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) as usize;
                at += 4;
                out.push(bytes[at..at + size].to_vec());
                at += size;
            }
            out
        }

        /// A message's address and its string or int arguments, as text.
        pub fn message(bytes: &[u8]) -> (String, Vec<String>) {
            let mut at = 0;
            let address = take_str(bytes, &mut at);
            let tags = take_str(bytes, &mut at);
            let mut args = Vec::new();
            for tag in tags.chars().skip(1) {
                match tag {
                    's' => args.push(take_str(bytes, &mut at)),
                    'i' => {
                        args.push(i32::from_be_bytes(bytes[at..at + 4].try_into().expect("4")).to_string());
                        at += 4;
                    }
                    'f' => {
                        args.push(f32::from_be_bytes(bytes[at..at + 4].try_into().expect("4")).to_string());
                        at += 4;
                    }
                    other => panic!("tag {other}"),
                }
            }
            (address, args)
        }
    }

    /// The sender, against a listener on this computer: what changed is sent, and a running
    /// timer ticks at the rate.
    #[test]
    fn an_osc_output_sends_to_a_listener_what_changes() {
        use crate::outputs::run::{Inbox, Status};
        let listener = UdpSocket::bind("127.0.0.1:0").expect("a socket");
        listener.set_read_timeout(Some(Duration::from_secs(5))).expect("a timeout");
        let port = listener.local_addr().expect("its address").port();
        let mut config = OutputConfig::new("osc-1".into(), Kind::Osc, format!("127.0.0.1:{port}"));
        config.keys = vec!["song".into(), "slide".into(), "timers".into()];
        config.rate = Some(20);
        let inbox = Arc::new(Inbox::new(&config));
        let ctx = Ctx {
            config,
            inbox: inbox.clone(),
            status: Arc::new(Status::default()),
            hub: crate::outputs::Hub::for_tests(),
            secrets: crate::secrets::Store::TestCopy(crate::test_folder::folder()),
        };
        let status = ctx.status.clone();
        let thread = std::thread::spawn(move || run(ctx));
        let receive = || {
            let mut buffer = [0u8; 2048];
            let size = listener.recv(&mut buffer).expect("a datagram");
            decode::bundle(&buffer[..size]).iter().map(|m| decode::message(m)).collect::<Vec<_>>()
        };
        inbox.put_now(Arc::new(json!({"song": "Amazing Grace", "slide": 1})));
        let first = receive();
        assert!(first.contains(&("/softpresenter/now/song".into(), vec!["Amazing Grace".into()])), "{first:?}");
        assert!(first.contains(&("/softpresenter/now/slide".into(), vec!["1".into()])));
        inbox.put_now(Arc::new(json!({"song": "Amazing Grace", "slide": 2})));
        assert_eq!(receive(), vec![("/softpresenter/now/slide".into(), vec!["2".into()])], "only what changed");
        let started = now_ms() - 1_000;
        inbox.put_now(Arc::new(json!({"song": "Amazing Grace", "slide": 2,
            "timers": {"t1": {"name": "Sermon", "started_at": started, "counted_ms": 0, "total_ms": 60_000}}})));
        let with_timer = receive();
        assert!(with_timer.iter().any(|(address, _)| address == "/softpresenter/timer/t1/name"), "{with_timer:?}");
        let ticked = Instant::now();
        let tick = receive();
        let gap = ticked.elapsed();
        assert!(tick.iter().all(|(address, _)| address.ends_with("_ms")), "a tick sends the times: {tick:?}");
        assert!(gap < Duration::from_millis(1000), "ticks at the rate, not once a second: {gap:?}");
        inbox.stop();
        thread.join().expect("the thread ends at the stop");
        assert!(status.counts().sent >= 5 && status.counts().trouble.is_none());
    }

    #[test]
    fn a_test_message_reaches_a_listener_and_a_closed_port_is_told() {
        let listener = UdpSocket::bind(("127.0.0.1", crate::test_ports::free())).expect("a socket");
        listener.set_read_timeout(Some(Duration::from_secs(5))).expect("a timeout");
        let port = listener.local_addr().expect("its address").port();
        let config = OutputConfig::new("osc-1".into(), Kind::Osc, format!("127.0.0.1:{port}"));
        let said = test(&config).expect("sent");
        assert!(said.contains("osc-1") && !said.contains("127.0.0.1"), "{said}");
        let mut buffer = [0u8; 256];
        let size = listener.recv(&mut buffer).expect("the test message");
        assert_eq!(decode::message(&buffer[..size]), ("/softpresenter/test".into(), vec!["SoftPresenter".into()]));
        drop(listener);
        // The port is closed now: this computer says so (on the systems that tell a sender).
        match test(&config) {
            Err(trouble) => assert_eq!(trouble, Trouble::Refused),
            Ok(said) => assert!(said.contains("no answer"), "{said}"),
        }
        let outside = OutputConfig::new("osc-2".into(), Kind::Osc, "8.8.8.8:9000".into());
        assert!(test(&outside).is_err(), "never sent outside the network");
    }

    /// The rate holds back a timer's ticking times only: a slide change at `--rate 1` still
    /// goes at once.
    #[test]
    fn a_change_goes_at_once_whatever_the_rate() {
        use crate::outputs::run::{Inbox, Status};
        assert!(ticks("/softpresenter/timer/t1/left_ms") && ticks("/softpresenter/timer/t1/elapsed_ms"));
        assert!(!ticks("/softpresenter/timer/t1/name") && !ticks("/softpresenter/now/media_duration_ms"));
        let listener = UdpSocket::bind("127.0.0.1:0").expect("a socket");
        listener.set_read_timeout(Some(Duration::from_secs(5))).expect("a timeout");
        let port = listener.local_addr().expect("its address").port();
        let mut config = OutputConfig::new("osc-1".into(), Kind::Osc, format!("127.0.0.1:{port}"));
        config.keys = vec!["slide".into(), "timers".into()];
        config.rate = Some(1);
        let inbox = Arc::new(Inbox::new(&config));
        let ctx = Ctx {
            config,
            inbox: inbox.clone(),
            status: Arc::new(Status::default()),
            hub: crate::outputs::Hub::for_tests(),
            secrets: crate::secrets::Store::TestCopy(crate::test_folder::folder()),
        };
        let thread = std::thread::spawn(move || run(ctx));
        let mut buffer = [0u8; 4096];
        let started = now_ms() - 5_000;
        let with = |slide: u64| {
            Arc::new(json!({"slide": slide,
                "timers": {"t1": {"name": "Sermon", "started_at": started, "counted_ms": 0, "total_ms": 600_000}}}))
        };
        inbox.put_now(with(1));
        listener.recv(&mut buffer).expect("the first send");
        std::thread::sleep(Duration::from_millis(50));
        let changed = Instant::now();
        inbox.put_now(with(2));
        let size = listener.recv(&mut buffer).expect("the change");
        assert!(changed.elapsed() < Duration::from_millis(500), "{:?}", changed.elapsed());
        let messages: Vec<_> = decode::bundle(&buffer[..size]).iter().map(|m| decode::message(m)).collect();
        assert_eq!(
            messages,
            vec![("/softpresenter/now/slide".to_owned(), vec!["2".to_owned()])],
            "times held to the rate"
        );
        // A timer that stops sends its last times at once, not at the next tick.
        let stopped = Arc::new(json!({"slide": 2,
            "timers": {"t1": {"name": "Sermon", "started_at": null, "counted_ms": 7_000, "total_ms": 600_000}}}));
        let changed = Instant::now();
        inbox.put_now(stopped);
        let size = listener.recv(&mut buffer).expect("the stop");
        assert!(changed.elapsed() < Duration::from_millis(500), "{:?}", changed.elapsed());
        let messages: Vec<_> = decode::bundle(&buffer[..size]).iter().map(|m| decode::message(m)).collect();
        assert!(
            messages.contains(&("/softpresenter/timer/t1/elapsed_ms".to_owned(), vec!["7000".to_owned()])),
            "{messages:?}"
        );
        assert!(
            messages.contains(&("/softpresenter/timer/t1/running".to_owned(), vec!["0".to_owned()])),
            "{messages:?}"
        );
        inbox.stop();
        thread.join().expect("stops");
    }

    #[test]
    fn an_osc_output_refuses_a_name_outside_the_network() {
        let mut target = Target::new("8.8.8.8".into(), 9000, false);
        assert_eq!(target.addr(), Err(Trouble::NotLocal));
        let mut target = Target::new("224.0.0.1".into(), 9000, false);
        assert_eq!(target.addr(), Err(Trouble::Never));
        let mut target = Target::new("127.0.0.1".into(), 9000, false);
        assert!(target.addr().is_ok());
        // Set up from a remote page, never to this computer, however its name is written: judged on
        // what it resolves to as it is sent.
        for host in ["127.0.0.1", "localhost", "::1"] {
            let mut target = Target::new(host.into(), 9000, true);
            assert_eq!(target.addr(), Err(Trouble::ThisComputer), "{host}");
        }
    }

    /// An output a page set up and the computer's own test of it: refused as it is sent, before
    /// anything goes, when its name turns out to be this computer.
    #[test]
    fn an_osc_output_a_page_set_up_never_sends_to_this_computer() {
        let listener = UdpSocket::bind("127.0.0.1:0").expect("a socket");
        let port = listener.local_addr().expect("its address").port();
        let mut config =
            OutputConfig::new("osc-1".into(), crate::outputs::config::Kind::Osc, format!("localhost:{port}"));
        config.from_page = true;
        assert_eq!(test(&config), Err(Trouble::ThisComputer));
        config.from_page = false;
        assert!(test(&config).is_ok(), "set up at the computer, it may");
    }
}
