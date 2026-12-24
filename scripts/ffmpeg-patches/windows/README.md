# Patches for the Windows FFmpeg

`scripts/build-ffmpeg.sh windows` applies every `*.patch` here, in filename order, to FFmpeg 9.0.2's
source before building. The Mac and Linux builds are unchanged, and so is dav1d in every build.

- **`scale_d3d11-single-textures.patch`** fixes FFmpeg's Direct3D 11 scaler (`scale_d3d11`), which fails
  on Intel UHD 770 graphics ("Failed to configure output pad", then "Failed to create input view"). With
  it, the graphics chip shrinks a 4K video to the screen's size, about one processor core less per 4K
  video on that PC. It changes three things:
  1. The output frames are single textures, not an NV12 render-target texture array, which Intel and
     AMD drivers refuse. **FFmpeg is fixing this itself in pull request #24115 on code.ffmpeg.org**
     (issue #23835). Once that is merged and in a release we build from, drop this hunk, build with
     FFmpeg's own fix, and test 4K on Windows again.
  2. The input view's `FourCC` is 0, as Microsoft documents, not the texture's DXGI format.
  3. The stream source rectangle is set to the picture's size, so the decoder's padding isn't scaled in.

  Changes 2 and 3 aren't reported or fixed upstream yet (checked 14 Dec 2026).
