#!/usr/bin/env python3
"""Verify the effective configure, license and available codecs of the exact
shared libraries. Never invoke or locate an external ffmpeg executable."""
import ctypes
from pathlib import Path
import platform
import sys

directory = Path(sys.argv[1])
suffix = ".dylib" if platform.system() == "Darwin" else ".so"

def load(name):
    candidates = sorted(directory.glob(f"{name}{suffix}"))
    if not candidates:
        # AppImage packaging may retain versioned sonames only.
        candidates = sorted(directory.glob(f"{name}.*.dylib" if suffix == ".dylib" else f"{name}.so.*"))
    if not candidates:
        raise SystemExit(f"required media library not found: {name} in {directory}")
    return ctypes.CDLL(str(candidates[0]))

codec = load("libavcodec")
fmt = load("libavformat")
for name in ("libavutil", "libswscale", "libswresample", "libx264"):
    load(name)
def string_function(lib, name):
    fun = getattr(lib, name)
    fun.argtypes = []
    fun.restype = ctypes.c_char_p
    return fun().decode("utf-8")

config = string_function(codec, "avcodec_configuration")
license = string_function(codec, "avcodec_license")
print("avcodec_configuration:", config)
print("avcodec_license:", license)
assert "GPL version 3 or later" in license, "unexpected effective FFmpeg license"
for flag in ("--enable-gpl", "--enable-version3", "--enable-libx264",
             "--disable-autodetect", "--disable-everything", "--disable-network",
             "--disable-programs"):
    assert flag in config, f"missing required configure flag: {flag}"
for flag in ("--enable-libzvbi", "--enable-nonfree", "--enable-libx265",
             "--enable-libfdk-aac"):
    assert flag not in config, f"forbidden configure flag: {flag}"

for fn, names in (
    ("avcodec_find_encoder_by_name", [b"libx264", b"aac"]),
    ("avcodec_find_decoder_by_name", [b"h264", b"aac"]),
):
    f = getattr(codec, fn)
    f.argtypes = [ctypes.c_char_p]
    f.restype = ctypes.c_void_p
    for name in names:
        assert f(name), f"required codec unavailable: {name.decode()}"
find = fmt.av_find_input_format
find.argtypes = [ctypes.c_char_p]
find.restype = ctypes.c_void_p
assert find(b"mov"), "MOV/MP4 demuxer unavailable"
guess = fmt.av_guess_format
guess.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p]
guess.restype = ctypes.c_void_p
assert guess(b"mp4", None, None), "MP4 muxer unavailable"
encoder = codec.avcodec_find_encoder_by_name
assert not encoder(b"libx265"), "unexpected extra x265 encoder"
print("Verified exact minimal media libraries: libx264/AAC encoders, H.264/AAC decoders, MP4 mux/demux.")
