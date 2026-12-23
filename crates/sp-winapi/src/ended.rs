//! How another process of this program ended, for the anonymous reports' watcher (the app's own
//! program started beside it, which waits for it to end): the code Windows kept for it, and what
//! Windows itself wrote of a crash in its Application log (the "Application Error" event: the
//! exception's code, the module it happened in and how far into it). Nothing is put into the
//! process that is watched, so a crash there runs no code of ours.
//!
//! The log's records are read from the newest back, a few at the most, and taken apart here in
//! plain safe code that never trusts a length the record gives ([`fault_in_records`]).

/// What Windows wrote of a crash: the exception's code, the whole path of the module it happened
/// in (the caller keeps only a system's or the program's own module's name, never the path), and
/// how far into the module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub code: u32,
    pub module_path: String,
    pub offset: u64,
}

/// A process being watched until it ends. Nothing on systems other than Windows, where a
/// process that isn't the parent can't ask how another ended.
pub struct Watched {
    #[cfg(windows)]
    handle: crate::windows::ended::Process,
}

impl Watched {
    /// Starts watching the process with this number, which must be running now; `None` when it
    /// is already gone or may not be asked (and always off Windows).
    pub fn open(pid: u32) -> Option<Watched> {
        #[cfg(windows)]
        {
            crate::windows::ended::Process::open(pid).map(|handle| Watched { handle })
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
            None
        }
    }

    /// The code the process ended with, waited for at most `timeout_ms`: 0 for a quit, an
    /// exception's code (0xC0000005…) for a crash Windows ended, 1 from Task Manager. `None`
    /// while it still runs.
    pub fn ended_with(&self, timeout_ms: u32) -> Option<u32> {
        #[cfg(windows)]
        {
            self.handle.ended_with(timeout_ms)
        }
        #[cfg(not(windows))]
        {
            let _ = timeout_ms;
            None
        }
    }
}

/// What Windows' Application log says of the crash of the process `pid` of the program named
/// `program` ("SoftPresenter.exe"), written no earlier than `not_before` (unix seconds). Asked while a [`Watched`]
/// holds the process, whose number no other can have until then. `None` when there is no such record (yet), the log can't be read, or off Windows.
pub fn application_error(pid: u32, program: &str, not_before: u64) -> Option<Fault> {
    #[cfg(windows)]
    {
        crate::windows::ended::application_error(pid, program, not_before)
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, program, not_before);
        None
    }
}

/// The record's fixed part is this long; its names and strings follow.
const FIXED: usize = 56;
/// "LfLe", which every record carries after its length.
const SIGNATURE: u32 = 0x654c_664c;
/// The "Application Error" event.
const APPLICATION_ERROR: u32 = 1000;

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The UTF-16 text that starts at `at` and ends with a zero, and where the next begins. At most
/// 1024 characters: nothing read here is longer, and a record without the zero ends the reading.
fn text_at(bytes: &[u8], at: usize) -> Option<(String, usize)> {
    let mut units = Vec::new();
    let mut at = at;
    loop {
        let unit = u16_at(bytes, at)?;
        at += 2;
        if unit == 0 {
            return Some((String::from_utf16_lossy(&units), at));
        }
        if units.len() >= 1024 {
            return None;
        }
        units.push(unit);
    }
}

/// What a run of records held ([`fault_in_records`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The crash's record.
    Fault(Fault),
    /// None of these records is the crash's; older ones may be.
    NotHere,
    /// A record older than asked for was met: nothing older is worth reading.
    TooOld,
}

impl Found {
    /// The crash's record, if it was found.
    pub fn fault(self) -> Option<Fault> {
        match self {
            Found::Fault(fault) => Some(fault),
            Found::NotHere | Found::TooOld => None,
        }
    }
}

/// What a run of the Application log's records (as `ReadEventLogW` hands them over, newest
/// first) says of the crash of process `pid` of `program`, reading no record older than
/// `not_before`.
/// Every length and place a record gives is checked against the bytes there are.
pub fn fault_in_records(records: &[u8], pid: u32, program: &str, not_before: u64) -> Found {
    let mut at = 0;
    while let Some(length) = u32_at(records, at).map(|length| length as usize) {
        let Some(record) = at.checked_add(length).and_then(|end| records.get(at..end)) else { break };
        if length < FIXED || u32_at(record, 4) != Some(SIGNATURE) {
            break;
        }
        at += length;
        if u64::from(u32_at(record, 12).unwrap_or(0)) < not_before {
            return Found::TooOld;
        }
        if let Some(fault) = fault_of(record, pid, program) {
            return Found::Fault(fault);
        }
    }
    Found::NotHere
}

/// One record, if it is the Application Error of that process of that program. Its strings, in
/// order: the program's name, version and time stamp; the module's name, version and time
/// stamp; the exception's code; the offset; the process's number; when it started; the
/// program's path; the module's path (and more, which nothing here reads).
fn fault_of(record: &[u8], pid: u32, program: &str) -> Option<Fault> {
    if u32_at(record, 20)? & 0xffff != APPLICATION_ERROR {
        return None;
    }
    let (source, _) = text_at(record, FIXED)?;
    if source != "Application Error" {
        return None;
    }
    let count = usize::from(u16_at(record, 26)?);
    let mut at = u32_at(record, 36)? as usize;
    let mut strings = Vec::new();
    for _ in 0..count.min(12) {
        let (text, next) = text_at(record, at)?;
        strings.push(text);
        at = next;
    }
    if strings.len() < 12 || !strings[0].eq_ignore_ascii_case(program) {
        return None;
    }
    let hex = |text: &str| u64::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok();
    if hex(&strings[8])? != u64::from(pid) {
        return None;
    }
    Some(Fault {
        code: u32::try_from(hex(&strings[6])?).ok()?,
        module_path: strings[11].clone(),
        offset: hex(&strings[7])?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record as Windows lays one out: the fixed part, the source's and the computer's names,
    /// then the strings.
    fn record(event: u32, source: &str, written: u32, strings: &[&str]) -> Vec<u8> {
        let wide = |text: &str| -> Vec<u8> { text.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect() };
        let mut names = wide(source);
        names.extend(wide("PC-NAME"));
        let mut texts = Vec::new();
        for text in strings {
            texts.extend(wide(text));
        }
        let length = (FIXED + names.len() + texts.len() + 4).next_multiple_of(4);
        let mut out = vec![0u8; length];
        out[0..4].copy_from_slice(&(length as u32).to_le_bytes());
        out[4..8].copy_from_slice(&SIGNATURE.to_le_bytes());
        out[12..16].copy_from_slice(&written.to_le_bytes());
        out[20..24].copy_from_slice(&event.to_le_bytes());
        out[26..28].copy_from_slice(&(strings.len() as u16).to_le_bytes());
        out[36..40].copy_from_slice(&((FIXED + names.len()) as u32).to_le_bytes());
        out[FIXED..FIXED + names.len()].copy_from_slice(&names);
        out[FIXED + names.len()..FIXED + names.len() + texts.len()].copy_from_slice(&texts);
        out[length - 4..].copy_from_slice(&(length as u32).to_le_bytes());
        out
    }

    fn crash_of(program: &str, pid: &str, written: u32) -> Vec<u8> {
        record(
            0x4000_03e8,
            "Application Error",
            written,
            &[
                program,
                "1.0.0.0",
                "6946a1b2",
                "igd10um64xe.DLL",
                "31.0.101.4502",
                "64a1b2c3",
                "c0000005",
                "00000000001a2b3c",
                pid,
                "01dd92f6a9d68000",
                r"C:\Users\Ann\AppData\Local\Programs\SoftPresenter\SoftPresenter.exe",
                r"C:\WINDOWS\System32\DriverStore\FileRepository\iigd_dch.inf_amd64_1\igd10um64xe.DLL",
                "0f1e2d3c-0000-0000-0000-000000000000",
            ],
        )
    }

    #[test]
    fn the_crash_of_this_process_is_found_among_other_programs_records() {
        let mut records = record(1001, "Windows Error Reporting", 2000, &["a", "b"]);
        records.extend(crash_of("Other.exe", "1a2c", 1990));
        records.extend(crash_of("softpresenter.exe", "ffff", 1985));
        records.extend(crash_of("SoftPresenter.exe", "1a2c", 1980));
        let fault = fault_in_records(&records, 0x1a2c, "SoftPresenter.exe", 1900).fault().expect("the record");
        assert_eq!((fault.code, fault.offset), (0xc000_0005, 0x1a_2b3c));
        assert!(fault.module_path.ends_with(r"\igd10um64xe.DLL"));
        // Another process of the program, or another program with that process number: nothing.
        assert_eq!(fault_in_records(&records, 0x9999, "SoftPresenter.exe", 1900), Found::NotHere);
        assert_eq!(fault_in_records(&records, 0x1a2c, "Third.exe", 1900), Found::NotHere);
    }

    #[test]
    fn reading_stops_at_a_record_older_than_asked() {
        let mut records = record(1001, "Windows Error Reporting", 2000, &["a"]);
        records.extend(crash_of("SoftPresenter.exe", "10", 1500));
        assert_eq!(fault_in_records(&records, 0x10, "SoftPresenter.exe", 1900), Found::TooOld);
        assert!(fault_in_records(&records, 0x10, "SoftPresenter.exe", 1500).fault().is_some());
    }

    #[test]
    fn a_record_that_lies_about_its_lengths_is_passed_over() {
        let whole = crash_of("SoftPresenter.exe", "10", 2000);
        // Cut anywhere, a length past the end, strings that never end, a place past the end.
        for cut in [0, 3, 20, FIXED, FIXED + 9, whole.len() - 6] {
            assert_eq!(fault_in_records(&whole[..cut], 0x10, "SoftPresenter.exe", 0), Found::NotHere, "cut at {cut}");
        }
        let mut long = whole.clone();
        long[0..4].copy_from_slice(&(whole.len() as u32 + 64).to_le_bytes());
        assert_eq!(fault_in_records(&long, 0x10, "SoftPresenter.exe", 0), Found::NotHere);
        let mut far = whole.clone();
        far[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(fault_in_records(&far, 0x10, "SoftPresenter.exe", 0), Found::NotHere);
        let mut many = whole.clone();
        many[26..28].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(fault_in_records(&many, 0x10, "SoftPresenter.exe", 0).fault().is_some(), "only twelve are read");
        let mut endless = whole;
        let strings = u32_at(&endless, 36).unwrap() as usize;
        for byte in &mut endless[strings..] {
            *byte = 0x41;
        }
        assert_eq!(fault_in_records(&endless, 0x10, "SoftPresenter.exe", 0), Found::NotHere);
    }
}
