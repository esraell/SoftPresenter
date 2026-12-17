//! A check of what the display controller makes of a video's picture on a plane, outside the
//! app: one picture of a video is put on a plane of the pipeline that ends in the card's
//! writeback connector, 1920 x 1080 from the picture's own size, and the composed frame is
//! captured into memory and written to a file, once read as BT.709 and once as BT.601. Beside
//! it goes the picture's own bytes (NV12, the shown part). Compared with FFmpeg's decode of the
//! same picture, they say whether the crop (1088 decoded lines of which 1080 are shown), the
//! place of the colour pairs and the colours are right.
//!
//! ```text
//! writeback_check VIDEO PICTURE OUT_FOLDER [--software | --three-planes]
//! ```
//!
//! The picture comes from the computer's own H.264 decoder (a Raspberry Pi 4's), as the app
//! shows it; with `--software` FFmpeg decodes it into a buffer of the card's, as the app reads
//! FFmpeg's pictures in two planes (NV12), and with `--three-planes` as it reads them in three
//! (FFmpeg's own decoders' yuv420p, laid out as the crate's `Yuv420` framebuffer is): the two
//! captures of one picture are then the same, byte for byte, if the controller reads both
//! layouts alike. The writeback connector has a pipeline of its own: this checks the
//! controller's composition of a plane set like the screen's, not the signal on HDMI. It takes
//! the card, so it runs where nothing else draws on it.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("writeback_check runs on Linux only");
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = linux::run() {
        eprintln!("writeback_check: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{self, Read};
    use std::os::fd::{AsFd, BorrowedFd};
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use drm::buffer::{Buffer as _, DrmFourcc, DrmModifier, PlanarBuffer};
    use drm::control::dumbbuffer::DumbBuffer;
    use drm::control::{AtomicCommitFlags, Device as _, FbCmd2Flags, ResourceHandle, property};
    use sp_kms::{Card, ChipDecoder};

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

    /// An object's properties: name, id, value now.
    fn properties<H: ResourceHandle>(dev: &Dev<'_>, handle: H) -> io::Result<Vec<(String, property::Info, u64)>> {
        let set = dev.get_properties(handle)?;
        let mut named = Vec::new();
        for (&id, &value) in &set {
            let info = dev.get_property(id)?;
            named.push((info.name().to_string_lossy().into_owned(), info, value));
        }
        Ok(named)
    }

    fn id_of(named: &[(String, property::Info, u64)], name: &str) -> io::Result<u32> {
        named
            .iter()
            .find(|(has, ..)| has == name)
            .map(|(_, info, _)| info.handle().into())
            .ok_or_else(|| other(format!("no {name} property")))
    }

    /// The value of a property that is a choice among names, for the name wanted.
    fn choice(named: &[(String, property::Info, u64)], name: &str, wanted: &str) -> io::Result<(u32, u64)> {
        let (_, info, _) =
            named.iter().find(|(has, ..)| has == name).ok_or_else(|| other(format!("no {name} property")))?;
        let property::ValueType::Enum(values) = info.value_type() else {
            return Err(other(format!("{name} is no choice")));
        };
        let (_, names) = values.values();
        let value = names.iter().find(|has| has.name().to_bytes() == wanted.as_bytes()).map(|has| has.value());
        Ok((info.handle().into(), value.ok_or_else(|| other(format!("{name} has no {wanted}")))?))
    }

    /// NV12 in one buffer of bytes: lines of `size.0`, the colour pairs at `chroma_at`.
    struct Nv12(DumbBuffer, (u32, u32), u32);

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
            [0, self.2, 0, 0]
        }
    }

    /// The same picture in three planes in one buffer of bytes: lines of `size.0`, then each
    /// colour value's plane, half as wide and half as high (as `sp_kms`'s own is laid out).
    struct Yuv420(DumbBuffer, (u32, u32));

    impl PlanarBuffer for Yuv420 {
        fn size(&self) -> (u32, u32) {
            self.1
        }
        fn format(&self) -> DrmFourcc {
            DrmFourcc::Yuv420
        }
        fn modifier(&self) -> Option<DrmModifier> {
            None
        }
        fn pitches(&self) -> [u32; 4] {
            [self.1.0, self.1.0.div_ceil(2), self.1.0.div_ceil(2), 0]
        }
        fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
            [Some(self.0.handle()), Some(self.0.handle()), Some(self.0.handle()), None]
        }
        fn offsets(&self) -> [u32; 4] {
            let (luma, colour) = (self.1.0 * self.1.1, self.1.0.div_ceil(2) * self.1.1.div_ceil(2));
            [0, luma, luma + colour, 0]
        }
    }

    /// The capture's buffer as a framebuffer of four-byte pixels.
    struct Whole<'a>(&'a DumbBuffer);

    impl PlanarBuffer for Whole<'_> {
        fn size(&self) -> (u32, u32) {
            self.0.size()
        }
        fn format(&self) -> DrmFourcc {
            DrmFourcc::Xrgb8888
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

    /// A decoder's picture for the check: its framebuffer, its size, the shown part of its
    /// bytes as NV12 with no padding, and the picture itself (kept while it is on the plane).
    type FromChip = (u32, (u32, u32), Vec<u8>, sp_kms::ChipPicture);

    /// Picture number `wanted` (from 0) of a video from the computer's own decoder.
    fn from_chip(card: &Card, path: &str, wanted: u64) -> io::Result<FromChip> {
        let mut ffmpeg = Command::new("ffmpeg");
        ffmpeg
            .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i", path])
            .args(["-map", "0:v:0", "-an", "-sn", "-dn", "-c:v", "copy"])
            .args(["-bsf:v", "h264_mp4toannexb,h264_metadata=aud=insert", "-f", "h264", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        let mut child = ffmpeg.spawn()?;
        let mut stream = Vec::new();
        child.stdout.take().ok_or_else(|| other("no pipe"))?.read_to_end(&mut stream)?;
        let _ = child.wait();
        // Access units: from one delimiter (NAL type 9) to the next.
        let mut starts = Vec::new();
        let mut at = 0;
        while at + 4 < stream.len() {
            if stream[at] == 0 && stream[at + 1] == 0 && stream[at + 2] == 1 && stream[at + 3] & 0x1f == 9 {
                starts.push(if at > 0 && stream[at - 1] == 0 { at - 1 } else { at });
                at += 3;
            }
            at += 1;
        }
        starts.push(stream.len());
        let mut decoder = ChipDecoder::open(card)?;
        let (mut next, mut pictures, began) = (0, 0u64, Instant::now());
        loop {
            while next + 1 < starts.len()
                && decoder.feed(&stream[starts[next]..starts[next + 1]], next as i64 * 1000)?
            {
                next += 1;
            }
            if next + 1 >= starts.len() {
                decoder.finish()?;
            }
            match decoder.picture()? {
                Some(picture) if pictures == wanted => {
                    let layout = picture.layout;
                    let (w, h) = (layout.size.0 as usize, layout.size.1 as usize);
                    let pitch = layout.pitch as usize;
                    let bytes = picture.bytes();
                    let mut shown = Vec::with_capacity(w * h * 3 / 2);
                    for row in 0..h {
                        shown.extend_from_slice(&bytes[row * pitch..row * pitch + w]);
                    }
                    for row in 0..h / 2 {
                        let from = layout.chroma_at + row * pitch;
                        shown.extend_from_slice(&bytes[from..from + w]);
                    }
                    eprintln!("picture {wanted} of the decoder's: {layout:?}, time {} ms", picture.micros / 1000);
                    let fb = card.chip_buffer(picture.slot()).and_then(|buffer| buffer.framebuffer());
                    let fb = fb.ok_or_else(|| other("no framebuffer for the decoder's picture"))?;
                    // (The decoder goes; the picture and its framebuffer stay while this is kept.)
                    return Ok((fb, layout.size, shown, picture));
                }
                Some(_) => pictures += 1,
                None if decoder.ended() => return Err(other(format!("the video has only {pictures} pictures"))),
                None if began.elapsed() > Duration::from_secs(20) => return Err(other("no picture in 20 s")),
                None => decoder.wait(Duration::from_millis(2))?,
            }
        }
    }

    /// Picture number `wanted` decoded by FFmpeg as NV12 (or, `three`, as its decoder's own
    /// three planes), in a buffer of the card's.
    fn from_ffmpeg(dev: &Dev<'_>, path: &str, wanted: u64, three: bool) -> io::Result<(u32, (u32, u32), Vec<u8>)> {
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height"])
            .args(["-of", "csv=p=0:s=x", path])
            .output()?;
        let said = String::from_utf8_lossy(&probe.stdout);
        let (w, h) = said.trim().split_once('x').ok_or_else(|| other("ffprobe gave no size"))?;
        let (w, h): (u32, u32) = (w.parse().map_err(|_| other("width"))?, h.parse().map_err(|_| other("height"))?);
        let out = Command::new("ffmpeg")
            .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i", path])
            .args(["-vf", &format!("select=eq(n\\,{wanted})"), "-frames:v", "1"])
            .args(["-pix_fmt", if three { "yuv420p" } else { "nv12" }, "-f", "rawvideo", "pipe:1"])
            .output()?;
        let len = (w * h * 3 / 2) as usize;
        if out.stdout.len() != len {
            return Err(other(format!("FFmpeg gave {} bytes, not {len}", out.stdout.len())));
        }
        let mut buffer = dev.create_dumb_buffer((w, h + h.div_ceil(2)), DrmFourcc::R8, 8)?;
        let pitch = buffer.pitch() as usize;
        let mut map = dev.map_dumb_buffer(&mut buffer)?;
        if pitch != w as usize {
            return Err(other(format!("the card's lines are {pitch} bytes for {w}")));
        }
        // (FFmpeg's bytes as they come, as the app reads them into the card's memory.)
        map[..len].copy_from_slice(&out.stdout);
        drop(map);
        let fb = if three {
            dev.add_planar_framebuffer(&Yuv420(buffer, (w, h)), FbCmd2Flags::empty())?
        } else {
            dev.add_planar_framebuffer(&Nv12(buffer, (w, h), w * h), FbCmd2Flags::empty())?
        };
        Ok((fb.into(), (w, h), out.stdout))
    }

    pub(super) fn run() -> io::Result<()> {
        let mut args = std::env::args().skip(1);
        let usage = "usage: writeback_check VIDEO PICTURE OUT_FOLDER [--software | --three-planes]";
        let path = args.next().ok_or_else(|| other(usage))?;
        let wanted: u64 = args.next().and_then(|n| n.parse().ok()).ok_or_else(|| other(usage))?;
        let out = args.next().ok_or_else(|| other(usage))?;
        let road = args.next();
        let three = road.as_deref() == Some("--three-planes");
        let software = three || road.as_deref() == Some("--software");
        let card = Card::open()?;
        let dev = Dev(card.as_fd());
        // (DRM_CLIENT_CAP_WRITEBACK_CONNECTORS: the writeback connector is listed from now on.)
        drm_ffi::set_capability(dev.as_fd(), 5, true)?;
        let resources = dev.resource_handles()?;

        // The writeback connector, the pipeline it can be driven from, and a 1920 x 1080 mode
        // (any display's: the writeback connector has none of its own).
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
                writeback = Some((handle, named, crtcs));
            } else if mode.is_none() {
                mode = info.modes().iter().find(|mode| mode.size() == (1920, 1080)).copied();
            }
        }
        let (connector, connector_named, crtcs) =
            writeback.ok_or_else(|| other("the card has no writeback connector"))?;
        let mode = mode.ok_or_else(|| other("no display offers a 1920 x 1080 mode to borrow"))?;
        let crtc = *crtcs.first().ok_or_else(|| other("no pipeline for the writeback connector"))?;
        let crtc_named = properties(&dev, crtc)?;
        eprintln!("writeback connector {}, pipeline {}", u32::from(connector), u32::from(crtc));

        // A plane this pipeline can show that takes NV12 and is on no pipeline now.
        let mut plane = None;
        for handle in dev.plane_handles()? {
            let info = dev.get_plane(handle)?;
            let fits = resources.filter_crtcs(info.possible_crtcs()).contains(&crtc);
            let wanted = if three { DrmFourcc::Yuv420 } else { DrmFourcc::Nv12 };
            if fits && info.crtc().is_none() && info.formats().contains(&(wanted as u32)) {
                plane = Some((handle, properties(&dev, handle)?));
                break;
            }
        }
        let (plane, plane_named) = plane.ok_or_else(|| other("no free plane takes NV12 on the writeback pipeline"))?;

        let (fb, size, shown, _kept) = if software {
            let (fb, size, shown) = from_ffmpeg(&dev, &path, wanted, three)?;
            (fb, size, shown, None)
        } else {
            let (fb, size, shown, picture) = from_chip(&card, &path, wanted)?;
            (fb, size, shown, Some(picture))
        };
        std::fs::create_dir_all(&out)?;
        let road = if three {
            "three"
        } else if software {
            "ffmpeg"
        } else {
            "chip"
        };
        let layout = if three { "yuv420p" } else { "nv12" };
        std::fs::write(Path::new(&out).join(format!("picture-{road}-{}x{}.{layout}", size.0, size.1)), &shown)?;

        let mut capture = dev.create_dumb_buffer((1920, 1080), DrmFourcc::Xrgb8888, 32)?;
        let capture_fb = dev.add_planar_framebuffer(&Whole(&capture), FbCmd2Flags::empty())?;
        let property::Value::Blob(blob) = dev.create_property_blob(&mode)? else {
            return Err(other("the mode could not be handed to the driver"));
        };
        let (plane_id, crtc_id, connector_id) = (u32::from(plane), u32::from(crtc), u32::from(connector));
        let range = choice(&plane_named, "COLOR_RANGE", "YCbCr limited range")?;
        for (name, standard) in [("bt709", "ITU-R BT.709 YCbCr"), ("bt601", "ITU-R BT.601 YCbCr")] {
            let encoding = choice(&plane_named, "COLOR_ENCODING", standard)?;
            let mut request = Request::default();
            request.set(connector_id, id_of(&connector_named, "CRTC_ID")?, u64::from(crtc_id));
            request.set(connector_id, id_of(&connector_named, "WRITEBACK_FB_ID")?, u64::from(u32::from(capture_fb)));
            request.set(crtc_id, id_of(&crtc_named, "MODE_ID")?, blob);
            request.set(crtc_id, id_of(&crtc_named, "ACTIVE")?, 1);
            request.set(plane_id, id_of(&plane_named, "FB_ID")?, u64::from(fb));
            request.set(plane_id, id_of(&plane_named, "CRTC_ID")?, u64::from(crtc_id));
            let place = [0, 0, u64::from(size.0) << 16, u64::from(size.1) << 16, 0, 0, 1920, 1080];
            for (at, property) in
                ["SRC_X", "SRC_Y", "SRC_W", "SRC_H", "CRTC_X", "CRTC_Y", "CRTC_W", "CRTC_H"].iter().enumerate()
            {
                request.set(plane_id, id_of(&plane_named, property)?, place[at]);
            }
            request.set(plane_id, encoding.0, encoding.1);
            request.set(plane_id, range.0, range.1);
            request.commit(&dev)?;
            // (The frame is written at the pipeline's next refresh.)
            std::thread::sleep(Duration::from_millis(250));
            let pitch = capture.pitch() as usize;
            let map = dev.map_dumb_buffer(&mut capture)?;
            let mut pixels = Vec::with_capacity(1920 * 1080 * 4);
            for row in 0..1080 {
                pixels.extend_from_slice(&map[row * pitch..row * pitch + 1920 * 4]);
            }
            drop(map);
            let file = Path::new(&out).join(format!("writeback-{road}-{name}-1920x1080.bgr0"));
            std::fs::write(&file, &pixels)?;
            println!("{}", file.display());
        }
        // The pipeline off again.
        let mut request = Request::default();
        request.set(connector_id, id_of(&connector_named, "CRTC_ID")?, 0);
        request.set(crtc_id, id_of(&crtc_named, "MODE_ID")?, 0);
        request.set(crtc_id, id_of(&crtc_named, "ACTIVE")?, 0);
        request.set(plane_id, id_of(&plane_named, "FB_ID")?, 0);
        request.set(plane_id, id_of(&plane_named, "CRTC_ID")?, 0);
        let _ = request.commit(&dev);
        let _ = dev.destroy_framebuffer(capture_fb);
        let _ = dev.destroy_dumb_buffer(capture);
        Ok(())
    }
}
