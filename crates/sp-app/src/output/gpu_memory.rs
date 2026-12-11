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
//! Measured on that PC (11 Dec 2026, Intel UHD 770 through Vulkan): the screens' first block of
//! 128 MB is nearly full once the painters are made, a video's first picture (8 MB) found no
//! room in it in half the runs, and the first hand-over to the GPU's queue after the library
//! took the next block then waited 0.1 to 0.55 s, the operator's window with it. Making the
//! texture itself took a millisecond: the wait is the system's, when memory it has only
//! promised is first used. So the next block is taken as the screens' thread starts, where a
//! wait shows nowhere, used once, and kept by one small texture left in it
//! ([`take_spare_block`]): what a service needs later (a video, a fade's two pictures, an NDI
//! screen's) then finds room that is already there.
//!
//! A Mac's Metal has no such blocks: every texture is the system's own piece of memory, there
//! is nothing to take ahead, and nothing is said or done.

use std::sync::Mutex;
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
    let what = match now.sizes.len().cmp(&before.sizes.len()) {
        std::cmp::Ordering::Greater => "took more GPU memory from the system",
        std::cmp::Ordering::Less => "gave GPU memory back to the system",
        std::cmp::Ordering::Equal => "changed its blocks of GPU memory",
    };
    Some(format!(
        "The graphics library {what} in the last {:.1} s: {} before, now {}. Largest now: {}.",
        ago.as_secs_f64(),
        before.words(),
        now.words(),
        now.largest_words()
    ))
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

/// The side of a spare texture, in pixels: 512 x 512 at four bytes a pixel is 1 MB.
const SPARE_SIDE: u32 = 512;
/// At most this many spare textures are made looking for the end of the blocks there are: more
/// than fill a block of the size the app asks for (128 MB, `gpu_memory_hints` in `main.rs`).
const SPARES_AT_MOST: usize = 140;

/// The texture that keeps the spare block, for as long as the app runs.
static SPARE: Mutex<Option<wgpu::Texture>> = Mutex::new(None);

/// Makes things one after another until one of them makes the count of blocks rise: that one
/// lies in the new block. It is given back, with how many were made in all; the others, which
/// filled the room left in the blocks before, are let go again, so that room is as it was.
/// `None`, with all let go, when the blocks can't be counted or none came after `most` things.
fn fill_to_a_new_block<T>(
    mut blocks: impl FnMut() -> Option<usize>,
    mut make: impl FnMut() -> T,
    most: usize,
) -> Option<(T, usize)> {
    let before = blocks()?;
    let mut made = Vec::new();
    while made.len() < most {
        made.push(make());
        if blocks()? > before {
            let count = made.len();
            return made.pop().map(|last| (last, count));
        }
    }
    None
}

/// The line for the log once the spare block was looked for.
fn spare_words(taken: Option<(usize, Duration, Duration)>, now: Option<&Blocks>) -> String {
    let now = now.map_or_else(|| "not known".to_owned(), Blocks::words);
    match taken {
        Some((made, making, using)) => format!(
            "A spare block of GPU memory was taken as the screens' thread started, so that nothing waits for one \
             later: {made} textures of 1 MB filled the room there was ({:.1} ms), and the first use of the new \
             block took {:.1} ms. Now: {now}.",
            making.as_secs_f64() * 1000.0,
            using.as_secs_f64() * 1000.0
        ),
        None => format!("No spare block of GPU memory was taken as the screens' thread started. Now: {now}."),
    }
}

/// Takes the graphics library's next block of GPU memory now, as the screens' thread starts,
/// uses it once and keeps it for the whole run (see the module's page). Once in a run: the
/// thread starting over finds it kept. A line for the log when something was done or tried;
/// `None` where the graphics keep no blocks (Metal, OpenGL) or the block is kept already.
pub(super) fn take_spare_block(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<String> {
    let mut kept = SPARE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if kept.is_some() {
        return None;
    }
    Blocks::read(device)?;
    let making = Instant::now();
    let found = fill_to_a_new_block(
        || device.generate_allocator_report().map(|report| report.blocks.len()),
        || {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("sp-app spare GPU memory"),
                size: wgpu::Extent3d { width: SPARE_SIDE, height: SPARE_SIDE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        },
        SPARES_AT_MOST,
    );
    let making = making.elapsed();
    let taken = found.map(|(spare, made)| {
        // The first use of the new block: the wait a video's first picture met is met here.
        let using = Instant::now();
        let side = SPARE_SIDE as usize;
        queue.write_texture(
            spare.as_image_copy(),
            &vec![0u8; side * side * 4],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SPARE_SIDE * 4), rows_per_image: None },
            spare.size(),
        );
        queue.submit([]);
        let using = using.elapsed();
        *kept = Some(spare);
        (made, making, using)
    });
    // What the textures let go held is given back once the device looks.
    let _ = device.poll(wgpu::PollType::Poll);
    Some(spare_words(taken, Blocks::read(device).as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the library's blocks: things of one size fill the room left, and one that
    /// finds none takes a new block.
    struct Room {
        free: usize,
        blocks: usize,
    }

    #[test]
    fn the_thing_that_made_the_new_block_is_kept_and_the_rest_let_go() {
        let room = std::cell::RefCell::new(Room { free: 3, blocks: 3 });
        let mut number = 0;
        let found = fill_to_a_new_block(
            || Some(room.borrow().blocks),
            || {
                let mut room = room.borrow_mut();
                if room.free == 0 {
                    room.blocks += 1;
                    room.free = 255;
                } else {
                    room.free -= 1;
                }
                number += 1;
                number
            },
            300,
        );
        // Three filled the room there was; the fourth lies in the new block.
        assert_eq!(found, Some((4, 4)));
    }

    #[test]
    fn nothing_is_kept_when_no_block_comes_or_the_blocks_cant_be_counted() {
        let mut made = 0;
        let found = fill_to_a_new_block(
            || Some(2),
            || {
                made += 1;
            },
            10,
        );
        assert_eq!((found, made), (None, 10));
        let mut made = 0;
        let found = fill_to_a_new_block(
            || None,
            || {
                made += 1;
            },
            10,
        );
        assert_eq!((found, made), (None, 0));
    }

    #[test]
    fn the_spare_blocks_line_says_what_was_done() {
        let now = Blocks::of(&report(&[128 * MB, 128 * MB], &[("a", 100 * MB), ("sp-app spare GPU memory", MB)]));
        assert_eq!(
            spare_words(Some((21, Duration::from_micros(3_400), Duration::from_millis(412))), Some(&now)),
            "A spare block of GPU memory was taken as the screens' thread started, so that nothing waits for one \
             later: 21 textures of 1 MB filled the room there was (3.4 ms), and the first use of the new block took \
             412.0 ms. Now: 2 blocks of 128 + 128 MB (256 MB), 101.0 MB of it in use by 2 textures and buffers."
        );
        assert_eq!(
            spare_words(None, None),
            "No spare block of GPU memory was taken as the screens' thread started. Now: not known."
        );
    }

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
                "The graphics library took more GPU memory from the system in the last 1.8 s: 2 blocks of 128 + 64 \
                 MB (192 MB), 120.0 MB of it in use by 1 textures and buffers before, now 3 blocks of 128 + 64 + 256 \
                 MB (448 MB), 134.0 MB of it in use by 3 textures and buffers. Largest now: \"a\" 120.0 MB, \
                 \"video\" 8.0 MB, \"b\" 6.0 MB."
            )
        );
        // And one given back.
        let said = change_words(&more, Duration::from_secs(60), &before).unwrap_or_default();
        assert!(
            said.starts_with("The graphics library gave GPU memory back to the system in the last 60.0 s"),
            "{said}"
        );
        // Another block of the same count (one went as one came).
        let other = Blocks::of(&report(&[128 * MB, 128 * MB], &[("a", 120 * MB)]));
        let said = change_words(&before, Duration::from_secs(1), &other).unwrap_or_default();
        assert!(said.starts_with("The graphics library changed its blocks of GPU memory"), "{said}");
    }
}
