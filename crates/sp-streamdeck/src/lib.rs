//! A Stream Deck plugged into this computer's USB, with nothing between: no vendor program and
//! no library, only the HID device files Linux gives (`/dev/hidraw*`).
//!
//! - [`MODELS`] says what each model spoken to needs: how many keys, how large a key's picture
//!   is and which way up, and how long its reports are.
//! - The reports themselves are put together and read by plain functions ([`image_reports`],
//!   [`keys_in`], [`reset_report`], [`brightness_report`]), which a test can call on any system.
//! - [`find`] lists the decks plugged in (from `/sys/class/hidraw`), and [`Deck`] is one opened.
//!   Both work on Linux only; elsewhere none is found.
//!
//! The numbers are those of the second-generation protocol (JPEG key pictures in 1024-byte
//! output reports), as publicly described and as python-elgato-streamdeck (MIT) uses them; no
//! code is taken from it. The first-generation decks (the first Stream Deck and the Minis, which
//! take BMP pictures in another layout) are named in [`NOT_SPOKEN`] and left alone.
//!
//! What a key shows and does is the app's (`sp-app/src/streamdeck`).

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod feature;

#[cfg(test)]
#[path = "../../sp-app/src/test_folder.rs"]
mod test_folder;

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Elgato's USB vendor number.
pub const VENDOR: u16 = 0x0fd9;

/// What a model needs to be spoken to.
#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    pub name: &'static str,
    /// The USB product numbers it is sold under.
    pub products: &'static [u16],
    /// Its keys with a picture, counted along the rows from the top left.
    pub keys: usize,
    pub columns: usize,
    pub rows: usize,
    /// A key's picture is this many pixels wide and high, sent as a JPEG.
    pub key_size: u32,
    /// The picture is sent mirrored left to right, and top to bottom (both: turned half round).
    pub flip: (bool, bool),
    /// The length of an output report carrying part of a key's picture, and of its header.
    pub image_report: usize,
    pub image_header: usize,
    /// The length of a feature report (reset, brightness, the serial number).
    pub feature_report: usize,
    /// Where the keys' states begin in an input report, one byte a key.
    pub keys_at: usize,
}

const fn second_generation(
    name: &'static str,
    products: &'static [u16],
    columns: usize,
    rows: usize,
    key_size: u32,
    flipped: bool,
) -> Model {
    Model {
        name,
        products,
        keys: columns * rows,
        columns,
        rows,
        key_size,
        flip: (flipped, flipped),
        image_report: 1024,
        image_header: 8,
        feature_report: 32,
        keys_at: 4,
    }
}

/// The models spoken to. Of the Neo and the Plus only the keys: the Neo's two touch points and
/// small screen, and the Plus's dials and strip, are not used.
pub static MODELS: &[Model] = &[
    second_generation("Stream Deck XL", &[0x006c, 0x008f, 0x00ba], 8, 4, 96, true),
    second_generation("Stream Deck (second version)", &[0x006d], 5, 3, 72, true),
    second_generation("Stream Deck MK.2", &[0x0080, 0x00a5, 0x00b9], 5, 3, 72, true),
    second_generation("Stream Deck Neo", &[0x009a], 4, 2, 96, true),
    second_generation("Stream Deck +", &[0x0084], 4, 2, 120, false),
];

/// Elgato devices known and not spoken to, with why.
pub static NOT_SPOKEN: &[(u16, &str)] = &[
    (0x0060, "the first Stream Deck takes its pictures another way (first generation)"),
    (0x0063, "the Stream Deck Mini takes its pictures another way (first generation)"),
    (0x0090, "the Stream Deck Mini takes its pictures another way (first generation)"),
    (0x00b3, "the Stream Deck Mini takes its pictures another way (first generation)"),
    (0x00b8, "the Stream Deck Mini takes its pictures another way (first generation)"),
    (0x0086, "the Stream Deck Pedal has no keys with pictures"),
    (0x00aa, "the Stream Deck Studio's numbers are not known here"),
    (0x00c6, "the Stream Deck + XL's numbers are not known here"),
];

/// The model sold under this USB product number, if it is one spoken to.
pub fn model(product: u16) -> Option<&'static Model> {
    MODELS.iter().find(|model| model.products.contains(&product))
}

/// Why an Elgato device with this product number is left alone.
pub fn why_not(product: u16) -> &'static str {
    NOT_SPOKEN.iter().find(|(id, _)| *id == product).map_or("this model is not known here", |(_, why)| why)
}

/// The output reports that put `jpeg` on `key`: each [`Model::image_report`] long, with the
/// second generation's header (report 2, command 7, the key, whether it is the last part, the
/// part's length and its number, both low byte first) and the rest zeros.
pub fn image_reports(model: &Model, key: usize, jpeg: &[u8]) -> Vec<Vec<u8>> {
    let room = model.image_report - model.image_header;
    let parts: Vec<&[u8]> = if jpeg.is_empty() { vec![&[][..]] } else { jpeg.chunks(room).collect() };
    let last = parts.len() - 1;
    parts
        .iter()
        .enumerate()
        .map(|(number, part)| {
            let mut report = vec![0u8; model.image_report];
            report[0] = 0x02;
            report[1] = 0x07;
            report[2] = key as u8;
            report[3] = u8::from(number == last);
            report[4..6].copy_from_slice(&(part.len() as u16).to_le_bytes());
            report[6..8].copy_from_slice(&(number as u16).to_le_bytes());
            report[model.image_header..model.image_header + part.len()].copy_from_slice(part);
            report
        })
        .collect()
}

/// The feature report that shows the deck's own logo again and forgets every key's picture.
pub fn reset_report(model: &Model) -> Vec<u8> {
    let mut report = vec![0u8; model.feature_report];
    report[..2].copy_from_slice(&[0x03, 0x02]);
    report
}

/// The feature report that sets how bright the keys are, from 0 to 100.
pub fn brightness_report(model: &Model, percent: u8) -> Vec<u8> {
    let mut report = vec![0u8; model.feature_report];
    report[..3].copy_from_slice(&[0x03, 0x08, percent.min(100)]);
    report
}

/// The feature report asked for the serial number.
pub const SERIAL_REPORT: u8 = 0x06;
/// The feature report asked for the firmware's version.
pub const FIRMWARE_REPORT: u8 = 0x05;

/// The words in a feature report read back, from `at`: up to the first zero byte.
pub fn words_in(report: &[u8], at: usize) -> String {
    let bytes = report.get(at..).unwrap_or_default();
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
}

/// Which keys are held, from an input report: `None` for a report that isn't the keys' (a dial
/// or a touch on a Plus), or one too short.
pub fn keys_in(model: &Model, report: &[u8]) -> Option<Vec<bool>> {
    // On a Plus the second byte says what the report is of: 2 a touch, 3 a dial.
    if report.first() != Some(&0x01) || matches!(report.get(1), Some(0x02 | 0x03)) {
        return None;
    }
    let states = report.get(model.keys_at..model.keys_at + model.keys)?;
    Some(states.iter().map(|state| *state != 0).collect())
}

/// A key pressed or let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChange {
    pub key: usize,
    pub down: bool,
}

/// The keys that changed between two readings, in key order.
pub fn changes(before: &[bool], now: &[bool]) -> Vec<KeyChange> {
    now.iter()
        .enumerate()
        .filter(|(key, down)| before.get(*key).copied().unwrap_or(false) != **down)
        .map(|(key, down)| KeyChange { key, down: *down })
        .collect()
}

/// A deck found plugged in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Its device file (`/dev/hidraw0`).
    pub path: PathBuf,
    pub product: u16,
    /// What the deck calls itself.
    pub name: String,
    /// Its serial number, which tells two decks of one model apart.
    pub serial: String,
}

/// What a HID device says of itself in `/sys/class/hidraw/<name>/device/uevent`, if it is
/// Elgato's: its product number, name and serial number. (`HID_ID=0003:00000FD9:0000008F` is the
/// bus, the vendor and the product, in hexadecimal.)
pub fn elgato_in(uevent: &str) -> Option<(u16, String, String)> {
    let value = |key: &str| {
        uevent.lines().find_map(|line| line.strip_prefix(key).and_then(|rest| rest.strip_prefix('='))).map(str::trim)
    };
    let mut id = value("HID_ID")?.split(':').skip(1).map(|part| u32::from_str_radix(part, 16).ok());
    let (vendor, product) = (id.next()??, id.next()??);
    if vendor != u32::from(VENDOR) {
        return None;
    }
    let words = |key: &str| value(key).unwrap_or_default().to_owned();
    Some((u16::try_from(product).ok()?, words("HID_NAME"), words("HID_UNIQ")))
}

/// The Elgato devices plugged in, by device file name. None on a system without
/// `/sys/class/hidraw` (anything but Linux).
pub fn find() -> Vec<Found> {
    find_under(Path::new("/sys/class/hidraw"), Path::new("/dev"))
}

fn find_under(sys: &Path, dev: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(sys) else { return Vec::new() };
    let mut found: Vec<Found> = entries
        .flatten()
        .filter_map(|entry| {
            let uevent = std::fs::read_to_string(entry.path().join("device/uevent")).ok()?;
            let (product, name, serial) = elgato_in(&uevent)?;
            Some(Found { path: dev.join(entry.file_name()), product, name, serial })
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// The other program that has a device file open, by the name the system gives it (`node`,
/// `companion`): two programs on one deck would each write over the other's keys. Looked for
/// among the programs of this user (`/proc`), as the system shows nobody another user's open
/// files: one of those isn't found. Reads every open file's name, so it is asked before a deck
/// is opened, not all the time.
pub fn held_by(path: &Path) -> Option<String> {
    held_under(Path::new("/proc"), path, std::process::id())
}

fn held_under(proc: &Path, path: &Path, own: u32) -> Option<String> {
    for entry in std::fs::read_dir(proc).ok()?.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else { continue };
        if pid == own {
            continue;
        }
        let Ok(files) = std::fs::read_dir(entry.path().join("fd")) else { continue };
        if files.flatten().any(|file| std::fs::read_link(file.path()).is_ok_and(|to| to == path)) {
            let name = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
            return Some(match name.trim() {
                "" => format!("process {pid}"),
                name => name.to_owned(),
            });
        }
    }
    None
}

/// A deck opened: its device file, and the model that says how to speak to it.
#[derive(Debug)]
pub struct Deck {
    file: File,
    pub model: &'static Model,
}

impl Deck {
    /// Opens a deck found, to read and write. Refused with words for a model not spoken to, and
    /// with the system's error when the file can't be opened (no udev rule lets this user).
    pub fn open(found: &Found) -> io::Result<Deck> {
        let model = model(found.product).ok_or_else(|| io::Error::other(why_not(found.product)))?;
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&found.path)?;
        Ok(Deck { file, model })
    }

    /// The same deck again, for a thread of its own to read the keys while another writes.
    pub fn another(&self) -> io::Result<Deck> {
        Ok(Deck { file: self.file.try_clone()?, model: self.model })
    }

    /// Puts a JPEG (already [`Model::key_size`] square, and flipped as [`Model::flip`] says) on
    /// a key.
    pub fn set_key(&mut self, key: usize, jpeg: &[u8]) -> io::Result<()> {
        if key >= self.model.keys {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "no such key"));
        }
        for report in image_reports(self.model, key, jpeg) {
            self.file.write_all(&report)?;
        }
        Ok(())
    }

    /// Waits for the next input report and says which keys are held; `None` for a report that
    /// isn't the keys'. An error means the deck is gone (unplugged).
    pub fn read_keys(&mut self) -> io::Result<Option<Vec<bool>>> {
        let mut report = [0u8; 1024];
        let read = self.file.read(&mut report)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(keys_in(self.model, &report[..read]))
    }

    /// Shows the deck's own logo again.
    pub fn reset(&self) -> io::Result<()> {
        self.set_feature(reset_report(self.model))
    }

    /// Sets how bright the keys are, from 0 to 100.
    pub fn set_brightness(&self, percent: u8) -> io::Result<()> {
        self.set_feature(brightness_report(self.model, percent))
    }

    /// The serial number the deck itself gives.
    pub fn serial(&self) -> io::Result<String> {
        Ok(words_in(&self.get_feature(SERIAL_REPORT)?, 2))
    }

    /// The firmware's version.
    pub fn firmware(&self) -> io::Result<String> {
        Ok(words_in(&self.get_feature(FIRMWARE_REPORT)?, 6))
    }

    #[cfg(target_os = "linux")]
    fn set_feature(&self, mut report: Vec<u8>) -> io::Result<()> {
        feature::set(&self.file, &mut report)
    }

    #[cfg(target_os = "linux")]
    fn get_feature(&self, number: u8) -> io::Result<Vec<u8>> {
        let mut report = vec![0u8; self.model.feature_report];
        report[0] = number;
        let read = feature::get(&self.file, &mut report)?;
        report.truncate(read);
        Ok(report)
    }

    #[cfg(not(target_os = "linux"))]
    fn set_feature(&self, _report: Vec<u8>) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    #[cfg(not(target_os = "linux"))]
    fn get_feature(&self, _number: u8) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xl() -> &'static Model {
        model(0x008f).expect("the XL")
    }

    #[test]
    fn the_models_table_says_what_each_deck_needs() {
        let xl = xl();
        assert_eq!((xl.name, xl.keys, xl.columns, xl.rows, xl.key_size), ("Stream Deck XL", 32, 8, 4, 96));
        assert_eq!(
            (xl.flip, xl.image_report, xl.image_header, xl.feature_report, xl.keys_at),
            ((true, true), 1024, 8, 32, 4)
        );
        assert_eq!(model(0x006c), Some(xl), "the first XL is spoken to the same way");
        let sizes: Vec<(usize, u32)> = [0x006d, 0x0080, 0x009a, 0x0084]
            .iter()
            .map(|product| model(*product).map(|model| (model.keys, model.key_size)).expect("spoken to"))
            .collect();
        assert_eq!(sizes, [(15, 72), (15, 72), (8, 96), (8, 120)]);
        assert_eq!(model(0x0084).map(|plus| plus.flip), Some((false, false)));
        // A first-generation deck, the pedal, and one never heard of: none is opened.
        for product in [0x0060, 0x0063, 0x0090, 0x0086, 0x1234] {
            assert_eq!(model(product), None);
        }
        assert!(why_not(0x0063).contains("first generation"));
        assert!(why_not(0x1234).contains("not known"));
        // No product number is in two rows, or both spoken to and not.
        let mut all: Vec<u16> = MODELS.iter().flat_map(|model| model.products.iter().copied()).collect();
        all.extend(NOT_SPOKEN.iter().map(|(product, _)| *product));
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
    }

    #[test]
    fn a_key_picture_goes_out_in_headed_parts() {
        let jpeg: Vec<u8> = (0..2500u32).map(|at| (at % 251) as u8).collect();
        let reports = image_reports(xl(), 31, &jpeg);
        assert_eq!(reports.len(), 3, "1016 bytes a part");
        assert!(reports.iter().all(|report| report.len() == 1024));
        assert_eq!(reports[0][..8], [0x02, 0x07, 31, 0, 0xf8, 0x03, 0, 0]);
        assert_eq!(reports[1][..8], [0x02, 0x07, 31, 0, 0xf8, 0x03, 1, 0]);
        // The last part: 2500 - 2032 = 468 bytes (0x01d4), marked last, the rest zeros.
        assert_eq!(reports[2][..8], [0x02, 0x07, 31, 1, 0xd4, 0x01, 2, 0]);
        assert!(reports[2][8 + 468..].iter().all(|byte| *byte == 0));
        let back: Vec<u8> = reports
            .iter()
            .flat_map(|report| {
                let length = usize::from(u16::from_le_bytes([report[4], report[5]]));
                report[8..8 + length].to_vec()
            })
            .collect();
        assert_eq!(back, jpeg);
        // One that fits a part exactly is one report, marked last.
        let exact = image_reports(xl(), 0, &vec![7u8; 1016]);
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0][..8], [0x02, 0x07, 0, 1, 0xf8, 0x03, 0, 0]);
        // Nothing at all is still one report, so the deck is told the picture ended.
        let none = image_reports(xl(), 4, &[]);
        assert_eq!(none.len(), 1);
        assert_eq!(none[0][..8], [0x02, 0x07, 4, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn reset_and_brightness_are_feature_reports() {
        let reset = reset_report(xl());
        assert_eq!((reset.len(), &reset[..3]), (32, &[0x03, 0x02, 0][..]));
        let bright = brightness_report(xl(), 70);
        assert_eq!((bright.len(), &bright[..4]), (32, &[0x03, 0x08, 70, 0][..]));
        assert_eq!(brightness_report(xl(), 250)[2], 100, "never over 100");
    }

    #[test]
    fn presses_and_releases_are_read_from_input_reports() {
        let mut report = vec![0u8; 512];
        report[0] = 0x01;
        report[2] = 0x20;
        let none = keys_in(xl(), &report).expect("a keys report");
        assert_eq!(none.len(), 32);
        assert!(none.iter().all(|down| !down));
        report[4] = 1;
        report[4 + 31] = 1;
        let two = keys_in(xl(), &report).expect("a keys report");
        assert_eq!(changes(&none, &two), [KeyChange { key: 0, down: true }, KeyChange { key: 31, down: true }]);
        report[4] = 0;
        let one = keys_in(xl(), &report).expect("a keys report");
        assert_eq!(changes(&two, &one), [KeyChange { key: 0, down: false }]);
        assert_eq!(changes(&one, &one), []);
        // The first reading has nothing before it: what is held counts as pressed.
        assert_eq!(changes(&[], &one), [KeyChange { key: 31, down: true }]);
        // A dial's report on a Plus (its second byte says so), another report's number, and one
        // cut short are not the keys'.
        let plus = model(0x0084).expect("the Plus");
        assert_eq!(keys_in(plus, &[0x01, 0x03, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(keys_in(xl(), &[0x02; 512]), None);
        assert_eq!(keys_in(xl(), &report[..20]), None);
        assert_eq!(keys_in(xl(), &[]), None);
    }

    #[test]
    fn the_serial_number_is_read_up_to_its_end() {
        let mut report = vec![0u8; 32];
        report[..2].copy_from_slice(&[0x06, 0x0c]);
        report[2..16].copy_from_slice(b"A00NA427327I24");
        assert_eq!(words_in(&report, 2), "A00NA427327I24");
        assert_eq!(words_in(&report, 40), "");
    }

    #[test]
    fn decks_are_found_by_what_they_say_of_themselves() {
        let xl = "DRIVER=hid-generic\nHID_ID=0003:00000FD9:0000008F\nHID_NAME=Elgato Stream Deck XL\n\
                  HID_PHYS=usb-xhci-hcd.1-1/input0\nHID_UNIQ=A00NA427327I24\nMODALIAS=hid:b0003g0001v00000FD9p0000008F\n";
        assert_eq!(elgato_in(xl), Some((0x008f, "Elgato Stream Deck XL".to_owned(), "A00NA427327I24".to_owned())));
        let keyboard = "DRIVER=hid-generic\nHID_ID=0003:0000046D:0000C31C\nHID_NAME=Logitech USB Keyboard\nHID_UNIQ=\n";
        assert_eq!(elgato_in(keyboard), None);
        assert_eq!(elgato_in("HID_ID=nonsense\n"), None);
        assert_eq!(elgato_in(""), None);

        let folder = crate::test_folder::folder().join(format!("sp-streamdeck-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for (name, uevent) in [("hidraw3", xl), ("hidraw1", keyboard), ("hidraw0", xl)] {
            let device = folder.join("sys").join(name).join("device");
            std::fs::create_dir_all(&device).expect("a folder");
            std::fs::write(device.join("uevent"), uevent).expect("a file");
        }
        let found = find_under(&folder.join("sys"), Path::new("/dev"));
        let paths: Vec<&Path> = found.iter().map(|deck| deck.path.as_path()).collect();
        assert_eq!(paths, [Path::new("/dev/hidraw0"), Path::new("/dev/hidraw3")]);
        assert_eq!(find_under(&folder.join("none"), Path::new("/dev")), []);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(unix)]
    #[test]
    fn the_other_program_with_a_deck_open_is_named() {
        let proc = crate::test_folder::folder().join(format!("sp-streamdeck-proc-{}", std::process::id()));
        let deck = Path::new("/dev/hidraw0");
        let program = |pid: &str, name: &str, open: &str| {
            let files = proc.join(pid).join("fd");
            std::fs::create_dir_all(&files).unwrap();
            std::fs::write(proc.join(pid).join("comm"), format!("{name}\n")).unwrap();
            std::os::unix::fs::symlink(open, files.join("3")).unwrap();
        };
        program("12", "softpresenter", "/dev/hidraw0");
        program("40", "keyboard", "/dev/hidraw1");
        std::fs::create_dir_all(proc.join("sys")).unwrap();
        assert_eq!(held_under(&proc, deck, 12), None, "its own copy open doesn't count");
        program("77", "companion", "/dev/hidraw0");
        assert_eq!(held_under(&proc, deck, 12).as_deref(), Some("companion"));
        let _ = std::fs::remove_dir_all(&proc);
    }
}
