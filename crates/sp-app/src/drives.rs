//! Whether a file goes away with its drive: a stick, an outside disk or a card that is taken out, or a
//! share on the network that isn't there tomorrow. What is added to the media bin from one is copied into
//! the library (`library_copies`); a file on a disk built into the computer stays where it is.
//!
//! Asked on a thread of the work's own (a share that has gone can take a minute to answer), and only for a
//! file on another disk than the library's: then the system says what that disk is. Where it doesn't say,
//! the file counts as one that goes: a copy too many costs some room, one too few a service's video.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sp_model::Uuid;

/// Those of `files` that go away with their drive. Each folder is asked about once.
pub(crate) fn that_go(files: Vec<(Uuid, PathBuf)>) -> Vec<(Uuid, PathBuf)> {
    let mut folders: HashMap<PathBuf, bool> = HashMap::new();
    files
        .into_iter()
        .filter(|(_, file)| {
            let Some(folder) = file.parent() else { return false };
            match folders.get(folder) {
                Some(goes) => *goes,
                None => {
                    let goes = goes_with_its_drive(folder);
                    folders.insert(folder.to_owned(), goes);
                    goes
                }
            }
        })
        .collect()
}

/// Whether what is in `folder` goes away with its drive.
fn goes_with_its_drive(folder: &Path) -> bool {
    crate::bringing::window_reads("a file's drive looked at");
    // Testing aid: SOFTPRESENTER_OTHER_DRIVE=<folder> makes what is in that folder count as on a stick.
    // (By their real names: `sp` sends a file by its own.)
    if let Some(drive) = crate::testing_aids::var_os("SOFTPRESENTER_OTHER_DRIVE") {
        let real = |path: &Path| std::fs::canonicalize(path).ok();
        if real(folder).is_some_and(|folder| real(Path::new(&drive)).is_some_and(|drive| folder.starts_with(drive))) {
            return true;
        }
    }
    crate::pack::on_another_disk(folder) && !built_in(folder)
}

/// Whether the disk holding `folder` is built into the computer, as the system says.
#[cfg(target_os = "macos")]
fn built_in(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let disk = |path: &Path| std::fs::metadata(path).ok().map(|meta| meta.dev());
    let here = disk(folder);
    // The disk's own folder: the highest one still on it.
    let Some(top) = folder.ancestors().take_while(|above| disk(above) == here).last() else { return false };
    let asked = std::process::Command::new("/usr/sbin/diskutil")
        .args(["info", "-plist"])
        .arg(top)
        .stdin(std::process::Stdio::null())
        .output();
    // (A share is no disk it knows: it fails.)
    asked.is_ok_and(|said| said.status.success() && built_in_by_diskutil(&String::from_utf8_lossy(&said.stdout)))
}

#[cfg(target_os = "linux")]
fn built_in(folder: &Path) -> bool {
    let (Ok(mounts), Ok(folder)) = (std::fs::read_to_string("/proc/self/mountinfo"), folder.canonicalize()) else {
        return false;
    };
    let Some(mount) = mount_of(&mounts, &folder) else { return false };
    let device = std::fs::canonicalize(Path::new("/sys/dev/block").join(&mount.device)).ok();
    // A partition's `removable` is its disk's, one folder up.
    let removable = device.as_deref().is_some_and(|device| {
        [Some(device), device.parent()]
            .into_iter()
            .flatten()
            .any(|at| std::fs::read_to_string(at.join("removable")).is_ok_and(|said| said.trim() == "1"))
    });
    mount.built_in(device.as_deref(), removable)
}

#[cfg(windows)]
fn built_in(folder: &Path) -> bool {
    use std::path::{Component, Prefix};
    // A drive letter that stands for a share is the share's own name once it is looked up.
    let Ok(folder) = folder.canonicalize() else { return false };
    let Some(Component::Prefix(prefix)) = folder.components().next() else { return false };
    let (Prefix::VerbatimDisk(letter) | Prefix::Disk(letter)) = prefix.kind() else { return false };
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
        [Console]::Out.Write((Get-Partition -DriveLetter $env:SP_DRIVE | Get-Disk).BusType)";
    let Ok(mut command) = sp_video::powershell(SCRIPT) else { return false };
    command.env("SP_DRIVE", char::from(letter).to_string());
    command.output().is_ok_and(|said| said.status.success() && built_in_bus(&String::from_utf8_lossy(&said.stdout)))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn built_in(_folder: &Path) -> bool {
    false
}

/// What `diskutil info -plist` says of a disk: inside the computer, and nothing that is taken out of it
/// (a card in the computer's own reader is inside it too).
#[cfg(any(target_os = "macos", test))]
fn built_in_by_diskutil(said: &str) -> bool {
    let is = |key: &str| {
        let after = said.split_once(&format!("<key>{key}</key>")).map(|(_, after)| after.trim_start());
        after.map(|after| after.starts_with("<true/>"))
    };
    is("Internal") == Some(true) && is("RemovableMedia") != Some(true)
}

/// How Windows names what connects a disk built into the computer. (A stick says USB, a card SD or MMC, a
/// disc ATAPI, an image File Backed Virtual.)
#[cfg(any(windows, test))]
fn built_in_bus(said: &str) -> bool {
    matches!(said.trim(), "NVMe" | "SATA" | "ATA" | "RAID" | "SAS" | "SCSI" | "Spaces" | "Storage Spaces")
}

/// One file system as `/proc/self/mountinfo` lists it.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, PartialEq, Eq)]
struct Mount {
    /// The folder it is at.
    at: PathBuf,
    /// Its device's numbers: `8:1`.
    device: String,
    /// What kind it is: `ext4`, `cifs`, `fuse.sshfs`.
    kind: String,
}

/// The file system `path` is on: of those over it, the one deepest down (and of several at one folder, the
/// last, which hides the others).
#[cfg(any(target_os = "linux", test))]
fn mount_of(mounts: &str, path: &Path) -> Option<Mount> {
    let one = |line: &str| {
        let (first, rest) = line.split_once(" - ")?;
        let mut first = first.split(' ');
        let device = first.nth(2)?.to_owned();
        let at = first.nth(1)?;
        // A space, a tab, a line's end and a backslash in a name are written as their numbers.
        let at = at.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\");
        Some(Mount { at: PathBuf::from(at), device, kind: rest.split(' ').next()?.to_owned() })
    };
    mounts
        .lines()
        .filter_map(one)
        .filter(|mount| path.starts_with(&mount.at))
        .max_by_key(|mount| mount.at.components().count())
}

#[cfg(any(target_os = "linux", test))]
impl Mount {
    /// Whether it is on a disk built into the computer: no share, nothing connected by USB (`device`, the
    /// device's folder under `/sys`, names what it hangs on) or that the system calls `removable`, and not
    /// where a desktop puts what is plugged in.
    fn built_in(&self, device: Option<&Path>, removable: bool) -> bool {
        let shares = ["nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "afs", "ceph", "ncpfs", "davfs", "virtiofs"];
        // (NTFS and exFAT disks are read through FUSE on some systems: `fuseblk`, which is a disk.)
        let share = shares.contains(&self.kind.as_str()) || self.kind == "fuse" || self.kind.starts_with("fuse.");
        let usb = device.is_some_and(|device| {
            device.components().any(|part| part.as_os_str().to_string_lossy().starts_with("usb"))
        });
        let plugged_in = ["/media", "/run/media"].iter().any(|place| self.at.starts_with(place));
        !(share || usb || removable || plugged_in)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_disk_is_built_in_when_it_is_inside_and_nothing_is_taken_out() {
        let said = |inside: &str, taken_out: &str| {
            format!(
                "<dict>\n\t<key>Ejectable</key>\n\t<false/>\n\t<key>Internal</key>\n\t<{inside}/>\n\
                 \t<key>RemovableMedia</key>\n\t<{taken_out}/>\n</dict>"
            )
        };
        assert!(built_in_by_diskutil(&said("true", "false")));
        assert!(!built_in_by_diskutil(&said("false", "false")), "an outside disk");
        assert!(!built_in_by_diskutil(&said("true", "true")), "a card in the Mac's reader");
        assert!(!built_in_by_diskutil("Could not find disk"));
    }

    #[test]
    fn a_windows_disk_is_built_in_by_what_connects_it() {
        assert!(built_in_bus("NVMe\r\n") && built_in_bus("SATA"));
        for goes in ["USB", "SD", "MMC", "1394", "File Backed Virtual", "iSCSI", ""] {
            assert!(!built_in_bus(goes), "{goes}");
        }
    }

    #[test]
    fn a_linux_mount_is_found_by_its_folder_and_told_from_a_stick_and_a_share() {
        let mounts = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
40 22 0:33 /@home /home rw,relatime shared:9 - btrfs /dev/nvme0n1p3 rw,subvol=/@home
51 22 8:17 / /run/media/anna/Easter\\040Loops rw,nosuid shared:20 - vfat /dev/sdb1 rw
52 22 0:60 / /mnt/church rw - cifs //nas/media rw
53 22 8:33 / /mnt/disk rw - ext4 /dev/sdc1 rw
54 22 0:61 / /home/anna/cloud rw - fuse.sshfs anna@host: rw
";
        let of = |path: &str| mount_of(mounts, Path::new(path)).expect(path);
        let nvme = Path::new("/sys/devices/pci0000:00/0000:01:00.0/nvme/nvme0/nvme0n1/nvme0n1p2");
        let usb = Path::new("/sys/devices/pci0000:00/0000:00:14.0/usb2/2-1/host6/block/sdc/sdc1");
        assert_eq!(of("/srv/a.mp4").device, "259:2");
        assert!(of("/srv/a.mp4").built_in(Some(nvme), false));
        assert!(of("/home/anna/a.mp4").built_in(None, false), "a part of the same disk, with no device of its own");
        let stick = of("/run/media/anna/Easter Loops/Sky.mp4");
        assert_eq!((stick.at.as_path(), stick.kind.as_str()), (Path::new("/run/media/anna/Easter Loops"), "vfat"));
        assert!(!stick.built_in(None, false), "where a desktop puts a stick");
        assert!(!of("/mnt/church/a.mp4").built_in(None, false), "a share");
        assert!(!of("/home/anna/cloud/a.mp4").built_in(None, false), "a share, deeper down than /home");
        assert!(!of("/mnt/disk/a.mp4").built_in(Some(usb), false), "a disk on USB");
        assert!(!of("/mnt/disk/a.mp4").built_in(None, true), "a disk that is taken out");
        assert!(of("/mnt/disk/a.mp4").built_in(None, false));
    }
}
