//! A check, in pixels, of a fill and its key with a video on the plane under the slide's,
//! outside the app: what the display controller makes of the planes a see-through screen and
//! its key are set to (`sp_kms`'s `Flips::commit`), composed on the pipeline that ends in the
//! card's writeback connector and captured into memory.
//!
//! ```text
//! keyed_video_check OUT_FOLDER
//! ```
//!
//! For each state (a slide over the video; steps of a dissolve in which the video comes, goes,
//! and of one between two slides over it) it captures:
//! - the fill with a white video on the lower plane, and with no video;
//! - the key (white where the video is, at the video plane's alpha, under the slide's mirror),
//!   and the mirror alone.
//!
//! What the video adds to the fill, pixel by pixel, is then how much of the video shows there;
//! what the white adds to the key is how much the key says of it. The check passes when the
//! two are the same at every pixel (to within one step of 255: the two are rounded apart), and
//! both begin and end at the video's rectangle to the pixel. It also writes the captures of
//! the half-way step with a picture for a video, to look at.
//!
//! The video is 1440 x 1080 fitted inside a place smaller than the display, so it is scaled
//! and all four of its edges are inside the picture. The writeback connector has a pipeline
//! of its own: this checks the controller's composition of the planes' states, not the signal
//! on HDMI. It takes the card, so it runs where nothing else draws on it.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("keyed_video_check runs on Linux only");
}

#[cfg(target_os = "linux")]
fn main() {
    match linux::run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(2),
        Err(e) => {
            eprintln!("keyed_video_check: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::os::fd::{AsFd, BorrowedFd};
    use std::path::Path;
    use std::time::Duration;

    use drm::buffer::{Buffer as _, DrmFourcc, DrmModifier, PlanarBuffer};
    use drm::control::dumbbuffer::DumbBuffer;
    use drm::control::{AtomicCommitFlags, Device as _, FbCmd2Flags, ResourceHandle, property};
    use sp_kms::Card;
    use sp_kms::plan::{self, Mix, Rows, SOLID};

    const W: usize = 1920;
    const H: usize = 1080;
    const VIDEO: (u32, u32) = (1440, 1080);

    /// The card's own open device, for the calls the crate has no need of itself.
    struct Dev<'a>(BorrowedFd<'a>);

    impl AsFd for Dev<'_> {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0
        }
    }
    impl drm::Device for Dev<'_> {}
    impl drm::control::Device for Dev<'_> {}

    fn other(said: impl Into<String>) -> io::Error {
        io::Error::other(said.into())
    }

    type Named = Vec<(String, property::Info, u64)>;

    fn properties<H: ResourceHandle>(dev: &Dev<'_>, handle: H) -> io::Result<Named> {
        let set = dev.get_properties(handle)?;
        let mut named = Vec::new();
        for (&id, &value) in &set {
            let info = dev.get_property(id)?;
            named.push((info.name().to_string_lossy().into_owned(), info, value));
        }
        Ok(named)
    }

    fn id_of(named: &Named, name: &str) -> io::Result<u32> {
        named
            .iter()
            .find(|(has, ..)| has == name)
            .map(|(_, info, _)| info.handle().into())
            .ok_or_else(|| other(format!("no {name} property")))
    }

    fn choice(named: &Named, name: &str, wanted: &str) -> io::Result<(u32, u64)> {
        let (_, info, _) =
            named.iter().find(|(has, ..)| has == name).ok_or_else(|| other(format!("no {name} property")))?;
        let property::ValueType::Enum(values) = info.value_type() else {
            return Err(other(format!("{name} is no choice")));
        };
        let (_, names) = values.values();
        let value = names.iter().find(|has| has.name().to_bytes() == wanted.as_bytes()).map(|has| has.value());
        Ok((info.handle().into(), value.ok_or_else(|| other(format!("{name} has no {wanted}")))?))
    }

    /// NV12 in one buffer of bytes: lines of `size.0`, then the colour pairs.
    struct Nv12(DumbBuffer, (u32, u32));

    impl PlanarBuffer for Nv12 {
        fn size(&self) -> (u32, u32) {
            self.1
        }
        fn format(&self) -> DrmFourcc {
            DrmFourcc::Nv12
        }
        fn modifier(&self) -> Option<DrmModifier> {
            None
        }
        fn pitches(&self) -> [u32; 4] {
            [self.1.0, self.1.0, 0, 0]
        }
        fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
            [Some(self.0.handle()), Some(self.0.handle()), None, None]
        }
        fn offsets(&self) -> [u32; 4] {
            [0, self.1.0 * self.1.1, 0, 0]
        }
    }

    /// A buffer of four-byte pixels as a framebuffer of a format.
    struct Whole<'a>(&'a DumbBuffer, DrmFourcc);

    impl PlanarBuffer for Whole<'_> {
        fn size(&self) -> (u32, u32) {
            self.0.size()
        }
        fn format(&self) -> DrmFourcc {
            self.1
        }
        fn modifier(&self) -> Option<DrmModifier> {
            None
        }
        fn pitches(&self) -> [u32; 4] {
            [self.0.pitch(), 0, 0, 0]
        }
        fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
            [Some(self.0.handle()), None, None, None]
        }
        fn offsets(&self) -> [u32; 4] {
            [0; 4]
        }
    }

    /// An atomic commit's lists (an object's properties one after another).
    #[derive(Default)]
    struct Request(Vec<u32>, Vec<u32>, Vec<u32>, Vec<u64>);

    impl Request {
        fn set(&mut self, object: u32, property: u32, value: u64) {
            if self.0.last() == Some(&object) {
                *self.1.last_mut().expect("a count") += 1;
            } else {
                self.0.push(object);
                self.1.push(1);
            }
            self.2.push(property);
            self.3.push(value);
        }

        fn commit(&mut self, dev: &Dev<'_>) -> io::Result<()> {
            let flags = AtomicCommitFlags::ALLOW_MODESET.bits();
            drm_ffi::mode::atomic_commit(dev.as_fd(), flags, &mut self.0, &mut self.1, &mut self.2, &mut self.3)
        }
    }

    /// A plane of the writeback pipeline, with its properties.
    struct Plane {
        id: u32,
        named: Named,
    }

    /// What a plane is set to: a framebuffer, its place (as `sp_kms` gives it) and its alpha.
    #[derive(Clone, Copy)]
    struct Set {
        fb: u32,
        place: [u64; 8],
        alpha: u16,
    }

    /// The pipeline and its two planes, and the buffer it writes its frames into.
    struct Bench<'a> {
        dev: Dev<'a>,
        connector: (u32, Named),
        crtc: (u32, Named),
        mode: u64,
        below: Plane,
        above: Plane,
        capture: DumbBuffer,
        capture_fb: u32,
    }

    impl Bench<'_> {
        /// Composes the two planes so (`None`: the plane is off) and gives the frame's rows of
        /// four bytes a pixel: blue, green, red, nothing.
        fn compose(&mut self, below: Option<Set>, above: Option<Set>) -> io::Result<Vec<u8>> {
            let mut request = Request::default();
            let (connector, crtc) = (self.connector.0, self.crtc.0);
            request.set(connector, id_of(&self.connector.1, "CRTC_ID")?, u64::from(crtc));
            request.set(connector, id_of(&self.connector.1, "WRITEBACK_FB_ID")?, u64::from(self.capture_fb));
            request.set(crtc, id_of(&self.crtc.1, "MODE_ID")?, self.mode);
            request.set(crtc, id_of(&self.crtc.1, "ACTIVE")?, 1);
            for (plane, set, zpos) in [(&self.below, below, 1), (&self.above, above, 2)] {
                let Some(set) = set else {
                    request.set(plane.id, id_of(&plane.named, "FB_ID")?, 0);
                    request.set(plane.id, id_of(&plane.named, "CRTC_ID")?, 0);
                    continue;
                };
                request.set(plane.id, id_of(&plane.named, "FB_ID")?, u64::from(set.fb));
                request.set(plane.id, id_of(&plane.named, "CRTC_ID")?, u64::from(crtc));
                let names = ["SRC_X", "SRC_Y", "SRC_W", "SRC_H", "CRTC_X", "CRTC_Y", "CRTC_W", "CRTC_H"];
                for (at, property) in names.iter().enumerate() {
                    request.set(plane.id, id_of(&plane.named, property)?, set.place[at]);
                }
                request.set(plane.id, id_of(&plane.named, "alpha")?, u64::from(set.alpha));
                request.set(plane.id, id_of(&plane.named, "zpos")?, zpos);
                // As the screens set them: colours multiplied by their alpha, BT.709, limited.
                let blend = choice(&plane.named, "pixel blend mode", "Pre-multiplied")?;
                request.set(plane.id, blend.0, blend.1);
                let encoding = choice(&plane.named, "COLOR_ENCODING", "ITU-R BT.709 YCbCr")?;
                let range = choice(&plane.named, "COLOR_RANGE", "YCbCr limited range")?;
                request.set(plane.id, encoding.0, encoding.1);
                request.set(plane.id, range.0, range.1);
            }
            request.commit(&self.dev)?;
            // (The frame is written at the pipeline's next refresh.)
            std::thread::sleep(Duration::from_millis(200));
            let pitch = self.capture.pitch() as usize;
            let map = self.dev.map_dumb_buffer(&mut self.capture)?;
            let mut pixels = Vec::with_capacity(W * H * 4);
            for row in 0..H {
                pixels.extend_from_slice(&map[row * pitch..row * pitch + W * 4]);
            }
            Ok(pixels)
        }

        /// A buffer of the display's size holding `pixels` (red, green, blue, alpha), read
        /// with its alphas (`alpha`) or without.
        fn picture(&self, pixels: &[u8], alpha: bool) -> io::Result<u32> {
            let format = if alpha { DrmFourcc::Abgr8888 } else { DrmFourcc::Xbgr8888 };
            let mut buffer = self.dev.create_dumb_buffer((W as u32, H as u32), format, 32)?;
            let pitch = buffer.pitch() as usize;
            let mut map = self.dev.map_dumb_buffer(&mut buffer)?;
            plan::copy_rows(pixels, &mut map, W, H, pitch, false);
            drop(map);
            Ok(self.dev.add_planar_framebuffer(&Whole(&buffer, format), FbCmd2Flags::empty())?.into())
        }

        /// A video's picture as NV12: `luma` gives each pixel's, the colour pairs are grey.
        fn video(&self, luma: impl Fn(usize, usize) -> u8) -> io::Result<u32> {
            let (w, h) = (VIDEO.0 as usize, VIDEO.1 as usize);
            let mut buffer = self.dev.create_dumb_buffer((VIDEO.0, VIDEO.1 * 3 / 2), DrmFourcc::R8, 8)?;
            if buffer.pitch() as usize != w {
                return Err(other(format!("the card's lines are {} bytes for {w}", buffer.pitch())));
            }
            let mut map = self.dev.map_dumb_buffer(&mut buffer)?;
            for y in 0..h {
                for x in 0..w {
                    map[y * w + x] = luma(x, y);
                }
            }
            map[w * h..w * h * 3 / 2].fill(128);
            drop(map);
            Ok(self.dev.add_planar_framebuffer(&Nv12(buffer, VIDEO), FbCmd2Flags::empty())?.into())
        }

        fn off(&mut self) {
            let mut request = Request::default();
            let ids =
                (id_of(&self.connector.1, "CRTC_ID"), id_of(&self.crtc.1, "MODE_ID"), id_of(&self.crtc.1, "ACTIVE"));
            if let (Ok(connector), Ok(mode), Ok(active)) = ids {
                request.set(self.connector.0, connector, 0);
                request.set(self.crtc.0, mode, 0);
                request.set(self.crtc.0, active, 0);
            }
            for plane in [&self.below, &self.above] {
                if let (Ok(fb), Ok(crtc)) = (id_of(&plane.named, "FB_ID"), id_of(&plane.named, "CRTC_ID")) {
                    request.set(plane.id, fb, 0);
                    request.set(plane.id, crtc, 0);
                }
            }
            let _ = request.commit(&self.dev);
        }
    }

    /// A slide painted on clear, colours multiplied by their alpha: a bar across the lower
    /// third whose left part is solid and whose right part is half clear, with soft ends, and
    /// a solid block that crosses the video's left edge. `shift` moves it all, for a second slide.
    fn slide(shift: usize, tint: [u8; 3]) -> Vec<u8> {
        let mut pixels = vec![0u8; W * H * 4];
        let mut put = |x: usize, y: usize, alpha: u32| {
            let at = (y * W + x) * 4;
            for (channel, value) in tint.iter().enumerate() {
                pixels[at + channel] = (u32::from(*value) * alpha / 255) as u8;
            }
            pixels[at + 3] = alpha as u8;
        };
        for y in 700 + shift..860 + shift {
            for x in 200..1700 {
                // Soft ends over 64 pixels; half clear right of the middle.
                let ramp = (x - 200).min(1699 - x).min(63) as u32 * 255 / 63;
                let most = if x < 960 { 255 } else { 128 };
                put(x, y, ramp.min(most));
            }
        }
        for y in 300 + shift..420 + shift {
            for x in 260..420 {
                put(x, y, 255);
            }
        }
        pixels
    }

    /// One state of the planes: its name, the slide plane's picture and its key mirror, and
    /// the video plane's alpha.
    struct State {
        name: String,
        top: Vec<u8>,
        mirror: Vec<u8>,
        video_alpha: u16,
    }

    fn mixed(name: String, from: &[u8], to: &[u8], mix: Mix, video_alpha: u16) -> State {
        let (mut top, mut mirror) = (vec![0u8; W * H * 4], vec![0u8; W * H * 4]);
        plan::mix_rows(from, to, &mut top, Rows { w: W, h: H, pitch: W * 4, swap: false }, mix);
        plan::mirror_mix_rows(from, to, &mut mirror, W, H, W * 4, mix);
        State { name, top, mirror, video_alpha }
    }

    /// Where a capture differs from another by more than `least` in its red: the pixels'
    /// bounding box (left, top, right, bottom, the last two past the end), and how many.
    fn differs(with: &[u8], without: &[u8], least: i32) -> (Option<[usize; 4]>, usize) {
        let (mut found, mut count) = (None::<[usize; 4]>, 0);
        for y in 0..H {
            for x in 0..W {
                let at = (y * W + x) * 4 + 2;
                if i32::from(with[at]) - i32::from(without[at]) > least {
                    count += 1;
                    found = Some(match found {
                        None => [x, y, x + 1, y + 1],
                        Some([l, t, r, b]) => [l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)],
                    });
                }
            }
        }
        (found, count)
    }

    pub(super) fn run() -> io::Result<bool> {
        let out = std::env::args().nth(1).ok_or_else(|| other("usage: keyed_video_check OUT_FOLDER"))?;
        std::fs::create_dir_all(&out)?;
        let card = Card::open()?;
        let dev = Dev(card.as_fd());
        // (DRM_CLIENT_CAP_WRITEBACK_CONNECTORS: the writeback connector is listed from now on.)
        drm_ffi::set_capability(dev.as_fd(), 5, true)?;
        let resources = dev.resource_handles()?;
        let mut writeback = None;
        let mut mode = None;
        for &handle in resources.connectors() {
            let info = dev.get_connector(handle, false)?;
            let named = properties(&dev, handle)?;
            if named.iter().any(|(name, ..)| name == "WRITEBACK_FB_ID") {
                let crtcs: Vec<_> = info
                    .encoders()
                    .iter()
                    .filter_map(|&encoder| dev.get_encoder(encoder).ok())
                    .flat_map(|encoder| resources.filter_crtcs(encoder.possible_crtcs()))
                    .collect();
                writeback = writeback.or(Some((handle, named, crtcs)));
            } else if mode.is_none() {
                mode = info.modes().iter().find(|mode| mode.size() == (W as u16, H as u16)).copied();
            }
        }
        let (connector, connector_named, crtcs) =
            writeback.ok_or_else(|| other("the card has no writeback connector"))?;
        let mode = mode.ok_or_else(|| other("no display offers a 1920 x 1080 mode to borrow"))?;
        let crtc = *crtcs.first().ok_or_else(|| other("no pipeline for the writeback connector"))?;
        // Two planes this pipeline can show, on no pipeline now, whose order can be set.
        let mut planes = Vec::new();
        for handle in dev.plane_handles()? {
            let info = dev.get_plane(handle)?;
            let named = properties(&dev, handle)?;
            let fits = resources.filter_crtcs(info.possible_crtcs()).contains(&crtc);
            let ordered = named.iter().any(|(name, info, _)| name == "zpos" && info.mutable());
            let video = info.formats().contains(&(DrmFourcc::Nv12 as u32));
            if fits && ordered && video && info.crtc().is_none() && planes.len() < 2 {
                planes.push(Plane { id: handle.into(), named });
            }
        }
        let (Some(above), Some(below)) = (planes.pop(), planes.pop()) else {
            return Err(other("no two free planes on the writeback pipeline"));
        };
        let capture = dev.create_dumb_buffer((W as u32, H as u32), DrmFourcc::Xrgb8888, 32)?;
        let capture_fb = dev.add_planar_framebuffer(&Whole(&capture, DrmFourcc::Xrgb8888), FbCmd2Flags::empty())?;
        let property::Value::Blob(blob) = dev.create_property_blob(&mode)? else {
            return Err(other("the mode could not be handed to the driver"));
        };
        println!(
            "writeback connector {}, pipeline {}, planes {} under {}",
            u32::from(connector),
            u32::from(crtc),
            below.id,
            above.id
        );
        let crtc_named = properties(&dev, crtc)?;
        let mut bench = Bench {
            dev,
            connector: (connector.into(), connector_named),
            crtc: (crtc.into(), crtc_named),
            mode: blob,
            below,
            above,
            capture,
            capture_fb: capture_fb.into(),
        };
        let passed = check(&mut bench, Path::new(&out));
        bench.off();
        passed
    }

    fn check(bench: &mut Bench<'_>, out: &Path) -> io::Result<bool> {
        // The video: fitted inside a place smaller than the display, as the screens place it.
        let placed = plan::place(VIDEO, plan::Fit::Fit, [100, 60, 1720, 960]).ok_or_else(|| other("no place"))?;
        let [source, onto] = [placed.source, placed.onto].map(|side| side.map(u64::from));
        let place = [source[0], source[1], source[2], source[3], onto[0], onto[1], onto[2], onto[3]];
        let rect = [onto[0] as usize, onto[1] as usize, (onto[0] + onto[2]) as usize, (onto[1] + onto[3]) as usize];
        println!("the video's rectangle on the display: x {} to {}, y {} to {}", rect[0], rect[2], rect[1], rect[3]);
        // (White unscaled where the video is, as `Flips::commit` lays the key's.)
        let white_place = [0, 0, onto[2] << 16, onto[3] << 16, onto[0], onto[1], onto[2], onto[3]];
        let whole = [0, 0, (W as u64) << 16, (H as u64) << 16, 0, 0, W as u64, H as u64];
        // White as a video says it (limited range), and a picture to look at.
        let white_video = bench.video(|_, _| 235)?;
        let picture_video = bench.video(|x, y| 16 + (((x / 8) ^ (y / 8)) % 2 * 60 + (x * 150 / 1440)) as u8)?;
        let white = bench.picture(&vec![255u8; W * H * 4], false)?;

        let (first, second) = (slide(0, [255, 220, 40]), slide(90, [60, 200, 255]));
        // A whole picture painted on clear, with no video in it: what a dissolve in which the
        // video comes starts from, and one in which it goes ends at.
        let without = slide(180, [255, 255, 255]);
        let plain = |name: &str, picture: &[u8]| {
            let mut mirror = vec![0u8; W * H * 4];
            plan::mirror_rows(picture, W * 4, &mut mirror, W, H, W * 4);
            State { name: name.to_owned(), top: picture.to_vec(), mirror, video_alpha: SOLID }
        };
        let mut states = vec![plain("a slide over the video", &first)];
        for quarter in 1..4u8 {
            let t = f32::from(quarter) / 4.0;
            let (mix, alpha) = plan::video_comes(1.0 - t, t, [0.0; 3]).ok_or_else(|| other("no mix"))?;
            states.push(mixed(format!("the video comes, {quarter}/4"), &without, &first, mix, alpha));
        }
        for quarter in 1..4u8 {
            let t = f32::from(quarter) / 4.0;
            let (mix, alpha) = plan::video_goes(1.0 - t, t, [0.0; 3]).ok_or_else(|| other("no mix"))?;
            states.push(mixed(format!("the video goes, {quarter}/4"), &first, &without, mix, alpha));
        }
        let (mix, alpha) = plan::over_video(0.5, 0.5, [0.0; 3]).ok_or_else(|| other("no mix"))?;
        states.push(mixed("two slides over the video, 2/4".to_owned(), &first, &second, mix, alpha));

        // (The first frame after the pipeline is lit is written before its planes show: one
        // is composed and let go.)
        bench.compose(Some(Set { fb: white, place: whole, alpha: SOLID }), None)?;
        let mut passed = true;
        for (number, state) in states.iter().enumerate() {
            let top = bench.picture(&state.top, true)?;
            let mirror = bench.picture(&state.mirror, true)?;
            let above = |fb: u32| Some(Set { fb, place: whole, alpha: SOLID });
            let video = |fb: u32, place: [u64; 8]| Some(Set { fb, place, alpha: state.video_alpha });
            let fill = bench.compose(video(white_video, place), above(top))?;
            let fill_bare = bench.compose(None, above(top))?;
            let key = bench.compose(video(white, white_place), above(mirror))?;
            let key_bare = bench.compose(None, above(mirror))?;
            // What the video adds to the fill and the white adds to the key, pixel by pixel.
            let (mut widest, mut beyond_one, mut outside) = (0i32, 0usize, 0usize);
            for y in 0..H {
                for x in 0..W {
                    let at = (y * W + x) * 4 + 2;
                    let in_fill = i32::from(fill[at]) - i32::from(fill_bare[at]);
                    let in_key = i32::from(key[at]) - i32::from(key_bare[at]);
                    let apart = (in_fill - in_key).abs();
                    widest = widest.max(apart);
                    beyond_one += usize::from(apart > 1);
                    let inside = x >= rect[0] && x < rect[2] && y >= rect[1] && y < rect[3];
                    outside += usize::from(!inside && (in_fill != 0 || in_key != 0));
                }
            }
            let (fill_box, fill_count) = differs(&fill, &fill_bare, 0);
            let (key_box, key_count) = differs(&key, &key_bare, 0);
            let ok = beyond_one == 0 && outside == 0 && fill_box == key_box && fill_box == Some(rect);
            passed &= ok;
            println!(
                "{}: {} — video plane alpha {}; the video shows in {fill_count} pixels of the fill, box {fill_box:?}; \
                 the key is whiter for it in {key_count} pixels, box {key_box:?}; the two differ by at most {widest} of \
                 255 ({beyond_one} pixels by more than 1); {outside} pixels changed outside the video's rectangle",
                if ok { "PASS" } else { "FAIL" },
                state.name,
                state.video_alpha,
            );
            // The half-way steps and the slide at rest, to look at: with a picture for a video.
            if number == 0 || state.name.ends_with("2/4") {
                let seen = bench.compose(video(picture_video, place), above(top))?;
                for (kind, pixels) in [("fill", &seen), ("key", &key)] {
                    let file = out.join(format!("{number}-{kind}-1920x1080.bgr0"));
                    std::fs::write(&file, pixels)?;
                }
            }
        }
        println!("{}", if passed { "ALL PASS" } else { "SOME FAILED" });
        Ok(passed)
    }
}
