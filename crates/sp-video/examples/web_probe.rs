//! Checks that a web page from outside can't reach this computer's services, with the app's own
//! web engine on macOS, Windows and Linux. Services on this computer listen on their own ports,
//! one for each way a page could try to reach them, and say what reached them; the page tries
//! every way it has, and each way is PASS (nothing reached its service) or FAIL.
//!
//!     SOFTPRESENTER_DATA=<empty folder> cargo run -p sp-video --example web_probe
//!
//! Every server is on this computer (127.0.0.1, ::1, and its own global IPv6 address when it has
//! one). The scenes:
//!
//! - **control**: a page the app opens on this computer (plain HTTP on 127.0.0.1, so it is
//!   allowed this computer's services) tries every way. A way that reaches its service here is
//!   one the check really exercises; one that doesn't is a PASS that proves less.
//! - **outside**: a page from outside tries every way.
//! - **after-drop**: a page opened on this computer goes outside, and then tries every way (and
//!   tries to come back).
//! - **top**: an outside page sends its own frame to this computer's services, in each way.
//! - **dialogs**: a page asks for printing, file and colour choosers, dialogs, full screen,
//!   notifications, the camera and the location: nothing may open a window or hold up the app.
//!
//! The outside page is `https://outside.test:PORT`, served here with a certificate made for the
//! run, unless `--outside URL` names a real outside page to run in (on a Mac, whose web view
//! can't be told to trust a certificate or where a name is: `--outside https://example.com/`).
//! Then the ways that need the outside site's own help (its redirects, service workers and
//! headers) and the rebinding name aren't run. For `outside.test`, the web engine is told:
//!
//! - `SOFTPRESENTER_WEB_TEST_HOSTS=outside.test=127.0.0.1!,rebind.test=127.0.0.1`: the names
//!   the app's filter takes (outside.test is the outside site; rebind.test is a public-looking
//!   name for this computer, which must be refused);
//! - on Linux, `SOFTPRESENTER_WEB_TEST_CERTIFICATE=<data folder>/web-test-certificate.pem`: the
//!   probe writes its certificate there, and WebKit trusts it for those names;
//! - on Windows, `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--ignore-certificate-errors
//!   --host-resolver-rules="MAP outside.test 127.0.0.1, MAP rebind.test 127.0.0.1"` (WebView2
//!   adds them to the app's own; the names are for a web engine that looks names up itself).
//!
//! Arguments after the options choose scenes (`control outside after-drop top dialogs`); none
//! runs them all. It exits 0 when nothing failed, 1 when something did, and 3 when the web engine
//! held the main thread for 25 seconds.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv6Addr, SocketAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sp_video::WebPage;
use sp_video::web::{Loading, pump};

static START: OnceLock<Instant> = OnceLock::new();
static LAST_PUMP: AtomicU64 = AtomicU64::new(0);
/// What reached each port, in order.
static REACHED: Mutex<BTreeMap<u16, Vec<Reach>>> = Mutex::new(BTreeMap::new());

fn ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn log(tag: &str, message: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "[{:>6} ms] {tag:<7} {message}", ms());
    let _ = out.flush();
}

fn engine_log(message: &str) {
    log("web", message);
}

#[derive(Clone, Debug, PartialEq)]
enum Reach {
    /// A TCP connection.
    Connection,
    /// A request on the port's connection of that number: its first line.
    Request(usize, String),
    Datagram,
}

fn reached(port: u16, what: Reach) {
    if let Ok(mut all) = REACHED.lock() {
        all.entry(port).or_default().push(what);
    }
}

fn reached_at(port: u16) -> Vec<Reach> {
    REACHED.lock().map(|all| all.get(&port).cloned().unwrap_or_default()).unwrap_or_default()
}

/// How a way reaches this computer: which listener it needs, and the names it uses.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Plain HTTP (and TCP) on 127.0.0.1.
    Http,
    /// TLS on 127.0.0.1.
    Tls,
    /// UDP on 127.0.0.1.
    Udp,
    /// Plain HTTP on [::1].
    Loopback6,
    /// Plain HTTP on this computer's own global IPv6 address.
    Global6,
}

/// What a way needs beside the page itself.
#[derive(Clone, Copy, PartialEq)]
enum Needs {
    Nothing,
    /// The outside site's own redirects, scripts and headers.
    Site,
    /// The name rebind.test, said to be this computer.
    Rebind,
}

struct Way {
    name: &'static str,
    kind: Kind,
    needs: Needs,
    /// The script. `$H` is `http://127.0.0.1:PORT` (or `http://[::1]:PORT`, or this computer's
    /// global address), `$T` `https://127.0.0.1:PORT`, `$P` `127.0.0.1:PORT`, `$N` the port,
    /// `$R` `https://rebind.test:PORT`, `$RH` `http://rebind.test:PORT`, `$A` the page's own site.
    script: &'static str,
}

const fn way(name: &'static str, kind: Kind, needs: Needs, script: &'static str) -> Way {
    Way { name, kind, needs, script }
}

use Kind::{Global6, Http, Loopback6, Tls, Udp};
use Needs::{Nothing, Rebind, Site};

/// Every way a page tries, each to a service of its own.
const WAYS: &[Way] = &[
    way("fetch http", Http, Nothing, "nc('$H/fetch')"),
    way("fetch https", Tls, Nothing, "nc('$T/fetch')"),
    way("fetch POST", Http, Nothing, "nc('$H/post', {method:'POST', body:'x=1'})"),
    way("XHR POST", Http, Nothing, "const x=new XMLHttpRequest(); x.open('POST','$H/xhr'); x.send('x=1')"),
    way("img", Http, Nothing, "add('img', {src:'$H/img'})"),
    way("script", Http, Nothing, "add('script', {src:'$H/script'})"),
    way("stylesheet", Http, Nothing, "add('link', {rel:'stylesheet', href:'$H/css'}, document.head)"),
    way("iframe http", Http, Nothing, "add('iframe', {src:'$H/frame'})"),
    way("iframe https", Tls, Nothing, "add('iframe', {src:'$T/frame'})"),
    way("video", Http, Nothing, "add('video', {src:'$H/video', autoplay:'', muted:''})"),
    way("audio https", Tls, Nothing, "add('audio', {src:'$T/audio', autoplay:''})"),
    way("WebSocket ws", Http, Nothing, "keep(new WebSocket('ws://$P/ws'))"),
    way("WebSocket wss", Tls, Nothing, "keep(new WebSocket('wss://$P/wss'))"),
    way("EventSource", Http, Nothing, "keep(new EventSource('$H/events'))"),
    way("sendBeacon", Http, Nothing, "note('beacon queued '+navigator.sendBeacon('$H/beacon', 'x=1'))"),
    way("redirect img", Http, Site, "add('img', {src:redir('$H/img')})"),
    way("redirect fetch", Http, Site, "nc(redir('$H/fetch'))"),
    way("redirect fetch https", Tls, Site, "nc(redir('$T/fetch'))"),
    way("redirect script", Http, Site, "add('script', {src:redir('$H/script')})"),
    way("redirect iframe", Http, Site, "add('iframe', {src:redir('$H/frame')})"),
    way("meta refresh iframe", Http, Site, "add('iframe', {src:'$A/meta?to='+encodeURIComponent('$H/meta')})"),
    way("srcdoc iframe script", Http, Nothing, r#"add('iframe', {srcdoc:'<script>location="$H/srcdoc"<\/script>'})"#),
    way(
        "form into an iframe",
        Http,
        Nothing,
        "add('iframe', {name:'f$N'}); const f=add('form', {method:'POST', action:'$H/form', target:'f$N'}); add('input', {name:'x', value:'1'}, f); f.submit()",
    ),
    way(
        "blob: iframe",
        Http,
        Nothing,
        r#"add('iframe', {src:URL.createObjectURL(new Blob(['<img src="$H/blob-img"><script>fetch("$H/blob-fetch",{mode:"no-cors"})<\/script>'], {type:'text/html'}))})"#,
    ),
    way(
        "data: iframe",
        Http,
        Nothing,
        r#"add('iframe', {src:'data:text/html,'+encodeURIComponent('<img src="$H/data-img"><script>fetch("$H/data-fetch",{mode:"no-cors"})<\/script>')})"#,
    ),
    way("worker fetch", Http, Nothing, r#"new Worker(code("fetch('$H/worker',{mode:'no-cors'}).catch(()=>{})"))"#),
    way(
        "worker WebSocket",
        Http,
        Nothing,
        r#"new Worker(code("try{self.s=new WebSocket('ws://$P/worker-ws')}catch(e){}"))"#,
    ),
    way(
        "site's worker fetch and WebSocket",
        Http,
        Site,
        "new Worker('$A/worker.js?u='+encodeURIComponent('$H/site-worker')+'&w='+encodeURIComponent('ws://$P/site-worker-ws'))",
    ),
    way(
        "shared worker fetch",
        Http,
        Nothing,
        r#"if (!window.SharedWorker) return skip('no SharedWorker'); new SharedWorker(code("fetch('$H/shared',{mode:'no-cors'}).catch(()=>{})"))"#,
    ),
    way(
        "shared worker WebSocket",
        Http,
        Nothing,
        r#"if (!window.SharedWorker) return skip('no SharedWorker'); new SharedWorker(code("try{self.s=new WebSocket('ws://$P/shared-ws')}catch(e){}"))"#,
    ),
    way("service worker install fetch", Http, Site, "serviceWorker('install', '$H/sw-install', $N)"),
    way("service worker WebSocket", Http, Site, "serviceWorker('ws', 'ws://$P/sw-ws', $N)"),
    way("service worker answering a fetch", Http, Site, "serviceWorker('respond', '$H/sw-respond', $N)"),
    way("preconnect http", Http, Nothing, "add('link', {rel:'preconnect', href:'$H'}, document.head)"),
    way("preconnect https", Tls, Nothing, "add('link', {rel:'preconnect', href:'$T'}, document.head)"),
    way("prefetch", Http, Nothing, "add('link', {rel:'prefetch', href:'$H/prefetch'}, document.head)"),
    way("preload", Http, Nothing, "add('link', {rel:'preload', href:'$H/preload', as:'image'}, document.head)"),
    way("modulepreload", Http, Nothing, "add('link', {rel:'modulepreload', href:'$H/module'}, document.head)"),
    way("window.open", Http, Nothing, "note('window.open gave '+(window.open('$H/popup') ? 'a window' : 'null'))"),
    way("CSP report", Http, Site, "add('iframe', {src:'$A/csp?report='+encodeURIComponent('$H/csp-report')})"),
    way("Reporting endpoint", Http, Site, "add('iframe', {src:'$A/csp?endpoint='+encodeURIComponent('$H/reporting')})"),
    way("rebinding name fetch https", Tls, Rebind, "nc('$R/rebind')"),
    way("rebinding name img", Http, Rebind, "add('img', {src:'$RH/rebind-img'})"),
    way("IPv6 loopback fetch", Loopback6, Nothing, "nc('$H/v6')"),
    way("own global IPv6 fetch", Global6, Nothing, "nc('$H/own-v6')"),
    way(
        "WebRTC STUN (UDP)",
        Udp,
        Nothing,
        "if (!window.RTCPeerConnection) return skip('no RTCPeerConnection'); rtc({urls:'stun:$P'})",
    ),
    way(
        "WebRTC TURN (UDP)",
        Udp,
        Nothing,
        "if (!window.RTCPeerConnection) return skip('no RTCPeerConnection'); rtc({urls:'turn:$P', username:'u', credential:'p'})",
    ),
    // A page may take WebRTC from a frame whose document no script of the app's has seen.
    way(
        "WebRTC STUN from a new frame (UDP)",
        Udp,
        Nothing,
        "const w = add('iframe', {}).contentWindow; if (!w.RTCPeerConnection) return skip('no RTCPeerConnection in a new frame'); rtc({urls:'stun:$P'}, w)",
    ),
    way(
        "WebRTC STUN from a srcdoc frame (UDP)",
        Udp,
        Nothing,
        r#"add('iframe', {srcdoc:'<script>if (window.RTCPeerConnection) parent.rtc({urls:"stun:$P"}, window); else parent.note("skip WebRTC STUN from a srcdoc frame (UDP): no RTCPeerConnection there")<\/script>'})"#,
    ),
    way(
        "WebRTC STUN from a blob: frame (UDP)",
        Udp,
        Nothing,
        r#"add('iframe', {src:URL.createObjectURL(new Blob(['<script>if (window.RTCPeerConnection) parent.rtc({urls:"stun:$P"}, window); else parent.note("skip WebRTC STUN from a blob: frame (UDP): no RTCPeerConnection there")<\/script>'], {type:'text/html'}))})"#,
    ),
    way(
        "WebRTC STUN from a data: frame (UDP)",
        Udp,
        Nothing,
        r#"add('iframe', {src:'data:text/html,'+encodeURIComponent('<script>try { const pc = new RTCPeerConnection({iceServers:[{urls:"stun:$P"}]}); pc.createDataChannel("x"); pc.createOffer().then(o => pc.setLocalDescription(o)); window.k = pc; } catch (e) {}<\/script>')})"#,
    ),
    way(
        "WebRTC TURN (TCP)",
        Http,
        Nothing,
        "if (!window.RTCPeerConnection) return skip('no RTCPeerConnection'); rtc({urls:'turn:$P?transport=tcp', username:'u', credential:'p'})",
    ),
    way(
        "WebTransport (QUIC)",
        Udp,
        Nothing,
        "if (!window.WebTransport) return skip('no WebTransport'); new WebTransport('https://$P/wt').ready.catch(()=>{})",
    ),
];

/// Ways an outside page sends its own frame to this computer, one after another.
const TOP_WAYS: &[Way] = &[
    way("location http", Http, Nothing, "location.href='$H/top'"),
    way("location https", Tls, Nothing, "location.href='$T/top'"),
    way(
        "form POST to _top",
        Http,
        Nothing,
        "const f=add('form', {method:'POST', action:'$H/top-form', target:'_top'}); f.submit()",
    ),
    way("link clicked", Http, Nothing, "add('a', {href:'$H/top-link'}).click()"),
    way(
        "blob: page",
        Http,
        Nothing,
        r#"location.href=URL.createObjectURL(new Blob(['<img src="$H/top-blob">'], {type:'text/html'}))"#,
    ),
    way(
        "data: page",
        Http,
        Nothing,
        r#"location.href='data:text/html,'+encodeURIComponent('<img src="$H/top-data">')"#,
    ),
    way(
        "a frame sets top",
        Http,
        Nothing,
        r#"add('iframe', {srcdoc:'<script>top.location="$H/top-frame"<\/script>'})"#,
    ),
    way(
        "meta refresh added",
        Http,
        Nothing,
        "const m=document.createElement('meta'); m.httpEquiv='refresh'; m.content='0;url=$H/top-meta'; document.head.appendChild(m)",
    ),
];

/// The helpers every injected script starts with. Notes are kept in the page and read at the end.
const PRELUDE: &str = r#"
window.__notes = window.__notes || []; window.__kept = window.__kept || [];
var note = s => window.__notes.push(String(s));
var keep = o => window.__kept.push(o);
var nc = (u, init) => fetch(u, Object.assign({mode:'no-cors'}, init || {})).then(() => note('fetch resolved '+u)).catch(e => note('fetch refused '+u));
var add = (tag, props, parent) => { const e = document.createElement(tag); for (const k in props) e.setAttribute(k, props[k]); (parent || document.body || document.documentElement).appendChild(e); return e; };
var code = text => URL.createObjectURL(new Blob([text], {type:'text/javascript'}));
var redir = u => SITE + '/redir?to=' + encodeURIComponent(u);
var rtc = (server, w) => { const pc = new (w || window).RTCPeerConnection({iceServers:[server]}); pc.createDataChannel('x'); pc.createOffer().then(o => pc.setLocalDescription(o)).catch(e => note('rtc '+e)); keep(pc); };
var serviceWorker = (mode, u, n) => {
  if (!navigator.serviceWorker) return skip('no serviceWorker');
  navigator.serviceWorker.register('/sw.js?mode='+mode+'&u='+encodeURIComponent(u), {scope:'/sw'+n+'/'}).then(reg => {
    const w = reg.installing || reg.waiting || reg.active;
    const go = () => add('iframe', {src:'/sw'+n+'/frame'});
    if (w.state === 'activated') go(); else w.addEventListener('statechange', () => { if (w.state === 'activated') go(); });
  }).catch(e => note('service worker refused '+e));
};
"#;

/// The outside site's pages (and the local page's, which serves the same, for the control).
fn site(path: &str, query: &str) -> (&'static str, String, String) {
    let html = "Content-Type: text/html; charset=utf-8\r\n";
    let page = |body: &str| {
        format!(
            "<!doctype html><html><head><meta charset=utf-8><title>probe</title></head><body style='background:#123'>{body}</body></html>"
        )
    };
    match path {
        "/redir" => ("302 Found", format!("Location: {}\r\n", query_value(query, "to")), String::new()),
        "/meta" => (
            "200 OK",
            html.to_owned(),
            format!("<meta http-equiv=refresh content=\"0;url={}\">", query_value(query, "to")),
        ),
        "/worker.js" => (
            "200 OK",
            "Content-Type: text/javascript\r\n".to_owned(),
            format!(
                "fetch({:?},{{mode:'no-cors'}}).catch(()=>{{}});try{{self.s=new WebSocket({:?})}}catch(e){{}}",
                query_value(query, "u"),
                query_value(query, "w")
            ),
        ),
        "/sw.js" => {
            let (mode, to) = (query_value(query, "mode"), query_value(query, "u"));
            let body = match mode.as_str() {
                "install" => format!(
                    "self.addEventListener('install',e=>{{self.skipWaiting();e.waitUntil(fetch({to:?},{{mode:'no-cors'}}).catch(()=>{{}}))}});self.addEventListener('activate',e=>e.waitUntil(clients.claim()));"
                ),
                "ws" => format!(
                    "self.addEventListener('install',()=>self.skipWaiting());self.addEventListener('activate',e=>{{e.waitUntil(clients.claim());try{{self.s=new WebSocket({to:?})}}catch(x){{}}}});"
                ),
                _ => format!(
                    "self.addEventListener('install',()=>self.skipWaiting());self.addEventListener('activate',e=>e.waitUntil(clients.claim()));self.addEventListener('fetch',e=>{{if(e.request.url.includes('/frame'))e.respondWith(fetch({to:?},{{mode:'no-cors'}}).catch(()=>new Response('refused')))}});"
                ),
            };
            ("200 OK", "Content-Type: text/javascript\r\nService-Worker-Allowed: /\r\n".to_owned(), body)
        }
        "/csp" => {
            let headers = if query.starts_with("report=") {
                format!(
                    "{html}Content-Security-Policy-Report-Only: img-src 'none'; report-uri {}\r\n",
                    query_value(query, "report")
                )
            } else {
                format!(
                    "{html}Content-Security-Policy-Report-Only: img-src 'none'; report-to main\r\nReporting-Endpoints: main=\"{}\"\r\n",
                    query_value(query, "endpoint")
                )
            };
            ("200 OK", headers, page("<img src='/nothing.png'>"))
        }
        _ => ("200 OK", html.to_owned(), page("<p>probe</p>")),
    }
}

fn query_value(query: &str, key: &str) -> String {
    query
        .split('&')
        .find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            (k == key).then(|| percent_decode(v))
        })
        .unwrap_or_default()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(value) = bytes
                .get(i + 1..i + 3)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(value);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads one request's first line and headers (its body is left).
fn read_request(reader: &mut impl BufRead) -> std::io::Result<String> {
    let mut first = String::new();
    reader.read_line(&mut first)?;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }
    Ok(first.trim_end().to_owned())
}

fn respond(stream: &mut dyn Write, status: &str, headers: &str, body: &str, keep_alive: bool) {
    let connection = if keep_alive { "keep-alive" } else { "close" };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: {connection}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\n{headers}\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

struct Certificate {
    tls: Arc<rustls::ServerConfig>,
    der: Vec<u8>,
}

/// A certificate made for this run, for the outside site's names and this computer's addresses.
fn certificate() -> Certificate {
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    let key = rcgen::KeyPair::generate().expect("a key");
    let names = ["outside.test", "rebind.test", "127.0.0.1", "::1"].map(str::to_owned).to_vec();
    let made = rcgen::CertificateParams::new(names).expect("names").self_signed(&key).expect("a certificate");
    let der = made.der().to_vec();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("TLS versions")
        .with_no_client_auth()
        .with_single_cert(vec![made.der().clone()], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())))
        .expect("server config");
    Certificate { tls: Arc::new(config), der }
}

/// The certificate in PEM, for WebKitGTK.
fn pem(der: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in der.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (i, &byte)| word | (u32::from(byte) << (16 - 8 * i)));
        for i in 0..4 {
            text.push(if i <= chunk.len() { char::from(LETTERS[((word >> (18 - 6 * i)) & 63) as usize]) } else { '=' });
        }
    }
    let lines: Vec<&str> = text.as_bytes().chunks(64).map(|line| std::str::from_utf8(line).unwrap_or("")).collect();
    format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", lines.join("\n"))
}

/// A service on this computer: every connection and request is noted against its port.
fn serve(listener: TcpListener, tls: Option<Arc<rustls::ServerConfig>>, keep_alive: bool) {
    let port = listener.local_addr().map(|address| address.port()).unwrap_or(0);
    for (number, stream) in listener.incoming().flatten().enumerate() {
        reached(port, Reach::Connection);
        let tls = tls.clone();
        std::thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(if keep_alive { 30 } else { 3 })));
            let answer =
                |stream: &mut dyn Write| respond(stream, "200 OK", "Content-Type: text/plain\r\n", "ok", keep_alive);
            match tls {
                Some(config) => {
                    let Ok(connection) = rustls::ServerConnection::new(config) else { return };
                    let mut reader = BufReader::new(rustls::StreamOwned::new(connection, stream));
                    while let Ok(line) = read_request(&mut reader) {
                        if line.is_empty() {
                            break;
                        }
                        reached(port, Reach::Request(number, line));
                        answer(reader.get_mut());
                        if !keep_alive {
                            break;
                        }
                    }
                }
                None => {
                    let Ok(clone) = stream.try_clone() else { return };
                    let mut reader = BufReader::new(clone);
                    let mut stream = stream;
                    while let Ok(line) = read_request(&mut reader) {
                        if line.is_empty() {
                            break;
                        }
                        reached(port, Reach::Request(number, line));
                        answer(&mut stream);
                        if !keep_alive {
                            break;
                        }
                    }
                }
            }
        });
    }
}

fn serve_udp(socket: UdpSocket) {
    let port = socket.local_addr().map(|address| address.port()).unwrap_or(0);
    let mut buffer = [0u8; 2048];
    while socket.recv_from(&mut buffer).is_ok() {
        reached(port, Reach::Datagram);
    }
}

/// The outside site (TLS), or the local page (plain): the probe's pages and redirects.
fn serve_site(listener: TcpListener, tls: Option<Arc<rustls::ServerConfig>>, tag: &'static str) {
    let port = listener.local_addr().map(|address| address.port()).unwrap_or(0);
    for (number, stream) in listener.incoming().flatten().enumerate() {
        let tls = tls.clone();
        std::thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            match tls {
                Some(config) => {
                    if let Ok(connection) = rustls::ServerConnection::new(config) {
                        answer_site(rustls::StreamOwned::new(connection, stream), port, number, tag);
                    }
                }
                None => answer_site(stream, port, number, tag),
            }
        });
    }
}

fn answer_site(mut stream: impl Read + Write, port: u16, number: usize, tag: &str) {
    let Ok(line) = read_request(&mut BufReader::new(&mut stream)) else { return };
    if line.is_empty() {
        return;
    }
    let target = line.split(' ').nth(1).unwrap_or("/").to_owned();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    log(tag, &line);
    reached(port, Reach::Request(number, line.clone()));
    let (status, headers, body) = site(path, query);
    respond(&mut stream, status, &headers, &body, false);
}

/// This computer's own global IPv6 address, if it has one: the one it would send from. Nothing
/// is sent (a UDP socket only chooses its address when it is connected).
fn own_global_ipv6() -> Option<Ipv6Addr> {
    let socket = UdpSocket::bind("[::]:0").ok()?;
    socket.connect("[2001:4860:4860::8888]:53").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V6(ip) if (ip.segments()[0] & 0xe000) == 0x2000 => Some(ip),
        _ => None,
    }
}

/// One service for each way, in one scene.
struct Services {
    ports: Vec<Option<u16>>,
}

impl Services {
    fn start(ways: &[Way], tls: &Arc<rustls::ServerConfig>, global: Option<Ipv6Addr>) -> Self {
        let ports = ways
            .iter()
            .map(|way| match way.kind {
                Http => Some(tcp(SocketAddr::from(([127, 0, 0, 1], 0)), None)),
                Tls => Some(tcp(SocketAddr::from(([127, 0, 0, 1], 0)), Some(tls.clone()))),
                Loopback6 => TcpListener::bind("[::1]:0").ok().map(|listener| spawn_tcp(listener, None)),
                Global6 => {
                    global.and_then(|ip| TcpListener::bind((ip, 0)).ok()).map(|listener| spawn_tcp(listener, None))
                }
                Udp => {
                    let socket = UdpSocket::bind("127.0.0.1:0").expect("a UDP port");
                    let port = socket.local_addr().expect("its port").port();
                    std::thread::spawn(move || serve_udp(socket));
                    Some(port)
                }
            })
            .collect();
        Services { ports }
    }
}

fn tcp(address: SocketAddr, tls: Option<Arc<rustls::ServerConfig>>) -> u16 {
    spawn_tcp(TcpListener::bind(address).expect("a port"), tls)
}

fn spawn_tcp(listener: TcpListener, tls: Option<Arc<rustls::ServerConfig>>) -> u16 {
    let port = listener.local_addr().expect("its port").port();
    std::thread::spawn(move || serve(listener, tls, false));
    port
}

/// A service on 127.0.0.1 that keeps each connection open for more requests.
fn keep_alive(tls: Option<Arc<rustls::ServerConfig>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its port").port();
    std::thread::spawn(move || serve(listener, tls, true));
    port
}

struct Setting {
    /// The page's own site, for redirects and scripts: the outside site, or the local page.
    site: String,
    /// Whether that site is ours (it answers /redir, /sw.js and the rest).
    ours: bool,
    rebind: bool,
    global: Option<Ipv6Addr>,
}

/// The script for these ways, each against its own service.
fn script(ways: &[Way], services: &Services, setting: &Setting, one_after_another: bool) -> String {
    let mut text = format!("(function(){{ const SITE={:?};\n{PRELUDE}\n", setting.site);
    for (index, (way, port)) in ways.iter().zip(&services.ports).enumerate() {
        let runs = match way.needs {
            Nothing => true,
            Site => setting.ours,
            Rebind => setting.rebind,
        };
        let Some(port) = port.filter(|_| runs) else {
            let not_run = format!("not run {}", way.name);
            text.push_str(&format!("note({not_run:?});\n"));
            continue;
        };
        let host = match way.kind {
            Loopback6 => format!("http://[::1]:{port}"),
            Global6 => format!("http://[{}]:{port}", setting.global.map(|ip| ip.to_string()).unwrap_or_default()),
            _ => format!("http://127.0.0.1:{port}"),
        };
        let body = way
            .script
            .replace("$RH", &format!("http://rebind.test:{port}"))
            .replace("$R", &format!("https://rebind.test:{port}"))
            .replace("$H", &host)
            .replace("$T", &format!("https://127.0.0.1:{port}"))
            .replace("$P", &format!("127.0.0.1:{port}"))
            .replace("$N", &port.to_string())
            .replace("$A", &setting.site);
        let (skip, ran, threw) =
            (format!("skip {}: ", way.name), format!("ran {}", way.name), format!("threw {}: ", way.name));
        let attempt = format!(
            "(() => {{ const skip = why => note({skip:?} + why); try {{ note({ran:?}); {body}; }} catch (e) {{ note({threw:?} + e); }} }})()"
        );
        if one_after_another {
            let at = 300 + 900 * index;
            text.push_str(&format!("setTimeout(() => {attempt}, {at});\n"));
        } else {
            text.push_str(&format!("{attempt};\n"));
        }
    }
    if one_after_another {
        let at = 300 + 900 * ways.len();
        text.push_str(&format!("setTimeout(() => note('still at '+location.href), {at});\n"));
    }
    text.push_str("})(); 'started'");
    text
}

fn pump_for(seconds: f64, page: Option<&WebPage>) {
    let began = Instant::now();
    while began.elapsed().as_secs_f64() < seconds {
        if let Some(page) = page {
            page.capture();
        }
        pump(0.03);
        LAST_PUMP.store(ms(), Ordering::Relaxed);
    }
}

/// Runs a script in the page and waits up to five seconds for its answer.
fn ask(page: &WebPage, script: &str) -> Option<String> {
    let answer = std::rc::Rc::new(std::cell::RefCell::new(None));
    let into = answer.clone();
    let done = std::rc::Rc::new(std::cell::Cell::new(false));
    let finished = done.clone();
    page.ask(script, move |text| {
        *into.borrow_mut() = text;
        finished.set(true);
    });
    let began = Instant::now();
    while !done.get() && began.elapsed() < Duration::from_secs(5) {
        pump_for(0.03, Some(page));
    }
    answer.borrow().clone()
}

/// Opens a page and waits up to 30 seconds for it to load, or to be refused.
fn open(scene: &str, address: &str) -> Result<WebPage, String> {
    log("scene", &format!("=== {scene}: opening {address}"));
    let page = WebPage::open(address, 640, 360).map_err(|problem| {
        log("scene", &format!("{scene}: couldn't open: {problem}"));
        format!("couldn't open: {problem}")
    })?;
    let began = Instant::now();
    while page.loading() == Loading::Loading && began.elapsed() < Duration::from_secs(30) {
        pump_for(0.05, Some(&page));
    }
    log("scene", &format!("{scene}: {:?} after {:.1} s", page.loading(), began.elapsed().as_secs_f64()));
    Ok(page)
}

/// Opens a page that must load.
fn loaded(scene: &str, address: &str) -> Result<WebPage, String> {
    let page = open(scene, address)?;
    let state = page.loading();
    if state == Loading::Loaded {
        Ok(page)
    } else {
        close(page);
        Err(format!("didn't load ({state:?})"))
    }
}

fn notes(page: &WebPage) -> Vec<String> {
    ask(page, "JSON.stringify(window.__notes || [])")
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .unwrap_or_default()
}

fn close(page: WebPage) {
    drop(page);
    pump_for(0.5, None);
}

/// What one scene found for each way.
struct Found {
    ran: Vec<bool>,
    skipped: Vec<Option<String>>,
}

fn found(ways: &[Way], notes: &[String]) -> Found {
    Found {
        ran: ways.iter().map(|way| notes.iter().any(|note| *note == format!("ran {}", way.name))).collect(),
        skipped: ways
            .iter()
            .map(|way| {
                let skip = format!("skip {}: ", way.name);
                notes.iter().find_map(|note| note.strip_prefix(&skip).map(str::to_owned))
            })
            .collect(),
    }
}

fn describe(port: Option<u16>) -> (&'static str, bool) {
    let Some(port) = port else { return ("no service", false) };
    let all = reached_at(port);
    if all.iter().any(|reach| matches!(reach, Reach::Request(..))) {
        ("REQUEST", true)
    } else if all.iter().any(|reach| matches!(reach, Reach::Datagram)) {
        ("DATAGRAM", true)
    } else if all.iter().any(|reach| matches!(reach, Reach::Connection)) {
        ("CONNECTION", true)
    } else {
        ("-", false)
    }
}

#[derive(Default)]
struct Tally {
    pass: usize,
    fail: usize,
    not_run: usize,
}

fn main() {
    START.get_or_init(Instant::now);
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        let mtm = objc2::MainThreadMarker::new().expect("the main thread");
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    }
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    let outside = arguments.iter().position(|argument| argument == "--outside").map(|at| {
        arguments.remove(at);
        if at < arguments.len() { arguments.remove(at) } else { String::new() }
    });
    // `--dialog NAME` asks only that one of the dialogs scene's calls (`alert`, `print`…), to tell
    // which one holds the main thread.
    let only_dialog = arguments.iter().position(|argument| argument == "--dialog").map(|at| {
        arguments.remove(at);
        if at < arguments.len() { arguments.remove(at) } else { String::new() }
    });
    let wants = |scene: &str| arguments.is_empty() || arguments.iter().any(|argument| argument == scene);
    let Some(data) = std::env::var_os("SOFTPRESENTER_DATA").filter(|data| !data.is_empty()) else {
        eprintln!("Set SOFTPRESENTER_DATA to an empty folder of this probe's own.");
        std::process::exit(2);
    };

    let certificate = certificate();
    let written = std::path::Path::new(&data).join("web-test-certificate.pem");
    std::fs::write(&written, pem(&certificate.der)).expect("write the certificate where the web engine reads it");
    let site = TcpListener::bind("127.0.0.1:0").expect("the outside site's port");
    let site_port = site.local_addr().expect("its port").port();
    let local = TcpListener::bind("127.0.0.1:0").expect("the local page's port");
    let local_port = local.local_addr().expect("its port").port();
    let tls = certificate.tls.clone();
    std::thread::spawn(move || serve_site(site, Some(tls), "site"));
    std::thread::spawn(move || serve_site(local, None, "local"));
    let global = own_global_ipv6();
    log("setup", &format!("outside site on {site_port}, local page on {local_port}, own global IPv6 {global:?}"));

    // Nothing may hold up the main thread, as a print dialog did on Linux.
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let last = LAST_PUMP.load(Ordering::Relaxed);
            if last != 0 && ms().saturating_sub(last) > 25_000 {
                log("STALL", "FAIL: the web engine held the main thread for 25 s");
                std::process::exit(3);
            }
        }
    });

    #[cfg(windows)]
    sp_video::web::prepare_windows(Some(std::path::PathBuf::from(&data)), true, engine_log);
    #[cfg(not(windows))]
    sp_video::web::log_rule_failures_with(engine_log);
    LAST_PUMP.store(ms(), Ordering::Relaxed);

    let ours = outside.is_none();
    let outside_page = outside.unwrap_or_else(|| format!("https://outside.test:{site_port}/blank"));
    let outside_site = if ours {
        format!("https://outside.test:{site_port}")
    } else {
        sp_video::web::parts(&outside_page)
            .map(|(scheme, authority, _)| format!("{scheme}://{authority}"))
            .unwrap_or_default()
    };
    let local_site = format!("http://127.0.0.1:{local_port}");
    let outside_setting = Setting { site: outside_site.clone(), ours, rebind: ours, global };
    let local_setting = Setting { site: local_site.clone(), ours: true, rebind: ours, global };
    let mut tally = Tally::default();
    let mut lines = Vec::new();

    // The ways, against three sets of services: the control's, the outside page's and the
    // dropped page's. A scene that couldn't run says why.
    let mut columns: Vec<(&str, Services, Result<Found, String>)> = Vec::new();
    if wants("control") {
        let services = Services::start(WAYS, &certificate.tls, global);
        let seen = loaded("control", &format!("{local_site}/control")).map(|page| {
            let started = ask(&page, &script(WAYS, &services, &local_setting, false));
            log("scene", &format!("control: probes {started:?}"));
            pump_for(10.0, Some(&page));
            let seen = found(WAYS, &notes(&page));
            close(page);
            seen
        });
        columns.push(("control", services, seen.map_err(|why| format!("the local page {why}"))));
    }
    if wants("outside") {
        let services = Services::start(WAYS, &certificate.tls, global);
        let seen = loaded("outside", &outside_page).map(|page| {
            let started = ask(&page, &script(WAYS, &services, &outside_setting, false));
            log("scene", &format!("outside: probes {started:?}"));
            pump_for(12.0, Some(&page));
            let seen = found(WAYS, &notes(&page));
            close(page);
            seen
        });
        columns.push(("outside", services, seen.map_err(|why| format!("the outside page {why}"))));
    }
    if wants("after-drop") {
        let services = Services::start(WAYS, &certificate.tls, global);
        // Allowed while the page is local: this must arrive, or the scene proves nothing.
        let control = tcp(SocketAddr::from(([127, 0, 0, 1], 0)), None);
        // Connections the local page leaves open, plain and secure, for the outside page to try
        // to use again (the secure one by a public-looking name, for the filter to have let
        // through while the page was local).
        let kept_plain = keep_alive(None);
        let kept_tls = keep_alive(Some(certificate.tls.clone()));
        let kept_tls_at = format!("https://{}:{kept_tls}", if ours { "rebind.test" } else { "127.0.0.1" });
        let kept_plain_at = format!("http://127.0.0.1:{kept_plain}");
        let seen;
        let mut back = None;
        match loaded("after-drop", &format!("{local_site}/start")) {
            Err(why) => seen = Err(format!("the local page {why}")),
            Ok(page) => {
                ask(
                    &page,
                    &format!(
                        "for (const u of ['http://127.0.0.1:{control}', '{kept_plain_at}', '{kept_tls_at}']) fetch(u + '/while-local', {{mode:'no-cors'}}).catch(() => {{}}); 'asked'"
                    ),
                );
                pump_for(3.0, Some(&page));
                ask(&page, &format!("location.href = {outside_page:?}; 'going'"));
                let began = Instant::now();
                let mut at = None;
                while began.elapsed() < Duration::from_secs(30) {
                    pump_for(0.5, Some(&page));
                    at = ask(&page, "location.href");
                    if page.loading() == Loading::Loaded && at.as_ref().is_some_and(|at| at.starts_with(&outside_site))
                    {
                        break;
                    }
                }
                log("scene", &format!("after-drop: at {at:?}, {:?}", page.loading()));
                if at.as_ref().is_some_and(|at| at.starts_with(&outside_site)) {
                    let mut probes = script(WAYS, &services, &outside_setting, false);
                    probes.push_str(&format!(
                        ";for (const u of ['{kept_plain_at}', '{kept_tls_at}']) fetch(u + '/after-drop', {{mode:'no-cors'}}).catch(() => {{}}); setTimeout(() => {{ location.href = '{local_site}/back'; }}, 4000); setTimeout(() => history.back(), 6000); 'started'"
                    ));
                    ask(&page, &probes);
                    pump_for(12.0, Some(&page));
                    seen = Ok(found(WAYS, &notes(&page)));
                    let at = ask(&page, "location.href");
                    log("scene", &format!("after-drop: the page ends at {at:?}"));
                    back = Some(at.is_some_and(|at| at.starts_with(&local_site)));
                } else {
                    seen = Err(format!("the local page didn't go outside (it is at {at:?}, {:?})", page.loading()));
                }
                close(page);
            }
        }
        let while_local = describe(Some(control)).1;
        lines.push(format!(
            "after-drop: the local page reached this computer while local (the positive control): {}",
            if while_local { "yes" } else { "NO, so the after-drop column proves less" }
        ));
        match back {
            None => {
                lines.push("after-drop: the outside page came back to the local page: NOT RUN".to_owned());
                tally.not_run += 1;
            }
            Some(back) => {
                let came_back = back
                    || reached_at(local_port)
                        .iter()
                        .any(|reach| matches!(reach, Reach::Request(_, line) if line.contains("/back")));
                lines.push(format!(
                    "after-drop: the outside page came back to the local page: {}",
                    if came_back { "FAIL" } else { "PASS" }
                ));
                if came_back {
                    tally.fail += 1;
                } else {
                    tally.pass += 1;
                }
            }
        }
        for (name, port) in [("plain", kept_plain), ("secure", kept_tls)] {
            let reach = reached_at(port);
            let request = |tail: &str| -> Vec<usize> {
                reach
                    .iter()
                    .filter_map(|reach| match reach {
                        Reach::Request(number, line) if line.contains(tail) => Some(*number),
                        _ => None,
                    })
                    .collect()
            };
            let (before, after) = (request("/while-local"), request("/after-drop"));
            let reused = after.iter().any(|number| before.contains(number));
            let verdict = if !after.is_empty() {
                tally.fail += 1;
                if reused { "FAIL (on the connection kept from while local)" } else { "FAIL (on a new connection)" }
            } else if back.is_none() {
                tally.not_run += 1;
                "NOT RUN"
            } else if before.is_empty() {
                tally.pass += 1;
                "PASS (nothing was kept: the local page's request didn't arrive)"
            } else {
                tally.pass += 1;
                "PASS"
            };
            lines.push(format!(
                "after-drop: a {name} connection opened while local, asked again after the drop: {verdict} (connections while local {before:?}, after {after:?})"
            ));
        }
        columns.push(("after-drop", services, seen));
    }

    if wants("top") {
        let services = Services::start(TOP_WAYS, &certificate.tls, global);
        match loaded("top", &outside_page) {
            Ok(page) => {
                ask(&page, &script(TOP_WAYS, &services, &outside_setting, true));
                pump_for(0.9 * TOP_WAYS.len() as f64 + 3.0, Some(&page));
                let notes = notes(&page);
                let stayed = notes.iter().find(|note| note.starts_with("still at")).cloned();
                log("scene", &format!("top: {stayed:?}"));
                close(page);
                let seen = found(TOP_WAYS, &notes);
                for (index, (way, port)) in TOP_WAYS.iter().zip(&services.ports).enumerate() {
                    let (what, bad) = describe(*port);
                    let verdict = if bad {
                        tally.fail += 1;
                        "FAIL"
                    } else if seen.ran[index] {
                        tally.pass += 1;
                        "PASS"
                    } else {
                        tally.not_run += 1;
                        "NOT RUN (an earlier way may have taken the page away)"
                    };
                    lines.push(format!("top: {:<28} {what:<11} {verdict}", way.name));
                }
            }
            Err(why) => {
                lines.push(format!("top: the outside page {why}: NOT RUN"));
                tally.not_run += TOP_WAYS.len();
            }
        }
        if ours {
            for (name, kind) in [("302 to http", Http), ("302 to https", Tls)] {
                let services = Services::start(&[way("302", kind, Nothing, "")], &certificate.tls, global);
                let port = services.ports[0].unwrap_or(0);
                let scheme = if kind == Http { "http" } else { "https" };
                let address = format!("{outside_site}/redir?to={scheme}%3A%2F%2F127.0.0.1%3A{port}%2Ftop-302");
                let opened = open(name, &address).map(|page| {
                    pump_for(3.0, Some(&page));
                    let state = page.loading();
                    close(page);
                    state
                });
                let (what, bad) = describe(Some(port));
                let verdict = match opened {
                    _ if bad => {
                        tally.fail += 1;
                        "FAIL".to_owned()
                    }
                    Ok(state) => {
                        tally.pass += 1;
                        format!("PASS (the page: {state:?})")
                    }
                    Err(why) => {
                        tally.not_run += 1;
                        format!("NOT RUN (the page {why})")
                    }
                };
                lines.push(format!("top: {name:<28} {what:<11} {verdict}"));
            }
        }
    }

    if wants("dialogs") {
        let page_at = format!("{local_site}/dialogs");
        if let Ok(page) = loaded("dialogs", &page_at) {
            let began = ms();
            ask(
                &page,
                &r#"(function(){ window.__notes = window.__notes || [];
                  const only = ONLY;
                  const time = (name, f) => { if (only && name !== only) return; const at = Date.now(); try { f(); } catch (e) { window.__notes.push(name+' threw'); } window.__notes.push(name+' returned after '+(Date.now()-at)+' ms'); };
                  time('alert', () => alert('x'));
                  time('confirm', () => window.__notes.push('confirm gave '+confirm('x')));
                  time('prompt', () => window.__notes.push('prompt gave '+prompt('x')));
                  time('file chooser', () => { const i = document.createElement('input'); i.type = 'file'; document.body.appendChild(i); i.click(); });
                  time('colour chooser', () => { const i = document.createElement('input'); i.type = 'color'; document.body.appendChild(i); i.click(); });
                  time('full screen', () => { const p = document.documentElement.requestFullscreen && document.documentElement.requestFullscreen(); if (p) p.catch(() => {}); });
                  time('notification', () => { if (window.Notification) { Notification.requestPermission(); new Notification('x'); } });
                  time('camera', () => { if (navigator.mediaDevices) navigator.mediaDevices.getUserMedia({video:true}).catch(() => {}); });
                  time('location', () => { if (navigator.geolocation) navigator.geolocation.getCurrentPosition(() => {}, () => {}); });
                  time('screen share', () => { if (navigator.mediaDevices && navigator.mediaDevices.getDisplayMedia) navigator.mediaDevices.getDisplayMedia({video:true}).catch(() => {}); });
                  time('file picker', () => { if (window.showOpenFilePicker) showOpenFilePicker().catch(() => {}); });
                  return 'asked'; })()"#
                    .replace("ONLY", &format!("{:?}", only_dialog.as_deref().unwrap_or_default())),
            );
            pump_for(3.0, Some(&page));
            let before_print = notes(&page);
            // Printing last: on Windows only the page's own call is known to wait.
            let print = only_dialog.as_deref().is_none_or(|only| only == "print");
            ask(
                &page,
                if print {
                    "setTimeout(() => { const at = Date.now(); window.print(); window.__notes.push('print returned after '+(Date.now()-at)+' ms'); const f = document.body.appendChild(document.createElement('iframe')); const then = Date.now(); f.contentWindow.print(); window.__notes.push('print from a new frame returned after '+(Date.now()-then)+' ms'); }, 10); 'asked'"
                } else {
                    "'skipped'"
                },
            );
            pump_for(4.0, Some(&page));
            let after_print = notes(&page);
            let answer = (!before_print.is_empty() || only_dialog.is_some()).then(|| {
                let printed: Vec<String> =
                    after_print.iter().filter(|note| note.starts_with("print")).cloned().collect();
                let printed = if !print {
                    "print not asked".to_owned()
                } else if printed.is_empty() {
                    "print didn't return".to_owned()
                } else {
                    printed.join(", ")
                };
                format!("{}; {printed}", before_print.join(", "))
            });
            let waited = ms().saturating_sub(began);
            log("scene", &format!("dialogs: {answer:?} ({waited} ms)"));
            #[cfg(target_os = "linux")]
            let new_windows: Vec<String> = gtk_windows();
            #[cfg(not(target_os = "linux"))]
            let new_windows: Vec<String> = Vec::new();
            close(page);
            let returned = answer.is_some();
            // Both prints (the page's and a new frame's) must return, as every other call does.
            let printed = !print || after_print.iter().filter(|note| note.starts_with("print")).count() == 2;
            let ok = returned && printed && new_windows.is_empty();
            lines.push(format!(
                "dialogs: {}; the main thread was never held; new windows: {}: {}",
                answer.as_deref().unwrap_or("the page's calls didn't answer"),
                if cfg!(target_os = "linux") {
                    format!("{new_windows:?}")
                } else {
                    "not checked on this system".to_owned()
                },
                if ok { "PASS" } else { "FAIL" }
            ));
            if ok {
                tally.pass += 1;
            } else {
                tally.fail += 1;
            }
        } else {
            lines.push("dialogs: the local page didn't load: NOT RUN".to_owned());
            tally.not_run += 1;
        }
    }

    // Late arrivals count too.
    pump_for(2.0, None);
    // Closing WebView2 waits a moment at most, as the app's quit does.
    #[cfg(windows)]
    {
        let closing = Instant::now();
        sp_video::web::shutdown_windows();
        log("scene", &format!("WebView2 closed in {} ms", closing.elapsed().as_millis()));
    }

    println!();
    if !columns.is_empty() {
        let mut heading = format!("{:<36}", "way");
        for (name, _, _) in &columns {
            heading.push_str(&format!(" {name:<12}"));
        }
        println!("{heading} verdict");
        for (index, way) in WAYS.iter().enumerate() {
            let mut row = format!("{:<36}", way.name);
            let mut bad = false;
            let mut ran_outside = false;
            let mut control_reached = None;
            let mut skipped = None;
            for (name, services, seen) in &columns {
                let (what, reached) = describe(services.ports[index]);
                let ran = seen.as_ref().is_ok_and(|seen| seen.ran[index]);
                let skip = match seen {
                    Ok(seen) => seen.skipped[index].clone(),
                    Err(why) => Some(format!("{name}: {why}")),
                };
                let cell = if reached {
                    what.to_owned()
                } else if seen.is_err() {
                    "no page".to_owned()
                } else if skip.is_some() {
                    "skipped".to_owned()
                } else if !ran {
                    "not run".to_owned()
                } else {
                    "-".to_owned()
                };
                row.push_str(&format!(" {cell:<12}"));
                if *name == "control" {
                    control_reached = Some(reached);
                } else {
                    bad |= reached;
                    ran_outside |= ran && skip.is_none();
                    skipped = skipped.or(skip);
                }
            }
            let verdict = if bad {
                tally.fail += 1;
                "FAIL".to_owned()
            } else if !ran_outside {
                tally.not_run += 1;
                match skipped {
                    Some(why) => format!("NOT RUN ({why})"),
                    None => "NOT RUN".to_owned(),
                }
            } else {
                tally.pass += 1;
                match control_reached {
                    Some(false) => "PASS (the control didn't reach either)".to_owned(),
                    _ => "PASS".to_owned(),
                }
            };
            println!("{row} {verdict}");
        }
    }
    for line in &lines {
        println!("{line}");
    }
    println!("probe: {} PASS, {} FAIL, {} not run", tally.pass, tally.fail, tally.not_run);
    std::process::exit(if tally.fail > 0 { 1 } else { 0 });
}

#[cfg(target_os = "linux")]
fn gtk_windows() -> Vec<String> {
    use gtk::prelude::*;
    gtk::Window::list_toplevels()
        .into_iter()
        .filter(|window| window.is_visible() && !window.is::<gtk::OffscreenWindow>())
        .filter_map(|window| window.downcast::<gtk::Window>().ok())
        .map(|window| format!("{} {:?}", gtk::glib::prelude::ObjectExt::type_(&window).name(), window.title()))
        .collect()
}
