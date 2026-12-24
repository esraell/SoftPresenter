//! `POST /api/media/upload`: a picture or video sent from a page, put in the media bin.
//!
//! What a file sent goes through, in order. Each refusal is JSON, `{"ok": false, "text"}`, in the
//! app's language, and comes before anything is written wherever it can:
//! 1. What every POST goes through: the `Host` ([`gate`]), and, of a page's cookie, an `Origin`
//!    of this server's own (a program's `Authorization` is sent only by that program).
//! 2. A device that runs the show: one signed in with the password (Control) or the room's phone
//!    (Room), as the media bin's own rows say (`commands::policy::sends_files`). A program paired
//!    for buttons or to read is refused; a main desk's token is no device here. At
//!    a box whose main computer is in control, the room's phone only watches: its file is refused
//!    in the words its commands get, with `main_in_control: true`
//!    ([`crate::room::follow::upload_refused_while_main_drives`]), asked again once the file has
//!    come, before it is kept (one cut short that way leaves nothing behind, as below).
//! 3. `Content-Type: application/octet-stream` (which no page of another site can send without
//!    asking first, and is never let), the file's name in `X-SP-Name` (percent-encoded UTF-8),
//!    and its size in `Content-Length`.
//! 4. A picture or video by its name's ending, from a short list ([`PICTURES`], [`VIDEOS`]: what
//!    phones and cameras make); of any size, as long as it leaves at least [`Place::keep_free`] on
//!    the disk, every file being sent counted (refused when the free space can't be read).
//! 5. One file at a time from a device, and [`MOST_AT_ONCE`] in all.
//! 6. Its first bytes are what its ending says (a JPEG's, a PNG's, an MP4's…): the ending is what
//!    chooses the reader that opens it.
//! 7. It is written as it comes, never held in memory, to a file of its own in
//!    [`Place::uploading`]; each piece must come within [`PIECE_WITHIN`], and the connection may
//!    last [`LONGEST_SENDING`] for it. One cut short, refused or failing leaves nothing behind;
//!    what a computer switched off part way left is taken away when the server next starts.
//! 8. The device is looked up again (one forgotten meanwhile adds nothing), and the file moved
//!    into [`Place::media`] under its name made safe ([`crate::bundle::place_file`]: no folder, no
//!    leading dot, nothing a file system can't hold, numbered when the name is taken, never over
//!    another file; a file there with the same contents is used as it is). The app adds it to
//!    the media bin on its main thread, as a file dropped on the window is
//!    ([`super::Backend::media_uploaded`]); one it can't add is taken away again.
//!
//! `?check` asks the same with the size in `X-SP-Size` and the file's first bytes as the body, and
//! writes nothing: a page asks first, so a refusal is said in words before a large file is sent
//! (a browser still sending a file may never read an answer that comes before it is all sent).

use std::collections::HashSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, HttpBody};
use axum::extract::{Request, State};
use axum::http::{Method, Response, StatusCode, header, request::Parts};
use sp_model::Uuid;

use super::{Caller, Longest, Shared, gate, json, origin_allowed, plain, token};
use crate::control::Reply;
use crate::i18n::{t, tf};

const GIB: u64 = 1024 * 1024 * 1024;
/// What a file sent must leave free on the disk. There is no largest file: a long video is as
/// welcome as a picture, as long as this much stays free.
pub const KEEP_FREE: u64 = 2 * GIB;
/// Files being sent at once, from every device together.
pub const MOST_AT_ONCE: usize = 2;
/// How long the next piece of a file may be in coming.
pub const PIECE_WITHIN: Duration = Duration::from_secs(30);
/// How long a connection may last once a file starts coming on it (the usual
/// [`super::LONGEST_CONNECTION`] would cut a large video short; this lets one of many GB come
/// over slow Wi-Fi).
pub const LONGEST_SENDING: Duration = Duration::from_secs(4 * 60 * 60);
/// How long a page waits for the app to add the file to the media bin and read its picture. Past it
/// (a long video on a small, busy computer) the page is told that it came and is still being read.
const ADD_WITHIN: Duration = if cfg!(test) { Duration::from_millis(500) } else { Duration::from_secs(20) };
/// What is gathered before it is written: a megabyte at a time.
const WRITE_EVERY: usize = 1024 * 1024;
/// The first bytes looked at.
const HEAD: usize = 64;
/// The most a `?check` takes as the file's first bytes.
const MOST_CHECK_BYTES: usize = 4 * 1024;
/// The longest name taken, as sent (percent-encoded).
const MOST_NAME_BYTES: usize = 1024;

/// The endings of the pictures a page may send.
pub const PICTURES: [&str; 11] = ["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif", "avif", "tif", "tiff"];
/// The endings of the videos a page may send.
pub const VIDEOS: [&str; 5] = ["mp4", "m4v", "mov", "webm", "mkv"];
/// The brands an ISO picture file (HEIF, AVIF) names in its first box; any other is a video's.
const PICTURE_BRANDS: [&[u8; 4]; 10] =
    [b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"mif1", b"msf1", b"avif", b"avis"];
/// The first atoms of an older QuickTime movie, which has no `ftyp`.
const QUICKTIME_ATOMS: [&[u8; 4]; 6] = [b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot"];

/// Where files sent go, and how much may come: set by the app as the server starts
/// ([`Shared::set_upload_place`]). Without one nothing is taken.
pub struct Place {
    /// The library's Media folder, where the files go.
    pub media: PathBuf,
    /// Where a file is written while it comes: a folder of the server's own in the data folder,
    /// on the same disk as `media`, so it is moved, not copied.
    pub uploading: PathBuf,
    pub keep_free: u64,
    /// The bytes free on the disk of a folder (`None` when that can't be told: nothing is taken then).
    pub free: fn(&Path) -> Option<u64>,
}

/// The files being sent now: by which devices, and the bytes they will take.
#[derive(Default)]
pub struct Uploads {
    place: Option<Arc<Place>>,
    devices: HashSet<String>,
    reserved: u64,
}

impl Shared {
    /// Where files sent from pages go (from the app, as the server starts): `None` takes none.
    /// What a computer switched off part way through left in `uploading` is taken away now.
    pub fn set_upload_place(&self, place: Option<Place>) {
        if let Some(place) = &place {
            sweep(&place.uploading);
        }
        if let Ok(mut uploads) = self.uploads.lock() {
            uploads.place = place.map(Arc::new);
        }
    }
}

/// Takes away the files of sendings that never ended: only the server's own (`up-…` with an
/// ending), never a folder, and never through a link.
fn sweep(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let ours = name.to_str().is_some_and(|name| name.starts_with("up-") && name.contains('.'));
        if ours && entry.file_type().is_ok_and(|kind| kind.is_file() || kind.is_symlink()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// A file being sent from a device: let go (its device free to send another, its bytes no longer
/// counted) however the sending ends.
struct Sending {
    shared: Arc<Shared>,
    device: String,
    bytes: u64,
}

impl Sending {
    /// The device's turn, if it has none going, there is room for another, and the disk has
    /// room for its file beside those being sent. All under one lock, so two files begun
    /// together can't both count on the same free space.
    fn take(shared: &Arc<Shared>, device: &str, bytes: u64, place: &Place) -> Result<Sending, Busy> {
        let mut uploads = shared.uploads.lock().map_err(|_| Busy::Others)?;
        Sending::may(&uploads, device, bytes, place)?;
        uploads.devices.insert(device.to_owned());
        uploads.reserved = uploads.reserved.saturating_add(bytes);
        Ok(Sending { shared: shared.clone(), device: device.to_owned(), bytes })
    }

    /// Whether the device could have its turn now ([`Sending::take`]; `?check` asks only this).
    /// With no largest file, the floor is all that keeps the disk from filling: free space that
    /// can't be read takes nothing.
    fn may(uploads: &Uploads, device: &str, bytes: u64, place: &Place) -> Result<(), Busy> {
        if uploads.devices.contains(device) {
            return Err(Busy::This);
        }
        if uploads.devices.len() >= MOST_AT_ONCE {
            return Err(Busy::Others);
        }
        let room = free_at(place).map_or(0, |free| free.saturating_sub(uploads.reserved));
        if room < bytes.saturating_add(place.keep_free) { Err(Busy::Disk) } else { Ok(()) }
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        if let Ok(mut uploads) = self.shared.uploads.lock() {
            uploads.devices.remove(&self.device);
            uploads.reserved = uploads.reserved.saturating_sub(self.bytes);
        }
    }
}

enum Busy {
    /// This device is sending one already.
    This,
    /// Others are, as many as may at once.
    Others,
    /// The disk would be left with less than [`Place::keep_free`].
    Disk,
}

/// A file written while it comes: taken away when the sending ends, whatever way (once it has
/// been moved into the Media folder there is nothing left to take).
struct Leftover(PathBuf);

impl Drop for Leftover {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The name a file is kept under, and its ending (lower case): the last part of the name sent
/// only (no folder, whichever way its slashes lean), without what can't be seen or turns text
/// around, without leading dots; `None` unless it ends in a picture's or a video's ending.
pub fn cleaned(sent: &str) -> Option<(String, String)> {
    let last = sent.rsplit(['/', '\\']).next().unwrap_or("");
    let shown: String = last
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
        })
        .collect();
    let shown = shown.trim().trim_start_matches('.').trim();
    let ending = Path::new(shown).extension()?.to_str()?.to_lowercase();
    let stem = Path::new(shown).file_stem()?.to_str()?.trim();
    if stem.is_empty() || !(PICTURES.contains(&ending.as_str()) || VIDEOS.contains(&ending.as_str())) {
        return None;
    }
    Some((shown.to_owned(), ending))
}

/// Whether a file's first bytes are what its ending says it is.
pub fn looks_like(ending: &str, head: &[u8]) -> bool {
    let at = |from: usize, bytes: &[u8]| head.get(from..from + bytes.len()) == Some(bytes);
    let boxed = at(4, b"ftyp");
    let picture_brand = head.get(8..12).is_some_and(|brand| PICTURE_BRANDS.iter().any(|b| b.as_slice() == brand));
    match ending {
        "jpg" | "jpeg" => at(0, &[0xFF, 0xD8, 0xFF]),
        "png" => at(0, b"\x89PNG\r\n\x1a\n"),
        "gif" => at(0, b"GIF87a") || at(0, b"GIF89a"),
        "webp" => at(0, b"RIFF") && at(8, b"WEBP"),
        "bmp" => at(0, b"BM"),
        "tif" | "tiff" => at(0, b"II*\0") || at(0, b"MM\0*"),
        "heic" | "heif" | "avif" => boxed && picture_brand,
        "mp4" | "m4v" => boxed && !picture_brand && head.len() >= 12,
        "mov" => (boxed && !picture_brand && head.len() >= 12) || QUICKTIME_ATOMS.iter().any(|atom| at(4, *atom)),
        "webm" | "mkv" => at(0, &[0x1A, 0x45, 0xDF, 0xA3]),
        _ => false,
    }
}

/// A header's text, as sent.
fn header_text<'a>(parts: &'a Parts, name: &str) -> Option<&'a str> {
    parts.headers.get(name).and_then(|value| value.to_str().ok())
}

/// A header's number.
fn header_number(parts: &Parts, name: &str) -> Option<u64> {
    header_text(parts, name).and_then(|text| text.trim().parse().ok())
}

/// Percent-encoded UTF-8, read.
fn decoded(sent: &str) -> Option<String> {
    let bytes = sent.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = sent.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The bytes sent as `application/octet-stream`, the one type a page sends a file as.
fn is_octets(parts: &Parts) -> bool {
    header_text(parts, header::CONTENT_TYPE.as_str())
        .and_then(|value| value.split(';').next())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/octet-stream"))
}

/// A name as a refusal says it: cut short when it is long.
fn named(name: &str) -> String {
    let mut short: String = name.chars().take(80).collect();
    if short.len() < name.len() {
        short.push('…');
    }
    short
}

/// The bytes free where a file is written, before the files being sent are counted.
fn free_at(place: &Place) -> Option<u64> {
    let folder = place.uploading.ancestors().find(|folder| folder.is_dir())?;
    (place.free)(folder)
}

/// Writes what has gathered, off the runtime's thread; the file and the emptied buffer back.
async fn write_out(mut file: File, mut buffer: Vec<u8>) -> Option<(File, Vec<u8>)> {
    tokio::task::spawn_blocking(move || {
        file.write_all(&buffer).ok()?;
        buffer.clear();
        Some((file, buffer))
    })
    .await
    .ok()
    .flatten()
}

/// The handler. See the module's head for what it checks, and in what order. Every answer closes
/// its connection, so one let last for a sending doesn't stay open for anything after it.
pub(super) async fn receive(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let mut answer = answer_to(shared, request).await;
    answer.headers_mut().insert(header::CONNECTION, header::HeaderValue::from_static("close"));
    answer
}

async fn answer_to(shared: Arc<Shared>, request: Request) -> Response<Body> {
    let (parts, body) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    if parts.method != Method::POST {
        let mut answer = plain(StatusCode::METHOD_NOT_ALLOWED, host, "Send it with POST.");
        answer.headers_mut().insert(header::ALLOW, header::HeaderValue::from_static("POST"));
        return answer;
    }
    if !gate.bearer && !origin_allowed(&parts, host) {
        return plain(StatusCode::FORBIDDEN, host, "Not from this page.");
    }
    let no = |status: StatusCode, text: String| json(status, host, serde_json::json!({"ok": false, "text": text}));
    let Some((device, device_name, role)) = gate.device.clone() else {
        return no(
            StatusCode::UNAUTHORIZED,
            shared.said(|| {
                t("remote.upload.signed_out", "Sign in again to add pictures and videos from here.").to_owned()
            }),
        );
    };
    if !crate::commands::policy::sends_files(role) {
        return no(
            StatusCode::FORBIDDEN,
            shared.said(|| t("remote.upload.role", "This device can't add pictures and videos.").to_owned()),
        );
    }
    let asker = crate::room::follow::Asker::of_device(role, gate.via);
    let main_holds = || {
        crate::room::follow::upload_refused_while_main_drives(asker, shared.main_connected()).then(|| {
            let refused = shared.said(crate::room::follow::refused_main_in_control);
            json(StatusCode::LOCKED, host, serde_json::to_value(&refused).unwrap_or_default())
        })
    };
    if let Some(refused) = main_holds() {
        return refused;
    }
    if !is_octets(&parts) {
        return no(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Send the file as application/octet-stream.".to_owned());
    }
    let checking = parts.uri.query() == Some("check");
    let Some(sent) = header_text(&parts, "x-sp-name").filter(|sent| sent.len() <= MOST_NAME_BYTES).and_then(decoded)
    else {
        return no(
            StatusCode::BAD_REQUEST,
            shared.said(|| t("remote.upload.no_name", "The file's name didn't come with it.").to_owned()),
        );
    };
    let shown = named(&sent);
    let not_media = || {
        shared.said(|| {
            tf("remote.upload.not_media", "{name} isn't a picture or video SoftPresenter can add.", &[("name", &shown)])
        })
    };
    let Some((name, ending)) = cleaned(&sent) else {
        return no(StatusCode::UNSUPPORTED_MEDIA_TYPE, not_media());
    };
    let size = header_number(&parts, if checking { "x-sp-size" } else { header::CONTENT_LENGTH.as_str() });
    let Some(size) = size.filter(|size| *size > 0) else {
        return no(
            StatusCode::LENGTH_REQUIRED,
            shared.said(|| tf("remote.upload.empty", "{name} is empty.", &[("name", &shown)])),
        );
    };
    let place = shared.uploads.lock().ok().and_then(|uploads| uploads.place.clone());
    let Some(place) = place else {
        return no(
            StatusCode::SERVICE_UNAVAILABLE,
            shared.said(|| {
                t(
                    "remote.upload.no_place",
                    "Pictures and videos can't be added from here: this computer has no library folder.",
                )
                .to_owned()
            }),
        );
    };
    let busy = |busy: Busy| match busy {
        Busy::This => no(
            StatusCode::CONFLICT,
            shared.said(|| {
                t("remote.upload.one_at_a_time", "One file at a time: wait until the one being sent is in.").to_owned()
            }),
        ),
        Busy::Others => {
            let mut answer = no(
                StatusCode::TOO_MANY_REQUESTS,
                shared.said(|| {
                    t("remote.upload.busy", "Other devices are sending files now. Try again in a moment.").to_owned()
                }),
            );
            answer.headers_mut().insert(header::RETRY_AFTER, header::HeaderValue::from_static("5"));
            answer
        }
        Busy::Disk => no(
            StatusCode::INSUFFICIENT_STORAGE,
            shared.said(|| {
                tf(
                    "remote.upload.no_room",
                    "There isn't room for {name} on this computer: it would leave less than {keep} free.",
                    &[("name", &shown), ("keep", &crate::pack::size_words(place.keep_free))],
                )
            }),
        ),
    };
    if checking {
        let may = match shared.uploads.lock() {
            Ok(uploads) => Sending::may(&uploads, &device, size, &place),
            Err(_) => Err(Busy::Others),
        };
        if let Err(why) = may {
            return busy(why);
        }
    }
    let wrong_kind = || {
        shared.said(|| {
            tf(
                "remote.upload.wrong_kind",
                "{name} isn't what its name says it is, so it isn't added.",
                &[("name", &shown)],
            )
        })
    };
    if checking {
        let Ok(head) = axum::body::to_bytes(body, MOST_CHECK_BYTES).await else {
            return no(StatusCode::PAYLOAD_TOO_LARGE, "Send at most the file's first 4 KB.".to_owned());
        };
        if !looks_like(&ending, &head) {
            return no(StatusCode::UNSUPPORTED_MEDIA_TYPE, wrong_kind());
        }
        return json(StatusCode::OK, host, serde_json::json!({"ok": true}));
    }
    let sending = match Sending::take(&shared, &device, size, &place) {
        Ok(sending) => sending,
        Err(why) => return busy(why),
    };
    // A large video takes longer than a connection usually may last.
    if let Some(longest) = parts.extensions.get::<Longest>() {
        longest.at_least(LONGEST_SENDING);
    }
    let cut_short =
        || shared.said(|| tf("remote.upload.cut_short", "{name} didn't all come. Try again.", &[("name", &shown)]));
    let not_written = || {
        shared.said(|| {
            tf("remote.upload.not_written", "{name} couldn't be written on this computer.", &[("name", &shown)])
        })
    };
    let writing = place.uploading.join(format!("up-{}.{ending}", Uuid::new_v4().simple()));
    let leftover = Leftover(writing.clone());
    let opened = {
        let (folder, writing) = (place.uploading.clone(), writing.clone());
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&folder)?;
            std::fs::OpenOptions::new().write(true).create_new(true).open(&writing)
        })
        .await
    };
    let Ok(Ok(mut file)) = opened else {
        return no(StatusCode::INTERNAL_SERVER_ERROR, not_written());
    };
    let mut body = body;
    let mut head: Vec<u8> = Vec::with_capacity(HEAD);
    let mut gathered: Vec<u8> = Vec::with_capacity(WRITE_EVERY);
    let mut came: u64 = 0;
    loop {
        let piece = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx));
        let frame = match tokio::time::timeout(PIECE_WITHIN, piece).await {
            Err(_) => {
                return no(
                    StatusCode::REQUEST_TIMEOUT,
                    shared
                        .said(|| tf("remote.upload.stalled", "{name} stopped coming. Try again.", &[("name", &shown)])),
                );
            }
            Ok(None) => break,
            Ok(Some(Err(_))) => return no(StatusCode::BAD_REQUEST, cut_short()),
            Ok(Some(Ok(frame))) => frame,
        };
        let Ok(data) = frame.into_data() else { continue };
        came = came.saturating_add(data.len() as u64);
        if came > size {
            return no(StatusCode::BAD_REQUEST, cut_short());
        }
        if head.len() < HEAD {
            let take = (HEAD - head.len()).min(data.len());
            head.extend_from_slice(&data[..take]);
            if head.len() == HEAD && !looks_like(&ending, &head) {
                return no(StatusCode::UNSUPPORTED_MEDIA_TYPE, wrong_kind());
            }
        }
        gathered.extend_from_slice(&data);
        if gathered.len() >= WRITE_EVERY {
            let Some((written, emptied)) = write_out(file, gathered).await else {
                return no(StatusCode::INSUFFICIENT_STORAGE, not_written());
            };
            (file, gathered) = (written, emptied);
        }
    }
    if came != size {
        return no(StatusCode::BAD_REQUEST, cut_short());
    }
    if head.len() < HEAD && !looks_like(&ending, &head) {
        return no(StatusCode::UNSUPPORTED_MEDIA_TYPE, wrong_kind());
    }
    let Some((file, _)) = write_out(file, gathered).await else {
        return no(StatusCode::INSUFFICIENT_STORAGE, not_written());
    };
    let synced = tokio::task::spawn_blocking(move || file.sync_all()).await;
    if !matches!(synced, Ok(Ok(()))) {
        return no(StatusCode::INSUFFICIENT_STORAGE, not_written());
    }
    // A device forgotten while its file came adds nothing.
    let still = token(&parts).0.and_then(|token| {
        let store = shared.store.lock().ok()?;
        store.device_of(&token).map(|d| (d.id.clone(), d.role))
    });
    if !still.is_some_and(|(id, role)| id == device && crate::commands::policy::sends_files(role)) {
        return no(
            StatusCode::UNAUTHORIZED,
            shared.said(|| {
                t("remote.upload.signed_out", "Sign in again to add pictures and videos from here.").to_owned()
            }),
        );
    }
    // The main computer came in while it came: the phone only watches now, and the file goes.
    if let Some(refused) = main_holds() {
        return refused;
    }
    // Into the Media folder, under its own name made safe; one with the same contents already
    // there is used as it is (and this copy goes with the leftover).
    let placed = {
        let (from, media, video) = (writing.clone(), place.media.clone(), VIDEOS.contains(&ending.as_str()));
        tokio::task::spawn_blocking(move || {
            let mut brought = crate::pack::Brought::default();
            let to =
                crate::bundle::place_file(&from, &name, video, &media, &mut brought, crate::bundle::Placing::Move)?;
            Some((to, brought.already == 0))
        })
        .await
        .ok()
        .flatten()
    };
    drop(leftover);
    let Some((file, new)) = placed else {
        return no(StatusCode::INTERNAL_SERVER_ERROR, not_written());
    };
    // All of it is on the disk: the next file may come while this one is read.
    drop(sending);
    let caller = Caller { client: 0, device, name: device_name, ip: gate.ip, role, via: gate.via, seen: None };
    let answer = shared.backend.media_uploaded(caller, file, new);
    let reply = match tokio::time::timeout(ADD_WITHIN, answer).await {
        Ok(Ok(reply)) => reply,
        // Not refused: it is here, and the app goes on with it.
        Err(_) => Reply::with(
            shared
                .said(|| tf("remote.upload.reading", "{name} was sent, and is still being read.", &[("name", &shown)])),
            serde_json::json!({ "reading": true }),
        ),
        // The app is closing.
        Ok(Err(_)) => Reply::failed(shared.said(|| {
            tf(
                "remote.upload.no_answer",
                "{name} came, and SoftPresenter hasn't added it to the media bin yet.",
                &[("name", &shown)],
            )
        })),
    };
    // Refused on the app's main thread because the main computer came in meanwhile: as above.
    let status = match (reply.ok, reply.data.get("main_in_control") == Some(&serde_json::Value::Bool(true))) {
        (true, _) => StatusCode::OK,
        (false, true) => StatusCode::LOCKED,
        (false, false) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    json(status, host, serde_json::to_value(&reply).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ending_taken_is_one_the_media_bin_takes() {
        for ending in PICTURES.iter().chain(&VIDEOS) {
            let file = PathBuf::from(format!("a.{ending}"));
            assert!(crate::media::is_media(&file), "{ending}");
            assert_eq!(crate::media::is_video(&file), VIDEOS.contains(ending), "{ending}");
        }
    }

    #[test]
    fn a_name_is_its_last_part_seen_and_its_ending_says_what_it_is() {
        let kept = |sent: &str| cleaned(sent);
        assert_eq!(kept("Sky.PNG"), Some(("Sky.PNG".to_owned(), "png".to_owned())));
        assert_eq!(kept("../../a/Sky.jpg"), Some(("Sky.jpg".to_owned(), "jpg".to_owned())));
        assert_eq!(kept("C:\\Users\\me\\Clip.MOV"), Some(("Clip.MOV".to_owned(), "mov".to_owned())));
        assert_eq!(kept("...Hidden.webm"), Some(("Hidden.webm".to_owned(), "webm".to_owned())));
        assert_eq!(kept("\u{202E}Turned\u{200B}.heic"), Some(("Turned.heic".to_owned(), "heic".to_owned())));
        for refused in
            ["", ".png", "..", "png", "Sky", "Sky.txt", "Sky.png.exe", "Sky.png/", "Photo\u{202E}gnp.exe", " .jpg"]
        {
            assert_eq!(kept(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn the_first_bytes_must_be_what_the_ending_says() {
        let ftyp = |brand: &[u8; 4]| {
            let mut head: Vec<u8> = vec![0, 0, 0, 24];
            head.extend_from_slice(b"ftyp");
            head.extend_from_slice(brand);
            head.resize(24, 0);
            head
        };
        assert!(looks_like("jpg", &[0xFF, 0xD8, 0xFF, 0xE1, 0, 0]));
        assert!(looks_like("png", b"\x89PNG\r\n\x1a\n...."));
        assert!(looks_like("gif", b"GIF89a.."));
        assert!(looks_like("webp", b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(looks_like("heic", &ftyp(b"heic")));
        assert!(looks_like("avif", &ftyp(b"avif")));
        assert!(looks_like("mp4", &ftyp(b"isom")));
        assert!(looks_like("mov", &ftyp(b"qt  ")));
        assert!(looks_like("mov", b"\0\0\0\x08wide\0\0"));
        assert!(looks_like("webm", &[0x1A, 0x45, 0xDF, 0xA3, 0x9F]));
        // A video as a picture, a picture as a video, one kind as another, and too short to tell.
        assert!(!looks_like("heic", &ftyp(b"isom")));
        assert!(!looks_like("mp4", &ftyp(b"heic")));
        assert!(!looks_like("png", &[0xFF, 0xD8, 0xFF, 0xE1]));
        assert!(!looks_like("jpg", b"\x89PNG\r\n\x1a\n"));
        assert!(!looks_like("mp4", b"\0\0\0\x18ftyp"));
        assert!(!looks_like("gif", b"GIF8"));
        assert!(!looks_like("svg", b"<svg"));
    }

    #[test]
    fn a_name_comes_percent_encoded() {
        assert_eq!(decoded("Sky%20at%20dusk.png").as_deref(), Some("Sky at dusk.png"));
        assert_eq!(decoded("%D0%9D%D0%B5%D0%B1%D0%BE.jpg").as_deref(), Some("Небо.jpg"));
        assert_eq!(decoded("bad%2"), None);
        assert_eq!(decoded("bad%zz"), None);
        assert_eq!(decoded("%FF%FE.png"), None);
    }
}
