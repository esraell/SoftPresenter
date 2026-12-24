"""Makes the films with a damaged stretch that ffmpeg.rs tests with, and longer ones to look at by hand.

    damaged-films.py FFMPEG FFPROBE FOLDER

Each is a small H.264 film whose pictures' data is overwritten with 0xff for a while: 2, 6 or 20
seconds, or from there to its end. One has a sound track, undamaged. FFMPEG needs libx264.
"""
import json
import subprocess
import sys

GOOD = 3
FILMS = [
    ("film-damaged-2", 2, 3),
    ("film-damaged-6", 6, 3),
    ("film-damaged-6-with-sound", 6, 3),
    ("film-damaged-20", 20, 3),
    ("film-damaged-to-its-end", 8, 0),
]


def run(*command):
    return subprocess.run(command, check=True, capture_output=True).stdout


ffmpeg, ffprobe, folder = sys.argv[1:4]
for name, damaged, after in FILMS:
    path = f"{folder}/{name}.mkv"
    source = f"testsrc2=s=320x180:r=30:d={GOOD + damaged + after}"
    encoded = ["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "30", "-bf", "0", "-crf", "48", "-preset", "veryslow"]
    tone = ["-f", "lavfi", "-i", f"sine=d={GOOD + damaged + after}", "-c:a", "aac", "-b:a", "16k"]
    sound = tone if name.endswith("with-sound") else []
    run(ffmpeg, "-v", "error", "-y", "-f", "lavfi", "-i", source, *sound, *encoded, "-bitexact", path)
    said = json.loads(run(ffprobe, "-v", "error", "-show_packets", "-select_streams", "v", "-of", "json", path))
    with open(path, "rb") as file:
        film = bytearray(file.read())
    count = 0
    for packet in said["packets"]:
        if GOOD <= float(packet["pts_time"]) < GOOD + damaged:
            at, size = int(packet["pos"]), int(packet["size"])
            # Where a block of Matroska's is: the track (1), three bytes about it, then its data.
            data = film.index(b"\x81", at, at + 12) + 4
            film[data : data + size] = b"\xff" * size
            count += 1
    with open(path, "wb") as file:
        file.write(film)
    print(f"{path}: {count} of {len(said['packets'])} pictures damaged, {len(film)} bytes")
