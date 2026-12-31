#!/usr/bin/env python3
"""Check all actual ELF files in the extracted AppImage against the exact
build runner inventory, including version/owner and installed APT candidate.
This is a provenance/security-update gate, not a claim of no vulnerabilities.
"""
import csv
import json
from pathlib import Path
import re
import subprocess
import sys

app = Path(sys.argv[1])
output = Path(sys.argv[2])
inventory = app / "usr/share/doc/rustysnip/native-owners.tsv"
with inventory.open(newline="") as stream:
    owners = list(csv.DictReader(stream, delimiter="\t"))
byname = {}
for row in owners:
    name = Path(row["library"]).name
    byname.setdefault(name, []).append(row)
rows = []
checked = {}
media = {"libavcodec.so.63", "libavformat.so.63", "libavutil.so.61",
         "libswscale.so.10", "libswresample.so.7", "libx264.so.165"}
for file in sorted(app.rglob("*")):
    if file.is_symlink() or not file.is_file():
        continue
    with file.open("rb") as stream:
        if stream.read(4) != b"\x7fELF":
            continue
    relative = str(file.relative_to(app))
    links = subprocess.check_output(["readelf", "-d", str(file)], text=True)
    match = re.search(r"SONAME.*\[(.*)\]", links)
    soname = match.group(1) if match else file.name
    if relative == "usr/bin/rustysnip":
        rows.append({"relative_path": relative, "soname": soname, "source": "application"})
        continue
    if soname in media:
        rows.append({"relative_path": relative, "soname": soname,
                     "source": "x264:b35605ace3ddf7c1a5d67a2eb553f034aef41d55" if soname.startswith("libx264") else "ffmpeg:9.1"})
        continue
    matches = byname.get(soname, []) + byname.get(file.name, [])
    distinct = {(row["binary_package"], row["binary_version"], row["source_package"], row["source_version"])
                for row in matches if row.get("binary_version") and row.get("source_package") and row.get("source_version")}
    if len(distinct) != 1:
        raise SystemExit(f"Unresolved or ambiguous native source owner: {relative} ({soname}) {distinct}")
    pkg, version, source, source_version = distinct.pop()
    if pkg not in checked:
        installed = subprocess.check_output(["dpkg-query", "-W", "-f=${Version}", pkg], text=True).strip()
        policy = subprocess.check_output(["apt-cache", "-o", "APT::Get::Always-Include-Phased-Updates=true", "policy", pkg], text=True)
        candidate = re.search(r"(?m)^\s*Candidate:\s*(.+)$", policy)
        checked[pkg] = (installed, candidate.group(1).strip() if candidate else "")
    installed, candidate = checked[pkg]
    if installed != version or installed != candidate:
        raise SystemExit(f"Stale or changed bundled native library: {relative} {pkg}, recorded {version}, installed {installed}, candidate {candidate}")
    rows.append({"relative_path": relative, "soname": soname, "binary_package": pkg,
                 "binary_version": version, "source_package": source, "source_version": source_version})
need = {entry["soname"] for entry in rows}
if not media.issubset(need) or "rustysnip" not in need:
    raise SystemExit("Required application or pinned media library missing")
output.write_text(json.dumps(rows, indent=2) + "\n")
print(f"Verified {len(rows)} bundled ELF files and {len(checked)} actual authenticated APT package candidates.")
