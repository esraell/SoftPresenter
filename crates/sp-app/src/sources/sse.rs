//! `sse`: a Server-Sent Events stream, held open. Each event's data is a document in the
//! source's format, and its name (`event:`) picks rules and places a whole document. After a
//! drop the stream is opened again with the last event's id (`Last-Event-ID`), after the
//! backoff or the wait the server asked for (`retry:`), whichever is longer. An event (or a line)
//! bigger than [`Limits::message`] ends the connection; nothing heard for [`Limits::idle`] opens
//! it again.
//!
//! The stream is read on a thread of its own, so that the source looks up every
//! [`Limits::poll`]: whether it was stopped, and to say that its values still hold while nothing
//! new comes. That thread ends with the connection or, once the source has let go of it, at the
//! next line or the idle time.

use std::io::{BufRead, BufReader};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::Duration;

use super::mapping::{self, Picked};
use super::net;
use super::run::{Backoff, Ctx, Limits, Tried};
use super::{SourceConfig, Trouble};

pub fn run(mut ctx: Ctx) {
    let agent = net::stream_agents(ctx.limits.timeout, ctx.limits.idle, ctx.limits.local);
    let mut resume = Resume::default();
    let mut backoff = Backoff::new();
    while ctx.running() {
        ctx.connecting();
        let started = ctx.clock.now();
        let (trouble, heard) = session(&agent, &mut ctx, &mut resume);
        if !ctx.running() {
            break;
        }
        if heard || ctx.clock.now().duration_since(started) >= ctx.limits.settled {
            backoff.reset();
        }
        let wait = backoff.failed().max(resume.retry.unwrap_or_default()).min(Backoff::LONGEST);
        ctx.trouble(trouble, wait);
        if !ctx.wait(wait) {
            break;
        }
    }
}

/// What carries over to the next connection.
#[derive(Debug, Default)]
pub struct Resume {
    pub last_id: Option<String>,
    pub retry: Option<Duration>,
}

/// One connection, until it ends: why, and whether any event came.
fn session(agent: &net::Agents, ctx: &mut Ctx, resume: &mut Resume) -> (Trouble, bool) {
    let opened = open(agent, &ctx.config, resume, None);
    let lines = match opened.and_then(|reader| read_on_its_own(reader, ctx.limits.message)) {
        Ok(lines) => lines,
        Err(trouble) => return (trouble, false),
    };
    ctx.opened();
    let mut heard = false;
    let mut parser = Parser::new(ctx.limits.message, resume.last_id.clone());
    loop {
        if !ctx.running() {
            return (Trouble::Closed, heard);
        }
        let line = match lines.recv_timeout(ctx.limits.poll) {
            Ok(Ok(line)) => line,
            Ok(Err(trouble)) => return (trouble, heard),
            // Quiet, but not for the idle time yet: the thread reading it says so then.
            Err(RecvTimeoutError::Timeout) => {
                ctx.open_still();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return (Trouble::Closed, heard),
        };
        let event = match parser.line(&String::from_utf8_lossy(&line)) {
            Ok(event) => event,
            Err(trouble) => return (trouble, heard),
        };
        resume.last_id.clone_from(&parser.last_id);
        resume.retry = parser.retry;
        ctx.heard();
        if let Some(event) = event {
            heard = true;
            match picked(&ctx.config, &event) {
                Ok(picked) => {
                    ctx.values(picked.batch);
                    ctx.live(None);
                }
                // The connection is fine; this one event couldn't be read.
                Err(trouble) => ctx.live(Some(trouble)),
            }
        }
    }
}

/// How many lines may wait to be taken in before the stream is read no further.
const LINES_WAITING: usize = 4;

/// A line of the stream, or why it can't be read on.
type Line = Result<Vec<u8>, Trouble>;

/// The stream's lines, each as it comes, read on a thread of their own; closed when it ends.
fn read_on_its_own(mut reader: impl BufRead + Send + 'static, most: usize) -> Result<Receiver<Line>, Trouble> {
    let (to, lines) = sync_channel::<Line>(LINES_WAITING);
    let read = move || {
        loop {
            let mut line = Vec::new();
            let read = match read_line(&mut reader, &mut line, most) {
                Ok(true) => Ok(line),
                Ok(false) => return,
                Err(trouble) => Err(trouble),
            };
            let last = read.is_err();
            if to.send(read).is_err() || last {
                return;
            }
        }
    };
    std::thread::Builder::new().name("source stream".to_owned()).spawn(read).map_err(|_| Trouble::Network)?;
    Ok(lines)
}

/// The stream opened: a `200`, read line by line.
fn open(
    agent: &net::Agents,
    config: &SourceConfig,
    resume: &Resume,
    deadline: Option<std::time::Instant>,
) -> Result<BufReader<ureq::BodyReader<'static>>, Trouble> {
    let url = config.address().map_err(|_| Trouble::Network)?;
    let mut extra = vec![("Accept", "text/event-stream".to_owned()), ("Cache-Control", "no-cache".to_owned())];
    // An id a header can carry: visible ASCII, not too long.
    if let Some(id) =
        resume.last_id.as_ref().filter(|id| id.len() <= 256 && id.bytes().all(|b| (b' '..=b'~').contains(&b)))
    {
        extra.push(("Last-Event-ID", id.clone()));
    }
    let response = net::get(agent, &url, &config.headers, &extra, deadline)?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(Trouble::Status(status));
    }
    Ok(BufReader::new(response.into_body().into_reader()))
}

fn picked(config: &SourceConfig, event: &Event) -> Result<Picked, Trouble> {
    let document = mapping::read(config.format, event.data.as_bytes())?;
    Ok(mapping::apply(config.target(), &config.map, &document, Some(&event.name)))
}

/// One line into `line`, without its ending: false at the end of the stream (a last line left
/// without an ending is dropped, as the standard says). A line longer than `most` is
/// [`Trouble::TooLarge`]; a read that waited too long is [`Trouble::Idle`].
pub fn read_line(reader: &mut impl BufRead, line: &mut Vec<u8>, most: usize) -> Result<bool, Trouble> {
    line.clear();
    loop {
        let buffer = match reader.fill_buf() {
            Ok(buffer) => buffer,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(match net::trouble_of_io(&error) {
                    Trouble::TimedOut => Trouble::Idle,
                    trouble => trouble,
                });
            }
        };
        if buffer.is_empty() {
            return Ok(false);
        }
        let (taken, ended) = match buffer.iter().position(|&b| b == b'\n') {
            Some(at) => (at + 1, true),
            None => (buffer.len(), false),
        };
        line.extend_from_slice(&buffer[..taken]);
        reader.consume(taken);
        if line.len() > most.saturating_add(2) {
            return Err(Trouble::TooLarge);
        }
        if ended {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(true);
        }
    }
}

/// An event: its name (`message` when it has none) and its data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub name: String,
    pub data: String,
}

/// Reads an event stream line by line, as the standard describes.
pub struct Parser {
    data: String,
    name: String,
    pub last_id: Option<String>,
    pub retry: Option<Duration>,
    most: usize,
}

impl Parser {
    pub fn new(most: usize, last_id: Option<String>) -> Parser {
        Parser { data: String::new(), name: String::new(), last_id, retry: None, most }
    }

    /// One line, without its ending: an event when a blank line ends one.
    pub fn line(&mut self, line: &str) -> Result<Option<Event>, Trouble> {
        if line.is_empty() {
            let name = std::mem::take(&mut self.name);
            if self.data.is_empty() {
                return Ok(None);
            }
            let mut data = std::mem::take(&mut self.data);
            data.pop();
            let name = if name.is_empty() { "message".to_owned() } else { name };
            return Ok(Some(Event { name, data }));
        }
        if line.starts_with(':') {
            return Ok(None);
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => self.name = value.chars().take(64).collect(),
            "data" => {
                if self.data.len() + value.len() + 1 > self.most {
                    return Err(Trouble::TooLarge);
                }
                self.data.push_str(value);
                self.data.push('\n');
            }
            "id" if !value.contains('\0') && value.len() <= 1024 => self.last_id = Some(value.to_owned()),
            "retry" if !value.is_empty() && value.len() <= 9 && value.bytes().all(|b| b.is_ascii_digit()) => {
                self.retry = value.parse::<u64>().ok().map(Duration::from_millis);
            }
            _ => {}
        }
        Ok(None)
    }
}

/// Waits for the first event, for `source test`: all within [`Limits::timeout`].
pub fn once(config: &SourceConfig, limits: Limits) -> Result<Tried, Trouble> {
    let agent = net::fetch_agents(limits.timeout, limits.local);
    let mut reader = open(&agent, config, &Resume::default(), Some(std::time::Instant::now() + limits.timeout))?;
    let mut parser = Parser::new(limits.message, None);
    let mut line = Vec::new();
    loop {
        if !read_line(&mut reader, &mut line, limits.message)? {
            return Err(Trouble::Closed);
        }
        if let Some(event) = parser.line(&String::from_utf8_lossy(&line))? {
            let picked = picked(config, &event)?;
            return Ok(Tried { batch: picked.batch, missing: picked.missing, event: Some(event.name) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(text: &str, most: usize) -> (Vec<Event>, Parser) {
        let mut parser = Parser::new(most, None);
        let mut reader = std::io::Cursor::new(text.as_bytes().to_vec());
        let mut line = Vec::new();
        let mut found = Vec::new();
        while read_line(&mut reader, &mut line, most).expect("a line") {
            if let Some(event) = parser.line(&String::from_utf8_lossy(&line)).expect("read") {
                found.push(event);
            }
        }
        (found, parser)
    }

    #[test]
    fn events_are_read_as_the_standard_says() {
        let text = ": a comment\r\nretry: 3000\r\nid: 41\r\ndata: {\"raised\":\r\ndata: 5}\r\n\r\nevent: need\ndata:For the Smiths\nid: 42\n\ndata\n\nevent: empty\n\n";
        let (found, parser) = events(text, 1024);
        assert_eq!(
            found,
            [
                Event { name: "message".to_owned(), data: "{\"raised\":\n5}".to_owned() },
                Event { name: "need".to_owned(), data: "For the Smiths".to_owned() },
                Event { name: "message".to_owned(), data: String::new() },
            ]
        );
        assert_eq!(parser.last_id.as_deref(), Some("42"));
        assert_eq!(parser.retry, Some(Duration::from_secs(3)));
    }

    #[test]
    fn an_event_or_a_line_bigger_than_allowed_is_refused() {
        let mut parser = Parser::new(16, None);
        assert_eq!(parser.line("data: 0123456789"), Ok(None));
        assert_eq!(parser.line("data: 0123456789"), Err(Trouble::TooLarge));
        // A line that never ends stops at the limit, however much more is coming.
        let endless = "x".repeat(10_000);
        let mut reader = std::io::BufReader::with_capacity(64, endless.as_bytes());
        assert_eq!(read_line(&mut reader, &mut Vec::new(), 100), Err(Trouble::TooLarge));
        // A last line left without its ending is dropped.
        let mut reader = std::io::Cursor::new(b"data: 1".to_vec());
        assert_eq!(read_line(&mut reader, &mut Vec::new(), 100), Ok(false));
    }
}
