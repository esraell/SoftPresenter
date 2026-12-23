/// What Windows says of a file without its words being read (`windows::look`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileLook {
    pub size: u64,
    /// When it was last written, which a program may set as it likes (`system_time_of`).
    pub modified: u64,
    /// When anything of it last changed, its written time included. 0 where the disk keeps no
    /// such time (FAT and exFAT).
    pub changed: u64,
    pub attributes: u32,
    /// How many names (hard links) it has.
    pub names: u32,
    /// Its number on its disk: another file moved into its place has another.
    pub number: u64,
}

impl FileLook {
    /// Whether it is a file whose words are on this disk under this name alone: not a folder, a
    /// link or another reparse point, nor one kept in the cloud and fetched when it is opened.
    pub fn is_plain(&self) -> bool {
        const DIRECTORY: u32 = 0x10;
        const REPARSE_POINT: u32 = 0x400;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        self.names == 1
            && self.attributes & (DIRECTORY | REPARSE_POINT | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_whose_words_are_here_under_one_name_is_plain() {
        let plain =
            |attributes, names| FileLook { size: 1, modified: 1, changed: 1, attributes, names, number: 1 }.is_plain();
        assert!(plain(0x20, 1) && plain(0x80, 1) && plain(0x1, 1));
        for not in [0x10, 0x400, 0x1000, 0x4_0000, 0x40_0000] {
            assert!(!plain(0x20 | not, 1), "{not:#x}");
        }
        assert!(!plain(0x20, 2) && !plain(0x20, 0));
    }
}
