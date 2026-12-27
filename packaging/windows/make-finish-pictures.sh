#!/bin/sh
# Draws the picture beside the installer's last page: a dark panel with SoftPresenter's mark (the
# card and the dot of assets/icons/icon.svg). One for each of Windows' usual scalings, at the size
# NSIS's page gives it there with Segoe UI 9, so that nothing is stretched. Needs ImageMagick.
set -eu
cd "$(dirname "$0")"
for size in 100:191:362 125:218:482 150:272:603 200:354:772; do
    scaling=${size%%:*}
    rest=${size#*:}
    wide=${rest%%:*}
    tall=${rest#*:}
    # The mark, drawn eight times as large on the icon's own grid (799 x 553, corners 143), then made smaller.
    card=$((wide * 48 / 100))
    magick -size 1597x1105 xc:'#1c1c1c' -fill '#F3F3EF' -draw 'roundrectangle 0,0 1596,1104 287,287' \
        -fill '#FF4A1A' -draw 'circle 1198,379 1198,174' -filter Lanczos -resize "${card}x" mark.miff
    magick -size "${wide}x${tall}" xc:'#1c1c1c' mark.miff -gravity center -composite \
        +dither -colors 256 -type Palette -compress none "BMP3:finish-$scaling.bmp"
done
rm -f mark.miff
