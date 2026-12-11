//! The GPU memory the graphics library holds in blocks, for the log.
//!
//! On Vulkan and DirectX 12 the library places textures and buffers in blocks it takes from the
//! system ahead (`gpu_memory_hints` in `main.rs` says how large). A texture that finds no room in
//! the blocks there are makes the library take another, 64 to 256 MB at once, inside whichever
//! call needed the room and under a lock every thread that draws shares: on a PC whose graphics
//! share the computer's memory that is suspected of holding the screens' thread and the
//! operator's window together for half a second to a second (a video's first picture, 11 Dec
//! 2026). So the blocks are looked at when a video starts or stops and once a minute, quietly,
//! and again after a pass that was held: a block that came or went since is then said, with
//! what is in them, beside the held pass's own line.
//!
//! Measured on that PC (11 Dec 2026, Intel UHD 770 through Vulkan), with the library's large
//! blocks (128 MB, then 256 MB): the first block is nearly full once the painters are made, a
//! video's first picture (8 MB) found no room in it in half the runs, the library took a 256 MB
//! block, and the first hand-over to the GPU's queue after that waited 0.1 to 0.55 s, the
//! operator's window with it. With its small blocks (8 to 64 MB, 4 to 32 MB) ten runs of ten
//! had no such wait, blocks coming and going meanwhile, and the app held 60 MB less: so the
//! small blocks are what the app asks for (`gpu_memory_hints`), and these lines stay, to show
//! on a screen nobody has measured (4K, where one picture is 33 MB and gets a block to itself)
//! whether a block that comes is ever waited for.
//!
//! A Mac's Metal and OpenGL have no such blocks: nothing is said.

use std::time::{Duration, Instant};

use sp_render::wgpu;

/// How many of the largest things in the blocks a line names.
const LARGEST: usize = 6;

/// The blocks at one moment: each one's size in bytes, in the library's order, how many bytes of
/// them are in use, by how many textures and buffers, and the largest of those by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Blocks {
    sizes: Vec<u64>,
    in_use: u64,
    things: usize,
    largest: Vec<(String, u64)>,
}

impl Blocks {
    /// The device's blocks now; `None` where the graphics keep none (Metal, OpenGL).
    fn read(device: &wgpu::Device) -> Option<Blocks> {
        device.generate_allocator_report().as_ref().map(Blocks::of)
    }

    fn of(report: &wgpu::AllocatorReport) -> Blocks {
        let mut largest: Vec<(String, u64)> =
            report.allocations.iter().map(|thing| (thing.name.clone(), thing.size)).collect();
        largest.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        largest.truncate(LARGEST);
        Blocks {
            sizes: report.blocks.iter().map(|block| block.size).collect(),
            in_use: report.total_allocated_bytes,
            things: report.allocations.len(),
            largest,
        }
    }

    /// "3 blocks of 128 + 64 + 256 MB (448 MB), 161.2 MB of it in use by 412 textures and buffers".
    fn words(&self) -> String {
        let sizes: Vec<String> = self.sizes.iter().map(|size| (size >> 20).to_string()).collect();
        let held: u64 = self.sizes.iter().sum();
        match self.sizes.len() {
            0 => "no blocks".to_owned(),
            1 => format!("1 block of {} MB, {}", sizes[0], self.use_words()),
            count => format!("{count} blocks of {} MB ({} MB), {}", sizes.join(" + "), held >> 20, self.use_words()),
        }
    }

    fn use_words(&self) -> String {
        format!("{} of it in use by {} textures and buffers", mb(self.in_use), self.things)
    }

    /// The largest things in the blocks, by the names the app gave them: `"video" 7.9 MB, …`.
    fn largest_words(&self) -> String {
        let named: Vec<String> = self
            .largest
            .iter()
            .map(|(name, size)| format!("\"{}\" {}", if name.is_empty() { "no name" } else { name }, mb(*size)))
            .collect();
        named.join(", ")
    }
}

/// Megabytes to a tenth.
fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// The line for blocks seen for the first time.
fn first_words(now: &Blocks) -> String {
    format!("GPU memory: {}. Largest: {}.", now.words(), now.largest_words())
}

/// The line for blocks that are not the ones seen `ago` before (one came, went or changed size);
/// `None` while they are the same, whatever came and went inside them.
fn change_words(before: &Blocks, ago: Duration, now: &Blocks) -> Option<String> {
    if before.sizes == now.sizes {
        return None;
    }
    let (came, went) = (apart(&now.sizes, &before.sizes), apart(&before.sizes, &now.sizes));
    let sizes = |blocks: &[u64]| -> String {
        let each: Vec<String> = blocks.iter().map(|size| (size >> 20).to_string()).collect();
        format!("{} of {} MB", if blocks.len() == 1 { "a block" } else { "blocks" }, each.join(" + "))
    };
    let what = match (came.is_empty(), went.is_empty()) {
        (false, true) => format!("took more GPU memory from the system ({})", sizes(&came)),
        (true, false) => format!("gave GPU memory back to the system ({})", sizes(&went)),
        (false, false) => format!("changed its blocks of GPU memory ({} came, {} went)", sizes(&came), sizes(&went)),
        // The same blocks in another order.
        (true, true) => return None,
    };
    Some(format!(
        "The graphics library {what} in the last {:.1} s: {} before, now {}. Largest now: {}.",
        ago.as_secs_f64(),
        before.words(),
        now.words(),
        now.largest_words()
    ))
}

/// The sizes in `these` that `those` has no block for, each block of `those` standing for one.
fn apart(these: &[u64], those: &[u64]) -> Vec<u64> {
    let mut left = those.to_vec();
    these
        .iter()
        .copied()
        .filter(|size| match left.iter().position(|other| other == size) {
            Some(at) => {
                left.swap_remove(at);
                false
            }
            None => true,
        })
        .collect()
}

/// The blocks as last looked at, and when.
#[derive(Default)]
pub(super) struct Watch {
    before: Option<(Blocks, Instant)>,
}

impl Watch {
    /// Looks at the blocks. A line for the log when they are seen for the first time, or are
    /// not the blocks last seen; what is seen now is kept to compare the next look with.
    ///
    /// It asks the graphics library for every texture and buffer it holds, under the lock its
    /// own calls take for memory: a fraction of a millisecond, so only at the few moments the
    /// module's page names, never for each picture.
    pub(super) fn look(&mut self, device: &wgpu::Device, now: Instant) -> Option<String> {
        let blocks = Blocks::read(device)?;
        let line = match &self.before {
            None => Some(first_words(&blocks)),
            Some((before, at)) => change_words(before, now.saturating_duration_since(*at), &blocks),
        };
        self.before = Some((blocks, now));
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn report(blocks: &[u64], things: &[(&str, u64)]) -> wgpu::AllocatorReport {
        wgpu::AllocatorReport {
            allocations: things
                .iter()
                .map(|(name, size)| wgpu::wgt::AllocationReport { name: (*name).to_owned(), offset: 0, size: *size })
                .collect(),
            blocks: blocks.iter().map(|size| wgpu::wgt::MemoryBlockReport { size: *size, allocations: 0..0 }).collect(),
            total_allocated_bytes: things.iter().map(|(_, size)| size).sum(),
            total_reserved_bytes: blocks.iter().sum(),
        }
    }

    #[test]
    fn the_blocks_are_said_with_what_is_in_them_largest_first() {
        let things = [("small", MB / 2), ("sp-render video", 8 * MB), ("", 3 * MB), ("atlas", 64 * MB)];
        let blocks = Blocks::of(&report(&[128 * MB, 64 * MB], &things));
        assert_eq!(
            first_words(&blocks),
            "GPU memory: 2 blocks of 128 + 64 MB (192 MB), 75.5 MB of it in use by 4 textures and buffers. \
             Largest: \"atlas\" 64.0 MB, \"sp-render video\" 8.0 MB, \"no name\" 3.0 MB, \"small\" 0.5 MB."
        );
        let one = Blocks::of(&report(&[128 * MB], &[("a", MB)]));
        assert_eq!(one.words(), "1 block of 128 MB, 1.0 MB of it in use by 1 textures and buffers");
        assert_eq!(Blocks::of(&report(&[], &[])).words(), "no blocks");
    }

    #[test]
    fn only_the_largest_few_are_named() {
        let things: Vec<(String, u64)> = (1..=10).map(|n| (format!("t{n}"), n * MB)).collect();
        let things: Vec<(&str, u64)> = things.iter().map(|(name, size)| (name.as_str(), *size)).collect();
        let blocks = Blocks::of(&report(&[128 * MB], &things));
        assert_eq!(blocks.largest.len(), LARGEST);
        assert_eq!(blocks.largest.first(), Some(&("t10".to_owned(), 10 * MB)));
        assert_eq!(blocks.things, 10);
    }

    #[test]
    fn a_new_block_is_said_and_a_change_inside_the_blocks_is_not() {
        let before = Blocks::of(&report(&[128 * MB, 64 * MB], &[("a", 120 * MB)]));
        // More in use, in the same blocks: nothing to say.
        let fuller = Blocks::of(&report(&[128 * MB, 64 * MB], &[("a", 120 * MB), ("b", 6 * MB)]));
        assert_eq!(change_words(&before, Duration::from_secs(2), &fuller), None);
        // A block more: said, with both states and how long ago the first was seen.
        let more =
            Blocks::of(&report(&[128 * MB, 64 * MB, 256 * MB], &[("a", 120 * MB), ("b", 6 * MB), ("video", 8 * MB)]));
        assert_eq!(
            change_words(&before, Duration::from_millis(1800), &more).as_deref(),
            Some(
                "The graphics library took more GPU memory from the system (a block of 256 MB) in the last 1.8 s: 2 blocks of 128 + 64 \
                 MB (192 MB), 120.0 MB of it in use by 1 textures and buffers before, now 3 blocks of 128 + 64 + 256 \
                 MB (448 MB), 134.0 MB of it in use by 3 textures and buffers. Largest now: \"a\" 120.0 MB, \
                 \"video\" 8.0 MB, \"b\" 6.0 MB."
            )
        );
        // And one given back.
        let said = change_words(&more, Duration::from_secs(60), &before).unwrap_or_default();
        assert!(
            said.starts_with(
                "The graphics library gave GPU memory back to the system (a block of 256 MB) in the last 60.0 s"
            ),
            "{said}"
        );
        // Another block of the same count (one went as one came).
        let other = Blocks::of(&report(&[128 * MB, 128 * MB], &[("a", 120 * MB)]));
        let said = change_words(&before, Duration::from_secs(1), &other).unwrap_or_default();
        assert!(
            said.starts_with(
                "The graphics library changed its blocks of GPU memory (a block of 128 MB came, a block of 64 MB \
                 went) in the last 1.0 s"
            ),
            "{said}"
        );
        // As on the PC: of two 4 MB blocks one went and an 8 MB one came.
        let small = |sizes: &[u64]| Blocks::of(&report(sizes, &[("a", MB)]));
        let (was, is) = (small(&[8 * MB, 64 * MB, 4 * MB, 4 * MB]), small(&[8 * MB, 64 * MB, 8 * MB, 4 * MB]));
        let said = change_words(&was, Duration::from_secs(55), &is).unwrap_or_default();
        assert!(said.contains("(a block of 8 MB came, a block of 4 MB went) in the last 55.0 s"), "{said}");
        // The same blocks in another order: nothing to say.
        assert_eq!(change_words(&was, Duration::from_secs(1), &small(&[4 * MB, 8 * MB, 4 * MB, 64 * MB])), None);
    }
}
