//! Web pages, drawn off-screen and copied into frames for the screens, as a video's are: a box
//! on a slide that shows a live web page or a VoxLive caption screen.
//!
//! A [`WebPage`] is made and driven on the main thread, like a video [`crate::Player`]; its
//! pictures are taken from a [`crate::Frames`], which can go to the thread drawing the screens.
//! Call [`WebPage::capture`] as often as new pictures are wanted (15 to 30 times a second); a
//! copy already on its way is not asked for again.
//!
//! What a page may do is kept small, because the address can come from anywhere (a song pack
//! made on another computer): only `https` pages (and plain `http` on this computer, for tests)
//! are loaded or followed, nothing is downloaded, no window opens, camera, microphone and other
//! permissions are refused, nothing is kept between pages (no cookies on disk), and nothing in
//! a page can call into the app. A page opened outside the local network is blocked from
//! navigating to local addresses and loading local resources by their URL.
//!
//! On macOS the system's web view (WebKit) draws the page in a window far off every screen.
//! On Windows, WebView2 draws into a detached composition visual. On Linux, WebKitGTK
//! draws in a GTK offscreen window.

use std::net::Ipv6Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::{Frame, Lent, PixelOrder};

#[cfg(target_os = "linux")]
use crate::web_linux as backend;
#[cfg(target_os = "macos")]
use crate::web_mac as backend;
#[cfg(windows)]
use crate::web_windows as backend;

/// A snapshot that has been outstanding this long no longer holds up new pictures.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) const GIVE_UP: Duration = Duration::from_secs(2);

/// The newest picture of a page, shared with the thread drawing the screens.
#[derive(Clone, Default)]
pub struct WebFrames(Arc<Mutex<Newest>>);

#[derive(Default)]
struct Newest {
    frame: Option<Arc<WebPicture>>,
    #[cfg(windows)]
    latest: Option<Arc<WebPicture>>,
    /// The last picture kept, by its size and a fingerprint of its pixels, and when it came.
    #[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
    last: Option<(u32, u32, u64)>,
    changed_at: Option<Instant>,
}

impl WebFrames {
    /// Keeps a new picture, in place of one not yet taken; one the same as the last is let go,
    /// so a page that isn't moving (most caption pages, most of the time) isn't drawn again on
    /// every screen thirty times a second.
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    pub(crate) fn put(&self, frame: Frame) {
        self.put_rows(frame.width, frame.height, frame.rgba, PixelOrder::Rgba);
    }

    #[cfg(windows)]
    pub(crate) fn put_bgra(&self, width: u32, height: u32, bytes: Vec<u8>) {
        self.put_rows(width, height, bytes, PixelOrder::Bgra);
    }

    #[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
    fn put_rows(&self, width: u32, height: u32, bytes: Vec<u8>, order: PixelOrder) {
        let seen = (width, height, fingerprint(&bytes));
        if let Ok(mut newest) = self.0.lock()
            && newest.last != Some(seen)
        {
            newest.last = Some(seen);
            let picture = Arc::new(WebPicture { width, height, bytes, order });
            #[cfg(windows)]
            {
                newest.latest = Some(picture.clone());
            }
            newest.frame = Some(picture);
            newest.changed_at = Some(Instant::now());
        }
    }

    /// True once the page has given a picture, whoever has taken it since.
    pub fn has_picture(&self) -> bool {
        self.0.lock().is_ok_and(|newest| newest.changed_at.is_some())
    }

    /// How long the page's picture has stayed the same (zero before the first).
    pub fn still_for(&self) -> Duration {
        self.0.lock().ok().and_then(|newest| newest.changed_at).map_or(Duration::ZERO, |at| at.elapsed())
    }

    /// The newest picture, if one has come since the last was taken.
    pub fn next(&self) -> Option<Frame> {
        let WebPicture { width, height, mut bytes, order } = Arc::unwrap_or_clone(self.take()?);
        if order == PixelOrder::Bgra {
            for pixel in bytes.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        Some(Frame { width, height, rgba: bytes })
    }

    pub(crate) fn next_with<R>(&self, show: impl FnOnce(&Lent<'_>) -> R) -> Option<R> {
        let picture = self.take()?;
        Some(show(&Lent {
            width: picture.width,
            height: picture.height,
            bytes_per_row: picture.width as usize * 4,
            bytes: &picture.bytes,
            order: picture.order,
            opaque: false,
        }))
    }

    fn take(&self) -> Option<Arc<WebPicture>> {
        self.0.lock().ok().and_then(|mut newest| newest.frame.take())
    }

    /// Lend the current picture again after the screens lose their textures.
    pub fn lend_again(&self) {
        #[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
        if let Ok(mut newest) = self.0.lock() {
            #[cfg(windows)]
            {
                // A static visual may never give us another capture.
                newest.frame = newest.latest.clone();
            }
            #[cfg(not(windows))]
            {
                newest.last = None;
            }
        }
    }

    /// True when both take pictures from the same page.
    pub fn same(&self, other: &WebFrames) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct WebPicture {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
    order: PixelOrder,
}

/// A fingerprint of a picture's pixels (FNV-1a over eight bytes at a time): fast, and two
/// different pictures all but never share one.
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let (words, rest) = bytes.as_chunks::<8>();
    for word in words {
        hash ^= u64::from_le_bytes(*word);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &byte in rest {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// How far a page has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loading {
    Loading,
    Loaded,
    /// It couldn't be loaded (no network, a bad address, a refused one).
    Failed,
}

/// An address's scheme, its authority (`name@host:port`) and the rest (path, query and
/// fragment), split as a web view splits them: the authority ends at `/`, `?`, `#` or `\`.
pub fn parts(address: &str) -> Option<(&str, &str, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    Some((scheme, &rest[..end], &rest[end..]))
}

/// The host to show in a message, without any credentials or path.
pub fn host(address: &str) -> &str {
    let Some((scheme, authority, _)) = parts(address) else { return "" };
    let host = authority.rsplit('@').next().unwrap_or("");
    let default_port = if scheme.eq_ignore_ascii_case("https") {
        ":443"
    } else if scheme.eq_ignore_ascii_case("http") {
        ":80"
    } else {
        return host.trim_end_matches('.');
    };
    host.strip_suffix(default_port).unwrap_or(host).trim_end_matches('.')
}

/// True for an address a page may be loaded from or go to: `https`, or plain `http` on this
/// computer (127.0.0.1, localhost, [::1]). No name and password in it, and the website named in
/// plain letters (see [`plain_name`]). Its website is read as [`parts`] reads it, as a web view
/// does, so `https://\name` names none.
pub fn allowed(address: &str) -> bool {
    let Some((scheme, authority, _)) = parts(address) else { return false };
    if authority.is_empty()
        || authority.contains('@')
        || address.chars().any(char::is_control)
        || !plain_name(authority)
    {
        return false;
    }
    match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => loopback(authority),
        _ => false,
    }
}

/// Whether a website's name (with its port) is written in plain ASCII without `%`. A web view
/// reads a name in other letters, or written with `%xx`, as another one (full-width
/// `ｖｏｘｌｉｖｅ．ａｐｐ` as `voxlive.app`), so the name read here would not be the page loaded.
/// A name in other letters is written in its `xn--` form.
fn plain_name(authority: &str) -> bool {
    authority.is_ascii() && !authority.contains('%')
}

/// Why [`allowed`] refuses an address, as the end of a sentence ("it must start with
/// https://"); it quotes nothing of the address.
pub fn why_refused(address: &str) -> &'static str {
    match parts(address).map(|(_, authority, _)| authority) {
        Some(authority) if authority.contains('@') => "it may not hold a user name or password",
        Some(_) if address.chars().any(char::is_control) => "it may not hold a tab or a line break",
        Some("") => "it names no website after https://",
        Some(authority) if !plain_name(authority) => {
            "it must name the website in plain letters (a name in other letters in its xn-- form)"
        }
        _ => "it must start with https://",
    }
}

/// Whether a page was opened at a plain HTTP address on this computer (a test's stand-in).
pub fn on_this_computer(address: &str) -> bool {
    let Some((scheme, authority, _)) = parts(address) else { return false };
    scheme.eq_ignore_ascii_case("http") && allowed(address) && loopback(authority)
}

// Every IPv4 prefix here fixes at least the first octet and at most the first two.
const LOCAL_V4: [(u16, u8); 7] = [
    (0x7f00, 8),  // 127.0.0.0/8
    (0x0000, 8),  // 0.0.0.0/8
    (0x0a00, 8),  // 10.0.0.0/8
    (0xac10, 12), // 172.16.0.0/12
    (0xc0a8, 16), // 192.168.0.0/16
    (0xa9fe, 16), // 169.254.0.0/16
    (0x6440, 10), // 100.64.0.0/10
];
const LOCAL_V6_WORDS: [(u16, u8); 2] = [(0xfc00, 7), (0xfe80, 10)];
const LOCAL_V6_ADDRESSES: [Ipv6Addr; 2] = [Ipv6Addr::UNSPECIFIED, Ipv6Addr::LOCALHOST];
const LOCAL_SUFFIXES: [&str; 5] = [".localhost", ".local", ".lan", ".home.arpa", ".internal"];
const NAT64_PREFIX: [u16; 6] = [0x64, 0xff9b, 0, 0, 0, 0];

fn name_character(byte: u8) -> bool {
    byte.is_ascii_lowercase() || matches!(byte, b'-' | b'_')
}

fn word_range((first, bits): (u16, u8)) -> std::ops::RangeInclusive<u16> {
    // A /16 fixes the entire word, so there are no remaining bits to set.
    let host_mask = u16::MAX.checked_shr(u32::from(bits)).unwrap_or(0);
    first..=(first | host_mask)
}

/// Whether the URL's host (without its port) names this computer or the local network.
/// This only classifies names and IP literals. It never queries DNS.
pub fn is_local_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if let Ok(ip) = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(&host).parse::<Ipv6Addr>()
    {
        let words = ip.segments();
        return if let Some(ip) = ip.to_ipv4_mapped() {
            local_v4(u32::from(ip))
        } else if words[..6] == NAT64_PREFIX {
            local_v4(u32::from(words[6]) << 16 | u32::from(words[7]))
        } else {
            LOCAL_V6_ADDRESSES.contains(&ip)
                || LOCAL_V6_WORDS.iter().any(|&prefix| word_range(prefix).contains(&words[0]))
        };
    }
    let host = host.strip_suffix('.').unwrap_or(&host);
    if let Some(ip) = browser_ipv4(host) {
        return local_v4(ip);
    }
    LOCAL_SUFFIXES.iter().any(|suffix| host.ends_with(suffix))
        || (host.bytes().any(name_character) && host.bytes().all(|byte| name_character(byte) || byte.is_ascii_digit()))
}

fn local_v4(ip: u32) -> bool {
    LOCAL_V4.iter().any(|&prefix| word_range(prefix).contains(&((ip >> 16) as u16)))
}

/// A browser lets the last component fill the remaining bytes, and accepts decimal, octal
/// and hexadecimal components.
fn browser_ipv4(host: &str) -> Option<u32> {
    let mut bytes = 0;
    let mut address = 0;
    let mut parts = host.split('.').peekable();
    while let Some(part) = parts.next() {
        if part.is_empty() {
            return None;
        }
        let (digits, radix) = if let Some(hex) = part.strip_prefix("0x") {
            (hex, 16)
        } else if let Some(octal) = part.strip_prefix('0') {
            (octal, 8)
        } else {
            (part, 10)
        };
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let value = if digits.is_empty() { 0 } else { u32::from_str_radix(digits, radix).ok()? };
        if parts.peek().is_none() {
            let remaining = 32 - 8 * bytes;
            return (u64::from(value) < 1u64 << remaining).then_some(address | value);
        }
        if bytes == 3 || value > 255 {
            return None;
        }
        bytes += 1;
        address |= value << (32 - 8 * bytes);
    }
    None
}

/// Local privileges start with the address the app opened and can be dropped on navigation.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Opening {
    #[default]
    Outside,
    Local,
    LoopbackHttp,
}

impl Opening {
    /// The initial privileges of a successfully opened page, before any navigation.
    pub fn for_opened_address(address: &str) -> Self {
        #[cfg(any(target_os = "linux", windows))]
        {
            url::Url::parse(address)
                .map_or(Self::Outside, |url| Self::confirmed(address, url.host_str().unwrap_or_default()))
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            Self::for_address(address)
        }
    }

    /// Grants local privileges only when the URL parser also reads a local host.
    #[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
    pub(crate) fn confirmed(address: &str, parsed_host: &str) -> Self {
        if is_local_host(parsed_host) { Self::for_address(address) } else { Self::Outside }
    }

    /// An allowed main-frame navigation can only keep or lose local privileges.
    #[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
    pub(crate) fn after_navigation(self, host: &str, main: bool) -> Self {
        if main && !host.is_empty() && !is_local_host(host) { Self::Outside } else { self }
    }

    pub(crate) fn for_address(address: &str) -> Self {
        if !allowed(address) {
            return Self::Outside;
        }
        if on_this_computer(address) {
            return Self::LoopbackHttp;
        }
        let (_, authority, _) = parts(address).expect("an allowed address has an authority");
        let host = if authority.starts_with('[') {
            authority.split_once(']').map_or("", |(host, _)| &host[1..])
        } else {
            authority.split(':').next().unwrap_or("")
        };
        if is_local_host(host) { Self::Local } else { Self::Outside }
    }
}

/// Whether a page or frame may navigate to the scheme and host the web view read.
/// Local HTTPS navigation requires local privileges. Plain HTTP requires loopback privileges.
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
pub(crate) fn may_go(scheme: &str, host: &str, main: bool, opening: Opening) -> bool {
    match scheme.to_ascii_lowercase().as_str() {
        "https" => !host.is_empty() && (opening != Opening::Outside || !is_local_host(host)),
        "http" => opening == Opening::LoopbackHttp && (host == "::1" || loopback(host)),
        "about" => true,
        "data" | "blob" => !main,
        _ => false,
    }
}

/// Checks an absolute URL from a browser navigation event and updates the page's privilege.
#[cfg(any(target_os = "linux", windows, test))]
pub(crate) fn navigation_allowed(address: &str, main: bool, opening: &std::cell::Cell<Opening>) -> bool {
    url::Url::parse(address).is_ok_and(|url| {
        let host = url.host_str().unwrap_or_default();
        let current = opening.get();
        if !may_go(url.scheme(), host, main, current) {
            return false;
        }
        opening.set(current.after_navigation(host, main));
        true
    })
}

/// WebResourceRequested covers document and subresource requests. An outside opening
/// keeps the restriction after redirects. Host classification only examines the URL.
#[cfg(any(windows, test))]
pub(crate) fn resource_allowed(address: &str, opening: Opening) -> bool {
    opening != Opening::Outside
        || url::Url::parse(address).is_ok_and(|url| {
            url.host_str().is_none_or(|host| {
                // For non-special schemes the URL parser can leave the host percent-encoded.
                !is_local_host(host) && url::Host::parse(host).is_ok_and(|host| !is_local_host(&host.to_string()))
            })
        })
}

/// Refusals that an operator may need to act on, shared by boxes with the same problem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unguarded,
    RuntimeUnavailable,
    RuntimeUpdate,
    StartFailed,
}

impl Refusal {
    /// The English wording for the log and callers that do not choose a language.
    pub fn english(self) -> &'static str {
        match self {
            Self::Unguarded => {
                "Web pages from the internet can't be shown: SoftPresenter couldn't start the filter that keeps them away from this computer and its network. Opening SoftPresenter again may fix it."
            }
            Self::RuntimeUnavailable => {
                "Web pages on slides need the Microsoft Edge WebView2 Runtime on this computer."
            }
            Self::RuntimeUpdate => "Web pages on slides need Microsoft Edge WebView2 Runtime version 131 or newer.",
            Self::StartFailed => "Web pages on slides are unavailable because WebView2 couldn't start.",
        }
    }
}

/// A reason the app can translate, or the original diagnostic for another opening error.
#[derive(Debug)]
pub enum OpenError {
    Refused(Refusal),
    Other(String),
}

impl OpenError {
    pub fn english(&self) -> &str {
        match self {
            Self::Refused(reason) => reason.english(),
            Self::Other(problem) => problem,
        }
    }
}

/// WebView2's browser switches. With a proxy, every connection goes through it: this
/// computer's own names and addresses too (Chromium otherwise sends loopback, link-local and
/// unspecified addresses straight; `<-loopback>` takes those rules away), and QUIC, which the
/// proxy can't carry, is off. WebRTC's UDP never goes through a proxy, and WebView2 reads no
/// switch to stop it (`--force-webrtc-ip-handling-policy` is for Chromium's test shells only):
/// `web_windows` takes WebRTC away from the pages instead.
#[cfg(any(windows, test))]
pub(crate) fn browser_arguments(proxy: Option<&str>) -> String {
    // Composition has no window for native occlusion to track; IsVisible still rests a view.
    let mut arguments =
        "--autoplay-policy=no-user-gesture-required --disable-features=CalculateNativeWinOcclusion".to_owned();
    if let Some(proxy) = proxy {
        arguments.push_str(&format!(" --proxy-server={proxy} --proxy-bypass-list=<-loopback> --disable-quic"));
    }
    arguments
}

/// A name the web block's probe gives an address, in a test copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TestHost {
    /// Lower case, without a final dot.
    pub(crate) name: String,
    pub(crate) address: std::net::IpAddr,
    /// It counts as outside although its address is on this computer: the probe's stand-in for
    /// a site on the internet.
    pub(crate) outside: bool,
}

/// The names a test copy's probe gives addresses (`outside.test=127.0.0.1!,rebind.test=127.0.0.1`),
/// for the web boxes' proxy to take instead of asking the network, and (on Linux) the names
/// its certificate is trusted for.
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn test_hosts() -> Vec<TestHost> {
    // Testing aid: SOFTPRESENTER_WEB_TEST_HOSTS (test copies only) maps the probe's names.
    crate::testing_aid("SOFTPRESENTER_WEB_TEST_HOSTS").map(|said| parse_test_hosts(&said)).unwrap_or_default()
}

/// `name=address` by commas; `!` after the address counts the name as outside. A name that is an
/// address, or a local name (`localhost`, `.local`), is left out: nothing but a made-up name can
/// be counted as outside.
#[cfg(any(target_os = "linux", windows, test))]
pub(crate) fn parse_test_hosts(said: &str) -> Vec<TestHost> {
    said.split(',')
        .filter_map(|entry| {
            let (name, address) = entry.trim().split_once('=')?;
            let (address, outside) = address.trim().strip_suffix('!').map_or((address.trim(), false), |a| (a, true));
            let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
            // (An address in any spelling the parser reads as one, or no name at all.)
            let made_up_name = matches!(url::Host::parse(&name), Ok(url::Host::Domain(_)));
            if !made_up_name || is_local_host(&name) {
                return None;
            }
            Some(TestHost { name, address: address.parse().ok()?, outside })
        })
        .collect()
}

/// Cairo ARGB32 holds a native-endian word with premultiplied colour and can pad rows.
#[cfg(any(target_os = "linux", test))]
pub(super) fn cairo_frame(bytes: &[u8], width: u32, height: u32, stride: usize) -> Frame {
    let row = width as usize * 4;
    let mut rgba = Vec::with_capacity(row * height as usize);
    for line in bytes.chunks_exact(stride).take(height as usize) {
        for &pixel in line[..row].as_chunks::<4>().0 {
            let [alpha, red, green, blue] = u32::from_ne_bytes(pixel).to_be_bytes();
            rgba.extend_from_slice(&[red, green, blue, alpha]);
        }
    }
    crate::unpremultiply(&mut rgba);
    Frame { width, height, rgba }
}

/// WebKit checks the browser's absolute URL, where the host is normally canonicalised.
/// These filters cover dotted decimal IPv4 and compressed IPv6, including both dotted and
/// hexadecimal IPv4 tails. If WebKit preserves a noncanonical spelling (e.g. short,
/// octal, hex or single-number IPv4, expanded IPv6 or a percent-encoded host), the filter
/// may miss it. These rules do not cover preconnect, WebRTC, or public names with local DNS
/// records (including DNS rebinding).
#[cfg(any(target_os = "macos", test))]
pub(crate) fn local_rule_json() -> String {
    let hosts = local_host_filters();
    // Match a whole authority. A colon alone could belong to credentials on an outside host.
    let top = url_filters(r"^https?://", &hosts, &[r"\.?[/?#]", r"\.?:[0-9]+[/?#]"]);
    let requests =
        url_filters(r"^[a-z][a-z0-9+.-]*://", &hosts, &[r"\.?[/?#]", r"\.?:[0-9]+[/?#]", r"\.?$", r"\.?:[0-9]+$"]);
    // Without a resource-type constraint WebKit applies the rule to every type, including
    // raw requests (fetch and WebSocket) and documents loaded into subframes.
    let rules: Vec<_> = requests
        .iter()
        .map(|filter| {
            serde_json::json!({
                "trigger": {"url-filter": filter, "unless-top-url": top},
                "action": {"type": "block"},
            })
        })
        .collect();
    serde_json::Value::Array(rules).to_string()
}

#[cfg(any(target_os = "macos", test))]
fn url_filters(scheme: &str, hosts: &[String], endings: &[&str]) -> Vec<String> {
    let mut filters = Vec::new();
    for host in hosts {
        for credentials in ["", "[^/?#@]*@"] {
            for ending in endings {
                filters.push(format!("{scheme}{credentials}{host}{ending}"));
            }
        }
    }
    filters
}

#[cfg(any(target_os = "macos", test))]
fn local_host_filters() -> Vec<String> {
    let mut hosts = vec!["localhost".to_owned(), "[a-z0-9_-]*[a-z_-][a-z0-9_-]*".to_owned()];
    hosts.extend(LOCAL_SUFFIXES.map(|suffix| format!("[^/:?#@]*{}", suffix.replace('.', r"\."))));
    hosts.extend(LOCAL_V6_ADDRESSES.map(|ip| format!(r"\[{ip}\]")));
    for prefix in LOCAL_V6_WORDS {
        for word in number_filters(word_range(prefix), 16) {
            hosts.push(format!(r"\[{word}:[0-9a-f:]+\]"));
        }
    }
    for prefix in LOCAL_V4 {
        let words = word_range(prefix);
        let first = words.start() >> 8;
        let second = (words.start() & 255)..=(words.end() & 255);
        // The URL parser has already checked the range and spelling of the unbounded octets.
        let dotted = if *second.start() == 0 && *second.end() == 255 {
            vec![format!(r"{first}\.[0-9]+\.[0-9]+\.[0-9]+")]
        } else {
            number_filters(second, 10).into_iter().map(|octet| format!(r"{first}\.{octet}\.[0-9]+\.[0-9]+")).collect()
        };
        for ip in dotted {
            hosts.push(format!(r"\[::ffff:{ip}\]"));
            hosts.push(format!(r"\[64:ff9b::{ip}\]"));
            hosts.push(ip);
        }
        for word in number_filters(words, 16) {
            hosts.push(format!(r"\[::ffff:{word}:[0-9a-f]+\]"));
            hosts.push(format!(r"\[64:ff9b::{word}:[0-9a-f]+\]"));
        }
    }
    // In the NAT64 zero network, a zero first tail word may join the prefix's compressed run.
    hosts.push(r"\[64:ff9b::[0-9a-f]*\]".to_owned());
    hosts
}

/// Spell a range as patterns for numbers without leading zeroes. WebKit's filter syntax
/// supports character classes but no alternation or counted repetition. Take the largest
/// complete runs of interchangeable trailing digits, then cover any partial runs.
#[cfg(any(target_os = "macos", test))]
fn number_filters(range: std::ops::RangeInclusive<u16>, radix: u32) -> Vec<String> {
    let digits = "0123456789abcdef";
    let (mut first, last) = (u32::from(*range.start()), u32::from(*range.end()));
    let mut filters = Vec::new();
    while first <= last {
        let mut place = 1;
        let mut tail = String::new();
        let digit_class = if radix == 10 { "[0-9]" } else { "[0-9a-f]" };
        while first >= place * radix && first.is_multiple_of(place * radix) && last - first + 1 >= place * radix {
            place *= radix;
            tail.push_str(digit_class);
        }
        let low = first / place % radix;
        let high = (low + (last - first + 1) / place - 1).min(radix - 1);
        let prefix = first / place / radix;
        let mut pattern = match (prefix, radix) {
            (0, _) => String::new(),
            (_, 10) => prefix.to_string(),
            _ => format!("{prefix:x}"),
        };
        let choices = &digits[low as usize..=high as usize];
        if low == 0 && high == radix - 1 {
            pattern.push_str(digit_class);
        } else if low == high {
            pattern.push_str(choices);
        } else {
            pattern.push('[');
            pattern.push_str(choices);
            pattern.push(']');
        }
        pattern.push_str(&tail);
        filters.push(pattern);
        first += (high - low + 1) * place;
    }
    filters
}

/// True for this computer's own address, with or without a port.
pub(crate) fn loopback(authority: &str) -> bool {
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    };
    matches!(host.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "::1")
}

/// A web page drawn off-screen at a size, in pixels.
pub struct WebPage {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    page: backend::Page,
    frames: WebFrames,
    address: String,
    size: (u32, u32),
}

impl WebPage {
    /// Opens a page at `address`, `width` × `height` pixels, with a see-through background
    /// where the page has none. On the main thread only. The error is a sentence for the
    /// operator.
    pub fn open(address: &str, width: u32, height: u32) -> Result<WebPage, String> {
        Self::open_with_reason(address, width, height).map_err(|problem| match problem {
            OpenError::Refused(reason) => reason.english().to_owned(),
            OpenError::Other(problem) => problem,
        })
    }

    /// Opens a page as in [`Self::open`], with a reason the app can translate.
    pub fn open_with_reason(address: &str, width: u32, height: u32) -> Result<WebPage, OpenError> {
        if !allowed(address) {
            let (host, why) = (host(address), why_refused(address));
            return Err(OpenError::Other(if host.is_empty() {
                format!("SoftPresenter couldn't read the web address ({why}).")
            } else {
                format!("SoftPresenter couldn't open the web address for {host} ({why}).")
            }));
        }
        let frames = WebFrames::default();
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        {
            let (width, height) = (width.clamp(64, 3840), height.clamp(64, 2160));
            let page = backend::Page::open(address, width, height, frames.clone());
            #[cfg(target_os = "macos")]
            let page = page.map_err(OpenError::Other);
            let page = page?;
            Ok(WebPage { page, frames, address: address.to_owned(), size: (width, height) })
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        {
            let _ = (frames, width, height);
            Err(OpenError::Other("Web pages on slides are available on macOS, Windows and Linux.".to_owned()))
        }
    }

    /// How long the page has looked the same: a page that isn't moving can be looked at less
    /// often.
    pub fn still_for(&self) -> Duration {
        self.frames.still_for()
    }

    /// Where the page's pictures are taken from.
    pub fn frames(&self) -> crate::Frames {
        crate::Frames::Web(self.frames.clone())
    }

    /// The address it was opened at.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The size it is drawn at, in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Asks for a new picture of the page, unless one is on its way or the page hasn't loaded
    /// yet (so a half-drawn page is never shown).
    pub fn capture(&self) {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        self.page.capture();
    }

    /// Lets the page run (shown) or rests it (not shown): resting, it all but stops (no
    /// animation, slow timers) and costs next to nothing, but stays loaded, and runs again at
    /// once when shown. Pictures of a resting page are slow to come. A page opens shown.
    pub fn set_shown(&self, shown: bool) {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        self.page.set_shown(shown);
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        let _ = shown;
    }

    /// Silences the Linux web view in quiet runs.
    #[cfg(target_os = "linux")]
    pub fn mute(&self) {
        self.page.mute();
    }

    /// True once the page has drawn a picture since it was opened.
    pub fn has_picture(&self) -> bool {
        self.frames.has_picture()
    }

    /// Puts the page's window back far off every screen, where it is always kept (the system
    /// mustn't bring it onto a display as the displays change): true when it was found on a
    /// display, which it should never be. Cheap enough to ask on every pass. On the main
    /// thread only.
    pub fn keep_off_screen(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.page.keep_off_screen();
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// How far the page has got.
    pub fn loading(&self) -> Loading {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        return self.page.loading();
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        Loading::Failed
    }

    /// Runs a script in the page, for its answer as text (a script should end in a string,
    /// such as `JSON.stringify(…)`). `reply` is called on the main thread, with `None` when
    /// there was no text.
    pub fn ask(&self, script: &str, reply: impl FnOnce(Option<String>) + 'static) {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        self.page.ask(script, reply);
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        {
            let _ = script;
            reply(None);
        }
    }
}

/// Lets the main thread's run loop work for a while (loading pages, taking their pictures).
/// For checks outside the app; the app's own event loop does this for it.
pub fn pump(seconds: f64) {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    backend::pump(seconds);
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let _ = seconds;
}

/// Sends the web engine's problems to the app's log: on macOS a WebKit rule list that failed to
/// compile, on Linux a page refused because nothing could keep it off local addresses.
/// Standalone users get stderr.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn log_rule_failures_with(logger: fn(&str)) {
    let _ = backend::RULE_FAILURE_LOGGER.set(logger);
}

/// Checks WebView2 at application startup. The browser itself starts with the first page.
#[cfg(windows)]
pub fn prepare_windows(data: Option<std::path::PathBuf>, quiet: bool, logger: fn(&str)) {
    backend::prepare(data, quiet, logger);
}

/// Starts closing WebView2 once all of the application's pages were dropped, and waits for
/// nothing: [`windows_closed`] says when it is done.
#[cfg(windows)]
pub fn close_windows() {
    backend::close();
}

/// True once WebView2 has closed, or has had a moment to (its browsers end with the app
/// anyway). Asked as the event loop turns: WebView2's last callbacks come there.
#[cfg(windows)]
pub fn windows_closed() -> bool {
    backend::closed()
}

/// Closes WebView2 and waits here until it has, a moment at most: for a quit with no turn of
/// the event loop left, and for the checks.
#[cfg(windows)]
pub fn shutdown_windows() {
    backend::close();
    backend::wait_closed();
}

/// Services GTK from winit and returns the next time GTK needs to be polled.
#[cfg(target_os = "linux")]
pub use backend::poll_gtk;

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn webview2_goes_through_the_proxy_with_nothing_left_out() {
        assert_eq!(
            browser_arguments(None),
            "--autoplay-policy=no-user-gesture-required --disable-features=CalculateNativeWinOcclusion"
        );
        assert_eq!(
            browser_arguments(Some("http://127.0.0.1:4321")),
            "--autoplay-policy=no-user-gesture-required --disable-features=CalculateNativeWinOcclusion \
             --proxy-server=http://127.0.0.1:4321 --proxy-bypass-list=<-loopback> --disable-quic"
        );
    }

    #[test]
    fn the_probes_names_are_made_up_names_only() {
        let hosts = parse_test_hosts(" Outside.Test.=127.0.0.1! ,rebind.test=127.0.0.1,v6.test=::1!");
        let said: Vec<(&str, String, bool)> =
            hosts.iter().map(|host| (host.name.as_str(), host.address.to_string(), host.outside)).collect();
        assert_eq!(
            said,
            [
                ("outside.test", "127.0.0.1".to_owned(), true),
                ("rebind.test", "127.0.0.1".to_owned(), false),
                ("v6.test", "::1".to_owned(), true)
            ]
        );
        // An address, a local name, or something that isn't a name can never be made outside.
        for refused in [
            "127.0.0.1=127.0.0.1!",
            "0x7f.1=127.0.0.1!",
            "[::1]=::1!",
            "localhost=127.0.0.1!",
            "printer.local=10.0.0.5!",
            "a b=1.2.3.4!",
            "=1.2.3.4!",
            "x.test=nowhere!",
            "x.test",
        ] {
            assert_eq!(parse_test_hosts(refused), [], "{refused}");
        }
        assert_eq!(parse_test_hosts(""), []);
    }

    #[test]
    fn local_privilege_requires_both_url_parsers() {
        assert_eq!(Opening::confirmed("https://localhost/", "example.com"), Opening::Outside);
        assert_eq!(Opening::confirmed("https://example.com/", "localhost"), Opening::Outside);
        assert_eq!(Opening::confirmed("https://[::1]:9000/", "[::1]"), Opening::Local);
        assert_eq!(Opening::confirmed("http://127.0.0.1:9000/", "127.0.0.1"), Opening::LoopbackHttp);
    }

    #[test]
    fn cairo_snapshot_keeps_straight_alpha_and_skips_padding() {
        let bytes: Vec<_> = [0x80402010u32, 0xff123456, 0xdeadbeef, 0, 0xffabcdef, 0xdeadbeef]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect();
        let frame = cairo_frame(&bytes, 2, 2, 12);
        assert_eq!((frame.width, frame.height), (2, 2));
        assert_eq!(frame.rgba, [128, 64, 32, 128, 0x12, 0x34, 0x56, 255, 0, 0, 0, 0, 0xab, 0xcd, 0xef, 255]);
    }

    #[test]
    fn web_open_error_quotes_only_the_host() {
        // The credentials make this fail before creating a web view.
        let address = "https://x@VoxLive.app.:443/listen/grace/screen/abc2345";
        let error = WebPage::open(address, 64, 64).err().expect("address refused");
        assert_eq!(
            error,
            "SoftPresenter couldn't open the web address for VoxLive.app (it may not hold a user name or password)."
        );
        let error = WebPage::open("http://voxlive.app/listen/grace/screen/abc2345", 64, 64).err().expect("refused");
        assert_eq!(error, "SoftPresenter couldn't open the web address for voxlive.app (it must start with https://).");
    }

    /// The reason given for a refused address is the one that applies, and quotes none of it.
    #[test]
    fn a_refused_address_says_why() {
        for (address, why) in [
            ("https://name@voxlive.app/listen/grace/screen/abc2345", "it may not hold a user name or password"),
            ("https://user:secret@example.com/", "it may not hold a user name or password"),
            ("http://example.com", "it must start with https://"),
            ("ftp://example.com", "it must start with https://"),
            ("example.com", "it must start with https://"),
            ("https://", "it names no website after https://"),
            ("https://example.com/\nmore", "it may not hold a tab or a line break"),
            (r"https://\voxlive.app/listen/grace/screen/abc2345", "it names no website after https://"),
            (
                "https://ｖｏｘｌｉｖｅ．ａｐｐ/listen/grace/screen/abc2345",
                "it must name the website in plain letters (a name in other letters in its xn-- form)",
            ),
        ] {
            assert!(!allowed(address), "{address}");
            assert_eq!(why_refused(address), why, "{address}");
        }
    }

    /// The website an address names is read one way wherever it is looked at, as a web view
    /// reads it: `\` ends it, as `/` does, and a name a web view would read as another (in other
    /// letters, or with `%xx`) is refused, so a page is never opened at a website other than
    /// the one checked.
    #[test]
    fn an_address_names_the_website_a_web_view_loads_or_is_refused() {
        for spelled in [
            r"https://\voxlive.app/listen/grace/screen/abc2345",
            r"https://\/voxlive.app/listen/grace/screen/abc2345",
            r"https://\\voxlive.app/listen/grace/screen/abc2345",
            "https://ｖｏｘｌｉｖｅ．ａｐｐ/listen/grace/screen/abc2345",
            "https://ＶＯＸＬＩＶＥ.APP/listen/grace/screen/abc2345",
            "https://voxlive。app/listen/grace/screen/abc2345",
            "https://vox\u{AD}live.app/listen/grace/screen/abc2345",
            "https://voxlive%2Eapp/listen/grace/screen/abc2345",
            "https://voxlive%E3%80%82app/listen/grace/screen/abc2345",
            "https://церковь.example/",
        ] {
            assert!(!allowed(spelled), "{spelled}");
            assert!(!on_this_computer(spelled), "{spelled}");
        }
        assert_eq!(parts(r"https://voxlive.app\listen"), Some(("https", "voxlive.app", r"\listen")));
        for good in ["https://xn--b1aqbc.example/", r"https://example.com\page", "https://example.com:8443/%41"] {
            assert!(allowed(good), "{good}");
        }
    }

    #[test]
    fn a_pages_picture_asked_for_again_is_kept_though_it_is_the_same() {
        let frames = WebFrames::default();
        let picture = || Frame { width: 2, height: 1, rgba: vec![9; 8] };
        frames.put(picture());
        assert!(frames.next().is_some());
        // The same picture again is let go, as ever.
        frames.put(picture());
        assert!(frames.next().is_none());
        // Asked for again (the screens' thread started over), the page's next picture is kept.
        frames.lend_again();
        frames.put(picture());
        assert_eq!(frames.next().map(|frame| frame.rgba), Some(vec![9; 8]));
        frames.put(picture());
        assert!(frames.next().is_none(), "once");
    }

    #[test]
    fn only_https_pages_and_this_computers_own_are_opened() {
        for good in [
            "https://example.com",
            "https://example.com/page?x=1#top",
            "HTTPS://Example.com:8443/a",
            "http://127.0.0.1:8000/page.html",
            "http://localhost/test",
            "http://[::1]:9000/",
        ] {
            assert!(allowed(good), "{good}");
        }
        for bad in [
            "http://example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ftp://example.com",
            "https://",
            "https://user:pass@example.com",
            "https://example.com/\nmore",
            "example.com",
            "http://127.0.0.1.evil.com/",
            "http://localhost.evil.com/",
            "facetime://someone",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn an_https_page_can_never_go_on_to_this_computers_own_services() {
        // An https page redirecting, posting or framing its way to http on this computer is
        // stopped, in the main frame and in a frame inside it.
        for host in ["127.0.0.1", "localhost", "::1"] {
            assert!(!may_go("http", host, true, Opening::Outside), "{host}");
            assert!(!may_go("http", host, false, Opening::Outside), "{host}");
        }
        assert!(!may_go("http", "example.com", true, Opening::Outside));
        assert!(may_go("https", "example.com", true, Opening::Outside));
        assert!(!may_go("file", "", true, Opening::Outside));
        assert!(!may_go("data", "", true, Opening::Outside), "the page itself never becomes data:");
        assert!(may_go("data", "", false, Opening::Outside));
        // A test's stand-in, opened on this computer, may go on within it, and nowhere plain.
        assert!(may_go("http", "127.0.0.1", true, Opening::LoopbackHttp));
        assert!(may_go("http", "::1", true, Opening::LoopbackHttp));
        assert!(!may_go("http", "example.com", true, Opening::LoopbackHttp));
        assert!(on_this_computer("http://127.0.0.1:8000/page.html"));
        assert!(on_this_computer("HTTP://localhost/test"));
        assert!(!on_this_computer("https://127.0.0.1/"));
        assert!(!on_this_computer("http://127.0.0.1.evil.com/"));
    }

    #[test]
    fn windows_guard_checks_main_and_frame_navigation() {
        for (address, main, frame) in [
            ("https://example.org/", true, true),
            ("https://example.org@0177.1:443/", false, false),
            ("https://[::ffff:127.1.2.3]/", false, false),
            ("http://localhost:8000/", false, false),
            ("about:blank", true, true),
            ("data:text/html,hello", false, true),
            ("blob:https://example.org/123", false, true),
            ("file:///C:/Windows", false, false),
            ("mailto:someone@example.org", false, false),
        ] {
            assert_eq!(navigation_allowed(address, true, &Cell::new(Opening::Outside)), main, "{address}");
            assert_eq!(navigation_allowed(address, false, &Cell::new(Opening::Outside)), frame, "{address}");
        }
        assert!(navigation_allowed("https://captions.local/", true, &Cell::new(Opening::Local)));
        assert!(!navigation_allowed("http://localhost:8000/", false, &Cell::new(Opening::Local)));
        assert!(navigation_allowed("http://[::1]:8000/", true, &Cell::new(Opening::LoopbackHttp)));
        assert!(!navigation_allowed("http://example.org/", false, &Cell::new(Opening::LoopbackHttp)));
    }

    #[test]
    fn a_local_opening_loses_its_privilege_on_leaving_in_the_main_frame() {
        for address in ["https://captions.local/", "http://localhost:8000/"] {
            let initial = Opening::for_address(address);
            let opening = Cell::new(initial);
            assert!(navigation_allowed(address, true, &opening));
            assert!(navigation_allowed("https://example.org/", false, &opening));
            assert!(!navigation_allowed("http://example.org/", true, &opening));
            assert!(navigation_allowed("about:blank", true, &opening));
            assert_eq!(opening.get(), initial);
            assert!(navigation_allowed("https://example.org/", true, &opening));
            assert_eq!(opening.get(), Opening::Outside);
            assert!(!navigation_allowed(address, true, &opening));
            assert!(!navigation_allowed(address, false, &opening));
            assert!(!resource_allowed("custom://captions.local/", opening.get()));
            assert!(navigation_allowed("about:blank", true, &opening));
            assert_eq!(opening.get(), Opening::Outside);
        }
    }

    #[test]
    fn windows_request_filter_keeps_outside_pages_off_local_addresses() {
        for address in [
            "https://example.org@localhost:8000/frame",
            "http://%6cocalhost/script",
            "http://0x7f.1/audio",
            "https://[0:0:0:0:0:ffff:192.168.1.1]/image",
            "https://CAPTIONS.local./font",
            "wss://session.localhost/socket",
            "ws://169.254.0.1/socket",
            "ftp://127.0.0.1/file",
            "custom://%6cocalhost/resource",
        ] {
            assert!(!resource_allowed(address, Opening::Outside), "{address}");
            assert!(resource_allowed(address, Opening::Local), "{address}");
            assert!(resource_allowed(address, Opening::LoopbackHttp), "{address}");
        }
        for address in [
            "https://localhost.example.org/127.0.0.1",
            "https://localhost@example.org/frame",
            "wss://example.org/socket",
            "custom://example.org/resource",
            "data:image/png;base64,",
            "blob:https://example.org/123",
        ] {
            assert!(resource_allowed(address, Opening::Outside), "{address}");
        }
    }

    #[test]
    fn web_bgra_rows_keep_their_order_and_alpha_until_rgba_is_requested() {
        let frames = WebFrames::default();
        frames.put_rows(1, 1, vec![20, 40, 60, 80], PixelOrder::Bgra);
        assert_eq!(
            frames.next_with(|rows| (rows.order, rows.opaque, rows.bytes.to_vec())),
            Some((PixelOrder::Bgra, false, vec![20, 40, 60, 80])),
        );
        frames.lend_again();
        #[cfg(not(windows))]
        frames.put_rows(1, 1, vec![20, 40, 60, 80], PixelOrder::Bgra);
        assert_eq!(frames.next().map(|frame| frame.rgba), Some(vec![60, 40, 20, 80]));
    }

    fn check_local_hosts(local: &[&str], outside: &[&str]) {
        for &host in local {
            assert!(is_local_host(host), "{host}");
            for main in [true, false] {
                assert!(!may_go("https", host, main, Opening::Outside), "{host}");
                assert!(may_go("https", host, main, Opening::Local), "{host}");
            }
        }
        for &host in outside {
            assert!(!is_local_host(host), "{host}");
            assert!(may_go("https", host, true, Opening::Outside), "{host}");
        }
    }

    macro_rules! local_host_test {
        ($name:ident, [$($local:literal),+], [$($outside:literal),*]) => {
            #[test]
            fn $name() {
                check_local_hosts(&[$($local),+], &[$($outside),*]);
            }
        };
    }

    local_host_test!(local_v4_loopback, ["127.0.0.0", "127.255.255.255"], ["126.255.255.255", "128.0.0.0"]);
    local_host_test!(local_v4_zero_network, ["0.0.0.0", "0.255.255.255"], ["1.0.0.0"]);
    local_host_test!(local_v4_private_10, ["10.0.0.0", "10.255.255.255"], ["9.255.255.255", "11.0.0.0"]);
    local_host_test!(local_v4_private_172, ["172.16.0.0", "172.31.255.255"], ["172.15.255.255", "172.32.0.0"]);
    local_host_test!(local_v4_private_192, ["192.168.0.0", "192.168.255.255"], ["192.167.255.255", "192.169.0.0"]);
    local_host_test!(local_v4_link_local, ["169.254.0.0", "169.254.255.255"], ["169.253.255.255", "169.255.0.0"]);
    local_host_test!(local_v4_shared, ["100.64.0.0", "100.127.255.255"], ["100.63.255.255", "100.128.0.0"]);
    local_host_test!(local_v6_loopback, ["::1", "[0:0:0:0:0:0:0:1]"], ["::2"]);
    local_host_test!(local_v6_unspecified, ["::", "[0:0:0:0:0:0:0:0]"], []);
    local_host_test!(local_v6_unique_local, ["fc00::", "fdff:ffff::1"], ["fbff::1", "fe00::1"]);
    local_host_test!(local_v6_link_local, ["fe80::", "febf:abcd::1"], ["fe7f::1", "fec0::1"]);
    local_host_test!(
        local_v6_mapped,
        [
            "[::FFFF:7f00:1]",
            "::ffff:0.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:172.31.3.4",
            "::ffff:192.168.0.1",
            "::ffff:169.254.0.1",
            "0:0:0:0:0:ffff:647f:0"
        ],
        ["::ffff:100.128.0.1", "::ffff:8.8.8.8", "::127.0.0.1"]
    );
    local_host_test!(local_v4_decimal, ["2130706433", "127.0.0.1."], ["2130706432.example", "4294967296"]);
    local_host_test!(local_v4_octal, ["017700000001", "0177.0.0.01"], ["0178.0.0.1"]);
    local_host_test!(local_v4_hexadecimal, ["0x7f000001", "0x7F.1"], ["0x80.1", "0x7g.1"]);
    local_host_test!(local_v4_short, ["127.1", "127.0.1"], ["127.16777216", "127.0.65536", "127.0.0.256"]);
    local_host_test!(
        local_host_names,
        [
            "localhost",
            "LOCALHOST.",
            "one.two.Localhost.",
            "captions.local",
            "one.two.local.",
            "router",
            "mylocalhost",
            "local",
            "not-local",
            "router.lan",
            "router.home.arpa",
            "router.internal"
        ],
        ["example.org", "localhost.example.org", "foo.local.example.org", "router.home.arpa.example.org"]
    );
    local_host_test!(
        local_v6_nat64,
        ["64:ff9b::", "64:ff9b::1", "64:ff9b::7f00:1", "[64:ff9b::192.168.0.1]"],
        ["64:ff9b::808:808", "64:ff9b:1::7f00:1", "65:ff9b::7f00:1"]
    );

    #[test]
    fn opening_privileges_follow_the_initial_address() {
        for address in ["https://example.org/", "https://localhost.example.org/", "https://example.org/127.0.0.1"] {
            assert_eq!(Opening::for_address(address), Opening::Outside, "{address}");
        }
        for address in ["http://127.0.0.1:8000/page.html", "http://[::1]:9000/"] {
            assert_eq!(Opening::for_address(address), Opening::LoopbackHttp, "{address}");
        }
        for address in ["https://captions.local./", "https://2130706433/", "https://[::ffff:7f00:1]:443/"] {
            assert_eq!(Opening::for_address(address), Opening::Local, "{address}");
        }
        assert!(!may_go("http", "localhost", true, Opening::Local));
    }

    #[test]
    fn content_rules_block_all_resource_types_with_local_top_exceptions() {
        let rules: Vec<serde_json::Value> = serde_json::from_str(&local_rule_json()).expect("rule JSON");
        let filter = |pattern: &str| rules.iter().any(|rule| rule["trigger"]["url-filter"] == pattern);
        for host in [
            "localhost",
            r"[^/?#@]*@[^/:?#@]*\.local",
            r"127\.[0-9]+\.[0-9]+\.[0-9]+",
            r"172\.1[6789]\.[0-9]+\.[0-9]+",
            r"172\.2[0-9]\.[0-9]+\.[0-9]+",
            r"\[::1\]",
            r"\[fe[89ab][0-9a-f]:[0-9a-f:]+\]",
            r"\[::ffff:7f[0-9a-f][0-9a-f]:[0-9a-f]+\]",
        ] {
            let pattern = format!(r"^[a-z][a-z0-9+.-]*://{host}\.?[/?#]");
            assert!(filter(&pattern), "{pattern}");
        }
        let top = &rules[0]["trigger"]["unless-top-url"];
        assert!(top.as_array().is_some_and(|urls| urls.iter().any(|url| url == r"^https?://localhost\.?[/?#]")));
        for rule in &rules {
            assert_eq!(rule["action"]["type"], "block");
            assert_eq!(&rule["trigger"]["unless-top-url"], top);
            assert!(rule["trigger"].get("resource-type").is_none());
        }
    }

    #[test]
    fn content_rule_patterns_agree_with_the_host_classifier() {
        let rules: Vec<serde_json::Value> = serde_json::from_str(&local_rule_json()).expect("rule JSON");
        let compile = |patterns: Vec<&str>| {
            regex::RegexSetBuilder::new(patterns).case_insensitive(true).build().expect("rule patterns")
        };
        let requests = compile(rules.iter().map(|rule| rule["trigger"]["url-filter"].as_str().unwrap()).collect());
        let top = compile(
            rules[0]["trigger"]["unless-top-url"].as_array().unwrap().iter().map(|url| url.as_str().unwrap()).collect(),
        );

        for (host, local) in [
            ("127.1.2.3", true),
            ("0.0.0.0", true),
            ("10.1.2.3", true),
            ("172.31.2.3", true),
            ("192.168.2.3", true),
            ("169.254.2.3", true),
            ("100.64.2.3", true),
            ("[::1]", true),
            ("[::]", true),
            ("[fc00::1]", true),
            ("[FDFF:FFFF::1]", true),
            ("[FEBF::1]", true),
            ("[::ffff:127.1.2.3]", true),
            ("[::ffff:7f01:203]", true),
            ("[64:ff9b::192.168.2.3]", true),
            ("[64:ff9b::c0a8:203]", true),
            ("[64:ff9b::]", true),
            ("[64:ff9b::1]", true),
            ("localhost", true),
            ("a.localhost", true),
            ("a.local", true),
            ("a.LAN.", true),
            ("a.home.arpa", true),
            ("a.INTERNAL", true),
            ("router", true),
            ("3d-printer", true),
            ("8.8.8.8", false),
            ("172.32.2.3", false),
            ("100.128.2.3", false),
            ("[::2]", false),
            ("[2001:db8::1]", false),
            ("[fec0::1]", false),
            ("[::ffff:808:808]", false),
            ("[::ffff:8.8.8.8]", false),
            ("[64:ff9b::808:808]", false),
            ("[64:ff9b::8.8.8.8]", false),
            ("example.org", false),
            ("router.lan.example.org", false),
            ("router.home-arpa", false),
            ("localhost.example.org", false),
        ] {
            assert_eq!(is_local_host(host), local, "{host}");
            for scheme in ["http", "https", "ws", "wss", "ftp", "TEST+1.a-b"] {
                for url in [format!("{scheme}://{host}/"), format!("{scheme}://name:password@{host}:9000/127.0.0.1")] {
                    assert_eq!(requests.is_match(&url), local, "{url}");
                    assert_eq!(top.is_match(&url), local && matches!(scheme, "http" | "https"), "{url}");
                }
                for url in [format!("{scheme}://{host}"), format!("{scheme}://{host}:9000")] {
                    assert_eq!(requests.is_match(&url), local, "{url}");
                }
            }
        }

        // WebKit canonicalises these browser spellings before applying its URL filters.
        for (spelling, canonical) in [
            ("127.1", "127.0.0.1"),
            ("2130706433", "127.0.0.1"),
            ("0177.0.0.01", "127.0.0.1"),
            ("0x7f.1", "127.0.0.1"),
            ("0x7f000001", "127.0.0.1"),
            ("[0:0:0:0:0:0:0:1]", "[::1]"),
            ("[0:0:0:0:0:ffff:7f00:1]", "[::ffff:7f00:1]"),
            ("[64:ff9b:0:0:0:0:7f00:1]", "[64:ff9b::7f00:1]"),
            ("0x08080808", "8.8.8.8"),
        ] {
            let url = format!("https://{canonical}/");
            assert_eq!(requests.is_match(&url), is_local_host(spelling), "{spelling}");
            assert_eq!(top.is_match(&url), is_local_host(spelling), "{spelling}");
        }
        for url in ["https://router@example.org/a.local", "https://router:123@example.org/"] {
            assert!(!requests.is_match(url), "{url}");
            assert!(!top.is_match(url), "{url}");
        }
    }

    #[test]
    fn a_picture_not_yet_taken_gives_way_to_a_newer_one_and_is_taken_once() {
        let frames = WebFrames::default();
        assert!(frames.next().is_none());
        frames.put(Frame { width: 1, height: 1, rgba: vec![1, 2, 3, 4] });
        frames.put(Frame { width: 1, height: 1, rgba: vec![5, 6, 7, 8] });
        assert_eq!(frames.next().map(|frame| frame.rgba), Some(vec![5, 6, 7, 8]));
        assert!(frames.next().is_none(), "taken once");
        assert!(frames.same(&frames.clone()) && !frames.same(&WebFrames::default()));
    }

    #[test]
    fn a_picture_the_same_as_the_last_is_let_go() {
        let frames = WebFrames::default();
        let picture = |byte: u8| Frame { width: 3, height: 1, rgba: vec![byte; 12] };
        frames.put(picture(1));
        assert!(frames.next().is_some());
        frames.put(picture(1));
        assert!(frames.next().is_none(), "the same picture again isn't drawn again");
        frames.put(picture(2));
        frames.put(picture(1));
        assert_eq!(frames.next().map(|frame| frame.rgba[0]), Some(1), "a change, and a change back, each count");
        assert_ne!(fingerprint(&[0; 9]), fingerprint(&[0, 0, 0, 0, 0, 0, 0, 0, 1]));
    }

    /// The screens wait for a page's first picture (VoxLive's captions going on): it has one
    /// once it has drawn, and still once that picture has been taken.
    #[test]
    fn a_page_has_a_picture_once_it_has_drawn() {
        let frames = WebFrames::default();
        assert!(!frames.has_picture());
        frames.put(Frame { width: 2, height: 1, rgba: vec![1; 8] });
        assert!(frames.has_picture());
        assert!(frames.next().is_some());
        assert!(frames.has_picture(), "still true once taken");
    }
}
