//! Small packs put together for tests, with words written for them.

use std::io::Write;

/// A pack of these files, each with its name.
pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A song's file: its title, what else it says of itself, its sections (each one's title and
/// words), and what comes after them.
pub fn song(title: &str, details: &str, sections: &[(&str, &str)], after: &str) -> String {
    let sections = sections.iter().map(|(title, words)| {
        format!(
            "<section title=\"{title}\" capitalise=\"true\"><smalllines>small</smalllines>\
             <lyrics>{words}</lyrics></section>"
        )
    });
    let sections: String = sections.collect();
    format!(
        "<song><updateInDB>true</updateInDB><title>{title}</title>{details}<lyrics>{sections}</lyrics>{after}</song>"
    )
}

/// Three songs of a verse each.
pub fn small() -> Vec<u8> {
    let songs = ["Harbour", "Lantern", "Meadow"]
        .map(|title| (format!("{title}.xml"), song(title, "", &[("Verse 1", &format!("Words of {title}"))], "")));
    let files: Vec<(&str, &[u8])> = songs.iter().map(|(name, xml)| (name.as_str(), xml.as_bytes())).collect();
    pack(&files)
}
