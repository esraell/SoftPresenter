//! Which of the graphics chip's video decoders FFmpeg is asked for on Linux: the decoder of the
//! graphics the app draws with (NVIDIA's through CUDA, `cuda`; Intel's and AMD's through
//! VA-API, `vaapi`, opened on that chip's own render node), for the kinds of video it decodes
//! for less than the processor does ([`pays`]); none for graphics drawn in software or made by
//! anyone else. The Mac and Windows ask for their system's decoder for every video, as before
//! (`HARDWARE` in `ffmpeg.rs`).
//!
//! The app says which graphics draw once its device is made ([`set_drawing_gpu`]); until then, and
//! in anything that never says (the tests, the examples), videos are decoded on the processor.
//!
//! Testing aid: SOFTPRESENTER_VIDEO_HWACCEL=off has every video decoded on the processor, in
//! any copy (one of two ways that both work). In a test copy only (`SOFTPRESENTER_DATA` set),
//! `cuda` or `vaapi`, with a device after a colon (`cuda:0`, `vaapi:/dev/dri/renderD128`), asks
//! for that decoder for every video and still, whatever draws: to measure it against the
//! processor, or, with a device that isn't there, to see a decoder that can't be set up fall
//! back.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::Codec;

/// The graphics the app draws with, as the graphics library says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrawingGpu {
    /// Its name, for the log.
    pub name: String,
    /// The PCI vendor's number: [`NVIDIA`], [`INTEL`], [`AMD`] and others.
    pub vendor: u32,
    /// The maker's number for the chip.
    pub device: u32,
    /// Where it sits on the PCI bus (`0000:01:00.0`), when the graphics library says.
    pub pci_bus_id: String,
    /// Drawn in software, on the processor (llvmpipe): no chip, and no chip's decoder.
    pub software: bool,
}

pub const NVIDIA: u32 = 0x10de;
pub const INTEL: u32 = 0x8086;
pub const AMD: u32 = 0x1002;

/// The decoders chosen here. A decoder of theirs whose device isn't there on this computer (no
/// driver, no render node, no right to open it) isn't asked for again while the app runs, as no
/// later video changes that; one whose device couldn't be made this time (NVIDIA's memory full)
/// is asked for again by the next video (see `DEVICE_FAILED` in `ffmpeg.rs`).
pub const DECODERS: [&str; 2] = ["cuda", "vaapi"];

/// The decoder asked for, and the device FFmpeg opens it on (`-hwaccel_device`); with none, its
/// own choice (CUDA's first device).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub decoder: &'static str,
    pub device: Option<String>,
    /// Asked for by the testing switch, for every video.
    pub forced: bool,
}

/// What SOFTPRESENTER_VIDEO_HWACCEL asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Switch {
    /// Not set: the drawing graphics' own decoder, where it pays.
    Graphics,
    /// `off`: the processor for every video.
    Off,
    /// A decoder for every video (a test copy only).
    Force { decoder: &'static str, device: Option<String> },
}

/// What the switch's `value` asks, in a copy that is a test copy or not. A name it doesn't know
/// is left alone, as is a decoder named in a copy that isn't a test copy.
fn switch_of(value: Option<&str>, test_copy: bool) -> Switch {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else { return Switch::Graphics };
    if value.eq_ignore_ascii_case("off") {
        return Switch::Off;
    }
    if !test_copy {
        return Switch::Graphics;
    }
    let (name, device) = match value.split_once(':') {
        Some((name, device)) => (name.trim(), Some(device.trim().to_owned()).filter(|device| !device.is_empty())),
        None => (value, None),
    };
    match DECODERS.iter().copied().find(|decoder| decoder.eq_ignore_ascii_case(name)) {
        Some(decoder) => Switch::Force { decoder, device },
        None => Switch::Graphics,
    }
}

/// The switch as this copy was started with it, read once.
fn switch() -> &'static Switch {
    static SWITCH: OnceLock<Switch> = OnceLock::new();
    SWITCH.get_or_init(|| {
        let test_copy = std::env::var_os("SOFTPRESENTER_DATA").is_some_and(|data| !data.is_empty());
        switch_of(std::env::var("SOFTPRESENTER_VIDEO_HWACCEL").ok().as_deref(), test_copy)
    })
}

/// A DRM render node, as `/sys/class/drm` says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Node {
    /// `/dev/dri/renderD128`.
    path: PathBuf,
    /// Its chip's place on the PCI bus (`0000:01:00.0`).
    bus_id: String,
    vendor: u32,
    device: u32,
    /// The kernel's driver for its chip (`nvidia`, `nouveau`, `i915`, `xe`, `amdgpu`), or empty.
    driver: String,
}

/// The render nodes listed in `drm` (`/sys/class/drm`), in name order.
fn render_nodes(drm: &Path) -> Vec<Node> {
    let Ok(entries) = std::fs::read_dir(drm) else { return Vec::new() };
    let mut nodes: Vec<Node> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("renderD") {
                return None;
            }
            let chip = entry.path().join("device");
            let last = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned());
            let number = |file: &str| {
                let text = std::fs::read_to_string(chip.join(file)).ok()?;
                u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
            };
            Some(Node {
                path: Path::new("/dev/dri").join(&name),
                bus_id: std::fs::canonicalize(&chip).ok().as_deref().and_then(last).unwrap_or_default(),
                vendor: number("vendor").unwrap_or(0),
                device: number("device").unwrap_or(0),
                driver: std::fs::read_link(chip.join("driver")).ok().as_deref().and_then(last).unwrap_or_default(),
            })
        })
        .collect();
    nodes.sort_by(|a, b| a.path.cmp(&b.path));
    nodes
}

/// The render node of the graphics `gpu`: the one at its place on the bus, or else the first of
/// its maker and chip, or else the first of its maker (OpenGL names no chip).
fn node_of<'a>(gpu: &DrawingGpu, nodes: &'a [Node]) -> Option<&'a Node> {
    let bus = gpu.pci_bus_id.trim();
    nodes
        .iter()
        .find(|node| !bus.is_empty() && node.bus_id.eq_ignore_ascii_case(bus))
        .or_else(|| nodes.iter().find(|node| node.vendor == gpu.vendor && node.device == gpu.device))
        .or_else(|| nodes.iter().find(|node| node.vendor == gpu.vendor))
}

/// The decoder of the graphics `gpu` (with `nodes`, this computer's render nodes), as the
/// switch has it.
fn chosen(gpu: &DrawingGpu, switch: &Switch, nodes: &[Node]) -> Option<Chosen> {
    let node = node_of(gpu, nodes);
    match switch {
        Switch::Off => None,
        Switch::Force { decoder, device } => {
            let on_node = || node.filter(|_| *decoder == "vaapi").map(|node| node.path.display().to_string());
            Some(Chosen { decoder, device: device.clone().or_else(on_node), forced: true })
        }
        Switch::Graphics if gpu.software => None,
        // NVIDIA's own driver; the open one (nouveau) has no CUDA.
        Switch::Graphics if gpu.vendor == NVIDIA => node
            .is_none_or(|node| node.driver.is_empty() || node.driver == "nvidia")
            .then_some(Chosen { decoder: "cuda", device: None, forced: false }),
        Switch::Graphics if gpu.vendor == INTEL || gpu.vendor == AMD => {
            node.map(|node| Chosen { decoder: "vaapi", device: Some(node.path.display().to_string()), forced: false })
        }
        Switch::Graphics => None,
    }
}

/// What was chosen once the app said which graphics draw (see [`set_drawing_gpu`]).
static CHOSEN: OnceLock<Option<Chosen>> = OnceLock::new();

/// Tells the choice which graphics draw. The first one told stays. Returns the log's line on
/// Linux: which decoder FFmpeg is asked for, and for which videos.
pub fn set_drawing_gpu(gpu: &DrawingGpu) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let nodes = render_nodes(Path::new("/sys/class/drm"));
    let picked = chosen(gpu, switch(), &nodes);
    let words = words(gpu, switch(), picked.as_ref(), !nodes.is_empty());
    CHOSEN.set(picked).ok().map(|()| words)
}

/// What is chosen now: what [`set_drawing_gpu`] chose, or, before the app has said which graphics
/// draw, what the switch forces (a test copy's), or nothing.
fn current() -> Option<&'static Chosen> {
    static FORCED: OnceLock<Option<Chosen>> = OnceLock::new();
    match CHOSEN.get() {
        Some(chosen) => chosen.as_ref(),
        None => {
            FORCED.get_or_init(|| chosen(&DrawingGpu::default(), switch(), &[]).filter(|chosen| chosen.forced)).as_ref()
        }
    }
}

/// Whether decoding a video of this codec and size (see `DecoderKind`: 0 up to 1080p, 1 up to
/// 4K, 2 larger) on the chip through `decoder` pays, against FFmpeg's own decoder on the
/// processor; for a still (`still`), or for playing.
///
/// - **AV1 always,** where the decoder takes it. The processor plays it too (dav1d, in our
///   FFmpeg), for more work than other codecs; an FFmpeg without dav1d can't play it at all.
///   Its stills too.
/// - **Stills never** otherwise: one picture doesn't pay for setting the chip's decoder up.
/// - **Up to 1080p, the processor:** on r1 (a 16-core Ryzen, RTX 2080 Ti) the processor plays
///   1080p for about a third of a core, and NVDEC saves part of that but holds more memory and
///   sets itself up at every start of FFmpeg (step1.2.md has the measurements).
/// - **Larger, the chip,** for each codec FFmpeg has its decoder for.
pub fn pays(decoder: &str, codec: Codec, size: u8, still: bool) -> bool {
    if !DECODERS.contains(&decoder) {
        return false;
    }
    match codec.on_chip(decoder) {
        Some(true) if codec == Codec::Av1 => true,
        Some(true) => !still && size >= 1,
        _ => false,
    }
}

/// The decoder FFmpeg is asked for on Linux for a video of this codec and size, playing or for a
/// still: the drawing graphics' own where it pays (see [`pays`]); the forced one for every video
/// in a test copy.
pub fn for_video(codec: Codec, size: u8, still: bool) -> Option<&'static str> {
    let chosen = current()?;
    (chosen.forced || pays(chosen.decoder, codec, size, still)).then_some(chosen.decoder)
}

/// The device FFmpeg opens `decoder` on (`-hwaccel_device`), where one was chosen.
pub fn device_for(decoder: &str) -> Option<&'static str> {
    current().filter(|chosen| chosen.decoder == decoder).and_then(|chosen| chosen.device.as_deref())
}

/// The log's line for the choice: what draws, and which videos are decoded where.
fn words(gpu: &DrawingGpu, switch: &Switch, chosen: Option<&Chosen>, any_node: bool) -> String {
    let name = if gpu.name.is_empty() { "the graphics" } else { gpu.name.as_str() };
    match (switch, chosen) {
        (Switch::Off, _) => "SOFTPRESENTER_VIDEO_HWACCEL=off: FFmpeg decodes every video on the processor".to_owned(),
        (Switch::Force { .. }, Some(chosen)) => format!(
            "SOFTPRESENTER_VIDEO_HWACCEL (a test copy): FFmpeg is asked for {}{} for every video",
            chosen.decoder,
            chosen.device.as_deref().map(|device| format!(" on {device}")).unwrap_or_default()
        ),
        (_, Some(chosen)) => format!(
            "{name} draws: FFmpeg is asked for its decoder ({}{}) for videos larger than 1080p, and for AV1; \
             1080p and smaller, and stills, are decoded on the processor",
            chosen.decoder,
            chosen.device.as_deref().map(|device| format!(" on {device}")).unwrap_or_default()
        ),
        _ if gpu.software => format!("{name} draws in software: FFmpeg decodes every video on the processor"),
        _ if gpu.vendor == INTEL || gpu.vendor == AMD => format!(
            "{name} draws, but {}: FFmpeg decodes every video on the processor",
            if any_node { "none of /sys/class/drm's render nodes is its own" } else { "no render node is listed" }
        ),
        _ if gpu.vendor == NVIDIA => {
            format!("{name} draws with a driver that isn't NVIDIA's own: FFmpeg decodes every video on the processor")
        }
        _ => format!("{name} draws, and FFmpeg has no decoder of its maker's: every video is decoded on the processor"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(vendor: u32, device: u32, bus: &str) -> DrawingGpu {
        DrawingGpu { name: "Card".to_owned(), vendor, device, pci_bus_id: bus.to_owned(), software: false }
    }

    fn node(name: &str, bus: &str, vendor: u32, device: u32, driver: &str) -> Node {
        Node {
            // Written whole, so the test reads the same on Windows, where `join` puts a `\` in.
            path: PathBuf::from(format!("/dev/dri/{name}")),
            bus_id: bus.to_owned(),
            vendor,
            device,
            driver: driver.to_owned(),
        }
    }

    /// The switch: `off` anywhere; a decoder, with or without its device, only in a test copy;
    /// anything else is left alone.
    #[test]
    fn the_switch_turns_the_chip_off_anywhere_and_forces_a_decoder_only_in_a_test_copy() {
        assert_eq!(switch_of(None, true), Switch::Graphics);
        assert_eq!(switch_of(Some("  "), true), Switch::Graphics);
        assert_eq!(switch_of(Some("OFF"), false), Switch::Off, "off works in any copy");
        assert_eq!(switch_of(Some("cuda"), false), Switch::Graphics, "a decoder only in a test copy");
        assert_eq!(switch_of(Some("Cuda"), true), Switch::Force { decoder: "cuda", device: None });
        assert_eq!(switch_of(Some("cuda:9"), true), Switch::Force { decoder: "cuda", device: Some("9".to_owned()) });
        assert_eq!(
            switch_of(Some("vaapi: /dev/dri/renderD999 "), true),
            Switch::Force { decoder: "vaapi", device: Some("/dev/dri/renderD999".to_owned()) }
        );
        assert_eq!(switch_of(Some("vaapi:"), true), Switch::Force { decoder: "vaapi", device: None });
        assert_eq!(switch_of(Some("vdpau"), true), Switch::Graphics, "a decoder not chosen here");
    }

    /// NVIDIA's chip gets CUDA; Intel's and AMD's VA-API on their own render node, found by the
    /// place on the bus first; software and other makers get nothing.
    #[test]
    fn the_drawing_graphics_choose_the_decoder_and_its_render_node() {
        let nodes = [
            node("renderD128", "0000:00:02.0", INTEL, 0x46a6, "i915"),
            node("renderD129", "0000:01:00.0", NVIDIA, 0x1e07, "nvidia"),
            node("renderD130", "0000:03:00.0", AMD, 0x73bf, "amdgpu"),
            node("renderD131", "0000:04:00.0", AMD, 0x73bf, "amdgpu"),
        ];
        let graphics = Switch::Graphics;
        let cuda = Chosen { decoder: "cuda", device: None, forced: false };
        let vaapi = |name: &str| Chosen { decoder: "vaapi", device: Some(format!("/dev/dri/{name}")), forced: false };
        assert_eq!(chosen(&gpu(NVIDIA, 0x1e07, "0000:01:00.0"), &graphics, &nodes), Some(cuda.clone()));
        assert_eq!(chosen(&gpu(NVIDIA, 0x1e07, ""), &graphics, &[]), Some(cuda), "no node needed for CUDA");
        assert_eq!(chosen(&gpu(INTEL, 0x46a6, "0000:00:02.0"), &graphics, &nodes), Some(vaapi("renderD128")));
        // Two of the same chip: the bus says which; without it, the first.
        assert_eq!(chosen(&gpu(AMD, 0x73bf, "0000:04:00.0"), &graphics, &nodes), Some(vaapi("renderD131")));
        assert_eq!(chosen(&gpu(AMD, 0x73bf, ""), &graphics, &nodes), Some(vaapi("renderD130")));
        // OpenGL names the maker only.
        assert_eq!(chosen(&gpu(AMD, 0, ""), &graphics, &nodes), Some(vaapi("renderD130")));
        assert_eq!(chosen(&gpu(INTEL, 0x46a6, ""), &graphics, &[]), None, "VA-API needs its render node");
        let mut software = gpu(0x10005, 0, "");
        software.software = true;
        assert_eq!(chosen(&software, &graphics, &nodes), None);
        assert_eq!(chosen(&gpu(0x14e4, 0, ""), &graphics, &nodes), None, "another maker's chip");
        // NVIDIA's chip on the open driver has no CUDA.
        let nouveau = [node("renderD128", "0000:01:00.0", NVIDIA, 0x1e07, "nouveau")];
        assert_eq!(chosen(&gpu(NVIDIA, 0x1e07, "0000:01:00.0"), &graphics, &nouveau), None);
        // Off, and forced: forced on any graphics, VA-API on the drawing chip's node unless named.
        assert_eq!(chosen(&gpu(NVIDIA, 0x1e07, ""), &Switch::Off, &nodes), None);
        let force = |decoder, device: Option<&str>| Switch::Force { decoder, device: device.map(str::to_owned) };
        assert_eq!(
            chosen(&software, &force("cuda", Some("9")), &nodes),
            Some(Chosen { decoder: "cuda", device: Some("9".to_owned()), forced: true })
        );
        assert_eq!(
            chosen(&gpu(INTEL, 0x46a6, "0000:00:02.0"), &force("vaapi", None), &nodes),
            Some(Chosen { decoder: "vaapi", device: Some("/dev/dri/renderD128".to_owned()), forced: true })
        );
        assert_eq!(
            chosen(&gpu(NVIDIA, 0x1e07, ""), &force("cuda", None), &nodes),
            Some(Chosen { decoder: "cuda", device: None, forced: true })
        );
    }

    /// The chip pays for videos larger than 1080p and for AV1 (the most work for the
    /// processor), for the codecs FFmpeg has its decoder for; never for another codec's still.
    #[test]
    fn the_chip_is_asked_for_large_videos_and_av1_only() {
        for decoder in DECODERS {
            assert!(!pays(decoder, Codec::H264, 0, false), "{decoder}: 1080p on the processor");
            assert!(pays(decoder, Codec::H264, 1, false), "{decoder}: 4K on the chip");
            assert!(pays(decoder, Codec::Hevc, 2, false), "{decoder}: larger than 4K on the chip");
            assert!(!pays(decoder, Codec::Hevc, 1, true), "{decoder}: never for a still");
            assert!(pays(decoder, Codec::Av1, 0, false) && pays(decoder, Codec::Av1, 0, true), "{decoder}: AV1");
            assert!(!pays(decoder, Codec::ProRes, 1, false), "{decoder}: no decoder for ProRes");
            assert!(!pays(decoder, Codec::Other, 1, false), "{decoder}: nor anything unnamed");
        }
        assert!(pays("cuda", Codec::Mpeg1, 1, false) && !pays("vaapi", Codec::Mpeg1, 1, false));
        assert!(pays("vaapi", Codec::H263, 1, false) && !pays("cuda", Codec::H263, 1, false));
        assert!(!pays("videotoolbox", Codec::H264, 1, false), "not a decoder chosen here");
    }

    /// The render nodes are read from a folder laid out as `/sys/class/drm` is: each node's
    /// `device` a link to its chip's folder, named by its place on the bus.
    #[cfg(unix)]
    #[test]
    fn render_nodes_are_read_as_sysfs_lists_them() {
        use std::os::unix::fs::symlink;
        let root = crate::test_folder::folder().join(format!("sp-drm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (drm, bus) = (root.join("class/drm"), root.join("devices"));
        for (name, place, vendor, device, driver) in [
            ("renderD129", "0000:0a:00.0", "0x10de\n", "0x1e07\n", "nvidia"),
            ("renderD128", "0000:00:02.0", "0x8086", "0x46a6", ""),
        ] {
            let chip = bus.join(place);
            std::fs::create_dir_all(&chip).unwrap();
            std::fs::write(chip.join("vendor"), vendor).unwrap();
            std::fs::write(chip.join("device"), device).unwrap();
            if !driver.is_empty() {
                std::fs::create_dir_all(bus.join(driver)).unwrap();
                symlink(bus.join(driver), chip.join("driver")).unwrap();
            }
            std::fs::create_dir_all(drm.join(name)).unwrap();
            symlink(&chip, drm.join(name).join("device")).unwrap();
        }
        std::fs::create_dir_all(drm.join("card0")).unwrap();
        let nodes = render_nodes(&drm);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(
            nodes,
            vec![
                node("renderD128", "0000:00:02.0", INTEL, 0x46a6, ""),
                node("renderD129", "0000:0a:00.0", NVIDIA, 0x1e07, "nvidia"),
            ]
        );
        assert_eq!(render_nodes(&root.join("none")), Vec::new(), "no folder, no nodes");
    }

    /// This computer's own render nodes, as read: run by hand on a Linux machine with graphics.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "reads this computer's /sys/class/drm; run by hand"]
    fn this_computers_render_nodes() {
        println!("{:#?}", render_nodes(Path::new("/sys/class/drm")));
    }

    /// The log's line says what draws, the decoder and its device, and for which videos.
    #[test]
    fn the_log_says_what_draws_and_which_videos_the_chip_decodes() {
        let card = gpu(NVIDIA, 0x1e07, "");
        let cuda = Chosen { decoder: "cuda", device: None, forced: false };
        assert_eq!(
            words(&card, &Switch::Graphics, Some(&cuda), true),
            "Card draws: FFmpeg is asked for its decoder (cuda) for videos larger than 1080p, and for AV1; 1080p and \
             smaller, and stills, are decoded on the processor"
        );
        let vaapi = Chosen { decoder: "vaapi", device: Some("/dev/dri/renderD128".to_owned()), forced: true };
        let forced = Switch::Force { decoder: "vaapi", device: None };
        assert!(words(&card, &forced, Some(&vaapi), true).ends_with("vaapi on /dev/dri/renderD128 for every video"));
        assert!(words(&card, &Switch::Off, None, true).contains("=off"));
        assert!(words(&gpu(INTEL, 1, ""), &Switch::Graphics, None, false).contains("no render node is listed"));
        assert!(words(&gpu(AMD, 1, ""), &Switch::Graphics, None, true).contains("none of /sys/class/drm"));
        let software = DrawingGpu { software: true, ..gpu(0x10005, 0, "") };
        assert!(words(&software, &Switch::Graphics, None, true).contains("draws in software"));
        assert!(words(&card, &Switch::Graphics, None, true).contains("isn't NVIDIA's own"));
    }
}
