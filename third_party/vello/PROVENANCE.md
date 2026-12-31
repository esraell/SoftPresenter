# Where this copy of Vello comes from, and what was changed

This folder is the `vello` crate, version 0.12.1, as published on crates.io on 2026-12-07
(<https://crates.io/crates/vello/0.12.1>, SHA-256 of the published file
`84afccdc4b167bcaceb71833070c7429d6903773bab2d05735506efdff77152d`), built from commit
`628e75b681b5b5710432fe6b474c252807ec7c19` of <https://github.com/linebender/vello>, where it
lives in `research/vello_research`. `.cargo_vcs_info.json` is the record crates.io ships with it.
The copy was first made from 0.12.0; "Updating", below, says how it was moved.

Vello is copyright the Vello Authors and licensed under Apache-2.0 OR MIT; both licences are
here as `LICENSE-APACHE` and `LICENSE-MIT`, unchanged. SoftPresenter's changes are offered
under the same two licences, so the folder stays usable on Vello's own terms.

The workspace's `Cargo.toml` puts this copy in place of the published crate with
`[patch.crates-io]`. `vello_encoding` and `vello_shaders` are still the published 0.12.1
crates, unchanged; no shader's source is changed. The shaders are compiled differently, though:
with bounds checks (see below).

## Why

Vello's compute stages write into scratch buffers (lines, tiles, segment counts, segments,
per-tile command lists) whose sizes must be set before a frame goes to the GPU. Vello 0.12
gives them constant sizes, "hand picked to accommodate the vello test scenes as well as
paris-30k" (`vello_encoding/src/config.rs`): about 165 MB, which every `Renderer` keeps for
good. It also never checks whether a frame outgrew them: such a frame is simply not drawn, and
`render_to_texture` still returns `Ok`.

For SoftPresenter that was wrong both ways. An ordinary slide needs a small part of that
memory, and the app has two renderers. And a slide full of small outlined text on a 4K screen
needs more lines and segments than the constants allow, so it was not drawn at all.

Upstream has nothing newer to move to: on 2026-11-20, `main` had the same constants and the
same unfinished check ("TODO: apply logic to determine whether we need to rerun coarse"), and
Vello's README still lists it among its limitations
(<https://github.com/linebender/vello/issues/366>). 0.12.1 (2026-12-07) has both too:
`vello_encoding/src/config.rs` and `src/render.rs` are the same files as in 0.12.0, and the
issue was open on 2026-12-16.

## What was changed

Everything is marked `SoftPresenter:` in the source. Removed from the published crate:
`Cargo.lock`, `Cargo.toml.orig` and `.cargo-ok`, which only crates.io's packaging uses.

- **`src/scratch.rs` (new, SoftPresenter's own):** the sizes of the scratch buffers for one
  frame (a resting size, what recent frames used, and a guess from the scene's path count for
  one not drawn yet); the one place every frame's sizes go through, which keeps each buffer
  within what the GPU allows and the segments buffer no shorter than the segment counts; how
  the counters the GPU kept are read and judged, counters it never wrote being told apart from
  a frame that fitted; how the sizes grow after a frame that ran out of room; the most one
  frame may have (1 GiB in all, counted as the buffers really made, for the first run of a
  frame as for the ones after, and never by refusing a scene for room that other scenes
  left behind); how long a heavy frame's sizes are remembered; and which scenes are known to
  fit, or to be too heavy, already, by a fingerprint of the scene.
- **`src/lib.rs`:**
  - `Renderer::render_to_texture` now draws in two submissions. The coarse stages run first
    with scratch sizes taken from what recent frames used; their counters are read back; if
    anything ran out of room the frame is run again with more, and only a frame that fitted
    goes on to the fine stage. An error means nothing was drawn: `Error::SceneTooHeavy` (the
    scene needs more than a frame may have; remembered, so the same scene is refused at once
    the next time without being sent to the GPU), `Error::GpuTooSlow` (see the wait, below) or
    `Error::FrameDropped` (the GPU never ran the frame: the counters were not written; the
    picture atlas is then let go and the resolver started again, so that the next frame sends
    its pictures again, since the resolver had counted them as sent). A frame still asking
    for more room after sixteen runs is given up with `Error::GpuTooSlow` as well, not
    refused.
  - `Ok` means the scene was sent to be drawn in full, with one case taken on trust: a scene
    that was drawn before at the same size and fitted (a playing video, frame after frame) is
    not read back again, since the same scene always counts the same. Nothing checks that
    frame; the bounds checks below are what keep a wrong guess there from doing harm.
  - Not checked at all: the fine stage. A frame the GPU drops after its counters were read
    (macOS drops the frames of every app when any app's GPU work faults) returns `Ok` and
    leaves the target as it was. Vello has no way to see that, and SoftPresenter does not
    make up for it: the screen is put right by the next thing that draws it, and nothing tells the operator
    meanwhile. Drawing still
    screens again every few seconds was tried and taken out: for a slide full of small text
    it took the slide's working memory again each time (footprint 179 MB at rest, 815 to
    852 MB every five seconds).
  - The wait for the counters only ever asks the device how far the GPU has got
    (`PollType::Poll`), again and again; the renderer never waits inside the device. A wait
    with a time limit for one submission, which an earlier version of this change made, trips
    an assertion inside wgpu 30 when another thread submits and polls the same device (tried
    by itself, within five hundred waits). An answer to the counters' mapping that wgpu 30
    drops without giving (it does when the mapping finishes while another thread sets a
    window's surface up and that set-up meets work handed to the GPU) is not taken for a
    mapping that failed: the buffer is asked whether it is mapped; and a word asked of the
    queue (`Queue::on_submitted_work_done`) that it drops the same way is no longer waited
    for (`Renderer::rest`, and the note a call that gave up leaves). A Mac's or a discrete GPU is given 0.4 seconds
    for each run of a frame (an integrated or other PC GPU four times that, one that runs on
    the processor sixteen times: an Intel UHD 770 took 0.54 seconds for a heavy 4K slide's
    first two runs and 1.4 seconds for one of four runs, with its shaders still being built),
    a run the GPU finishes gives the next its own wait, and a call as a whole ends after four
    waits, with `Error::GpuTooSlow`, keeping the room found so far for the next try. A call
    that gave up leaves a note with the queue (`Queue::on_submitted_work_done`); when the next
    call finds the GPU has finished that work (slow, not stuck), it is given twice the wait
    the one before had, up to four seconds. A GPU that has not finished it changes nothing,
    so behind a stuck one a call still gives up after the usual wait. The longest whole call seen in the tests, for a heavy 4K
    slide run again, with other threads working the same device as hard as they could, was
    about 100 ms (103 ms).
  - Vello's own single pass is kept as `Renderer::render_to_texture_unchecked`, and is still
    what a renderer with `use_cpu` runs.
  - New: `Renderer::rest` (give back what a heavy frame took, when drawing stops; it never
    waits, and says whether the GPU still holds any buffer given back, by `rest` or by a
    frame as it was drawn), `Renderer::set_fixed_scratch`,
    `Renderer::spare_bytes`, `Renderer::scratch_wanted`, `Renderer::scratch_reruns`,
    `Renderer::scratch_runs`, `Renderer::scratch_unwaited`, `Renderer::gpu_waited` (how long
    the renderer has waited for the GPU, in all, reading back counters: the app's log of a
    hold-up of the screens tells the GPU's time from the renderer's own by it),
    `Renderer::paint_work` with the type `PaintWork` (running totals of where the renderer's
    own time went: working out what a frame sends, making the picture atlas's texture,
    sending pictures' pixels from memory with their count and bytes, pictures copied from
    textures already on the GPU, handing commands over, and the rest of running the
    recordings; the engine keeps them as it runs a recording, by the clock alone) and
    `Renderer::atlas_side`; for tests,
    `Renderer::set_longest_wait`, `Renderer::set_most_runs` and `Renderer::drop_frames`; the
    errors above and
    `Error::GpuWait`; the types `ScratchSizes`, `ScratchPlan` and `ScratchRoom`.
- **`src/render.rs`:** `Render::render_encoding_coarse` takes the scratch room for the frame
  and writes it over the constants `RenderConfig::new` starts with, and takes the fingerprint
  of the scene as it is sent to the GPU; `Render::abandon_fine` frees a frame that will be
  run again; `pictures_only` keeps, of a frame that is refused before it is run, the commands
  that put its pictures in the atlas; `Render::scratch_plan` and `Render::scene_print`.
- **`src/wgpu_engine.rs`:**
  - The shaders are compiled with bounds checks (`ShaderRuntimeChecks::bounds_checks`), which
    upstream leaves off. Not every stage stops writing when its scratch buffer is full
    (`tile_alloc.wgsl` clears the tiles it could not allocate; `path_tiling.wgsl` trusts that
    the segments fit). With upstream's constant sizes that is rare; with sizes that follow
    the drawing a frame runs out of room as a matter of course, and an unchecked write past a
    buffer faults the GPU: macOS drops the frame, restarts the GPU under every app on the
    computer, and after a few faults ignores the process. Measured on an Apple GPU, the
    checks cost nothing that shows: a song slide and a full reading, at 1080p and 4K, took the
    same time with and without them to within 2%, which is the difference between two runs.
  - The buffer the counters are copied into is made for that one copy with every byte set to
    0xFF (`unread_download`), where upstream takes a zeroed buffer from the pool: a copy the
    GPU never made would otherwise read as "everything fitted".
  - The buffer pool notes when each spare buffer was handed back and can give buffers back to
    the GPU (`release_idle`, `release_larger_than`, `release_spare`, `spare_bytes`). Upstream
    keeps every buffer it ever made.
  - `SIZE_CLASS_BITS` is 2, not 1: a buffer is at most a quarter larger than asked for, not a
    half, which matters for buffers of tens of megabytes.
- **`src/util.rs`:** `RenderContext` asks the GPU for its largest storage buffer sizes (up to
  1 GiB) in place of the default 128 MiB, so that a heavy frame's buffers are allowed, and
  for the rest of wgpu's default limits only as far as the GPU offers them (`limits_to_ask`):
  a Raspberry Pi's V3D offers textures of 4096, 4 colour attachments and 15 inter-stage
  variables, less than the defaults, and a device asked for more is refused. On
  Windows it also chooses the adapter itself, unless `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` or
  `WGPU_POWER_PREF` is set, in the order `adapter_order` gives: a discrete GPU, then an
  integrated one, then the others, each through Vulkan or DirectX 12 before any through
  OpenGL (which guesses an adapter's kind from its name), then one that runs on the
  processor, whatever it is reached through; and within a kind Vulkan, then DirectX 12,
  trying the next adapter if one cannot make a device. Elsewhere wgpu's own choice
  is kept. `RenderContext::memory_hints_for` lets the caller choose memory hints for each
  adapter tried in `new_device_on`, so SoftPresenter can ask for smaller blocks on built-in
  graphics on Windows. Without that rule the context uses `memory_hints`, which starts at
  wgpu's default. `DeviceHandle` keeps the hints passed in the device request for the app's
  log. The context also has a `refused` field: each adapter that
  was tried and could not make a device, by name, with what wgpu said, which upstream lets go
  (SoftPresenter's log says it when no device could be made), and an `adapters_listed`
  field: when the adapters had been listed, for the app's log of how long each step of its
  start took. `RenderContext::with_instance` makes a context on an instance made elsewhere
  (the tests' own, on Linux), so that a new field is filled in one place.
  `RenderContext::software_first` makes one that tries software graphics before the usual
  choice (on Windows with DirectX 12 alone started), for a start after two in a row that ended
  before the window was up; where none makes a device, the usual choice is made.
  On Windows the instance is made with Vulkan and DirectX 12 only, unless one of those three
  variables is set (`backends_to_start`): upstream starts every backend, and starting OpenGL
  loads `opengl32.dll` and makes a WGL context at every start. OpenGL is started, in a second
  instance, only when no real GPU of the first made a device (`choose_adapter`): a real GPU
  through OpenGL is then tried before software graphics (Windows' own through DirectX 12
  first), which are known by their kind and, through OpenGL, by their names
  (`runs_on_processor`). `device(None)` does this itself; for a window,
  `device_for_window` does, taking a function that makes the window's surface, since a
  surface belongs to its instance and is made again from the second. When the device comes
  from the second instance it takes the first one's place. `later_started` says whether
  OpenGL was started.
  A `listed` field keeps every adapter the choice was made among, in the order tried, with
  whether it can draw to the window asked for: SoftPresenter's log says them.
  Only after every full request fails does a second pass try lowered limits in the same order.
- **`src/lib.rs`, stages on the processor (`RendererOptions::use_cpu`):** Vello can run every
  stage but the last on the processor, "useful for debugging". SoftPresenter draws that way on
  Windows' software graphics (WARP, "Microsoft Basic Render Driver"), whose compiler faults
  the first time `vello.coarse` is run there (an access violation inside `d3d10warp.dll`, in
  `ComputeShaderTransformer::ConstructLoadStoreSets`, seen in version 10.0.26100.10068, with
  bounds checks and without; every other stage ran, the last one included), which ends the
  program. The engine only passes data from the processor to the GPU, never back, so one
  stage cannot be moved alone. `Renderer::render_on_processor` draws such a frame in Vello's
  single pass with its constant scratch sizes (counters kept on the processor cannot be read
  back as the GPU's are). Vello's stages for the processor trust that everything fits: one
  that runs out of room indexes past its buffer and panics. That panic is caught there, the
  scene is refused with `Error::SceneTooHeavy` and remembered by its fingerprint
  (`Scratch::refuse`, so it is not run, and does not panic, each time it is asked for; once
  more at most, for a scene with pictures, whose place in the atlas has changed), the pictures are
  forgotten, as after a frame the GPU dropped, and what the engine still held for the stopped
  recording is let go (`WgpuEngine::forget_stopped_recording`). While such a stage runs,
  `stage_on_processor_runs` says so on its thread, so SoftPresenter's panic hook logs a panic
  past a buffer's end as a drawing refused and not as a crash (any other in there is a crash to it;
  `as_stage_on_processor` lets a test try both). `Render` now takes the scene's
  fingerprint for every frame, not only for one given scratch sizes. Nothing in such a frame
  waits for the GPU, so one is begun only when the GPU has finished all but two of those
  before it (`FRAMES_AHEAD`; the device is asked, never waited in), and given up with
  `Error::GpuTooSlow` after the wait a run of a frame may have: without that, a video behind
  the words handed Windows' software graphics frames faster than it finished them, and the
  program took 17 MB more every second. Upstream's `use_cpu` has none of this: a scene too
  heavy for the constant sizes panics, and nothing holds the frames back.
  A frame can be drawn aside (`Renderer::set_aside`): it never waits for the GPU and is counted
  apart, so the frames that must not be late never wait for it either, and a new one is drawn
  only once those before it are finished (`Renderer::room_aside`). SoftPresenter draws the
  operator's preview so, and the operator's window its own small pictures.
  `Renderer::pretend_unfinished` is for tests, and `Renderer::drop_frames` holds for such a frame too.
- **`src/wgpu_engine.rs`, buffers filled on the processor:** when a stage on the GPU needs a
  buffer the processor's stages filled, upstream makes a GPU buffer of the buffer's whole
  constant size and sends it all (about 80 MB a frame for the three the last stage reads,
  nearly all zeros). The copy makes it only as long as what was written, with 256 bytes of
  zeros after (`written_len`), and sends every byte of it. The last stage reads the same
  either way: what is left out was zeros, and with bounds checks a read past the end gives
  the buffer's last element, which is zeros. On Windows' software graphics, on a busy PC, a
  480 x 270 picture took 16 seconds with the whole buffers and 0.9 with the shorter ones; a
  1080p one 21 seconds and 6.5. The spare GPU buffers are given back when idle, as after a
  frame the GPU works out itself.
- **`src/wgpu_engine.rs` and `src/render.rs`, the large buffers of a frame on the processor:**
  upstream makes each buffer a stage on the processor writes anew, zeroed, for every frame:
  165 MB at the constant sizes for the five large ones (lines, tiles, segment counts, path
  segments, per-tile command lists), nearly all of it never touched. The copy above then read
  through the two the last stage needs for their last byte that is not zero. Together that was
  nearly all of a picture's time, whatever its size: on a 2015 Intel iMac, 43 ms for an empty
  1080p picture (28 ms reading through the two, about 11 ms making the five). Now the frame's
  own counters, which the processor's stages keep in the bump buffer, say how much of each of
  the five was written (`WrittenBounds`, `BindMap::known_written`): the two are sent that far
  (with the same 256 bytes of zeros after), and the five are kept for the next frame with only
  that much made zero again (`BindMap::keep`), so each frame still starts from zeros. Debug
  builds check that nothing past the counters was written. The kept buffers are let go when
  the renderer rests (`Renderer::rest`) and when a stage panics. The same iMac: an empty 1080p
  picture 2.5 ms, a line of words 12 ms (was 53), at 5120 x 2880 28 ms (was 65). Stages on
  the GPU are untouched.
- **`src/lib.rs`, the size of the picture atlas:** upstream's atlas (in `vello_encoding`, which
  is not copied here) starts at 1024 pixels a side, doubles up to 8192 (256 MB) and never gets
  smaller. When it is full it makes room only from pictures the last two frames did not draw,
  so in an app that draws one frame for a change, the third picture 2560 pixels wide in a row
  made it grow from 64 MB to 256 MB, for good. `Renderer::age_pictures`, called before
  something new is drawn, has the resolver count two empty frames, so that everything not
  drawn again can make room; nothing is let go unless the room is needed.
  `Renderer::shrink_pictures`, called while nothing moves, puts an empty atlas of a given
  size, made at once, in the place of a larger one, with a new resolver (one row of clear
  pixels is sent to it, which is what has the resolver start at that size). The old texture
  is let go as `Renderer::rest` says (`WgpuEngine::note_destroyed`). Neither changes anything
  when it is not called.
- **`src/lib.rs`, the last frame's pictures:** the resolver keeps a copy of each picture of the
  last frame until it resolves another with a late-bound resource. `Renderer::forget_last_frame`
  has it resolve one gradient, with nothing sent to the GPU, for a screen that is cleared
  without a frame. It changes nothing when it is not called.
- **`src/lib.rs`, wait for the GPU:** see the account of `Renderer::render_to_texture` above
  (a wait for each run, longer for a GPU that is not a Mac's or a discrete one, and
  learnt from a GPU seen to finish what a call gave up on).

The crate has one `unsafe` block, upstream's own: creating the shader modules as trusted, in
`wgpu_engine.rs`. SoftPresenter's changes add none; the bounds checks are turned on inside
that block, which asks for more checking than upstream does, not less.

## Checking it

From the repository's root (inside this folder Cargo wants a lock file of the folder's own,
which is not kept, and so goes to the network and fails without one):

    cargo test -p vello --lib scratch

runs the tests of `src/scratch.rs`; one of them uses a GPU if there is one. The tests that
draw are in `crates/sp-render/tests/golden.rs`: pictures that outgrow their room many times
over, one too heavy to draw, more slides than are kept in mind, and several threads drawing
with one device.

## Updating

To move to a newer Vello, check first whether it sizes these buffers itself (then this copy
can go). If not, copy the new crate here and carry the changes above across; the picture tests
in `crates/sp-render/tests/golden.rs` say whether heavy slides still draw.

**0.12.0 to 0.12.1 (2026-12-16).** Done as a three-way merge of each file (the published
0.12.0 as the base, this copy, the published 0.12.1). Upstream's changes to `src/lib.rs`,
`src/scene.rs` and `src/util.rs` went in beside SoftPresenter's without meeting them. Two
places in `src/wgpu_engine.rs` met:

- **A download of a buffer:** upstream now copies a buffer that stages on the processor
  filled straight from memory, and still takes a pooled buffer for one on the GPU. The copy
  keeps upstream's new case as it is, and for a buffer on the GPU still makes its own buffer
  marked as not yet written (`unread_download`).
- **Sending a buffer the processor filled to the GPU:** upstream adds the vertex usage for
  its debug layers (a feature SoftPresenter doesn't build). The copy has that line, and
  still sends only what was written.

Everything SoftPresenter changed in 0.12.0 is in 0.12.1 line for line, but for those two
places: the lines of `diff` between the published crate and this copy are the same set for
both versions.
