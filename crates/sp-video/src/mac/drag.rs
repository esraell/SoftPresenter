//! What a drag from another program offers, read from the system's drag pasteboard.
//!
//! The window library takes a drop by the old list of file names
//! (`NSFilenamesPboardType`) and hands the app each file's path, nothing more. Since macOS 14
//! a file in another program's own folder can't be opened by its path alone. Here the same
//! drag is read the way AppKit has it read today, as file URLs
//! (`readObjectsForClasses:options:` with `NSURL`), and the kinds of thing it offers are
//! listed, so the app can try such a file again and its log can say what the drag held.

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{ClassType, msg_send};
use objc2_app_kit::{NSPasteboard, NSPasteboardNameDrag, NSPasteboardURLReadingFileURLsOnlyKey};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};

/// What the drag in hand (or the last one: its pasteboard stays until the next begins) offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DragOffer {
    /// The kinds of thing it offers, by the system's identifiers ("public.file-url").
    pub types: Vec<String>,
    /// The files it names, read as file URLs, in its order: `None` when the system gave no
    /// answer at all.
    pub files: Option<Vec<PathBuf>>,
}

/// Reads the drag pasteboard: the kinds it offers, and its files as file URLs. Nothing where there is none.
pub fn drag_offer() -> DragOffer {
    // SAFETY: `NSPasteboardNameDrag` is a constant of AppKit's, an NSString set when AppKit is
    // loaded (it is: this program links it) that lives as long as the program; it is only read.
    let name = unsafe { NSPasteboardNameDrag };
    // SAFETY: `pasteboardWithName:` is a class method of NSPasteboard's that takes an NSString and returns a
    // pasteboard it doesn't hand over, which is how it is asked here. The binding's own method says that it is
    // never nil and stops the app when it is, as where nobody is signed in at the screen: here nil is `None`.
    let board: Option<Retained<NSPasteboard>> = unsafe { msg_send![NSPasteboard::class(), pasteboardWithName: name] };
    let Some(board) = board else { return DragOffer::default() };
    let types = board.types().map(|types| types.iter().map(|kind| kind.to_string()).collect()).unwrap_or_default();
    let classes: Retained<NSArray<AnyClass>> = NSArray::from_slice(&[NSURL::class()]);
    // SAFETY: a constant of AppKit's, as the pasteboard's name above.
    let files_only: &NSString = unsafe { NSPasteboardURLReadingFileURLsOnlyKey };
    let yes = NSNumber::numberWithBool(true);
    let yes: &AnyObject = &yes;
    let options = NSDictionary::from_slices(&[files_only], &[yes]);
    // SAFETY: `readObjectsForClasses:options:` asks for an array of classes that can be read
    // from a pasteboard, and NSURL is one (it conforms to NSPasteboardReading); the options
    // are the one NSURL reads, `NSPasteboardURLReadingFileURLsOnlyKey`, with the NSNumber it
    // expects. The array it returns (or nil) holds objects of those classes, each checked to be
    // an NSURL below before it is used as one.
    let read = unsafe { board.readObjectsForClasses_options(&classes, Some(&options)) };
    let files = read.map(|objects| {
        objects
            .iter()
            .filter_map(|object| object.downcast::<NSURL>().ok())
            .filter_map(|url| url.path())
            .map(|path| PathBuf::from(path.to_string()))
            .collect()
    });
    DragOffer { types, files }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drag_pasteboard_is_read_without_a_drag_in_hand() {
        // Whatever the last drag on this computer left there: only that asking is answered.
        let offer = drag_offer();
        assert!(offer.types.len() < 10_000);
        assert!(offer.files.as_ref().is_none_or(|files| files.len() < 100_000));
        if std::env::var_os(NO_CLIPBOARD).is_some() {
            assert_eq!(offer, DragOffer::default());
        }
    }

    /// Set for the test above when it is run where there is no clipboard.
    const NO_CLIPBOARD: &str = "SOFTPRESENTER_TEST_NO_CLIPBOARD";

    /// An account nobody has signed in to at the screen has no clipboard: the system gives no pasteboard. Made
    /// so here by running the test above where the system's clipboard can't be asked.
    #[test]
    fn where_there_is_no_clipboard_a_drag_offers_nothing() {
        let run = std::process::Command::new("/usr/bin/sandbox-exec")
            .args(["-p", r#"(version 1)(allow default)(deny mach-lookup (global-name "com.apple.pasteboard.1"))"#])
            .arg(std::env::current_exe().expect("this test's program"))
            .args(["--exact", "mac::drag::tests::the_drag_pasteboard_is_read_without_a_drag_in_hand"])
            .env(NO_CLIPBOARD, "1")
            .output()
            .expect("the test run again");
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success(), "{said}{}", String::from_utf8_lossy(&run.stderr));
        assert!(said.contains("1 passed"), "it ran: {said}");
    }
}
