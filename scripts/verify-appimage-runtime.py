#!/usr/bin/env python3
"""Verify the exact pinned AppImage Type-2 runtime after packaging.
appimagetool fills the 16-byte .digest_md5 section in the otherwise unchanged
ELF prefix. The checked runtime SHA fixes the layout and every other byte.
"""
import hashlib
from pathlib import Path
import sys

UPSTREAM_SHA256 = "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46"
RUNTIME_BYTES = 944632
DIGEST_OFFSET = 0xE3900
DIGEST_BYTES = 16
runtime, appimage = map(Path, sys.argv[1:3])
original = runtime.read_bytes()
if len(original) != RUNTIME_BYTES or hashlib.sha256(original).hexdigest() != UPSTREAM_SHA256:
    raise SystemExit("unexpected upstream AppImage runtime")
with appimage.open("rb") as stream:
    embedded = stream.read(RUNTIME_BYTES)
head = DIGEST_OFFSET
tail = DIGEST_OFFSET + DIGEST_BYTES
if len(embedded) != RUNTIME_BYTES or embedded[:head] != original[:head] or embedded[tail:] != original[tail:]:
    raise SystemExit("embedded AppImage runtime differs outside the appimagetool digest section")
if original[head:tail] != bytes(DIGEST_BYTES) or embedded[head:tail] == bytes(DIGEST_BYTES):
    raise SystemExit("unexpected AppImage digest section")
print("Pinned runtime fedfad51 verified; only .digest_md5 payload-specific bytes differ.")
print("Embedded runtime prefix SHA256:", hashlib.sha256(embedded).hexdigest())
