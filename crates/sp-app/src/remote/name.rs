//! A Room box's own public name (`k7q2m9.r.example.com`) and the certificate a public CA issued
//! for it, kept beside the certificate made on this computer (`cert.rs`), in the same private
//! `remote` folder. Prototype (Phase 1 of the Room certificate plan): no service registers the
//! name or renews the certificate yet; the operator makes the request (`sp remote name csr`) and
//! installs the chain issued for it (`sp remote name install`).
//!
//! - **One key.** The request is made from the key the certificate made here uses (`key.der`), so
//!   the key fingerprint paired programs pin is the same whichever certificate they get. The key
//!   never leaves the folder.
//! - **The name comes from the files,** never from the code: the one name the installed
//!   certificate holds.
//! - **Both certificates, chosen by the name asked for (SNI):** the public one for its name while
//!   it is valid, the one made here for anything else (an address, `church-mac.local`, no name at
//!   all). Installing or releasing swaps it in place: new connections get it, open ones carry on.
//! - **Files** (mode 600, through `auth::write_private`): `public.pem`, the chain as issued, and
//!   `public.json` (`name`, `not_before`, `not_after`, `installed_at`), written last.

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_rustls::rustls;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use tokio_rustls::rustls::server::{ClientHello, ResolvesServerCert};
use tokio_rustls::rustls::sign::{CertifiedKey, SigningKey};

use super::auth;

const PEM_FILE: &str = "public.pem";
const ABOUT_FILE: &str = "public.json";
const KEY_FILE: &str = "key.der";
/// The most bytes a chain file to install may have (a chain is a few kilobytes).
pub const MOST_PEM_BYTES: u64 = 64 * 1024;
/// The join address uses the name only while the certificate has more than this left.
pub const LEFT_AT_LEAST: u64 = 24 * 60 * 60;

/// What is kept of the installed certificate (`public.json`), in seconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub name: String,
    pub not_before: u64,
    pub not_after: u64,
    #[serde(default)]
    pub installed_at: u64,
}

/// The public certificate, checked, as the server presents it.
pub struct Public {
    pub about: About,
    key: Arc<CertifiedKey>,
}

impl std::fmt::Debug for Public {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Public").field("about", &self.about).finish_non_exhaustive()
    }
}

impl Public {
    /// Whether it can be presented at `now`: begun and not ended.
    pub fn valid_at(&self, now: u64) -> bool {
        self.about.not_before <= now && now < self.about.not_after
    }
}

/// The certificates the server presents: the one made here, and the public one when held.
pub struct Certs {
    key: Arc<dyn SigningKey>,
    own: Arc<CertifiedKey>,
    public: RwLock<Option<Arc<Public>>>,
}

impl std::fmt::Debug for Certs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = self.public().map(|public| public.about.name.clone());
        f.debug_struct("Certs").field("public", &name).finish_non_exhaustive()
    }
}

impl Certs {
    /// The certificate made here, and no public one yet.
    pub fn new(cert: &super::cert::Cert) -> Result<Certs, String> {
        let key = signing_key(cert.key.clone_key())?;
        let own = CertifiedKey::new(cert.chain.clone(), key.clone());
        own.keys_match().map_err(|e| format!("The certificate can't be used: {e}"))?;
        Ok(Certs { key, own: Arc::new(own), public: RwLock::new(None) })
    }

    /// The key both certificates are for.
    pub fn key(&self) -> &Arc<dyn SigningKey> {
        &self.key
    }

    /// Holds `public` in place of any before (none to release): new connections get it.
    pub fn set_public(&self, public: Option<Arc<Public>>) {
        if let Ok(mut slot) = self.public.write() {
            *slot = public;
        }
    }

    pub fn public(&self) -> Option<Arc<Public>> {
        self.public.read().ok().and_then(|slot| slot.clone())
    }
}

impl ResolvesServerCert for Certs {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        if let Some(asked) = hello.server_name()
            && let Some(public) = self.public()
            && public.about.name.eq_ignore_ascii_case(asked)
            && public.valid_at(auth::now_seconds())
        {
            return Some(public.key.clone());
        }
        Some(self.own.clone())
    }
}

/// A private key as rustls signs with it (aws-lc-rs).
fn signing_key(key: PrivateKeyDer<'static>) -> Result<Arc<dyn SigningKey>, String> {
    rustls::crypto::aws_lc_rs::default_provider()
        .key_provider
        .load_private_key(key)
        .map_err(|e| format!("The key can't be used: {e}"))
}

/// The key kept in `folder` (`key.der`), as rustls signs with it.
pub fn kept_key(folder: &Path) -> Result<Arc<dyn SigningKey>, String> {
    let der = std::fs::read(folder.join(KEY_FILE)).map_err(|_| no_key())?;
    signing_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(der)))
}

fn no_key() -> String {
    "This computer has no Remote Control key yet: switch Remote Control on once (sp remote on), which makes it."
        .to_owned()
}

/// Checks a chain (PEM) against `key`: it parses, its first certificate is for `key`, its dates
/// can be read, and it names exactly one host (no wildcard), which it is valid for. The dates
/// are read, not judged: installing refuses one not valid now, loading keeps it to say so.
pub fn check(pem: &[u8], key: &Arc<dyn SigningKey>) -> Result<Public, String> {
    let chain = CertificateDer::pem_slice_iter(pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("The file isn't a certificate chain in PEM ({e})."))?;
    if chain.is_empty() {
        return Err("The file holds no certificate (PEM, BEGIN CERTIFICATE).".to_owned());
    }
    let certified = CertifiedKey::new(chain, key.clone());
    match certified.keys_match() {
        Ok(()) => {}
        Err(rustls::Error::InconsistentKeys(rustls::InconsistentKeys::KeyMismatch)) => {
            return Err("The certificate isn't for this computer's Remote Control key (key.der): it was issued for another request.".to_owned());
        }
        Err(e) => return Err(format!("The certificate can't be checked against this computer's key: {e}")),
    }
    let first = &certified.cert[0];
    let (not_before, not_after) =
        dates(first.as_ref()).map_err(|e| format!("The certificate's dates can't be read ({e:?})."))?;
    let end = webpki::EndEntityCert::try_from(first).map_err(|e| format!("The certificate can't be read ({e})."))?;
    let names: Vec<String> = end.valid_dns_names().map(str::to_ascii_lowercase).collect();
    let name = match names.as_slice() {
        [one] if !one.starts_with('*') => one.clone(),
        [one] => return Err(format!("The certificate is for {one}, a wildcard: it must name this computer alone.")),
        [] => return Err("The certificate names no host.".to_owned()),
        _ => {
            return Err(format!(
                "The certificate names {} hosts ({}): it must name one.",
                names.len(),
                names.join(", ")
            ));
        }
    };
    let server_name = ServerName::try_from(name.as_str()).map_err(|_| format!("{name} isn't a host name."))?;
    end.verify_is_valid_for_subject_name(&server_name)
        .map_err(|e| format!("The certificate isn't valid for {name} ({e})."))?;
    drop(end);
    Ok(Public { about: About { name, not_before, not_after, installed_at: 0 }, key: Arc::new(certified) })
}

/// A certificate's not-before and not-after, in seconds since 1970 (UTCTime or GeneralizedTime).
fn dates(der: &[u8]) -> yasna::ASN1Result<(u64, u64)> {
    fn rest(seq: &mut yasna::BERReaderSeq<'_, '_>) -> yasna::ASN1Result<()> {
        while seq.read_optional(|r| r.read_der())?.is_some() {}
        Ok(())
    }
    fn seconds(r: yasna::BERReader<'_, '_>) -> yasna::ASN1Result<u64> {
        let at = if r.lookahead_tag()? == yasna::tags::TAG_UTCTIME {
            r.read_utctime()?.datetime().unix_timestamp()
        } else {
            r.read_generalized_time()?.datetime().unix_timestamp()
        };
        Ok(at.max(0) as u64)
    }
    yasna::parse_der(der, |r| {
        r.read_sequence(|certificate| {
            let dates = certificate.next().read_sequence(|tbs| {
                // version [0], serialNumber, signature, issuer, then validity.
                tbs.read_optional(|r| r.read_tagged(yasna::Tag::context(0), |r| r.read_der()))?;
                for _ in 0..3 {
                    tbs.next().read_der()?;
                }
                let dates =
                    tbs.next().read_sequence(|validity| Ok((seconds(validity.next())?, seconds(validity.next())?)))?;
                rest(tbs)?;
                Ok(dates)
            })?;
            rest(certificate)?;
            Ok(dates)
        })
    })
}

/// The public certificate kept in `folder`, checked against `key`: `None` when none is kept,
/// `Err` when one is kept that can't be used (cut off, another key since Make a New Certificate).
pub fn load(folder: &Path, key: &Arc<dyn SigningKey>) -> Result<Option<Public>, String> {
    let about = match std::fs::read(folder.join(ABOUT_FILE)) {
        Ok(about) => about,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{ABOUT_FILE} can't be read: {e}")),
    };
    let about: About = serde_json::from_slice(&about).map_err(|_| format!("{ABOUT_FILE} can't be read."))?;
    let pem = std::fs::read(folder.join(PEM_FILE)).map_err(|e| format!("{PEM_FILE} can't be read: {e}"))?;
    let mut public = check(&pem, key)?;
    if public.about.name != about.name {
        return Err(format!("{PEM_FILE} is for {}, {ABOUT_FILE} says {}.", public.about.name, about.name));
    }
    public.about.installed_at = about.installed_at;
    Ok(Some(public))
}

/// Checks a chain (PEM) for this computer's key and keeps it, in place of any before: refused
/// when `check` refuses it, or it isn't valid at `now`.
pub fn install(folder: &Path, pem: &[u8], now: u64) -> Result<Public, String> {
    let key = kept_key(folder)?;
    let mut public = check(pem, &key)?;
    if now < public.about.not_before {
        return Err(format!("The certificate isn't valid yet: it starts {}.", when(public.about.not_before)));
    }
    if now >= public.about.not_after {
        return Err(format!("The certificate has run out: it ended {}.", when(public.about.not_after)));
    }
    public.about.installed_at = now;
    let about = serde_json::to_vec_pretty(&public.about).map_err(|e| e.to_string())?;
    // The note last, so a pair cut short is never taken for whole (and it is checked on loading).
    let _ = std::fs::remove_file(folder.join(ABOUT_FILE));
    auth::write_private(folder, PEM_FILE, pem)?;
    auth::write_private(folder, ABOUT_FILE, &about)?;
    Ok(public)
}

/// Removes the public certificate; whether one was kept.
pub fn release(folder: &Path) -> bool {
    let about = std::fs::remove_file(folder.join(ABOUT_FILE)).is_ok();
    let pem = std::fs::remove_file(folder.join(PEM_FILE)).is_ok();
    about || pem
}

/// A certificate signing request (PEM) for `name`, made with the key kept in `folder`.
pub fn request(folder: &Path, name: &str) -> Result<String, String> {
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    let host = matches!(ServerName::try_from(name.as_str()), Ok(ServerName::DnsName(_)));
    if !host || !name.contains('.') || name.contains('*') || name.ends_with(".local") {
        return Err(format!("{name} isn't a public host name."));
    }
    let der = std::fs::read(folder.join(KEY_FILE)).map_err(|_| no_key())?;
    let key = rcgen::KeyPair::try_from(der.as_slice()).map_err(|e| format!("The key can't be used: {e}"))?;
    let mut params =
        rcgen::CertificateParams::new(vec![name.clone()]).map_err(|e| format!("No request for {name}: {e}"))?;
    let mut subject = rcgen::DistinguishedName::new();
    subject.push(rcgen::DnType::CommonName, name.as_str());
    params.distinguished_name = subject;
    let csr = params.serialize_request(&key).map_err(|e| format!("No request for {name}: {e}"))?;
    Ok(pem("CERTIFICATE REQUEST", csr.der().as_ref()))
}

/// DER as PEM: standard base64 with padding, 64 to a line.
fn pem(label: &str, der: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = Vec::with_capacity(der.len().div_ceil(3) * 4);
    for chunk in der.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for at in 0..4 {
            text.push(if at <= chunk.len() { ALPHABET[(n >> (18 - 6 * at)) as usize & 63] } else { b'=' });
        }
    }
    let mut out = format!("-----BEGIN {label}-----\n");
    for line in text.chunks(64) {
        out.push_str(&String::from_utf8_lossy(line));
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

/// A time in seconds since 1970, as `2027-03-14 18:00 UTC`.
pub fn when(seconds: u64) -> String {
    jiff::Timestamp::from_second(seconds as i64).map_or_else(
        |_| seconds.to_string(),
        |at| crate::when::written("%Y-%m-%d %H:%M UTC", &at.to_zoned_datetime(jiff::tz::TimeZone::UTC)),
    )
}

/// This computer's own lookup of its public name, through the system's resolver, on a thread of
/// its own: looked at as Remote Control switches on and as a certificate is installed, then now
/// and then for as long as the name is held ([`keep_looking`]), so the join address follows when
/// the internet goes or the computer's address changes, and comes back to the name by itself.
#[derive(Default)]
pub struct Lookup {
    found: Arc<Mutex<Option<Looked>>>,
    asked: Arc<AtomicU64>,
}

/// What a lookup found: the addresses the name has, or why there are none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    pub name: String,
    pub answer: Answer,
}

type Answer = Result<Vec<IpAddr>, String>;

/// How long after each answer in a row that doesn't lead here the name is looked up again, in
/// seconds; then, and after one that does, [`LOOK_EVERY`].
const LOOK_AGAIN_AFTER: [u64; 4] = [10, 30, 60, 120];
const LOOK_EVERY: Duration = Duration::from_secs(5 * 60);
/// How often in between the computer's own address is looked at: a change looks the name up at once.
const GLANCE_EVERY: Duration = Duration::from_secs(5);
/// How long an answer is waited for: longer than a resolver takes to go on to its next server.
const ANSWER_WITHIN: Duration = Duration::from_secs(15);

impl Lookup {
    /// Looks `name` up and goes on doing so, in place of any lookup before, for a server that
    /// listens at `local`. What was found for the same name before stands until the first answer.
    pub fn start(&self, name: String, local: SocketAddr) {
        let asked = self.asked.fetch_add(1, Ordering::AcqRel) + 1;
        let (found, current) = (self.found.clone(), self.asked.clone());
        let _ = std::thread::Builder::new().name("remote-name".to_owned()).spawn(move || {
            let wanted = || current.load(Ordering::Acquire) == asked;
            let lan = || if local.ip().is_unspecified() { super::lan_address() } else { Some(local.ip()) };
            let mut out = None;
            let look = || {
                let name = name.clone();
                within(ANSWER_WITHIN, &mut out, move || {
                    let addresses = (name.as_str(), local.port()).to_socket_addrs().map_err(|e| e.to_string())?;
                    let addresses: Vec<IpAddr> = addresses.map(|at| plain(at.ip())).collect();
                    if addresses.is_empty() { Err("no address".to_owned()) } else { Ok(addresses) }
                })
            };
            keep_looking(&name, &found, wanted, lan, look, std::thread::sleep);
        });
    }

    /// Forgets what was found, and any lookup going on.
    pub fn clear(&self) {
        self.asked.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut found) = self.found.lock() {
            *found = None;
        }
    }

    pub fn looked(&self) -> Option<Looked> {
        self.found.lock().ok().and_then(|found| found.clone())
    }

    /// Whether a thread of its own is there still.
    #[cfg(test)]
    pub(super) fn going_on(&self) -> bool {
        Arc::strong_count(&self.found) > 1
    }
}

impl Drop for Lookup {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Looks `name` up again and again while `wanted`, and keeps the answer in `found`. One lookup
/// that fails after a good answer changes nothing: the next, a moment later, settles it.
fn keep_looking(
    name: &str,
    found: &Mutex<Option<Looked>>,
    wanted: impl Fn() -> bool,
    lan: impl Fn() -> Option<IpAddr>,
    mut look: impl FnMut() -> Answer,
    mut pause: impl FnMut(Duration),
) {
    // The computer's address, and how many answers in a row didn't lead to it.
    let (mut here, mut misses) = (lan(), 0_usize);
    loop {
        let looked = Looked { name: name.to_owned(), answer: look() };
        let leads_here = looked.answer.as_ref().is_ok_and(|at| here.is_some_and(|ip| at.contains(&plain(ip))));
        misses = if leads_here { 0 } else { misses + 1 };
        {
            let Ok(mut slot) = found.lock() else { return };
            // Asked with the lock held, so nothing is put back after `clear`.
            if !wanted() {
                return;
            }
            let had_answer = slot.as_ref().is_some_and(|had| had.name == name && had.answer.is_ok());
            if looked.answer.is_ok() || !had_answer || misses > 1 {
                *slot = Some(looked);
            }
        }
        let again = misses.checked_sub(1).and_then(|at| LOOK_AGAIN_AFTER.get(at));
        let wait = again.map_or(LOOK_EVERY, |seconds| Duration::from_secs(*seconds));
        let mut waited = Duration::ZERO;
        while waited < wait {
            pause(GLANCE_EVERY);
            waited += GLANCE_EVERY;
            if !wanted() {
                return;
            }
            let now = lan();
            if now != here {
                (here, misses) = (now, 0);
                break;
            }
        }
    }
}

/// What `ask` answers, or that it didn't within `limit`. The system's resolver can't be called
/// off: its thread is left to end by itself, and while it is still `out`, its answer is waited for
/// again rather than another thread started.
fn within(
    limit: Duration,
    out: &mut Option<Receiver<Answer>>,
    ask: impl FnOnce() -> Answer + Send + 'static,
) -> Answer {
    // (One that has answered since then is not asked: its answer may be old.)
    let told = out.take().filter(|told| matches!(told.try_recv(), Err(TryRecvError::Empty))).unwrap_or_else(|| {
        let (tell, told) = channel();
        let _ = std::thread::Builder::new().name("remote-name-ask".to_owned()).spawn(move || {
            let _ = tell.send(ask());
        });
        told
    });
    told.recv_timeout(limit).unwrap_or_else(|_| {
        *out = Some(told);
        Err("no answer in time".to_owned())
    })
}

/// An IPv4 address mapped into IPv6 as its IPv4 figures.
fn plain(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    }
}

/// Why the join address doesn't use the public name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unused {
    NoCertificate,
    /// It has a day or less left, has ended, or hasn't begun.
    Expiring,
    /// The lookup hasn't answered yet.
    NotLookedUp,
    LookupFailed(String),
    /// The name has other addresses (an old record still cached, or another network).
    OtherAddress(Vec<IpAddr>),
}

impl Unused {
    pub fn said(&self) -> String {
        match self {
            Unused::NoCertificate => "no certificate".to_owned(),
            Unused::Expiring => "the certificate has a day or less left".to_owned(),
            Unused::NotLookedUp => "looking the name up".to_owned(),
            Unused::LookupFailed(why) => format!("the name doesn't look up here ({why})"),
            Unused::OtherAddress(addresses) => {
                let addresses: Vec<String> = addresses.iter().map(ToString::to_string).collect();
                format!("the name looks up as {}, not this computer", addresses.join(", "))
            }
        }
    }
}

/// The public name, when the join address can use it: a certificate held with more than a day
/// left, and this computer's lookup of its name gives `lan`, the address it serves on.
pub fn usable_name(public: Option<&Public>, looked: Option<&Looked>, lan: IpAddr, now: u64) -> Result<String, Unused> {
    let public = public.ok_or(Unused::NoCertificate)?;
    if !public.valid_at(now) || public.about.not_after.saturating_sub(now) <= LEFT_AT_LEAST {
        return Err(Unused::Expiring);
    }
    let looked = looked.filter(|looked| looked.name == public.about.name).ok_or(Unused::NotLookedUp)?;
    match &looked.answer {
        Err(why) => Err(Unused::LookupFailed(why.clone())),
        Ok(addresses) if addresses.contains(&plain(lan)) => Ok(public.about.name.clone()),
        Ok(addresses) => Err(Unused::OtherAddress(addresses.clone())),
    }
}

/// Testing aid (tests only): a chain for `names`, from a stand-in CA, for `key`, from `days`
/// (from today) for `lasting` days, as PEM (the end certificate first, then the CA's), and the
/// CA's certificate, for a client to trust.
#[cfg(test)]
pub(crate) fn test_chain(
    key: &rcgen::KeyPair,
    names: &[&str],
    days: i64,
    lasting: i64,
) -> (String, CertificateDer<'static>) {
    let ca_key = rcgen::KeyPair::generate().unwrap();
    let mut ca = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let ca_cert = ca.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(ca, ca_key);
    let mut params = rcgen::CertificateParams::new(names.iter().map(|n| n.to_string()).collect::<Vec<_>>()).unwrap();
    let today = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::UTC).date();
    let day = |date: jiff::civil::Date| {
        rcgen::date_time_ymd(i32::from(date.year()), date.month().unsigned_abs(), date.day().unsigned_abs())
    };
    let from = crate::when::days_after(today, days);
    params.not_before = day(from);
    params.not_after = day(crate::when::days_after(from, lasting));
    let cert = params.signed_by(key, &issuer).unwrap();
    let pem = format!("{}{}", pem("CERTIFICATE", cert.der()), pem("CERTIFICATE", ca_cert.der()));
    (pem, ca_cert.der().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "k7q2m9.r.example.com";

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = crate::test_folder::folder().join(format!("sp-remote-name-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    fn issued(key: &rcgen::KeyPair, names: &[&str], days: i64, lasting: i64) -> String {
        test_chain(key, names, days, lasting).0
    }

    #[test]
    fn a_chain_for_the_kept_key_and_one_name_installs_and_others_are_refused() {
        let folder = folder("install");
        let names = super::super::cert::Names::now(None);
        let own = super::super::cert::make(&folder, &names, false).unwrap();
        let key = rcgen::KeyPair::try_from(std::fs::read(folder.join(KEY_FILE)).unwrap().as_slice()).unwrap();
        let now = auth::now_seconds();
        // The request names the host, and is a PEM request.
        let csr = request(&folder, NAME).unwrap();
        assert!(csr.starts_with("-----BEGIN CERTIFICATE REQUEST-----\n"));
        // It reads back as a request, carrying the name in a subjectAltName (2.5.29.17), which
        // a CA issues for, and this computer's public key.
        let der = rustls::pki_types::CertificateSigningRequestDer::from_pem_slice(csr.as_bytes()).expect("a request");
        let der = der.as_ref();
        assert!(der.windows(5).any(|w| w == [0x06, 0x03, 0x55, 0x1d, 0x11]), "a subjectAltName");
        assert!(der.windows(NAME.len()).any(|w| w == NAME.as_bytes()));
        use rcgen::PublicKeyData;
        let spki = key.subject_public_key_info();
        assert!(der.windows(spki.len()).any(|w| w == spki.as_slice()), "this computer's key");
        assert!(request(&folder, "*.r.example.com").is_err());
        assert!(request(&folder, "box.local").is_err());
        // A good chain: installed, its dates read to the day.
        let good = issued(&key, &[NAME], -1, 90);
        let public = install(&folder, good.as_bytes(), now).expect("installed");
        assert_eq!(public.about.name, NAME);
        assert!(public.valid_at(now));
        let days = public.about.not_after.saturating_sub(now) / 86_400;
        assert!((88..=90).contains(&days), "{days} days left");
        let certs = Certs::new(&own).unwrap();
        let loaded = load(&folder, certs.key()).unwrap().expect("kept");
        assert_eq!(loaded.about, public.about);
        // Refused: another key, another name count, a wildcard, not yet valid, ended, not PEM.
        let other = rcgen::KeyPair::generate().unwrap();
        assert!(install(&folder, issued(&other, &[NAME], -1, 90).as_bytes(), now).unwrap_err().contains("key"));
        assert!(install(&folder, issued(&key, &[NAME, "b.example.com"], -1, 90).as_bytes(), now).is_err());
        assert!(install(&folder, issued(&key, &["*.r.example.com"], -1, 90).as_bytes(), now).is_err());
        assert!(install(&folder, issued(&key, &[NAME], 2, 90).as_bytes(), now).unwrap_err().contains("yet"));
        assert!(install(&folder, issued(&key, &[NAME], -90, 30).as_bytes(), now).unwrap_err().contains("run out"));
        assert!(install(&folder, b"not a chain", now).is_err());
        // What was installed is still the one kept.
        assert_eq!(load(&folder, certs.key()).unwrap().expect("kept").about, public.about);
        // A cut-off note is no certificate.
        auth::write_private(&folder, ABOUT_FILE, b"{\"name\": \"k7").unwrap();
        assert!(load(&folder, certs.key()).is_err());
        assert!(release(&folder));
        assert!(load(&folder, certs.key()).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_name_is_used_only_with_time_left_and_a_lookup_that_gives_this_computer() {
        let folder = folder("usable");
        let own = super::super::cert::make(&folder, &super::super::cert::Names::now(None), false).unwrap();
        let key = rcgen::KeyPair::try_from(std::fs::read(folder.join(KEY_FILE)).unwrap().as_slice()).unwrap();
        let certs = Certs::new(&own).unwrap();
        let public = check(issued(&key, &[NAME], -1, 90).as_bytes(), certs.key()).unwrap();
        let (lan, now) = (IpAddr::from([192, 168, 1, 20]), auth::now_seconds());
        let looked = |answer| Looked { name: NAME.to_owned(), answer };
        assert_eq!(usable_name(None, None, lan, now), Err(Unused::NoCertificate));
        assert_eq!(usable_name(Some(&public), None, lan, now), Err(Unused::NotLookedUp));
        let here = looked(Ok(vec![lan]));
        assert_eq!(usable_name(Some(&public), Some(&here), lan, now).as_deref(), Ok(NAME));
        let elsewhere = looked(Ok(vec![IpAddr::from([192, 168, 1, 99])]));
        assert!(matches!(usable_name(Some(&public), Some(&elsewhere), lan, now), Err(Unused::OtherAddress(_))));
        let failed = looked(Err("no address".to_owned()));
        assert!(matches!(usable_name(Some(&public), Some(&failed), lan, now), Err(Unused::LookupFailed(_))));
        let late = public.about.not_after - 3_600;
        assert_eq!(usable_name(Some(&public), Some(&here), lan, late), Err(Unused::Expiring));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Runs [`keep_looking`] for `until` seconds of a clock of its own, with the address and the
    /// answer at each second: when it looked the name up, and each change of what was found.
    fn looked_for(
        until: u64,
        lan: impl Fn(u64) -> Option<IpAddr>,
        answer: impl Fn(u64) -> Answer,
    ) -> (Vec<u64>, Vec<(u64, Answer)>) {
        let (clock, looks) = (std::cell::Cell::new(0), std::cell::RefCell::new(Vec::new()));
        let (found, mut changes) = (Mutex::new(None), Vec::<(u64, Answer)>::new());
        let look = || {
            looks.borrow_mut().push(clock.get());
            answer(clock.get())
        };
        let pause = |time: Duration| {
            let now = found.lock().unwrap().as_ref().map(|looked: &Looked| looked.answer.clone()).unwrap();
            if changes.last().is_none_or(|(_, last)| *last != now) {
                changes.push((clock.get(), now));
            }
            clock.set(clock.get() + time.as_secs());
        };
        keep_looking(NAME, &found, || clock.get() < until, || lan(clock.get()), look, pause);
        (looks.into_inner(), changes)
    }

    #[test]
    fn the_name_is_looked_up_now_and_then_and_only_a_second_failure_in_a_row_counts() {
        let lan = IpAddr::from([10, 0, 0, 7]);
        let (here, gone): (Answer, Answer) = (Ok(vec![lan]), Err("offline".to_owned()));
        // Every five minutes; after one failure soon again, and nothing changes.
        let once = |at| if at == 300 { gone.clone() } else { here.clone() };
        assert_eq!(looked_for(700, |_| Some(lan), once), (vec![0, 300, 310, 610], vec![(0, here.clone())]));
        // The internet away for a time: the second failure says so, and the name comes back.
        let away = |at| if (300..400).contains(&at) { gone.clone() } else { here.clone() };
        let (looks, changes) = looked_for(500, |_| Some(lan), away);
        assert_eq!(looks, [0, 300, 310, 340, 400]);
        assert_eq!(changes, [(0, here.clone()), (310, gone.clone()), (400, here.clone())]);
        // No network for the first half hour: still found once there is one.
        let late = |at| if at < 1800 { gone.clone() } else { here.clone() };
        assert_eq!(looked_for(2400, |_| Some(lan), late).1, [(0, gone.clone()), (2020, here.clone())]);
    }

    #[test]
    fn a_change_of_the_computers_address_looks_the_name_up_at_once_until_it_follows() {
        let (old, new) = (IpAddr::from([10, 0, 0, 7]), IpAddr::from([10, 0, 0, 8]));
        let lan = |at| Some(if at < 100 { old } else { new });
        let (looks, changes) = looked_for(400, lan, |at| Ok(vec![if at < 200 { old } else { new }]));
        assert_eq!(looks, [0, 100, 110, 140, 200]);
        assert_eq!(changes, [(0, Ok(vec![old])), (200, Ok(vec![new]))]);
    }

    #[test]
    fn a_lookup_no_longer_wanted_leaves_nothing_and_one_that_hangs_is_not_waited_for() {
        let found = Mutex::new(None);
        keep_looking(NAME, &found, || false, || None, || Ok(Vec::new()), |_| panic!("it waits for nothing"));
        assert_eq!(*found.lock().unwrap(), None);
        let (open, hangs) = channel::<Vec<IpAddr>>();
        let (short, mut out) = (Duration::from_millis(20), None);
        let answer = within(short, &mut out, move || hangs.recv().map_err(|e| e.to_string()));
        assert_eq!(answer, Err("no answer in time".to_owned()));
        // Still out: no other is started, which would answer at once.
        for _ in 0..3 {
            let answer = within(short, &mut out, || Ok(Vec::new()));
            assert_eq!((answer, out.is_some()), (Err("no answer in time".to_owned()), true));
        }
        // It ends: the next look has an answer again.
        open.send(Vec::new()).unwrap();
        assert_eq!(within(Duration::from_secs(60), &mut out, || Ok(Vec::new())), Ok(Vec::new()));
        assert!(out.is_none());
    }
}
