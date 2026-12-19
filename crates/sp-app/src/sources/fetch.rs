//! `fetch`: an HTTP GET every `interval_secs`. The answer's ETag and Last-Modified are sent back
//! (`If-None-Match`, `If-Modified-Since`), so a document that hasn't changed costs a `304` and
//! nothing is set. At most [`Limits::document`] bytes are read (after decompressing), within
//! [`Limits::timeout`] for each step.

use std::time::Duration;

use super::mapping;
use super::net;
use super::run::{Backoff, Ctx, Limits, Tried};
use super::{SourceConfig, Trouble};
use crate::sources::config::Format;

pub fn run(mut ctx: Ctx) {
    let agent = net::fetch_agents(ctx.limits.timeout, ctx.limits.local);
    let interval = Duration::from_secs(ctx.config.interval_secs);
    let mut validators = Validators::default();
    let mut backoff = Backoff::new();
    ctx.connecting();
    while ctx.running() {
        let wait = match step(&agent, &mut ctx, &mut validators) {
            Ok(()) => {
                backoff.reset();
                interval
            }
            Err(trouble) => {
                let wait = backoff.failed();
                ctx.trouble(trouble, wait);
                wait
            }
        };
        if !ctx.wait(wait) {
            break;
        }
    }
}

/// One fetch: values set when the document changed. The validators are kept only once a
/// document was read and mapped, so one that couldn't be is fetched whole again.
fn step(agent: &net::Agents, ctx: &mut Ctx, validators: &mut Validators) -> Result<(), Trouble> {
    match get(agent, &ctx.config, ctx.limits, validators)? {
        Got::NotModified => ctx.heard(),
        Got::Body { bytes, next } => {
            let document = mapping::read(ctx.config.format, &bytes)?;
            let picked = mapping::apply(ctx.config.target(), &ctx.config.map, &document, None);
            *validators = next;
            ctx.values(picked.batch);
        }
    }
    ctx.live(None);
    Ok(())
}

/// What tells the server which version was read last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Validators {
    pub etag: Option<String>,
    pub modified: Option<String>,
}

pub enum Got {
    NotModified,
    Body { bytes: Vec<u8>, next: Validators },
}

/// What the server answers to one GET.
pub fn get(
    agent: &net::Agents,
    config: &SourceConfig,
    limits: Limits,
    validators: &Validators,
) -> Result<Got, Trouble> {
    let url = config.address().map_err(|_| Trouble::Network)?;
    let mut extra: Vec<(&str, String)> = vec![("Accept", accept(config.format).to_owned())];
    if let Some(etag) = &validators.etag {
        extra.push(("If-None-Match", etag.clone()));
    }
    if let Some(modified) = &validators.modified {
        extra.push(("If-Modified-Since", modified.clone()));
    }
    let deadline = std::time::Instant::now() + limits.timeout;
    let mut response = net::get(agent, &url, &config.headers, &extra, Some(deadline))?;
    let status = response.status().as_u16();
    if status == 304 {
        return Ok(Got::NotModified);
    }
    if !(200..300).contains(&status) {
        return Err(Trouble::Status(status));
    }
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty() && value.len() <= 512)
            .map(str::to_owned)
    };
    let next = Validators { etag: header("etag"), modified: header("last-modified") };
    let length = header("content-length").and_then(|length| length.parse::<u64>().ok());
    if length.is_some_and(|length| length > limits.document as u64) {
        return Err(Trouble::TooLarge);
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limits.document as u64)
        .read_to_vec()
        .map_err(|error| net::trouble_of(&error))?;
    Ok(Got::Body { bytes, next })
}

fn accept(format: Format) -> &'static str {
    match format {
        Format::Json => "application/json, */*;q=0.1",
        Format::Csv => "text/csv, */*;q=0.1",
        Format::Xml => "application/xml, text/xml, */*;q=0.1",
        Format::Rss => "application/rss+xml, application/atom+xml, application/xml, */*;q=0.1",
        Format::Text => "text/plain, */*;q=0.1",
    }
}

/// One fetch, for `source test`.
pub fn once(config: &SourceConfig, limits: Limits) -> Result<Tried, Trouble> {
    let agent = net::fetch_agents(limits.timeout, limits.local);
    match get(&agent, config, limits, &Validators::default())? {
        Got::NotModified => Ok(Tried::default()),
        Got::Body { bytes, .. } => {
            let document = mapping::read(config.format, &bytes)?;
            let picked = mapping::apply(config.target(), &config.map, &document, None);
            Ok(Tried { batch: picked.batch, missing: picked.missing, event: None })
        }
    }
}
