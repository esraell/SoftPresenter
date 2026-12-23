//! What Windows says of a folder's files without opening them, taken apart. The questions
//! themselves are asked in `windows::folder`.

/// A file (or folder) as Windows' listing of its folder says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderFile {
    pub name: std::ffi::OsString,
    pub look: FileLook,
    /// The file's number on its disk: another file moved into its place has another.
    pub number: u64,
}

/// What Windows says of a file without its words being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileLook {
    pub size: u64,
    /// When it was last written, which a program may set as it likes (`system_time_of`).
    pub modified: u64,
    /// When anything of it last changed, its written time included. 0 where the disk keeps no
    /// such time (FAT and exFAT).
    pub changed: u64,
    pub attributes: u32,
}

impl FileLook {
    /// Whether it is a file whose words are on this disk under this name: not a folder, a link or
    /// another reparse point, nor one kept in the cloud and fetched when it is opened.
    pub fn is_plain(&self) -> bool {
        const DIRECTORY: u32 = 0x10;
        const REPARSE_POINT: u32 = 0x400;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        self.attributes & (DIRECTORY | REPARSE_POINT | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) == 0
    }
}

/// Where the parts of a `FILE_ID_BOTH_DIR_INFO` lie (checked against windows-sys' own where it is
/// used, in `windows::folder`).
#[cfg(any(windows, test))]
pub(crate) mod parts {
    pub const MODIFIED: usize = 24;
    pub const CHANGED: usize = 32;
    pub const SIZE: usize = 40;
    pub const ATTRIBUTES: usize = 56;
    pub const NAME_BYTES: usize = 60;
    pub const NUMBER: usize = 96;
    pub const NAME: usize = 104;
}

/// The entries of one answer to a listing, `FILE_ID_BOTH_DIR_INFO`s each saying how far on the
/// next begins: each one's name as the UTF-16 it is, its look and its number. `None` for an
/// answer that isn't whole and in order: an entry or a name past its end, a step that is odd or
/// too short, a time or size below 0.
#[cfg(any(windows, test))]
pub(crate) fn entries_of(answer: &[u8]) -> Option<Vec<(Vec<u16>, FileLook, u64)>> {
    let mut entries = Vec::new();
    let mut rest = answer;
    loop {
        let u32_at = |at: usize| Some(u32::from_le_bytes(rest.get(at..at + 4)?.try_into().ok()?));
        let i64_at = |at: usize| Some(i64::from_le_bytes(rest.get(at..at + 8)?.try_into().ok()?));
        let positive = |at: usize| u64::try_from(i64_at(at)?).ok();
        let next = u32_at(0)? as usize;
        let name_bytes = u32_at(parts::NAME_BYTES)? as usize;
        let end = parts::NAME.checked_add(name_bytes)?;
        if name_bytes == 0 || !name_bytes.is_multiple_of(2) || (next != 0 && (next < end || !next.is_multiple_of(8))) {
            return None;
        }
        let name = rest.get(parts::NAME..end)?;
        let look = FileLook {
            size: positive(parts::SIZE)?,
            modified: positive(parts::MODIFIED)?,
            changed: positive(parts::CHANGED)?,
            attributes: u32_at(parts::ATTRIBUTES)?,
        };
        let name = name.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
        entries.push((name, look, i64_at(parts::NUMBER)? as u64));
        if next == 0 {
            return Some(entries);
        }
        rest = rest.get(next..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One entry of a folder's listing, as Windows lays it out, `next` bytes long (0: the last).
    fn listed(name: &str, next: u32, changed: i64) -> Vec<u8> {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut entry = vec![0; parts::NAME];
        let mut put = |at: usize, bytes: &[u8]| entry[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, &next.to_le_bytes());
        put(parts::MODIFIED, &7i64.to_le_bytes());
        put(parts::CHANGED, &changed.to_le_bytes());
        put(parts::SIZE, &42i64.to_le_bytes());
        put(parts::ATTRIBUTES, &0x20u32.to_le_bytes());
        put(parts::NAME_BYTES, &(name.len() as u32).to_le_bytes());
        put(parts::NUMBER, &(-3i64).to_le_bytes());
        entry.extend(name);
        entry.resize(entry.len().max(next as usize), 0);
        entry
    }

    #[test]
    fn a_folders_listing_is_read_and_one_short_odd_or_cut_is_refused() {
        let look = FileLook { size: 42, modified: 7, changed: 9, attributes: 0x20 };
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let two = [listed("a.sppres", 128, 9), listed("Утро.sppres", 0, 9)].concat();
        let entries = vec![(wide("a.sppres"), look, -3i64 as u64), (wide("Утро.sppres"), look, -3i64 as u64)];
        assert_eq!(entries_of(&two), Some(entries.clone()));
        // The room after the last entry isn't read, whatever is in it.
        assert_eq!(entries_of(&[two.clone(), vec![0xff; 500]].concat()), Some(entries));
        for cut in 0..two.len() {
            assert_eq!(entries_of(&two[..cut]), None, "cut short at {cut}");
        }
        // A step into the entry itself, an odd one, one past the end; a name of no or odd length,
        // or longer than the answer; a time below 0.
        for step in [1u32, 8, 104, 121, 4096, u32::MAX] {
            let mut bad = two.clone();
            bad[..4].copy_from_slice(&step.to_le_bytes());
            assert_eq!(entries_of(&bad), None, "a step of {step}");
        }
        for length in [0u32, 3, 5000, u32::MAX] {
            let mut bad = two.clone();
            bad[parts::NAME_BYTES..][..4].copy_from_slice(&length.to_le_bytes());
            assert_eq!(entries_of(&bad), None, "a name of {length} bytes");
        }
        assert_eq!(entries_of(&listed("a.sppres", 0, -1)), None);
    }

    #[test]
    fn only_a_file_whose_words_are_here_is_plain() {
        let plain = |attributes| FileLook { size: 1, modified: 1, changed: 1, attributes }.is_plain();
        assert!(plain(0x20) && plain(0x80) && plain(0x1));
        for not in [0x10, 0x400, 0x1000, 0x4_0000, 0x40_0000] {
            assert!(!plain(0x20 | not), "{not:#x}");
        }
    }
}
