#!/bin/sh
# Builds the FFmpeg that goes inside SoftPresenter.app: the ffmpeg and ffprobe programs, which
# play the videos macOS's own player can't (MKV, WebM, AVI and others).
# The Windows build is FFmpeg 9.0.2 plus the patches in scripts/ffmpeg-patches/windows (see its
# README); the Mac and Linux builds are FFmpeg 9.0.2 unchanged.
#
# - LGPL: configured without --enable-gpl and without --enable-nonfree, from FFmpeg's own code
#   and dav1d's (BSD 2-clause; and, on a Linux PC, the hardware decoders' MIT-licensed libraries,
#   below), so its licence is LGPL 2.1 or later.
# - With dav1d, VideoLAN's AV1 decoder, linked in: FFmpeg's own AV1 decoder works only through
#   video hardware that takes AV1, which Macs before M3, every Intel Mac and many PCs lack.
#   Asked for the hardware (-hwaccel), FFmpeg still uses its own decoder and the hardware;
#   without it, dav1d decodes on the processor.
# - Linked statically, needing nothing but macOS itself.
# - For both kinds of Mac: built once for Apple silicon (arm64) and once for Intel (x86_64), each
#   for the oldest macOS the app runs on (MACOSX_DEPLOYMENT_TARGET in .cargo/config.toml), and
#   joined with lipo into programs that run on either. The Intel build uses FFmpeg's
#   and dav1d's x86 assembly, which needs nasm (brew install nasm).
# - Only what SoftPresenter asks of it: every decoder and file format to read, but writing only
#   the raw pictures and sound it pipes to the app, and no network.
# - The source is downloaded once from ffmpeg.org and checked against its SHA-256 (the same as
#   Homebrew's for this release) before anything is built. So are dav1d's source and the two tools
#   that build it, Meson and Ninja: each a fixed version, checked against its SHA-256, and used
#   from the build folder only, never installed. That needs python3 (3.10 or later), which runs
#   Meson, and pkg-config.
#
#   scripts/build-ffmpeg.sh
#
# The programs land in target/ffmpeg/bin, with FFmpeg's licence and a note of the exact source
# in target/ffmpeg; scripts/macos-app.sh puts them in the app. A second run does nothing if
# the version, patches and macOS build still match.
#
#   scripts/build-ffmpeg.sh windows
#
# The same, cross-built on a Mac for 64-bit Windows with the mingw-w64 toolchain (Homebrew's
# x86_64-w64-mingw32-gcc): ffmpeg.exe and ffprobe.exe in target/ffmpeg-windows/bin, linked
# statically so they need nothing but Windows itself. They can decode on the graphics chip
# through Direct3D 11 or DXVA2 where the codec allows. FFmpeg's and dav1d's x86 assembly needs
# nasm. This build is published once, as the zip that crates/sp-app/src/ffmpeg_fetch.rs names, and
# scripts/windows-package.sh takes the programs from that zip (scripts/ffmpeg-windows-published.sh),
# the build the app checks for; it puts these in its package only with SP_FFMPEG_LOCAL=1.
#
#   scripts/build-ffmpeg.sh linux
#
# The same, built on Linux for Linux (scripts/linux-deb.sh builds it on Ubuntu 22.04 for the .deb):
# ffmpeg and ffprobe in target/ffmpeg-linux/bin, with FFmpeg's own code linked in, so a video
# plays the same whichever distribution's FFmpeg is installed, or none. They need from the
# system only the C library, zlib and bzip2, which every Linux has, and on a PC (x86_64) the
# libraries of the graphics chip's video decoders:
#   - VA-API, for Intel and AMD: libva, libva-drm and libdrm (MIT; sudo apt install libva-dev
#     libdrm-dev to build);
#   - NVIDIA's NVDEC: built with NVIDIA's codec headers (nv-codec-headers, MIT), downloaded and
#     checked against their SHA-256 as FFmpeg's source is. FFmpeg opens NVIDIA's own libraries
#     (libcuda, libnvcuvid) as it runs, where NVIDIA's driver is installed.
# On a PC FFmpeg's and dav1d's x86 assembly needs nasm (sudo apt install nasm): a build for others
# to use must not be the slow one. On other processors (arm64) the build has neither: no x86
# assembly, and no hardware decoders, so it needs only the C library, zlib and bzip2.
#
# JOBS=8 builds with 8 jobs instead of one for each processor.
set -eu
cd "$(dirname "$0")/.."

VERSION=9.0.2
SHA256=8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e
URL="https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"
# NVIDIA's codec headers, for NVDEC in a Linux PC's build: needed only to build. 12.1 asks the
# least of NVIDIA's driver (530.41 or newer, by its README) of the versions FFmpeg 9.0.2 takes,
# and Debian 13 packages driver 550. 13.0 asks for 570, loads the same driver functions, and
# adds only 4:2:2 decoding, which only the newest cards have.
NVCODEC_VERSION=12.1.14.1
NVCODEC_SHA256=043e46265517855f13bcb98b3a225b2761b2a83983b1645fa1d05876f1c3a781
NVCODEC_URL="https://github.com/FFmpeg/nv-codec-headers/releases/download/n$NVCODEC_VERSION/nv-codec-headers-$NVCODEC_VERSION.tar.gz"
# dav1d, as VideoLAN publishes it, with the SHA-256 it publishes beside it.
DAV1D_VERSION=1.5.4
DAV1D_SHA256=686616b7c69eb88d44459391ab25cac13b6647a3b288835c5784e71c1514a5c5
DAV1D_URL="https://downloads.videolan.org/pub/videolan/dav1d/$DAV1D_VERSION/dav1d-$DAV1D_VERSION.tar.xz"
# What builds dav1d, needed only to build: Meson (Python code) and Ninja (a program for the
# computer that builds), the wheels their makers publish on PyPI, with the SHA-256s it gives.
MESON_WHEEL=meson-1.13.1-py3-none-any.whl
MESON_SHA256=a00d772ab99f1388b360f9641563927261b27856f61d0f34e3efee791967acf7
MESON_URL="https://files.pythonhosted.org/packages/03/61/c3c6dffe016ccdbb39811912124207cbc184720c37db79fc16536c738038/$MESON_WHEEL"
case "$(uname -s) $(uname -m)" in
Darwin*)
    NINJA_WHEEL=ninja-1.13.2-py3-none-macosx_10_9_universal2.whl
    NINJA_SHA256=fd82e26c0706ad4ab88e5fdd26f3fab0a987a90f810160f6c322e752c6af298b
    NINJA_PATH=b5/b8/90a9518f2264637084d6199bc20c2f3fb97fefc4c474d277720150c3bd6d
    ;;
"Linux x86_64" | "Linux amd64")
    NINJA_WHEEL=ninja-1.13.2-py3-none-manylinux2014_x86_64.manylinux_2_17_x86_64.whl
    NINJA_SHA256=65a24341b5ac09fcadcc37082660be40a94174e51a937fabf6e2cae26225fa2c
    NINJA_PATH=6e/53/ebfed7b689c338dd8ebeec9c0730c8d56821292f14e2536e5f3ef1a05744
    ;;
"Linux aarch64" | "Linux arm64")
    NINJA_WHEEL=ninja-1.13.2-py3-none-manylinux2014_aarch64.manylinux_2_17_aarch64.whl
    NINJA_SHA256=d775a5e43e9088f507a6250d57fcf5678eb31268c545feb5064ffeee33735622
    NINJA_PATH=35/54/7368ce188625e39acc03ee362bb86cc9bfa6ad15e25c50889ae36e2889b3
    ;;
*)
    echo "error: dav1d's build has no Ninja for $(uname -s) $(uname -m)" >&2
    exit 1
    ;;
esac
NINJA_URL="https://files.pythonhosted.org/packages/$NINJA_PATH/$NINJA_WHEEL"
platform=${1:-macos}
# Only the Windows build is patched: each patch changes Windows-only code.
patch_dir="scripts/ffmpeg-patches/$platform"
patches="$PWD/$patch_dir"
# shasum on a Mac; sha256sum on Linux, where shasum (Perl's) may not be installed.
if command -v sha256sum >/dev/null; then sha256=sha256sum; else sha256="shasum -a 256"; fi
patch_sums=$(
    LC_ALL=C
    export LC_ALL
    for change in "$patch_dir"/*.patch; do
        [ -f "$change" ] || continue
        $sha256 "$change" || exit 1
    done
)
# The oldest macOS the app runs on, the one every Mac build is made for.
MACOS=$(sed -n 's/^MACOSX_DEPLOYMENT_TARGET = "\(.*\)"/\1/p' .cargo/config.toml)
if [ -z "$MACOS" ]; then
    echo "error: .cargo/config.toml doesn't say MACOSX_DEPLOYMENT_TARGET" >&2
    exit 1
fi
# The processors a Mac build is for: Apple silicon and Intel.
MAC_ARCHS="arm64 x86_64"

case "$platform" in
macos)
    out=target/ffmpeg
    exe=""
    work=$PWD/target/ffmpeg-build
    ;;
windows)
    out=target/ffmpeg-windows
    exe=".exe"
    work=$PWD/target/ffmpeg-build-windows
    ;;
linux)
    out=target/ffmpeg-linux
    exe=""
    work=$PWD/target/ffmpeg-build-linux
    if [ "$(uname -s)" != Linux ]; then
        echo "error: the Linux FFmpeg is built on Linux" >&2
        exit 1
    fi
    # A PC (x86_64) gets FFmpeg's x86 assembly and the graphics chip's decoders; any other
    # processor (arm64) neither. The build records which in $out/HARDWARE.
    case "$(uname -m)" in
    x86_64 | amd64) pc=yes hardware="vaapi, nvdec (nv-codec-headers $NVCODEC_VERSION)" ;;
    *) pc="" hardware=none ;;
    esac
    ;;
*)
    echo "usage: scripts/build-ffmpeg.sh [macos|windows|linux]" >&2
    exit 2
    ;;
esac
# Whether the Mac programs in $out have a part for each processor, each made for $MACOS.
for_every_mac() {
    for program in ffmpeg ffprobe; do
        for arch in $MAC_ARCHS; do
            otool -arch "$arch" -l "$out/bin/$program" 2>/dev/null | grep -A4 LC_BUILD_VERSION | grep -qx " *minos $MACOS" || return 1
        done
    done
}
# Whether $out already has these sources' programs (on a Mac, for every Mac).
built() {
    [ -x "$out/bin/ffmpeg$exe" ] && [ -x "$out/bin/ffprobe$exe" ] && [ "$(cat "$out/VERSION" 2>/dev/null)" = "$VERSION" ] || return 1
    [ -f "$out/PATCHES" ] && [ "$(cat "$out/PATCHES")" = "$patch_sums" ] || return 1
    # A build from before dav1d, or with another version of it, is built again.
    [ "$(cat "$out/DAV1D" 2>/dev/null)" = "$DAV1D_VERSION" ] || return 1
    # A Linux build from before the hardware decoders, or with other headers, is built again.
    [ "$platform" != linux ] || [ "$(cat "$out/HARDWARE" 2>/dev/null)" = "$hardware" ] || return 1
    [ "$platform" != macos ] || for_every_mac
}
if built; then
    echo "FFmpeg $VERSION is built in $out"
    exit 0
fi

# Meson is Python code; FFmpeg's configure finds dav1d through pkg-config.
if ! python3 -I -c 'import sys; sys.exit(sys.version_info < (3, 10))' 2>/dev/null; then
    echo "error: python3 (3.10 or later) isn't installed; dav1d, FFmpeg's AV1 decoder, is built with it" >&2
    exit 1
fi
if ! command -v pkg-config >/dev/null; then
    echo "error: pkg-config isn't installed (brew install pkgconf, or sudo apt install pkg-config); FFmpeg finds dav1d with it" >&2
    exit 1
fi
# dav1d's x86 assembly can't be built without it, nor FFmpeg's. Only Linux's build for another
# processor has none.
if { [ "$platform" != linux ] || [ -n "$pc" ]; } && ! command -v nasm >/dev/null; then
    echo "error: nasm (2.14 or later) isn't installed (brew install nasm, or sudo apt install nasm); dav1d's and FFmpeg's x86 assembly is built with it" >&2
    exit 1
fi

mkdir -p "$work"
# fetch FILE URL SHA256: downloads a file into the build folder once, and stops the build, with
# the file removed, unless it has that SHA-256.
fetch() {
    if [ ! -f "$1" ]; then
        echo "downloading $2"
        curl -fsSL -o "$1.part" "$2" || exit 1
        mv "$1.part" "$1"
    fi
    if ! echo "$3  $1" | $sha256 -c - >/dev/null 2>&1; then
        echo "error: $1 doesn't match its SHA-256; it has been removed" >&2
        rm -f "$1"
        exit 1
    fi
}
tarball="$work/ffmpeg-$VERSION.tar.xz"
fetch "$tarball" "$URL" "$SHA256"

# How the source was changed, for SOURCE.txt: unchanged, or the patches applied.
patched() {
    if [ -z "$patch_sums" ]; then
        echo "unchanged."
    else
        echo "with the patches from https://github.com/esraell/SoftPresenter/tree/master/$patch_dir"
        echo "(SHA-256 and filename, in the order applied):"
        printf '%s\n' "$patch_sums"
    fi
}
# Unpacks and patches a fresh copy of the source into the folder named.
unpack() {
    rm -rf "$1"
    mkdir -p "$1"
    tar -xJf "$tarball" -C "$1" --strip-components 1
    (
        LC_ALL=C
        export LC_ALL
        cd "$1"
        for change in "$patches"/*.patch; do
            [ -f "$change" ] || continue
            patch -p1 --forward <"$change" || exit 1
        done
    )
}
jobs=${JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || sysctl -n hw.ncpu)}

# get_dav1d: downloads dav1d's source and what builds it, checked, and unpacks Meson and Ninja from
# their wheels (zip files) into the build folder. python3 -I takes no code from the folder it runs
# in, nor from anyone's own Python folders.
dav1d_tarball="$work/dav1d-$DAV1D_VERSION.tar.xz"
tools="$work/tools"
unzip_wheel() { python3 -I -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])' "$1" "$2"; }
get_dav1d() {
    fetch "$dav1d_tarball" "$DAV1D_URL" "$DAV1D_SHA256"
    fetch "$work/$MESON_WHEEL" "$MESON_URL" "$MESON_SHA256"
    fetch "$work/$NINJA_WHEEL" "$NINJA_URL" "$NINJA_SHA256"
    rm -rf "$tools"
    mkdir -p "$tools/meson" "$tools/ninja" "$tools/bin"
    unzip_wheel "$work/$MESON_WHEEL" "$tools/meson"
    unzip_wheel "$work/$NINJA_WHEEL" "$tools/ninja"
    cp "$tools/ninja/ninja-1.13.2.data/scripts/ninja" "$tools/bin/ninja"
    chmod 755 "$tools/bin/ninja"
    cat >"$tools/meson/meson.py" <<'PYTHON'
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mesonbuild.mesonmain import main
sys.exit(main())
PYTHON
}
# build_dav1d NAME [CROSS_FILE]: builds dav1d as a static library, for this computer or the one the
# cross file describes, into $work/dav1d-NAME/built. 8 and 10 bit (its 16-bit half also does 12),
# with its assembly; without its own programs and tests, and with nothing more downloaded.
build_dav1d() {
    dav1d="$work/dav1d-$1"
    rm -rf "$dav1d"
    mkdir -p "$dav1d/src"
    tar -xJf "$dav1d_tarball" -C "$dav1d/src" --strip-components 1
    NINJA="$tools/bin/ninja" python3 -I "$tools/meson/meson.py" setup "$dav1d/build" "$dav1d/src" \
        ${2:+--cross-file "$2"} --prefix "$dav1d/built" --libdir lib \
        --buildtype release --default-library static --wrap-mode nodownload \
        -Dbitdepths=8,16 -Denable_asm=true -Denable_tools=false -Denable_tests=false \
        >"$work/dav1d-$1.log" 2>&1 || { tail -20 "$work/dav1d-$1.log" >&2; exit 1; }
    "$tools/bin/ninja" -C "$dav1d/build" -j"$jobs" install >>"$work/dav1d-$1.log" 2>&1 ||
        { tail -20 "$work/dav1d-$1.log" >&2; exit 1; }
}
# Meson's description of a Mac of one processor, for the oldest macOS the app runs on.
mac_cross_file() {
    case "$1" in arm64) family=aarch64 ;; *) family=$1 ;; esac
    cat <<CROSS
[binaries]
c = ['clang', '-arch', '$1']
ar = 'ar'
strip = 'strip'
[built-in options]
c_args = ['-mmacosx-version-min=$MACOS']
c_link_args = ['-mmacosx-version-min=$MACOS']
[host_machine]
system = 'darwin'
cpu_family = '$family'
cpu = '$family'
endian = 'little'
CROSS
}
# A Mac's two builds each have a folder of their own (below); the others are built in one.
if [ "$platform" != macos ]; then
    unpack "$work/src"
    cd "$work/src"
fi
# The programs are taken from where they are built, not installed, so no folder of this
# computer is written into them (FFmpeg records how it was configured).
if [ "$platform" = macos ]; then
    # One build for each processor; the one this Mac doesn't have is cross-compiled.
    get_dav1d
    for arch in $MAC_ARCHS; do
        unpack "$work/src-$arch"
        cross=
        if [ "$arch" != "$(uname -m)" ]; then cross=--enable-cross-compile; fi
        asm=
        if [ "$arch" = x86_64 ]; then asm=--enable-x86asm; fi
        mac_cross_file "$arch" >"$work/mac-$arch.meson"
        build_dav1d "$arch" "$work/mac-$arch.meson"
        (
            cd "$work/src-$arch"
            # Only this build's dav1d can be found, never a library of Homebrew's.
            unset PKG_CONFIG_PATH
            PKG_CONFIG_LIBDIR="$work/dav1d-$arch/built/lib/pkgconfig"
            export PKG_CONFIG_LIBDIR
            ./configure \
                $cross --arch="$arch" --target-os=darwin --cc="clang -arch $arch" \
                --enable-static --disable-shared \
                --disable-autodetect $asm --enable-libdav1d \
                --enable-videotoolbox --enable-audiotoolbox --enable-zlib --enable-bzlib \
                --disable-network --disable-avdevice \
                --disable-programs --enable-ffmpeg --enable-ffprobe \
                --disable-doc --disable-debug \
                --disable-encoders --enable-encoder=rawvideo,pcm_f32le \
                --disable-muxers --enable-muxer=rawvideo,pcm_f32le \
                --disable-protocols --enable-protocol=file,pipe \
                --extra-cflags="-mmacosx-version-min=$MACOS" \
                --extra-ldflags="-mmacosx-version-min=$MACOS" \
                >"$work/configure-$arch.log"
            make -j"$jobs" >"$work/make-$arch.log" 2>&1
        )
    done
elif [ "$platform" = linux ]; then
    asm=--disable-x86asm
    hardware_options=""
    if [ -n "$pc" ]; then
        asm=--enable-x86asm
        if ! pkg-config --exists libva libva-drm libdrm 2>/dev/null; then
            echo "error: VA-API's and DRM's headers aren't installed (sudo apt install pkg-config libva-dev libdrm-dev)" >&2
            exit 1
        fi
        # NVIDIA's codec headers, checked as FFmpeg's source is, and put in the build folder,
        # where configure finds them through pkg-config.
        headers="$work/nv-codec-headers-$NVCODEC_VERSION.tar.gz"
        fetch "$headers" "$NVCODEC_URL" "$NVCODEC_SHA256"
        rm -rf "$work/nv-codec-headers" "$work/nv-codec"
        mkdir -p "$work/nv-codec-headers"
        tar -xzf "$headers" -C "$work/nv-codec-headers" --strip-components 1
        make -C "$work/nv-codec-headers" PREFIX="$work/nv-codec" install >/dev/null
        PKG_CONFIG_PATH="$work/nv-codec/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
        export PKG_CONFIG_PATH
        # The graphics chip's video decoders: VA-API (Intel and AMD) through libva, opening the
        # chip's DRM device (libva-drm, libdrm), and NVIDIA's NVDEC (with CUDA, which it uses).
        hardware_options="--enable-vaapi --enable-libdrm --enable-ffnvcodec --enable-nvdec"
    fi
    get_dav1d
    build_dav1d linux
    # Before any dav1d of this computer's.
    PKG_CONFIG_PATH="$work/dav1d-linux/built/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    export PKG_CONFIG_PATH
    # The same choices as the Mac's, without Apple's frameworks. zlib and bzip2 are the
    # system's own (zlib1g-dev and libbz2-dev to build), as on a Mac. Position-independent, and
    # its relocations read-only once loaded (RELRO, bound at start), as Debian builds its own.
    ./configure \
        --enable-static --disable-shared \
        --disable-autodetect $asm --enable-libdav1d --enable-pic \
        $hardware_options \
        --enable-zlib --enable-bzlib \
        --disable-network --disable-avdevice \
        --disable-programs --enable-ffmpeg --enable-ffprobe \
        --disable-doc --disable-debug \
        --disable-encoders --enable-encoder=rawvideo,pcm_f32le \
        --disable-muxers --enable-muxer=rawvideo,pcm_f32le \
        --disable-protocols --enable-protocol=file,pipe \
        --extra-ldflags="-Wl,-z,relro -Wl,-z,now" \
        >"$work/configure.log"
else
    cross=x86_64-w64-mingw32-
    if ! command -v "${cross}gcc" >/dev/null; then
        echo "error: the mingw-w64 cross compiler (${cross}gcc) isn't installed (brew install mingw-w64)" >&2
        exit 1
    fi
    cat >"$work/windows.meson" <<CROSS
[binaries]
c = '${cross}gcc'
ar = '${cross}ar'
strip = '${cross}strip'
windres = '${cross}windres'
[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
CROSS
    get_dav1d
    build_dav1d windows "$work/windows.meson"
    # Only this build's dav1d can be found, never a library of this computer's; and found with this
    # computer's own pkg-config, as the toolchain has none.
    unset PKG_CONFIG_PATH
    PKG_CONFIG_LIBDIR="$work/dav1d-windows/built/lib/pkgconfig"
    export PKG_CONFIG_LIBDIR
    # The Windows hardware decoders (Direct3D 11 and DXVA2) need only Windows' own headers and
    # libraries. -static leaves out the toolchain's own DLLs. No zlib or bzip2: the toolchain
    # has none, and without them FFmpeg skips only PNG pictures inside videos and the few
    # Matroska files with compressed headers.
    ./configure \
        --enable-cross-compile --target-os=mingw32 --arch=x86_64 --cross-prefix="$cross" \
        --enable-static --disable-shared \
        --disable-autodetect --enable-x86asm --enable-libdav1d --pkg-config=pkg-config \
        --enable-d3d11va --enable-dxva2 \
        --disable-network --disable-avdevice \
        --disable-programs --enable-ffmpeg --enable-ffprobe \
        --disable-doc --disable-debug \
        --disable-encoders --enable-encoder=rawvideo,pcm_f32le \
        --disable-muxers --enable-muxer=rawvideo,pcm_f32le \
        --disable-protocols --enable-protocol=file,pipe \
        --extra-ldflags="-static" \
        >"$work/configure.log"
fi
if [ "$platform" != macos ]; then
    make -j"$jobs" >"$work/make.log" 2>&1
    cd - >/dev/null
fi

rm -rf "$out"
mkdir -p "$out/bin"
for program in ffmpeg ffprobe; do
    if [ "$platform" = macos ]; then
        # Each processor's program, stripped, then the two joined into one.
        set --
        for arch in $MAC_ARCHS; do
            strip -o "$work/$program-$arch" "$work/src-$arch/$program"
            set -- "$@" "$work/$program-$arch"
        done
        lipo -create "$@" -output "$out/bin/$program"
        continue
    fi
    cp "$work/src/$program$exe" "$out/bin/$program$exe"
    if [ "$platform" = windows ]; then
        x86_64-w64-mingw32-strip "$out/bin/$program$exe"
    else
        strip "$out/bin/$program"
    fi
done
# Where the build was made, and how, for SOURCE.txt (a Mac's says so for both of its builds).
source="$work/src"
described() {
    echo "Configured with:"
    configuration | sed -n 's/^ *--/  --/p'
}
if [ "$platform" = macos ]; then
    # A build that needs anything outside macOS (a Homebrew library, say) won't run elsewhere.
    if otool -arch all -L "$out/bin/ffmpeg" "$out/bin/ffprobe" | grep -v ':$' | grep -vE '^\s+(/usr/lib/|/System/Library/)'; then
        echo "error: the FFmpeg build needs libraries from outside macOS (above)" >&2
        exit 1
    fi
    if ! for_every_mac; then
        echo "error: the FFmpeg programs aren't for both processors ($MAC_ARCHS), each for macOS $MACOS" >&2
        exit 1
    fi
    # How each build was configured, one option a line, read from its record.
    recorded() { sed -n 's/^#define FFMPEG_CONFIGURATION "\(.*\)"/\1/p' "$work/src-$1/config.h" | sed 's/ --/\
  --/g'; }
    configuration() { for arch in $MAC_ARCHS; do recorded "$arch"; done; }
    source="$work/src-arm64"
    described() {
        echo "Built once for each kind of Mac,"
        echo "each for macOS $MACOS and later, and joined into programs that run on both. For Apple silicon"
        echo "(arm64) they were configured with:"
        recorded arm64 | sed -n 's/^ *--/  --/p'
        echo "and for Intel (x86_64) with:"
        recorded x86_64 | sed -n 's/^ *--/  --/p'
    }
elif [ "$platform" = linux ]; then
    # Only libraries every Linux has: the C library's own, zlib and bzip2; and on a PC, VA-API's
    # three, which the package depends on (libva2, libva-drm2, libdrm2).
    needed=$(objdump -p "$out/bin/ffmpeg" "$out/bin/ffprobe" | sed -n 's/^ *NEEDED *//p' | sort -u)
    echo "needs: $(echo $needed)"
    allowed='(libc|libm|libpthread|libdl|libz|libbz2)\.so\.[0-9.]+'
    if [ -n "$pc" ]; then allowed="$allowed|libva\.so\.2|libva-drm\.so\.2|libdrm\.so\.2"; fi
    if echo "$needed" | grep -vxE "$allowed"; then
        echo "error: the FFmpeg build needs other libraries (above)" >&2
        exit 1
    fi
    if [ -n "$pc" ]; then
        # VA-API without libva-drm would open no device (configure goes on without it), so all
        # three must be there; and FFmpeg must offer NVIDIA's, VA-API's and DRM's devices.
        for library in libva.so.2 libva-drm.so.2 libdrm.so.2; do
            if ! echo "$needed" | grep -qx "$library"; then
                echo "error: the FFmpeg build doesn't use $library, so VA-API can't decode" >&2
                exit 1
            fi
        done
        devices=$("$out/bin/ffmpeg" -hide_banner -hwaccels)
        for device in cuda vaapi drm; do
            if ! echo "$devices" | grep -qx "$device"; then
                echo "error: the FFmpeg build has no $device decoding (ffmpeg -hwaccels)" >&2
                exit 1
            fi
        done
    fi
    configuration() { "$out/bin/ffmpeg" -hide_banner -buildconf; }
else
    # Only Windows' own DLLs may be needed: the toolchain's runtime DLLs wouldn't be there.
    dlls=$(x86_64-w64-mingw32-objdump -p "$out/bin/ffmpeg.exe" "$out/bin/ffprobe.exe" | sed -n 's/^.*DLL Name: //p' | sort -u)
    echo "needs: $(echo $dlls)"
    if echo "$dlls" | grep -iE 'pthread|libgcc|libstdc'; then
        echo "error: the FFmpeg build needs the toolchain's own libraries (above)" >&2
        exit 1
    fi
    # The programs can't run on this computer, so the configuration is read from the build's record.
    configuration() { sed -n 's/^#define FFMPEG_CONFIGURATION "\(.*\)"/\1/p' "$work/src/config.h" | sed 's/ --/\
  --/g'; }
fi
# Without dav1d an AV1 video plays only where the video hardware takes it.
if [ "$platform" = macos ]; then sources=$MAC_ARCHS; else sources=""; fi
for arch in ${sources:-""}; do
    if ! grep -qx '#define CONFIG_LIBDAV1D_DECODER 1' "$work/src${arch:+-$arch}/config_components.h"; then
        echo "error: the FFmpeg build has no dav1d ($work/src${arch:+-$arch})" >&2
        exit 1
    fi
done
if configuration | grep -qE 'enable-(gpl|nonfree)'; then
    echo "error: the FFmpeg build isn't LGPL" >&2
    exit 1
fi
# -a: every part of a program (of a universal one, both processors' parts).
if strings -a "$out/bin/ffmpeg$exe" "$out/bin/ffprobe$exe" | grep -q "$HOME"; then
    echo "error: the FFmpeg build has a folder of this computer written into it" >&2
    exit 1
fi
cp "$source/COPYING.LGPLv2.1" "$out/COPYING.LGPLv2.1"
cp "$source/LICENSE.md" "$out/LICENSE.md"
# A Linux PC's build: its hardware decoders, for SOURCE.txt, and the notices of NVIDIA's codec
# headers, whose loader is compiled into the programs, so their notices go with them (MIT).
hardware_note() {
    [ "$platform" = linux ] && [ -n "$pc" ] || return 0
    # Two line ends: $(...) keeps the leading ones, and the first ends the line before.
    printf '\n\n'
    echo "They decode on the graphics chip too: through VA-API (Intel and AMD), with the system's"
    echo "libva, libva-drm and libdrm (MIT), and through NVIDIA's NVDEC, which opens NVIDIA's own"
    echo "libraries (libcuda, libnvcuvid) as it runs, where NVIDIA's driver is installed. NVDEC was"
    echo "built with NVIDIA's codec headers as FFmpeg publishes them, nv-codec-headers $NVCODEC_VERSION,"
    echo "  $NVCODEC_URL"
    echo "  (SHA-256 $NVCODEC_SHA256)"
    echo "under the MIT licence; the notice of each of their files is in nv-codec-headers.txt."
}
if [ "$platform" = linux ] && [ -n "$pc" ]; then
    {
        echo "NVIDIA's codec headers (nv-codec-headers $NVCODEC_VERSION), which the NVIDIA decoder (NVDEC)"
        echo "in these copies of ffmpeg and ffprobe is built with: the notice at the top of each file."
        for header in "$work/nv-codec-headers/include/ffnvcodec/"*.h; do
            echo
            echo "include/ffnvcodec/${header##*/}:"
            sed -n '1,/\*\//p' "$header"
        done
    } >"$out/nv-codec-headers.txt"
fi
# dav1d's part of SOURCE.txt: its source, and the words its licences ask to go with the programs
# (its own; that of x86inc.asm, in the builds for Intel and AMD processors; and the Alliance for
# Open Media's patent licence). In SOURCE.txt, so they are wherever the programs are.
dav1d_note() {
    set -- "$work"/dav1d-*/src
    echo "They decode AV1 with dav1d $DAV1D_VERSION, VideoLAN's AV1 decoder, which is linked into them,"
    echo "built unchanged from the source VideoLAN publishes at"
    echo "  $DAV1D_URL"
    echo "  (SHA-256 $DAV1D_SHA256)"
    echo "as a static library with its assembly, for 8, 10 and 12 bits (Meson's options"
    echo "  --buildtype release --default-library static -Dbitdepths=8,16 -Denable_asm=true"
    echo "  -Denable_tools=false -Denable_tests=false). dav1d's licence is BSD 2-clause:"
    echo
    cat "$1/COPYING"
    echo
    echo "Its assembly for Intel and AMD processors uses x86inc.asm, under this licence:"
    echo
    sed -n '/^;\* Copyright/,/^;\*\*\*/s/^;\** \{0,1\}//p' "$1/src/ext/x86/x86inc.asm" | sed '/^\*/d'
    echo
    echo "dav1d comes with the patent licence of the Alliance for Open Media, AV1's makers:"
    echo
    cat "$1/doc/PATENTS"
}
cat >"$out/SOURCE.txt" <<NOTE
These copies of ffmpeg and ffprobe are FFmpeg $VERSION, licensed under the GNU Lesser General
Public License, version 2.1 or later (COPYING.LGPLv2.1, and LICENSE.md for the details).

They were built from the source FFmpeg publishes at
  $URL
  (SHA-256 $SHA256)
$(patched)

$(described)$(hardware_note)

FFmpeg is a trademark of Fabrice Bellard, originator of the FFmpeg project. SoftPresenter runs
these programs as separate programs; no FFmpeg code is built into SoftPresenter itself.

$(dav1d_note)
NOTE
echo "$DAV1D_VERSION" >"$out/DAV1D"
# dav1d's licence by itself, for the Linux package's copyright file.
if [ "$platform" = linux ]; then cp "$work/dav1d-linux/src/COPYING" "$out/dav1d-COPYING.txt"; fi
printf '%s\n' "$patch_sums" >"$out/PATCHES"
if [ "$platform" = linux ]; then echo "$hardware" >"$out/HARDWARE"; fi
echo "$VERSION" >"$out/VERSION"
echo "built FFmpeg $VERSION in $out: $(du -sh "$out/bin" | cut -f1)"
