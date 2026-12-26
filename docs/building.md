# Building SoftPresenter

## On a Mac

To build SoftPresenter from source on a Mac, you
need:

- **The Xcode Command Line Tools:** `xcode-select --install`.
- **Rust through [rustup](https://rustup.rs).** `rust-toolchain.toml` pins the version
  (1.100.1), and rustup installs it by itself.

Then:

    git clone https://github.com/esraell/SoftPresenter
    cd SoftPresenter
    cargo run --release

For a proper `SoftPresenter.app`, named correctly in the menu bar and the Dock:

    scripts/macos-app.sh
    open target/release/SoftPresenter.app

That one is for your own Mac's processor only. One to give to others, which runs on Apple silicon
and Intel Macs alike, is built with `scripts/macos-app.sh --universal` (once, first:
`rustup target add x86_64-apple-darwin`, or `aarch64-apple-darwin` on an Intel Mac). It builds
everything twice, once for each, so it takes about twice as long.

The first build also downloads FFmpeg's source from ffmpeg.org (12 MB, checked against its
SHA-256) and builds the LGPL FFmpeg that plays MKV, WebM, AVI and other videos, for Apple silicon
and Intel both (`scripts/build-ffmpeg.sh`, a few minutes); later builds reuse it. dav1d, the AV1
decoder built into it, and the tools that build dav1d are downloaded and checked the same way. That
needs nasm and pkg-config (`brew install nasm pkgconf`) and Python 3.10 or later. Without them the
app still builds, without an FFmpeg of its own, and uses one installed on the computer.

For a Windows 10 or 11 (64-bit) package, built on a Mac with `brew install mingw-w64` and
`rustup target add x86_64-pc-windows-gnu`:

    scripts/windows-package.sh

It leaves `target/windows-package/SoftPresenter-Windows.zip`: `SoftPresenter.exe`, the LGPL
FFmpeg for Windows (`ffmpeg.exe`, `ffprobe.exe`), the sample backgrounds, the licences and a
READ ME. The FFmpeg is the project's own build, downloaded from its release and checked against
the SHA-256s the app expects (`SP_FFMPEG_LOCAL=1` builds it from source instead, but the app
then fetches its own the first time it starts). A package built this way isn't signed, so Windows asks the first
time ("More info", then "Run anyway"); `scripts/windows-sign.sh` signs the project's own builds.

## The Linux package

To build the package yourself, on Ubuntu 22.04 (the oldest
it is for) with the packages `.github/workflows/linux-package.yml` installs:

    scripts/linux-deb.sh

It leaves `target/linux-deb/softpresenter_<version>_amd64.deb`, with the program, the LGPL FFmpeg
for Linux (`scripts/build-ffmpeg.sh linux`), the sample backgrounds, the menu entry and icons,
and the licences in `/usr/share/doc/softpresenter`.

## Running from the source

Song text files can be opened from the command line, such as the sample:
`cargo run --release -- samples/sample-song.txt`. Other options: `--list-displays`,
`--output-display N`. Running from the source, the command line is `cargo run --release --
status` instead of `sp status`.

## The code

The code is a Rust workspace:

    crates/sp-model    slides, groups, themes, the song text parser
    crates/sp-engine   what is live and the commands that change it (no windows)
    crates/sp-render   draws slides on the GPU: screens, thumbnails, preview
    crates/sp-bible    Bible files, references, search, verse numbering
    crates/sp-ndi      NDI output and input
    crates/sp-decklink DeckLink output (a small C++ bridge to Blackmagic's driver)
    crates/sp-video    videos (macOS's AVFoundation, then FFmpeg), system picture formats, and
                       web pages drawn off-screen (macOS's web view, WebView2 on Windows,
                       WebKitGTK on Linux)
    crates/sp-capture  cameras and capture cards (AVFoundation on the Mac, Media Foundation on
                       Windows)
    crates/sp-wayland  files dragged onto the window on a Linux Wayland desktop
    crates/sp-streamdeck  a Stream Deck plugged into the computer, through Linux's HID device files
    crates/sp-kms      screens on Linux with no desktop, through the display hardware
    crates/sp-winapi   the few Windows calls the app makes itself
    crates/sp-app      the app and its windows
    crates/sp-mirror   softpresenter-mirror, a separate program that receives an iPhone, iPad or
                       Mac screen (unofficial; docs/licences/screen-mirroring.md)
    third_party/vello  the vello renderer's main crate, changed to size its GPU memory from
                       what is drawn (outside the workspace; its PROVENANCE.md explains)
    third_party/fontique  the font finder Parley uses, changed to map only font files nothing
                       else can change and read the rest (outside the workspace; its
                       PROVENANCE.md explains)
    third_party/smithay-clipboard  the clipboard on Linux Wayland desktops, changed so that the
                       windows share one thread and one data device (the published crate
                       makes one of each for every window) and to take files dragged onto the
                       window (outside the workspace; its PROVENANCE.md explains)
    third_party/decklink-sdk  the DeckLink SDK's header files, unchanged (its PROVENANCE.md
                       lists them)

[AGENTS.md](../AGENTS.md#rules) says where `unsafe` code is allowed. Before sending a change:

    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    SOFTPRESENTER_QUIET=1 cargo test --workspace

The picture tests in `sp-render` need a GPU and the macOS system font. The automatic checks run
the rest on a Mac, on Windows and on Linux (Ubuntu; `.github/workflows/linux.yml` lists the
packages a Linux build needs), with the lints on all three.

Files dragged onto the window on a Linux Wayland desktop, and copy and paste there, depend on
the changed copy of the clipboard crate in `third_party/smithay-clipboard`, which the automatic
checks can't try (they have no desktop). After an update of egui, winit or that copy, run on a
Linux computer with GNOME:

    cargo build -p sp-app
    scripts/wayland-drop-check.sh
    cargo test -p smithay-clipboard --lib

The script makes real drags and real copy and paste in a private headless GNOME Shell, with no
one at the desk and nothing of the desktop's own session used, and says which of its three
runs passed (about three minutes; the script's first lines say what it needs). The last line
runs the copy's own unit test, which `cargo test --workspace` leaves out (the copy is not a
workspace crate).
