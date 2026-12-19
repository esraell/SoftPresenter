//! Web addresses and the HTTP side the sources share: reading an address, following a
//! redirect only where it is allowed, hiding what looks like a key, and saying what went wrong
//! as one of a closed list of troubles (never the network library's own words, which can carry
//! the address and so a token).

use std::time::Duration;

use super::Trouble;
use super::config::Header;

/// The most redirects one request follows.
pub const MOST_HOPS: usize = 3;
/// The longest address taken.
pub const LONGEST_URL: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
    Ws,
    Wss,
}

impl Scheme {
    fn word(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
            Scheme::Ws => "ws",
            Scheme::Wss => "wss",
        }
    }

    fn default_port(self) -> u16 {
        match self {
            Scheme::Http | Scheme::Ws => 80,
            Scheme::Https | Scheme::Wss => 443,
        }
    }

    pub fn is_secure(self) -> bool {
        matches!(self, Scheme::Https | Scheme::Wss)
    }

    pub fn is_web(self) -> bool {
        matches!(self, Scheme::Http | Scheme::Https)
    }
}

/// Why an address can't be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlProblem {
    /// Not http, https, ws or wss.
    Scheme,
    /// A user name or password in the address.
    UserInfo,
    /// Anything else: no host, spaces, letters outside ASCII, a bad port, too long.
    Bad,
}

/// An address, taken apart: only what the sources need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: Scheme,
    /// The host, lower case, without the brackets of an IPv6 address.
    pub host: String,
    pub port: u16,
    /// The path and the query, starting with `/`. The fragment is dropped.
    pub path: String,
}

impl Url {
    pub fn parse(text: &str) -> Result<Url, UrlProblem> {
        let text = text.trim();
        if text.is_empty() || text.len() > LONGEST_URL || text.chars().any(|c| !c.is_ascii_graphic()) {
            return Err(UrlProblem::Bad);
        }
        let (scheme, rest) = text.split_once("://").ok_or(UrlProblem::Bad)?;
        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            "ws" => Scheme::Ws,
            "wss" => Scheme::Wss,
            _ => return Err(UrlProblem::Scheme),
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        if authority.contains('@') {
            return Err(UrlProblem::UserInfo);
        }
        let (host, port) = if let Some(inside) = authority.strip_prefix('[') {
            let (host, after) = inside.split_once(']').ok_or(UrlProblem::Bad)?;
            if host.parse::<std::net::Ipv6Addr>().is_err() {
                return Err(UrlProblem::Bad);
            }
            (host, after.strip_prefix(':'))
        } else {
            match authority.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            }
        };
        if host.is_empty()
            || (!authority.starts_with('[') && !host.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c)))
        {
            return Err(UrlProblem::Bad);
        }
        let port = match port {
            None => scheme.default_port(),
            Some(digits) if !digits.is_empty() && digits.len() <= 5 && digits.bytes().all(|b| b.is_ascii_digit()) => {
                digits.parse::<u16>().ok().filter(|port| *port != 0).ok_or(UrlProblem::Bad)?
            }
            Some(_) => return Err(UrlProblem::Bad),
        };
        let path = path.split('#').next().unwrap_or_default();
        let path = if path.starts_with('/') { path.to_owned() } else { format!("/{path}") };
        Ok(Url { scheme, host: host.to_ascii_lowercase(), port, path })
    }

    fn authority(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == self.scheme.default_port() { host } else { format!("{host}:{}", self.port) }
    }

    /// The address written out again.
    pub fn text(&self) -> String {
        format!("{}://{}{}", self.scheme.word(), self.authority(), self.path)
    }

    /// The same scheme, host and port: where a source's own headers may be sent.
    pub fn same_origin(&self, other: &Url) -> bool {
        self.scheme == other.scheme && self.host == other.host && self.port == other.port
    }

    /// Where a redirect's `Location` points, from this address.
    pub fn join(&self, location: &str) -> Result<Url, UrlProblem> {
        let location = location.trim();
        let scheme = location.split_once("://").map(|(scheme, _)| scheme).unwrap_or_default();
        if !scheme.is_empty() && scheme.bytes().all(|b| b.is_ascii_alphabetic()) {
            return Url::parse(location);
        }
        if let Some(rest) = location.strip_prefix("//") {
            return Url::parse(&format!("{}://{rest}", self.scheme.word()));
        }
        let base = format!("{}://{}", self.scheme.word(), self.authority());
        if location.starts_with('/') {
            return Url::parse(&format!("{base}{location}"));
        }
        let path = self.path.split('?').next().unwrap_or("/");
        let folder = &path[..path.rfind('/').map_or(0, |at| at + 1)];
        Url::parse(&format!("{base}{folder}{location}"))
    }

    /// A host that is this computer or on its own network, by its name or address: what a
    /// redirect from somewhere else may not send a source to.
    pub fn is_local(&self) -> bool {
        let host = self.host.as_str();
        // What a web page box and a picture a value names count as local, too: a shared address
        // (100.64.0.0/10, as Tailscale's), a local address behind NAT64, a `.lan` or `.internal` name.
        if sp_video::web::is_local_host(host) {
            return true;
        }
        if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") || !host.contains('.') {
            // A name without a dot is a name on the local network.
            return host.parse::<std::net::Ipv6Addr>().map_or(true, |ip| local_ip(ip.into()));
        }
        // No name on the internet ends in a number, so a host that does is an address. One the
        // parser refuses (127.1, 0x7f.1, 017.0.0.1) may still be read as one by the system's
        // resolver: counted as local, so nothing is sent there from outside.
        let last = host.rsplit('.').next().unwrap_or_default();
        if last.bytes().all(|byte| byte.is_ascii_digit()) || last.starts_with("0x") {
            return host.parse::<std::net::IpAddr>().map_or(true, local_ip);
        }
        false
    }

    /// The address as lists and the status show it: anything in it that looks like a key (a
    /// query value named like one, or a long string of letters and digits) is `***`.
    pub fn redacted(&self) -> String {
        let (path, query) = match self.path.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (self.path.as_str(), None),
        };
        let path: Vec<String> = path
            .split('/')
            .map(|part| if looks_like_a_key(part) { HIDDEN.to_owned() } else { part.to_owned() })
            .collect();
        let mut out = format!("{}://{}{}", self.scheme.word(), self.authority(), path.join("/"));
        if let Some(query) = query {
            let pairs: Vec<String> = query
                .split('&')
                .map(|pair| match pair.split_once('=') {
                    Some((name, value)) if secret_name(name) || looks_like_a_key(value) => format!("{name}={HIDDEN}"),
                    _ if looks_like_a_key(pair) => HIDDEN.to_owned(),
                    _ => pair.to_owned(),
                })
                .collect();
            out.push('?');
            out.push_str(&pairs.join("&"));
        }
        out
    }
}

/// What stands in for a hidden secret.
pub const HIDDEN: &str = "***";

/// A header or query name that carries a secret.
pub fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["auth", "token", "key", "secret", "pass", "signature", "sig", "session", "cookie", "credential", "bearer"]
        .iter()
        .any(|word| name.contains(word))
}

/// A long run of letters, digits and the marks keys are written with, holding both letters
/// and digits: how a key, a token or a shared link's code looks.
fn looks_like_a_key(text: &str) -> bool {
    text.len() >= 24
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~%+=".contains(&b))
        && text.bytes().any(|b| b.is_ascii_digit())
        && text.bytes().any(|b| b.is_ascii_alphabetic())
}

fn local_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ip) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified() || ip.octets()[0] == 0
        }
        std::net::IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || ip.to_ipv4_mapped().is_some_and(|v4| local_ip(v4.into()))
        }
    }
}

/// The client for a fetch: each request within `timeout` (and the whole of one, redirects
/// included, within the deadline [`get`] is given), no redirects of its own (they are followed
/// there), statuses handed back rather than made errors, no cookies.
pub fn fetch_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(false)
        .max_redirects(0)
        .timeout_global(Some(timeout))
        .max_response_header_size(64 * 1024)
        .user_agent("SoftPresenter")
        .build()
        .into()
}

/// The client for a stream (SSE): connecting and the answer's headers within `timeout`, then
/// no limit on the whole body, only on the silence between two reads (`idle`).
pub fn stream_agent(timeout: Duration, idle: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(false)
        .max_redirects(0)
        .timeout_resolve(Some(timeout))
        .timeout_connect(Some(timeout))
        .timeout_send_request(Some(timeout))
        .timeout_recv_response(Some(timeout))
        .timeout_per_read(Some(idle))
        .max_response_header_size(64 * 1024)
        .user_agent("SoftPresenter")
        .build()
        .into()
}

/// A GET of `start`, following at most [`MOST_HOPS`] redirects: only to http or https, never
/// from https to http, never from somewhere else to this computer's own network, and with the
/// source's own `headers` sent only to the address's own origin. `extra` headers (the caching
/// and stream headers SoftPresenter sets, which hold nothing secret) go to every step. With a
/// `deadline`, every step, and the reading of the last answer's body, ends by then.
pub fn get(
    agent: &ureq::Agent,
    start: &Url,
    headers: &[Header],
    extra: &[(&str, String)],
    deadline: Option<std::time::Instant>,
) -> Result<ureq::http::Response<ureq::Body>, Trouble> {
    let mut url = start.clone();
    for _ in 0..=MOST_HOPS {
        let mut request = agent.get(url.text());
        if let Some(deadline) = deadline {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(Trouble::TimedOut);
            }
            request = request.config().timeout_global(Some(left)).build();
        }
        if url.same_origin(start) {
            for header in headers {
                request = request.header(header.name.as_str(), header.value.as_str());
            }
        }
        for (name, value) in extra {
            request = request.header(*name, value.as_str());
        }
        let response = request.call().map_err(|error| trouble_of(&error))?;
        if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(response);
        }
        let next = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .and_then(|location| url.join(location).ok())
            .ok_or(Trouble::Redirect)?;
        if !redirect_allowed(&url, &next) {
            return Err(Trouble::Redirect);
        }
        url = next;
    }
    Err(Trouble::Redirect)
}

/// Whether a redirect from `from` to `to` is followed.
pub fn redirect_allowed(from: &Url, to: &Url) -> bool {
    to.scheme.is_web() && !(from.scheme.is_secure() && !to.scheme.is_secure()) && (from.is_local() || !to.is_local())
}

/// What kind of trouble a network error is. Its own words are never kept: they can hold the
/// address, and so a token in it.
pub fn trouble_of(error: &ureq::Error) -> Trouble {
    match error {
        ureq::Error::Timeout(_) => Trouble::TimedOut,
        ureq::Error::HostNotFound => Trouble::HostNotFound,
        ureq::Error::ConnectionFailed => Trouble::Unreached,
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) => Trouble::Tls,
        ureq::Error::BodyExceedsLimit(_) | ureq::Error::LargeResponseHeader(..) => Trouble::TooLarge,
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => Trouble::Redirect,
        ureq::Error::Io(error) => trouble_of_io(error),
        _ => Trouble::Network,
    }
}

/// The same for an I/O error, from a socket or from reading a body (which wraps ureq's own).
pub fn trouble_of_io(error: &std::io::Error) -> Trouble {
    use std::io::ErrorKind as Kind;
    use tokio_rustls::rustls;
    if let Some(inner) = error.get_ref() {
        if inner.downcast_ref::<rustls::Error>().is_some() {
            return Trouble::Tls;
        }
        if let Some(inner) = inner.downcast_ref::<ureq::Error>() {
            return trouble_of(inner);
        }
    }
    match error.kind() {
        Kind::TimedOut | Kind::WouldBlock => Trouble::TimedOut,
        Kind::ConnectionRefused
        | Kind::NetworkUnreachable
        | Kind::HostUnreachable
        | Kind::NetworkDown
        | Kind::AddrNotAvailable
        | Kind::NotConnected => Trouble::Unreached,
        Kind::ConnectionReset | Kind::ConnectionAborted | Kind::UnexpectedEof | Kind::BrokenPipe => Trouble::Closed,
        _ => Trouble::Network,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_and_written_back() {
        let url = Url::parse("HTTPS://Example.ORG/feed?x=1#top").expect("an address");
        assert_eq!(
            (url.scheme, url.host.as_str(), url.port, url.path.as_str()),
            (Scheme::Https, "example.org", 443, "/feed?x=1")
        );
        assert_eq!(url.text(), "https://example.org/feed?x=1");
        let url = Url::parse("ws://127.0.0.1:8080").expect("an address");
        assert_eq!((url.port, url.path.as_str()), (8080, "/"));
        assert_eq!(url.text(), "ws://127.0.0.1:8080/");
        let url = Url::parse("http://[::1]:9/x").expect("an address");
        assert_eq!((url.host.as_str(), url.text().as_str()), ("::1", "http://[::1]:9/x"));
    }

    #[test]
    fn addresses_sources_cant_use_are_refused() {
        assert_eq!(Url::parse("ftp://example.org/"), Err(UrlProblem::Scheme));
        assert_eq!(Url::parse("file:///etc/passwd"), Err(UrlProblem::Scheme));
        assert_eq!(Url::parse("https://user:pass@example.org/"), Err(UrlProblem::UserInfo));
        for bad in [
            "",
            "example.org",
            "https://",
            "https://exa mple.org/",
            "https://example.org:0/",
            "https://example.org:99999/",
            "https://example.org:8a/",
            "https://bücher.example/",
            "https://[nothost]/",
            "https://example.org/\r\nX: y",
        ] {
            assert_eq!(Url::parse(bad), Err(UrlProblem::Bad), "{bad:?}");
        }
        assert_eq!(Url::parse(&format!("https://example.org/{}", "a".repeat(LONGEST_URL))), Err(UrlProblem::Bad));
    }

    #[test]
    fn redirects_are_joined_to_where_they_came_from() {
        let base = Url::parse("https://example.org/a/b.csv?x=1").expect("an address");
        assert_eq!(base.join("c.csv").expect("joined").text(), "https://example.org/a/c.csv");
        assert_eq!(base.join("/d").expect("joined").text(), "https://example.org/d");
        assert_eq!(base.join("//cdn.example.net/e").expect("joined").text(), "https://cdn.example.net/e");
        assert_eq!(base.join("http://other.example/f").expect("joined").text(), "http://other.example/f");
    }

    #[test]
    fn redirects_go_only_where_they_are_allowed() {
        let url = |text: &str| Url::parse(text).expect("an address");
        let public = url("https://example.org/x");
        assert!(redirect_allowed(&public, &url("https://cdn.example.net/y")));
        assert!(!redirect_allowed(&public, &url("http://example.org/x")), "never from https to http");
        assert!(!redirect_allowed(&public, &url("ws://example.org/x")));
        for local in [
            "https://localhost/",
            "https://127.0.0.1/",
            "https://10.1.2.3/",
            "https://192.168.1.5/",
            "https://[::1]/",
            "https://router/",
            "https://nas.local/",
            "https://169.254.169.254/",
            "https://127.1/",
            "https://0x7f.0.0.1/",
            "https://017.0.0.1/",
        ] {
            assert!(url(local).is_local(), "{local}");
            assert!(!redirect_allowed(&public, &url(local)), "{local}");
        }
        // A source on the church's own network may be sent on within it.
        assert!(redirect_allowed(&url("http://192.168.1.5/a"), &url("http://192.168.1.6/b")));
        assert!(!url("https://8.8.8.8/").is_local() && !url("https://example.org/").is_local());
    }

    /// A redirect from outside never reaches what the pictures values name count as local
    /// either: a shared address (Tailscale's 100.64.0.0/10), a local address behind NAT64, or a
    /// `.lan`, `.internal` or `.home.arpa` name.
    #[test]
    fn a_redirect_from_outside_never_reaches_a_shared_or_nat64_address_or_a_home_name() {
        let url = |text: &str| Url::parse(text).expect("an address");
        let public = url("https://example.org/x");
        for local in [
            "http://100.100.100.100/",
            "http://100.64.0.1:8080/",
            "http://100.127.255.254/",
            "http://[64:ff9b::7f00:1]/",
            "http://[64:ff9b::c0a8:101]/",
            "http://[64:ff9b::127.0.0.1]/",
            "http://nas.lan/",
            "http://printer.internal/",
            "http://router.home.arpa/",
            "http://localhost./",
        ] {
            assert!(url(local).is_local(), "{local}");
            assert!(!redirect_allowed(&public, &url(local)), "{local}");
        }
        for outside in ["https://100.128.0.1/", "https://100.63.255.255/", "https://[64:ff9b::808:808]/"] {
            assert!(!url(outside).is_local(), "{outside}");
            assert!(redirect_allowed(&public, &url(outside)), "{outside}");
        }
    }

    #[test]
    fn what_looks_like_a_key_is_hidden_from_an_address() {
        let url =
            Url::parse("https://w.example.workers.dev/feed?event=fund&token=abc&k=2PACX1vQ2xYzABCDEFGHIJKLMNOP123")
                .expect("an address");
        assert_eq!(url.redacted(), "https://w.example.workers.dev/feed?event=fund&token=***&k=***");
        let sheet = Url::parse(
            "https://docs.google.com/spreadsheets/d/e/2PACX-1vQabcdefghijklmnopqrstuvwxyz0123/pub?output=csv",
        )
        .expect("an address");
        assert_eq!(sheet.redacted(), "https://docs.google.com/spreadsheets/d/e/***/pub?output=csv");
    }

    #[test]
    fn network_errors_keep_only_their_kind() {
        let io = |kind| std::io::Error::new(kind, "https://example.org/?token=abc");
        assert_eq!(trouble_of_io(&io(std::io::ErrorKind::TimedOut)), Trouble::TimedOut);
        assert_eq!(trouble_of_io(&io(std::io::ErrorKind::ConnectionRefused)), Trouble::Unreached);
        assert_eq!(trouble_of(&ureq::Error::BadUri("https://example.org/?token=abc".to_owned())), Trouble::Network);
        assert_eq!(trouble_of(&ureq::Error::BodyExceedsLimit(5)), Trouble::TooLarge);
    }
}
