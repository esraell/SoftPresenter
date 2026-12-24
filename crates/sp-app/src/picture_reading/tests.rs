use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ColorType, ImageEncoder as _, Rgba, RgbaImage};

use super::*;

const MB: u64 = 1024 * 1024;

/// Bounds for tests: what a computer has free isn't looked at.
fn bounds(pixels: u64, memory: u64) -> Bounds {
    Bounds {
        pixels,
        side: u32::MAX,
        memory,
        free: || None,
        first: false,
        wanted: Wanted::default(),
        answers_within: Duration::from_secs(600),
    }
}

/// What one picture may take on a Mac or a Windows computer that lets it have this much, whatever part of
/// its memory that is.
fn room(memory: u64) -> u64 {
    share(memory * ONE_IN, true)
}

fn read(bytes: &[u8], max_side: u32) -> Result<Picture, Refused> {
    decode(Cursor::new(bytes), max_side, &bounds(MOST_PIXELS, 256 * MB))
}

/// A PNG's start: its size and kind, and no pixels.
fn png_start(width: u32, height: u32, depth: u8, kind: u8, interlaced: u8) -> Vec<u8> {
    let mut chunk = b"IHDR".to_vec();
    chunk.extend(width.to_be_bytes());
    chunk.extend(height.to_be_bytes());
    chunk.extend([depth, kind, 0, 0, interlaced]);
    let mut crc = u32::MAX;
    for byte in &chunk {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0d".to_vec();
    png.extend(chunk);
    png.extend((!crc).to_be_bytes());
    // The start of its pixels, which a decoder looks for: one byte of them.
    png.extend(b"\0\0\0\x01IDAT\x78");
    png
}

/// A JPEG's start, up to its first pass: `kind` is the marker that says its size.
fn jpeg_start(kind: u8, width: u16, height: u16, parts: &[u8], in_pass: u8) -> Vec<u8> {
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, kind, 0, (8 + 3 * parts.len()) as u8, 8];
    jpeg.extend(height.to_be_bytes());
    jpeg.extend(width.to_be_bytes());
    jpeg.push(parts.len() as u8);
    for (at, sampling) in parts.iter().enumerate() {
        jpeg.extend([at as u8 + 1, *sampling, 0]);
    }
    jpeg.extend([0xFF, 0xDA, 0, 6 + 2 * in_pass, in_pass]);
    for at in 0..in_pass {
        jpeg.extend([at + 1, 0]);
    }
    jpeg.extend([0, 63, 0]);
    jpeg
}

fn gif_start(width: u16, height: u16) -> Vec<u8> {
    let mut gif = b"GIF89a".to_vec();
    gif.extend(width.to_le_bytes());
    gif.extend(height.to_le_bytes());
    gif.extend([0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
    // Its first picture, as large as it is, and the start of its pixels.
    gif.extend([0x2C, 0, 0, 0, 0]);
    gif.extend(width.to_le_bytes());
    gif.extend(height.to_le_bytes());
    gif.extend([0, 2, 1, 0x44, 0]);
    gif
}

/// A picture with something in every part of it, kept as one of the kinds read here.
fn sample(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let picture = RgbaImage::from_fn(width, height, |x, y| {
        Rgba([(x * 255 / width) as u8, (y * 255 / height) as u8, ((x / 16 + y / 16) % 2 * 200) as u8, 255])
    });
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(picture).into_rgb8().write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

const READ_HERE: [ImageFormat; 5] =
    [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP, ImageFormat::Gif, ImageFormat::Bmp];

/// A small file that says it holds a huge picture is refused for its size, before anything of
/// it is unpacked: these have no pixels, so a decoder that got as far would say they are cut
/// short.
#[test]
fn a_file_that_says_it_is_huge_is_refused_for_its_size() {
    let huge = [
        ("PNG", png_start(50_000, 50_000, 8, 6, 0)),
        ("PNG that can't be shrunk as it comes", png_start(30_000, 30_000, 8, 6, 1)),
        ("PNG of one long row", png_start(1_000_000_000, 1, 8, 6, 0)),
        ("PNG, one bit a pixel", png_start(1_000_000, 1_000_000, 1, 0, 0)),
        ("PNG as large as one can say", png_start(0x7FFF_FFFF, 0x7FFF_FFFF, 16, 6, 0)),
        ("JPEG", jpeg_start(0xC0, 65_535, 65_535, &[0x22, 0x11, 0x11], 3)),
        ("JPEG in passes", jpeg_start(0xC2, 30_000, 20_000, &[0x22, 0x11, 0x11], 3)),
        ("GIF", gif_start(65_535, 65_535)),
    ];
    for (what, bytes) in huge {
        for max_side in [0, 640, 3840] {
            let refused = decode(Cursor::new(&bytes), max_side, &bounds(MOST_PIXELS, MOST_MEMORY)).unwrap_err();
            assert!(matches!(refused, Refused::TooLarge { .. }), "{what} at {max_side}: {refused:?}");
        }
        assert!(bytes.len() < 100, "{what} is a tiny file");
    }
}

/// What is refused is what a picture costs. A PNG of 800 megapixels is shrunk as it comes and
/// is read on any computer; a JPEG as large, which is held whole here, only where the memory is
/// enough; a Mac's own reader shrinks both, and holds an interlaced PNG whole.
#[test]
fn a_picture_is_refused_for_what_it_costs() {
    let gb = 1024 * MB;
    assert_eq!((share(4 * gb, false), room(2 * gb), share(gb / 2, true)), (3 * gb, 2 * gb, 768 * MB));
    let png = png_start(32_000, 25_000, 8, 2, 0);
    let jpeg = jpeg_start(0xC0, 32_000, 25_000, &[0x22, 0x11, 0x11], 3);
    let interlaced = png_start(32_000, 25_000, 8, 2, 1);
    let asked = |bytes: &[u8], need: fn(&Header) -> u64, memory: u64| {
        let header = header(&mut Cursor::new(bytes)).unwrap();
        check_size(header.width, header.height, &bounds(MOST_PIXELS, memory)).unwrap();
        header.within(need, memory)
    };
    let here: fn(&Header) -> u64 = |header| header.need(3840);
    for side in [640, 2560, 3840] {
        let need = header(&mut Cursor::new(&png)).unwrap().need(side);
        assert!(need < 768 * MB, "{} MB at {side}", need / MB);
    }
    asked(&png, here, share(gb, false)).unwrap();
    asked(&jpeg, here, share(4 * gb, false)).unwrap();
    let refused = asked(&jpeg, here, share(2 * gb, false)).unwrap_err();
    assert_eq!(
        refused.said("Banner.jpg"),
        "Banner.jpg: too large to open on this computer (32000 × 25000 pixels). Save a copy of at most 8000 × 6250 \
         pixels and add that."
    );
    for bytes in [&png, &jpeg] {
        assert!(asked(bytes, Header::system_need, share(4 * gb, true)).unwrap() < 128 * MB);
    }
    assert!(asked(&interlaced, Header::system_need, room(4 * gb)).is_ok());
    assert!(asked(&interlaced, Header::system_need, room(2 * gb)).is_err());
}

/// A TIFF's header with these entries: a tag, its kind (3 for shorts, 4 for longs) and its values, kept
/// elsewhere in the file when they don't fit.
fn tiff_start(little: bool, entries: &[(u16, u16, &[u32])]) -> Vec<u8> {
    let short = |value: u32| if little { (value as u16).to_le_bytes() } else { (value as u16).to_be_bytes() };
    let long = |value: u32| if little { value.to_le_bytes() } else { value.to_be_bytes() };
    let mut tiff = if little { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
    tiff.extend(long(8));
    tiff.extend(short(entries.len() as u32));
    let elsewhere = 8 + 2 + 12 * entries.len() + 4;
    let mut kept = Vec::new();
    for (tag, kind, values) in entries {
        tiff.extend(short((*tag).into()));
        tiff.extend(short((*kind).into()));
        tiff.extend(long(values.len() as u32));
        let mut bytes: Vec<u8> = match kind {
            3 => values.iter().flat_map(|value| short(*value)).collect(),
            _ => values.iter().flat_map(|value| long(*value)).collect(),
        };
        if bytes.len() > 4 {
            tiff.extend(long((elsewhere + kept.len()) as u32));
            kept.extend(bytes);
        } else {
            bytes.resize(4, 0);
            tiff.extend(bytes);
        }
    }
    tiff.extend(long(0));
    tiff.extend(kept);
    tiff
}

/// What a Mac's own reader is let have for a kind only it reads: a TIFF in strips is shrunk as it is
/// read, and one in tiles, kept colour by colour or in one piece may be held whole, as may a photo of an
/// iPhone. Those get what any picture gets, and no more.
#[test]
fn a_kind_only_the_system_reads_is_bounded_as_any_other() {
    type Entry<'a> = (u16, u16, &'a [u32]);
    let gb = 1024 * MB;
    let large = (32_000, 25_000);
    let asked = |size, bytes: &[u8]| {
        let strips = strips(&mut Cursor::new(bytes), size);
        system_need_for(size, strips, 4, &bounds(MOST_PIXELS, room(2 * gb)))
    };
    let (wide, high): (Entry, Entry) = ((256, 4, &[32_000]), (257, 3, &[25_000]));
    let (deep, plain, squeezed): (Entry, Entry, Entry) = ((258, 3, &[8, 8, 8]), (259, 3, &[1]), (259, 3, &[8]));
    let (three, rows, together): (Entry, Entry, Entry) = ((277, 3, &[3]), (278, 3, &[100]), (284, 3, &[1]));
    for little in [true, false] {
        let strips = tiff_start(little, &[wide, high, deep, squeezed, three, rows, together]);
        assert!(asked(large, &strips).unwrap() < 256 * MB);
        assert!(asked((25_000, 32_000), &strips).unwrap() < 256 * MB, "turned by its camera");
        let far = u32::MAX;
        for (what, bytes) in [
            ("in tiles", tiff_start(little, &[wide, high, deep, plain, three, (322, 3, &[256]), (323, 3, &[256])])),
            ("colour by colour", tiff_start(little, &[wide, high, deep, plain, three, rows, (284, 3, &[2])])),
            ("in one strip", tiff_start(little, &[wide, high, deep, plain, three, together])),
            ("its rows given twice", tiff_start(little, &[wide, high, deep, plain, three, (278, 3, &[25_000]), rows])),
            ("out of order", tiff_start(little, &[high, wide, deep, plain, three, rows])),
            ("a small picture's", tiff_start(little, &[(256, 3, &[320]), (257, 3, &[250]), deep, plain, three, rows])),
            ("no size", tiff_start(little, &[deep, plain, three, rows])),
            ("bits past counting", tiff_start(little, &[wide, high, (258, 4, &[far]), plain, (277, 4, &[far]), rows])),
            ("one value past them", tiff_start(little, &[wide, high, (258, 3, &[8, 8, 65]), plain, three, rows])),
            ("no rows in a strip", tiff_start(little, &[wide, high, deep, plain, three, (278, 3, &[0])])),
            ("another kind", b"\0\0\0\x18ftypheic\0\0\0\0".to_vec()),
            ("cut short", strips[..40].to_vec()),
        ] {
            let refused = asked(large, &bytes).unwrap_err();
            let Refused::TooLarge { fits, .. } = refused else { panic!("{what}: {refused:?}") };
            asked(fits, &bytes).unwrap_or_else(|e| panic!("{what}: the size it names: {e:?}"));
        }
        // In one strip: twice in memory only if it is compressed.
        let one = |how| {
            let bytes = tiff_start(little, &[(256, 3, &[20_000]), (257, 3, &[20_000]), deep, how, three]);
            asked((20_000, 20_000), &bytes)
        };
        assert!(one(plain).is_ok() && one(squeezed).is_err());
        // Sixteen bits a value, kept elsewhere in the file: the deepest of them counts.
        let deep = tiff_start(little, &[wide, high, (258, 3, &[8, 16, 16, 16]), plain, (277, 3, &[4]), rows]);
        assert_eq!(super::strips(&mut Cursor::new(&deep), large), Some(Strips { rows: 100, pixel: 8, plain: true }));
    }
    // The most a header can say without its need going round.
    let most = Some(Strips { rows: u32::MAX, pixel: 512, plain: false });
    assert!(system_need_for((50_000, 40_000), most, 4, &bounds(MOST_PIXELS, u64::MAX)).unwrap() >= 2_048_000_000_000);
    // A phone's largest, on the smallest Mac.
    system_need_for((16_320, 12_240), None, 4, &bounds(MOST_PIXELS, share(4 * gb, true))).unwrap();
}

/// Whatever is held whole has the one bound, on a Mac too: 800 megapixels take 3.2 GB, and are refused where
/// a picture may have 2.
#[test]
fn every_kind_held_whole_has_the_same_bound() {
    let small = room(2 * 1024 * MB);
    let mut bmp = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    bmp.extend(32_000_i32.to_le_bytes());
    bmp.extend(25_000_i32.to_le_bytes());
    bmp.extend([1, 0, 24, 0]);
    bmp.extend([0; 24]);
    for (what, bytes) in [
        ("an interlaced PNG", png_start(32_000, 25_000, 8, 2, 1)),
        ("a BMP", bmp),
        ("a GIF", gif_start(32_000, 25_000)),
    ] {
        let header = header(&mut Cursor::new(&bytes)).unwrap();
        let refused = header.within(Header::system_need, small);
        assert!(matches!(refused, Err(Refused::TooLarge { .. })), "{what}: {}", header.system_need());
    }
    // The kinds only the system reads: sixteen bits a value take twice as much, floats four times.
    let depths = [Some(8), None, Some(10), Some(16), Some(32)];
    assert_eq!(depths.map(|depth| whole_pixel(depth, false)), [4, 4, 8, 8, 16]);
    assert_eq!((whole_pixel(Some(8), true), whole_pixel(Some(32), true)), (12, 16));
}

/// A GIF whose first picture says it is larger than the whole takes what that picture does.
#[test]
fn a_gif_is_reckoned_by_its_first_picture_too() {
    let mut gif = gif_start(64, 64);
    let at = gif.iter().position(|byte| *byte == 0x2C).unwrap();
    assert_eq!(gif_first(&mut Cursor::new(&gif)), Some((64, 64)));
    gif[at + 5..at + 9].copy_from_slice(&[0x00, 0x7D, 0xA8, 0x61]);
    // Something said of it before, as a moving one has.
    gif.splice(at..at, [0x21, 0xF9, 4, 0, 0, 0, 0, 0]);
    assert_eq!(gif_first(&mut Cursor::new(&gif)), Some((32_000, 25_000)));
    let header = header(&mut Cursor::new(&gif)).unwrap();
    assert!(header.need(3840) > 3_200_000_000 && header.system_need() > 3_200_000_000);
}

/// Where the system and the reader here find two sizes in a file, the larger is reckoned with.
#[test]
fn a_file_with_two_sizes_is_reckoned_by_the_larger() {
    assert_eq!(larger_if_other((640, 480), (32_000, 25_000)), Some((32_000, 25_000)));
    assert_eq!(larger_if_other((32_000, 25_000), (640, 480)), Some((32_000, 25_000)));
    assert_eq!(larger_if_other((4032, 3024), (3024, 4032)), None, "turned by its camera");
}

/// The size a refusal names is one that opens, whatever the picture and however little room.
#[test]
fn the_size_a_refusal_names_opens() {
    type Start = fn(u16, u16) -> Vec<u8>;
    let kinds: [Start; 4] = [
        |width, height| png_start(width.into(), height.into(), 16, 6, 1),
        |width, height| jpeg_start(0xC0, width, height, &[0x11, 0x11, 0x11], 3),
        |width, height| jpeg_start(0xC2, width, height, &[0x11, 0x11, 0x11], 3),
        gif_start,
    ];
    let need = |header: &Header| header.need(3840);
    for (width, height) in [(32_000, 25_000), (9000, 65_000), (20_000, 20_000), (65_000, 300)] {
        for start in kinds {
            for room in [150, 300, 700, 1300].map(|mb| mb * MB) {
                let large = header(&mut Cursor::new(start(width, height))).unwrap();
                let Err(refused) = large.within(need, room) else { continue };
                let Refused::TooLarge { fits: (w, h), .. } = refused else { panic!("{refused:?}") };
                assert!(w.max(h) >= 1920, "{w} × {h} is smaller than a screen");
                let copy = header(&mut Cursor::new(start(w as u16, h as u16))).unwrap();
                assert!(need(&copy) <= room, "{w} × {h} takes {} of {} MB", need(&copy) / MB, room / MB);
            }
        }
    }
    let Err(Refused::TooLarge { fits, .. }) =
        system_need_for((40_000, 40_000), None, 4, &bounds(MOST_PIXELS, 768 * MB))
    else {
        panic!("a Mac's reader might hold it whole");
    };
    assert_eq!(fits, (8000, 8000));
}

/// One with few enough pixels, but which takes more memory than any may, is refused too.
#[test]
fn a_picture_that_takes_too_much_memory_is_refused() {
    // 400 million pixels: one plain JPEG of them takes 1.2 GB; one in passes keeps them all
    // twice over beside that.
    let plain = jpeg_start(0xC0, 20_000, 20_000, &[0x11, 0x11, 0x11], 3);
    let passes = jpeg_start(0xC2, 20_000, 20_000, &[0x11, 0x11, 0x11], 3);
    let need = |bytes: &[u8], side| header(&mut Cursor::new(bytes)).unwrap().need(side);
    assert!((1_200_000_000..MOST_MEMORY).contains(&need(&plain, 3840)), "{}", need(&plain, 3840));
    assert!(need(&passes, 3840) > 3_600_000_000, "{}", need(&passes, 3840));
    let refused = decode(Cursor::new(&passes), 3840, &bounds(MOST_PIXELS, MOST_MEMORY)).unwrap_err();
    assert!(matches!(refused, Refused::TooLarge { width: 20_000, height: 20_000, .. }), "{refused:?}");
    for format in READ_HERE {
        let bytes = sample(400, 300, format);
        let refused = decode(Cursor::new(&bytes), 0, &bounds(MOST_PIXELS, 300_000)).unwrap_err();
        assert!(matches!(refused, Refused::TooLarge { width: 400, height: 300, .. }), "{format:?}: {refused:?}");
        let refused = decode(Cursor::new(&bytes), 0, &bounds(119_999, MOST_MEMORY)).unwrap_err();
        assert!(matches!(refused, Refused::TooLarge { width: 400, height: 300, .. }), "{format:?}: {refused:?}");
    }
}

/// Phone photos and banners pass: 200 megapixels as a phone makes them, and a scan three metres
/// wide. (Their sizes alone; none is unpacked.)
#[test]
fn real_large_pictures_are_within_the_bounds() {
    for (what, bytes) in [
        ("48 megapixels", jpeg_start(0xC0, 8064, 6048, &[0x22, 0x11, 0x11], 3)),
        ("200 megapixels", jpeg_start(0xC0, 16_320, 12_240, &[0x22, 0x11, 0x11], 3)),
        ("200 megapixels in passes", jpeg_start(0xC2, 16_320, 12_240, &[0x22, 0x11, 0x11], 3)),
        ("a scanned banner", png_start(35_433, 11_811, 8, 2, 0)),
        ("a long panorama", jpeg_start(0xC0, 65_000, 4000, &[0x22, 0x11, 0x11], 3)),
    ] {
        let header = header(&mut Cursor::new(&bytes)).unwrap();
        check_size(header.width, header.height, &Bounds::default()).unwrap();
        for side in [640, 2560, 3840] {
            assert!(header.need(side) <= MOST_MEMORY, "{what} at {side} takes {} MB", header.need(side) / MB);
        }
    }
    // A PNG is shrunk as it is unpacked, so the banner takes little.
    let banner = header(&mut Cursor::new(png_start(35_433, 11_811, 8, 2, 0))).unwrap();
    assert!(banner.need(3840) < 512 * MB, "{} MB", banner.need(3840) / MB);
}

/// One that would fit within the bounds, but not in the memory free now, says that instead.
#[test]
fn a_picture_too_large_for_the_memory_free_now_is_refused_for_that() {
    let little = Bounds { free: || Some(400 * 1024 * 1024), ..bounds(MOST_PIXELS, MOST_MEMORY) };
    let bytes = png_start(12_000, 12_000, 8, 6, 1);
    let refused = decode(Cursor::new(&bytes), 0, &little).unwrap_err();
    assert!(matches!(refused, Refused::NoMemory { needs, .. } if needs >= 576_000_000), "{refused:?}");
    let said = refused.said("photo.png");
    assert!(said.contains("enough free memory") && said.contains("at most 4096 × 4096 pixels"), "{said}");
    // A small one is read however little is free: that is not where the memory went.
    let nothing = Bounds { free: || Some(0), ..bounds(MOST_PIXELS, MOST_MEMORY) };
    assert!(decode(Cursor::new(sample(400, 300, ImageFormat::Png)), 0, &nothing).is_ok());
}

/// Only one large picture is unpacked at a time; small ones don't wait.
#[test]
fn large_pictures_take_turns() {
    let any = bounds(MOST_PIXELS, MOST_MEMORY);
    let first = turn(LARGE + 1, &any).unwrap();
    assert!(first.is_some());
    assert!(turn(LARGE, &any).unwrap().is_none(), "a small one has nothing to wait for");
    let (said, heard) = mpsc::channel();
    let second = std::thread::spawn(move || {
        let _turn = turn(LARGE + 1, &bounds(MOST_PIXELS, MOST_MEMORY)).unwrap();
        said.send(()).unwrap();
    });
    assert!(heard.recv_timeout(Duration::from_millis(200)).is_err(), "two at once");
    drop(first);
    heard.recv_timeout(Duration::from_secs(60)).expect("its turn never came");
    second.join().unwrap();
}

/// A shortage that passes is waited out; an ordinary photo is read however long it lasts; and what
/// is refused for it once is read when asked again.
#[test]
fn a_shortage_that_passes_refuses_nothing() {
    static LOOKED: AtomicUsize = AtomicUsize::new(0);
    fn little_at_first() -> Option<u64> {
        Some(if LOOKED.fetch_add(1, Ordering::SeqCst) < 2 { 200 * MB } else { 4096 * MB })
    }
    let passing = Bounds { free: little_at_first, ..bounds(MOST_PIXELS, 1536 * MB) };
    assert!(turn(1000 * MB, &passing).expect("read once there was room").is_some());
    assert_eq!(LOOKED.load(Ordering::SeqCst), 3, "looked at again until there was");

    let short = Bounds { free: || Some(200 * MB), ..bounds(MOST_PIXELS, 1536 * MB) };
    for ordinary in [198 * MB, 309 * MB] {
        assert!(turn(ordinary, &short).expect("an ordinary photo").is_some());
    }
    assert_eq!(turn(1000 * MB, &short).unwrap_err(), 72 * MB, "one that could take the computer down isn't");
    assert!(turn(1000 * MB, &passing).is_ok(), "asked again");
}

/// One no longer wanted gives up its place in line, the screens' before the bin's too, and those
/// behind it go on.
#[test]
fn a_large_picture_no_longer_wanted_does_not_wait_for_its_turn() {
    let any = bounds(MOST_PIXELS, MOST_MEMORY);
    let held = turn(LARGE + 1, &any).unwrap();
    let (said, heard) = mpsc::channel();
    let wait = |name: &'static str, first: bool| {
        let (said, bounds) = (said.clone(), Bounds { first, ..bounds(MOST_PIXELS, MOST_MEMORY) });
        let wanted = bounds.wanted.clone();
        let waits = std::thread::spawn(move || {
            let turn = turn(LARGE + 1, &bounds).unwrap();
            said.send((name, turn.is_some())).unwrap();
        });
        // Time to get in line.
        std::thread::sleep(Duration::from_millis(100));
        (waits, wanted)
    };
    let (screens, screens_wanted) = wait("screens", true);
    let (bin, _) = wait("bin", false);
    assert!(heard.recv_timeout(Duration::from_millis(100)).is_err(), "both wait");
    screens_wanted.let_go();
    assert_eq!(heard.recv_timeout(Duration::from_secs(60)), Ok(("screens", false)), "with the turn still held");
    drop(held);
    assert_eq!(heard.recv_timeout(Duration::from_secs(60)), Ok(("bin", true)));
    screens.join().unwrap();
    bin.join().unwrap();
}

/// The turn, or none if it hasn't come within a minute.
fn turn_in_time(bounds: &Bounds) -> Option<Turn> {
    let wanted = bounds.wanted.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        wanted.let_go();
    });
    turn(LARGE + 1, bounds).unwrap()
}

/// A drive that goes while a large picture is read from it doesn't keep the turn from the next. If its
/// file answers after all, it waits for the turn again, and ending gives up only its own.
#[test]
fn a_large_picture_whose_file_never_answers_loses_its_turn_to_the_next() {
    let within = Duration::from_millis(300);
    let any = move || Bounds { answers_within: within, ..bounds(MOST_PIXELS, MOST_MEMORY) };
    let (said, heard) = mpsc::channel();
    let (answers, answer) = mpsc::channel::<()>();
    let hangs = std::thread::spawn(move || {
        let _turn = turn(LARGE + 1, &any()).unwrap();
        said.send("has it").unwrap();
        at_file::ask(|| answer.recv().unwrap());
        take_turn_back().unwrap();
        said.send("has it again").unwrap();
    });
    assert_eq!(heard.recv_timeout(Duration::from_secs(60)), Ok("has it"));
    let second = turn_in_time(&any());
    assert!(second.is_some(), "its turn never came");
    answers.send(()).unwrap();
    assert!(heard.recv_timeout(within * 3).is_err(), "two at once");
    drop(second);
    assert_eq!(heard.recv_timeout(Duration::from_secs(60)), Ok("has it again"));
    hangs.join().unwrap();
    assert!(turn(LARGE + 1, &any()).unwrap().is_some(), "and it gives it back");
}

/// One that ends while the turn it lost is another's doesn't end that one's.
#[test]
fn a_turn_lost_ends_without_the_next_ones() {
    let any = move || Bounds { answers_within: Duration::from_millis(100), ..bounds(MOST_PIXELS, MOST_MEMORY) };
    let (said, heard) = mpsc::channel();
    let (ends, end) = mpsc::channel::<()>();
    let hangs = std::thread::spawn(move || {
        let turn = turn(LARGE + 1, &any()).unwrap();
        said.send(()).unwrap();
        at_file::ask(|| end.recv().unwrap());
        drop(turn);
    });
    heard.recv_timeout(Duration::from_secs(60)).expect("its turn never came");
    let second = turn_in_time(&any()).expect("its turn never came");
    ends.send(()).unwrap();
    hangs.join().unwrap();
    assert_eq!(line().holder.as_ref().map(|holder| holder.turn), Some(second.0));
}

/// A picture that only takes long to unpack keeps its turn, however long the next waits.
#[test]
fn a_large_picture_that_only_takes_long_keeps_its_turn() {
    let any = move || Bounds { answers_within: Duration::from_millis(50), ..bounds(MOST_PIXELS, MOST_MEMORY) };
    let held = turn(LARGE + 1, &any()).unwrap();
    let (said, heard) = mpsc::channel();
    let next = std::thread::spawn(move || {
        let _turn = turn(LARGE + 1, &any()).unwrap();
        said.send(()).unwrap();
    });
    assert!(heard.recv_timeout(Duration::from_millis(500)).is_err(), "two at once");
    drop(held);
    heard.recv_timeout(Duration::from_secs(60)).expect("its turn never came");
    next.join().unwrap();
}

/// One let go while it is unpacked ends at its next row: long before the last of them.
#[test]
fn a_picture_no_longer_wanted_is_given_up_between_its_rows() {
    /// A file whose bytes come one at a time, and which lets the picture go part-way.
    struct LetsGo<'a> {
        bytes: Cursor<&'a [u8]>,
        after: u64,
        wanted: Wanted,
    }
    impl Read for LetsGo<'_> {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            if self.bytes.position() >= self.after {
                self.wanted.let_go();
            }
            let some = into.len().min(64);
            self.bytes.read(&mut into[..some])
        }
    }
    impl BufRead for LetsGo<'_> {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            if self.bytes.position() >= self.after {
                self.wanted.let_go();
            }
            let left = self.bytes.fill_buf()?;
            Ok(&left[..left.len().min(64)])
        }
        fn consume(&mut self, read: usize) {
            self.bytes.consume(read);
        }
    }
    impl Seek for LetsGo<'_> {
        fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
            self.bytes.seek(to)
        }
    }
    let bytes = sample(1601, 903, ImageFormat::Png);
    let of = |after: u64| {
        let bounds = bounds(MOST_PIXELS, 256 * MB);
        let mut source = LetsGo { bytes: Cursor::new(&bytes), after, wanted: bounds.wanted.clone() };
        let read = decode(&mut source, 160, &bounds).map(|picture| (picture.width(), picture.height()));
        (read, source.bytes.position())
    };
    let length = bytes.len() as u64;
    assert_eq!(of(u64::MAX).0, Ok((160, 90)));
    let (read, at) = of(length / 3);
    assert_eq!(read, Err(Refused::LetGo));
    assert!(at < length * 2 / 3, "read on to {at} of {length}");
}

/// Of the large pictures waiting for their turn, one for the screens goes before the bin's.
#[test]
fn a_large_picture_for_the_screens_takes_its_turn_before_the_bins() {
    let any = bounds(MOST_PIXELS, MOST_MEMORY);
    let held = turn(LARGE + 1, &any).unwrap();
    let (said, heard) = mpsc::channel();
    let wait = |name: &'static str, first: bool| {
        let said = said.clone();
        let waits = std::thread::spawn(move || {
            let _turn = turn(LARGE + 1, &Bounds { first, ..bounds(MOST_PIXELS, MOST_MEMORY) }).unwrap();
            said.send(name).unwrap();
        });
        // Time to get in line.
        std::thread::sleep(Duration::from_millis(100));
        waits
    };
    let waiting = [wait("bin", false), wait("bin", false), wait("screens", true)];
    drop(held);
    let order: Vec<&str> = (0..3).map(|_| heard.recv_timeout(Duration::from_secs(60)).expect("a turn")).collect();
    assert_eq!(order, ["screens", "bin", "bin"]);
    for one in waiting {
        one.join().unwrap();
    }
}

/// Every kind is read, scaled, to the same size as before and with the same picture in it.
#[test]
fn every_kind_is_read_at_the_size_asked_for() {
    for format in READ_HERE {
        let bytes = sample(1601, 903, format);
        for (side, size) in [(0, (1601, 903)), (5000, (1601, 903)), (900, (900, 508)), (160, (160, 90)), (7, (7, 4))] {
            let picture = read(&bytes, side).unwrap();
            assert_eq!((picture.width(), picture.height()), size, "{format:?} at {side}");
            // Red grows from left to right and green from top to bottom.
            let (width, height) = (size.0 as usize, size.1 as usize);
            let at = |x: usize, y: usize| &picture.pixels()[(y * width + x) * 4..][..4];
            let (right, down) = (at(width - 1, height / 2)[0], at(width / 2, height - 1)[1]);
            assert!(right > 200 && at(0, height / 2)[0] < 50, "{format:?} at {side}: {:?}", at(width - 1, height / 2));
            assert!(down > 180 && at(width / 2, 0)[1] < 70, "{format:?} at {side}: {:?}", at(width / 2, height - 1));
            assert_eq!(at(0, 0)[3], 255);
        }
    }
}

/// The sizes are those the decoder's own scaling gave, whatever the shape.
#[test]
fn a_scaled_size_is_the_one_it_always_was() {
    for (width, height) in [(3000, 1000), (1000, 3001), (5120, 5), (3, 4000), (2561, 2560), (4032, 3024), (999, 998)] {
        for side in [640, 100, 7] {
            let was = DynamicImage::new_luma8(width, height).resize(side, side, image::imageops::FilterType::Nearest);
            let was = if width.max(height) > side { (was.width(), was.height()) } else { (width, height) };
            assert_eq!(fitted(width, height, side), was, "{width} by {height} at {side}");
        }
    }
}

/// A PNG shrunk row by row is the picture that shrinking it whole gives, for every kind of
/// pixel; see-through ones stay so.
#[test]
fn a_png_shrunk_by_rows_is_the_same_picture() {
    let (width, height) = (333_u32, 207_u32);
    for (color, bytes_each) in [
        (ColorType::L8, 1),
        (ColorType::La8, 2),
        (ColorType::Rgb8, 3),
        (ColorType::Rgba8, 4),
        (ColorType::L16, 2),
        (ColorType::Rgba16, 8),
    ] {
        let pixels: Vec<u8> =
            (0..width as usize * height as usize * bytes_each).map(|at| (at * 7 % 251) as u8).collect();
        let mut png = Vec::new();
        PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
            .write_image(&pixels, width, height, color.into())
            .unwrap();
        let header = header(&mut Cursor::new(&png)).unwrap();
        assert!(header.in_rows);
        for step in [2, 3, 10, 500] {
            let by_rows = reduced_png(Cursor::new(&png), &header, step, &Wanted::default()).unwrap();
            let whole = reduced(unpacked(Cursor::new(&png), &header).unwrap(), step);
            assert_eq!(by_rows, whole, "{color:?} by {step}");
        }
    }
}

/// What a file is turned by is kept through every way it is read.
#[test]
fn a_large_picture_is_turned_after_it_is_shrunk() {
    let jpeg = sample(1600, 800, ImageFormat::Jpeg);
    let mut turned = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, 34];
    turned.extend(b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
    turned.extend(&jpeg[2..]);
    let picture = read(&turned, 100).unwrap();
    assert_eq!((picture.width(), picture.height()), (50, 100));
    let header = header(&mut Cursor::new(&turned)).unwrap();
    assert_eq!(header.shown(), (800, 1600));
}

/// Cut files, files of nothing and files that are something else are errors with a reason.
#[test]
fn a_damaged_file_says_so() {
    for format in READ_HERE {
        let whole = sample(400, 300, format);
        for keep in [whole.len() / 2, 40, 20] {
            let cut = &whole[..keep];
            // A decoder may show the part of a photo that came; it may never fail otherwise.
            match read(cut, 100) {
                Ok(picture) => assert_eq!((picture.width(), picture.height()), (100, 75), "{format:?} cut at {keep}"),
                Err(refused) => {
                    assert_eq!(refused, Refused::Damaged, "{format:?} cut at {keep}");
                    assert_eq!(
                        refused.said("photo"),
                        "photo: could not be opened (the file is damaged or incomplete).",
                        "the decoder's own words can hold bytes of the file"
                    );
                }
            }
        }
    }
    assert_eq!(read(b"", 100).unwrap_err(), Refused::Unknown);
    assert_eq!(read(b"just some words, not a picture at all", 100).unwrap_err(), Refused::Unknown);
    for empty in [png_start(0, 100, 8, 2, 0), jpeg_start(0xC0, 0, 100, &[0x11], 1), gif_start(0, 0)] {
        let refused = read(&empty, 100).unwrap_err();
        assert!(matches!(refused, Refused::Empty | Refused::Damaged), "{refused:?}");
    }
    // A header that says another size than the pixels there are.
    let mut lies = sample(400, 300, ImageFormat::Png);
    lies.splice(..33, png_start(800, 600, 8, 2, 0)[..33].iter().copied());
    assert_eq!(read(&lies, 100).unwrap_err(), Refused::Damaged);
}

/// Only a file that surely ends before its picture does is said to be cut short: a PNG without its last
/// part. A JPEG without its end mark can be a whole one, and the other kinds can't say either.
#[test]
fn only_a_png_is_said_to_be_cut_short() {
    let cut = |bytes: &[u8]| ends_early(&mut Cursor::new(bytes)).unwrap();
    let png = sample(400, 300, ImageFormat::Png);
    assert!(!cut(&png));
    assert!(!cut(&[&png[..], b"more after its end"].concat()));
    for keep in (8..png.len()).step_by(97).chain([33, 42, png.len() - 12, png.len() - 1]) {
        assert!(cut(&png[..keep]), "cut at {keep} of {}", png.len());
    }
    let mut damaged = png.clone();
    damaged[37..41].copy_from_slice(&[0, 1, 2, 3]);
    assert!(!cut(&damaged), "damaged in some other way");
    let jpeg = sample(400, 300, ImageFormat::Jpeg);
    assert!(!cut(&jpeg[..jpeg.len() - 2]) && read(&jpeg[..jpeg.len() - 2], 100).is_ok());
    for format in READ_HERE.into_iter().filter(|format| *format != ImageFormat::Png) {
        let whole = sample(400, 300, format);
        assert!(!cut(&whole) && !cut(&whole[..whole.len() / 2]), "{format:?}");
    }
    assert!(!cut(b"") && !cut(b"words"));
}

/// A file is surely whole when it goes as far as its picture does, whatever comes after that; half of one
/// never is, nor a JPEG cut after the small picture in its head.
#[test]
fn a_file_says_that_it_is_whole_only_when_it_is() {
    let whole = |bytes: &[u8]| reaches_its_end(&mut Cursor::new(bytes)).unwrap_or(false);
    for format in READ_HERE {
        let picture = sample(400, 300, format);
        assert!(whole(&picture), "{format:?}");
        for keep in [1, 11, 40, picture.len() / 2, picture.len() - 1] {
            assert!(!whole(&picture[..keep]), "{format:?} cut at {keep} of {}", picture.len());
        }
        let mut half_filled = picture;
        let half = half_filled.len() / 2;
        half_filled[half..].fill(0);
        assert!(!whole(&half_filled), "{format:?} of its full length, and half filled");
    }
    let jpeg = sample(400, 300, ImageFormat::Jpeg);
    assert!(whole(&[&jpeg[..], &[7; 5000][..]].concat()), "more after its end");
    let small = sample(16, 12, ImageFormat::Jpeg);
    let size = u16::try_from(small.len() + 2).unwrap().to_be_bytes();
    let with_small = [&jpeg[..2], &[0xFF, 0xE1], &size[..], &small[..], &jpeg[2..]].concat();
    assert!(whole(&with_small) && !whole(&with_small[..with_small.len() / 2]));
    let heic = [&[0, 0, 0, 16][..], b"ftypheic\0\0\0\0", &[0, 0, 0, 20], b"mdat", &[7; 12]].concat();
    assert!(whole(&heic) && !whole(&heic[..heic.len() - 1]) && !whole(&heic[..20]));
    let empty = [&heic[..heic.len() - 12], &[0; 12]].concat();
    assert!(whole(&empty), "a few zeros are nothing");
    let empty = [&[0, 0, 0, 16][..], b"ftypheic\0\0\0\0", &[0, 0, 0, 28], b"mdat", &[0; 20]].concat();
    assert!(!whole(&empty), "of its full length, and not filled");
    assert!(!whole(b"") && !whole(b"words that are no picture"));
}

/// Of a PNG cut so short that no row of it came, there is nothing to draw; any more of it is a part of
/// the picture, which a Mac draws.
#[test]
fn a_png_with_no_row_of_its_picture_holds_nothing() {
    let file = crate::test_folder::folder().join(format!("sp-holds-nothing-{}.png", std::process::id()));
    let holds_nothing = |bytes: &[u8]| {
        std::fs::write(&file, bytes).unwrap();
        holds_nothing(&file)
    };
    let png = sample(400, 300, ImageFormat::Png);
    for keep in [8, 20, 33, 42] {
        assert!(holds_nothing(&png[..keep]), "cut at {keep}");
    }
    for keep in [png.len() / 2, png.len() - 12, png.len()] {
        assert!(!holds_nothing(&png[..keep]), "cut at {keep}");
    }
    let jpeg = sample(400, 300, ImageFormat::Jpeg);
    assert!(!holds_nothing(&jpeg[..jpeg.len() / 2]));
    let _ = std::fs::remove_file(&file);
}

/// Files changed at random are read or refused, and nothing else: no panic reaches the caller.
#[test]
fn files_changed_at_random_are_read_or_refused() {
    let mut random = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |below: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % below as u64) as usize
    };
    for format in READ_HERE {
        let whole = sample(64, 48, format);
        for _ in 0..200 {
            let mut bytes = whole.clone();
            for _ in 0..=next(4) {
                let at = if next(2) == 0 { next(bytes.len().min(64)) } else { next(bytes.len()) };
                bytes[at] = next(256) as u8;
            }
            let _ = decode(Cursor::new(&bytes), 20, &bounds(4_000_000, 32 * MB));
        }
    }
}

/// What Linux says is free, as its file has it.
#[test]
fn the_memory_free_is_read_as_linux_says_it() {
    let said = "MemTotal:        3884000 kB\nMemFree:          200000 kB\nMemAvailable:    1500000 kB\nBuffers: 1 kB\n";
    assert_eq!(line_of(said, "MemAvailable:"), Some(1_500_000 * 1024));
    assert_eq!(line_of(said, "MemTotal:"), Some(3_884_000 * 1024));
    assert_eq!(line_of("MemTotal: 1 kB\n", "MemAvailable:"), None);
    assert_eq!(line_of("MemAvailable: a lot\n", "MemAvailable:"), None);
}

/// Reads the file SP_MEASURE_PICTURE names as the app does and says how long it took. Its peak
/// memory is the whole process's: `/usr/bin/time -l` (macOS) or `-v` (Linux) around the test's
/// own program says it.
#[test]
#[ignore = "a measurement, not a check; needs SP_MEASURE_PICTURE"]
fn measure_a_picture() {
    let path = std::path::PathBuf::from(std::env::var_os("SP_MEASURE_PICTURE").expect("SP_MEASURE_PICTURE"));
    let side = std::env::var("SP_MEASURE_SIDE").ok().and_then(|side| side.parse().ok()).unwrap_or(2560);
    let needs = header(&mut open(&path).unwrap()).map(|header| header.need(side) / MB);
    let start = std::time::Instant::now();
    let read = decode_file(&path, side, &Bounds::default()).map(|picture| (picture.width(), picture.height()));
    eprintln!("{}: {read:?} in {:?}, reckoned at {needs:?} MB", path.display(), start.elapsed());
}

/// A photo held on its side: its pixels as they lie in the file aren't turned, though the picture
/// for the screens is; and both keep to the bounds.
#[test]
fn pixels_as_stored_are_not_turned_and_keep_to_the_bounds() {
    let mut photo = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new(&mut photo);
    encoder.write_image(&[90; 40 * 20 * 3], 40, 20, ColorType::Rgb8.into()).expect("a JPEG");
    // One entry, "orientation": 6, a quarter turn.
    let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
    let mut part = vec![0xFF, 0xE1];
    part.extend((exif.len() as u16 + 2).to_be_bytes());
    part.append(&mut exif);
    photo.splice(2..2, part);
    let source = || Cursor::new(photo.as_slice());
    let free = bounds(MOST_PIXELS, 256 * MB);
    let size = |picture: DynamicImage| (picture.width(), picture.height());
    assert_eq!(stored_size(source(), &free), Ok((40, 20)));
    assert_eq!(pixels(source(), 0, Way::Stored, &free).map(size), Ok((40, 20)));
    assert_eq!(pixels(source(), 10, Way::Stored, &free).map(size), Ok((10, 5)));
    assert_eq!(pixels(source(), 0, Way::Up, &free).map(size), Ok((20, 40)));
    let few = bounds(700, 256 * MB);
    assert!(matches!(stored_size(source(), &few), Err(Refused::TooLarge { width: 40, height: 20, .. })));
    assert!(matches!(pixels(source(), 0, Way::Stored, &few), Err(Refused::TooLarge { .. })));
}
