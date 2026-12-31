#!/usr/bin/env python3
"""Stage exact-six official files locally. No network, tag, branch or release writes.
Input is authentic GitHub run/jobs/artifact JSON plus downloaded artifact ZIPs
named by numeric artifact id. Source review is a separate required gate.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import zipfile

REPO = "Rocan2007yt/RustySnip"

def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()

def need(condition, message):
    if not condition:
        raise SystemExit(message)

def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))

def pe_machine(stream):
    header = stream.read(64)
    need(header[:2] == b"MZ" and len(header) == 64, "invalid PE header")
    stream.seek(struct.unpack_from("<I", header, 60)[0])
    sig = stream.read(6)
    need(sig[:4] == b"PE\0\0" and len(sig) == 6, "invalid PE signature")
    return struct.unpack_from("<H", sig, 4)[0]

def check_format(path, kind, expected_notice):
    with path.open("rb") as stream:
        magic = stream.read(8)
        if kind == "setup":
            stream.seek(0)
            # NSIS bootstrap is often PE32; the workflow verifies the
            # installed x64 RustySnip executable's version and startup.
            need(pe_machine(stream) in (0x14c, 0x8664), f"unexpected setup PE: {path.name}")
        elif kind == "zip":
            need(magic[:2] == b"PK", "invalid portable ZIP")
            with zipfile.ZipFile(path) as archive:
                files = archive.namelist()
                need("RustySnip/rustysnip.exe" in files, "portable ZIP lacks application")
                need("RustySnip/DISTRIBUTION_NOTICE.md" in files, "portable ZIP lacks distribution notice")
                with archive.open("RustySnip/rustysnip.exe") as exe:
                    need(pe_machine(exe) == 0x8664, "portable application is not x64")
                notice = archive.read("RustySnip/DISTRIBUTION_NOTICE.md").replace(b"\r\n", b"\n")
                need(notice == expected_notice, "portable notice differs from tested source")
        elif kind == "deb":
            need(magic == b"!<arch>\n", "invalid DEB archive")
        elif kind == "appimage":
            need(magic[:5] == b"\x7fELF\x02", "AppImage is not ELF64")
            stream.seek(18)
            need(stream.read(2) == b"\x3e\x00", "AppImage is not x86-64")
        elif kind == "dmg":
            stream.seek(-512, 2)
            need(stream.read(4) == b"koly", "invalid UDIF DMG trailer")

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--version", required=True)
parser.add_argument("--commit", required=True)
parser.add_argument("--run-id", type=int, required=True)
parser.add_argument("--run-json", type=Path, required=True)
parser.add_argument("--jobs-json", type=Path, required=True)
parser.add_argument("--artifacts-json", type=Path, required=True)
parser.add_argument("--artifact-zips", type=Path, required=True)
parser.add_argument("--source-assets", type=Path, required=True)
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
need(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", args.version), "invalid version")
need(re.fullmatch(r"[a-f0-9]{40}", args.commit), "commit must be full SHA")
need(not args.output.exists(), "refusing to overwrite an existing staging directory")
prefix = f"RustySnip-{args.version}"
run = read_json(args.run_json)
need(run["id"] == args.run_id and run["head_sha"] == args.commit, "run SHA/id mismatch")
need(run["status"] == "completed" and run["conclusion"] == "success", "validation incomplete")
need(run.get("name") == "Validate installers" and run.get("path") == ".github/workflows/validate-installers.yml", "unexpected validation workflow")
need(run.get("repository", {}).get("full_name") == REPO, "run repository mismatch")
jobs = read_json(args.jobs_json)["jobs"]
expected_jobs = {
    "windows": ["Tests", "Build release", "Smoke NSIS migration guard, install, upgrade and uninstall"],
    "linux": ["Build and verify pinned H264/AAC media libraries", "Tests", "Functional X11 capture, OCR, video and GIF", "Install and launch the DEB", "Package native AppImage", "Smoke the actual AppImage settings window"],
    "macOS x64 DMG": ["Build and verify pinned H264/AAC media libraries", "Tests", "Build release and package"],
    "macOS arm64 DMG": ["Build and verify pinned H264/AAC media libraries", "Tests", "Build release and package"],
}
need(len(jobs) == len(expected_jobs), "unexpected job count")
for job in jobs:
    name = job["name"]
    need(name in expected_jobs and job["conclusion"] == "success" and job["status"] == "completed", f"job not successful: {name}")
    need(job.get("head_sha", args.commit) == args.commit, f"job SHA mismatch: {name}")
    steps = {step["name"]: step["conclusion"] for step in job["steps"]}
    for step in expected_jobs[name]:
        need(steps.get(step) == "success", f"required step not successful: {name}/{step}")

expected = {
    "windows-x64-setup-validation": (f"{prefix}-windows-x64-Setup.exe", "setup", "windows"),
    "windows-x64-zip-validation": (f"{prefix}-portable.zip", "zip", "windows"),
    "linux-x64-deb-validation": (f"{prefix}-linux-x64.deb", "deb", "linux"),
    "linux-x64-appimage-validation": (f"{prefix}-linux-x64.AppImage", "appimage", "linux"),
    "macos-x64-dmg-validation": (f"{prefix}-macos-x64.dmg", "dmg", "macOS x64 DMG"),
    "macos-arm64-dmg-validation": (f"{prefix}-macos-arm64.dmg", "dmg", "macOS arm64 DMG"),
}
all_artifacts = read_json(args.artifacts_json)["artifacts"]
artifacts = {artifact["name"]: artifact for artifact in all_artifacts}
need(len(artifacts) == len(all_artifacts), "duplicate artifact names")
expected_media_sources = {"linux-x64-media-source-validation", "macos-x64-media-source-validation", "macos-arm64-media-source-validation"}
need(set(artifacts) == set(expected) | expected_media_sources, "unexpected artifact inventory or missing installer/media source")
need(all(not artifacts[name].get("expired") for name in expected_media_sources), "media source evidence expired")
# Source manifests and review approval are independent of successful packaging.
source_manifest_name = f"{prefix}-source-manifest.json"
source_manifest = read_json(args.source_assets / source_manifest_name)
need(source_manifest["source_commit"] == args.commit and source_manifest["validation_run_id"] == args.run_id and source_manifest["version"] == args.version, "source manifest identity mismatch")
components = source_manifest["components"]
need(isinstance(components, list) and bool(components), "component source inventory missing")
review = source_manifest["review"]
need(review["status"] == "approved" and review["unresolved"] == [] and review["linux_combined_license"] == "GPL-3.0-only" and review["macos_combined_license"] == "GPL-3.0-or-later" and review["application_source_license"] == "MIT", "source/licence gate not cleared")
required_sources = {
    f"{prefix}-source.tar.gz",
    f"{prefix}-rust-sources.tar.gz",
    f"{prefix}-unix-media-sources.tar.gz",
    f"{prefix}-linux-native-sources.tar.gz",
    f"{prefix}-macos-x64-native-sources.tar.gz",
    f"{prefix}-macos-arm64-native-sources.tar.gz",
    f"{prefix}-windows-installer-sources.tar.gz",
}
source_entries = {item["name"]: item for item in source_manifest["source_assets"]}
need(set(source_entries) == required_sources, "source manifest does not describe the exact required source assets")
for name, item in source_entries.items():
    path = args.source_assets / name
    need(path.is_file() and path.stat().st_size == item["size"] and sha256(path) == item["sha256"], f"source asset mismatch: {name}")
notice_path = Path(__file__).resolve().parents[1] / "docs" / "DISTRIBUTION_NOTICE.md"
notice = notice_path.read_bytes().replace(b"\r\n", b"\n")
need(f"/releases/tag/v{args.version}".encode() in notice, "distribution notice release URL mismatch")
for name in required_sources | {source_manifest_name}:
    need(f"/releases/download/v{args.version}/{name}".encode() in notice, f"source notice link missing: {name}")
args.output.mkdir()
try:
    manifest = {"repository": REPO, "version": args.version, "commit": args.commit, "validation_run_id": args.run_id, "installers": [], "supplemental_source_assets": []}
    for name, (filename, kind, job) in expected.items():
        artifact = artifacts[name]
        need(not artifact.get("expired"), f"artifact expired: {name}")
        need(artifact.get("workflow_run", {}).get("head_sha", args.commit) == args.commit, f"artifact SHA mismatch: {name}")
        path = args.artifact_zips / f"{artifact['id']}.zip"
        need(path.is_file(), f"missing exact downloaded artifact archive: {artifact['id']}.zip")
        digest = artifact.get("digest")
        if digest:
            need(digest == "sha256:" + sha256(path), f"outer artifact archive digest mismatch: {name}")
        with zipfile.ZipFile(path) as archive:
            files = [entry for entry in archive.infolist() if not entry.is_dir()]
            need(len(files) == 1 and files[0].filename == filename, f"unexpected artifact payload: {name}")
            member = files[0]
            dest = args.output / filename
            with archive.open(member) as src, dest.open("xb") as out:
                shutil.copyfileobj(src, out)
            need(dest.stat().st_size == member.file_size, f"payload size mismatch: {filename}")
        check_format(dest, kind, notice)
        manifest["installers"].append({"name": filename, "sha256": sha256(dest), "size": dest.stat().st_size, "artifact_id": artifact["id"], "job": job, "validation": "success"})
    for name in sorted(required_sources | {source_manifest_name}):
        dest = args.output / name
        # Staged sources can be large. Link already verified immutable
        # files on the same filesystem; copy only when linking is unavailable.
        # The resulting stage is re-hashed before publication, never modified.
        try:
            os.link(args.source_assets / name, dest)
        except OSError:
            shutil.copyfile(args.source_assets / name, dest)
        manifest["supplemental_source_assets"].append({"name": name, "sha256": sha256(dest), "size": dest.stat().st_size})
    shutil.copyfile(notice_path, args.output / "DISTRIBUTION_NOTICE.md")
    manifest_path = args.output / "release-manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    files = sorted(p for p in args.output.iterdir() if p.is_file())
    (args.output / "SHA256SUMS.txt").write_text("".join(f"{sha256(p)}  {p.name}\n" for p in files), encoding="utf-8")
    print("Locally staged exact six verified installers, source assets and checksums; no publication performed.")
except BaseException:
    shutil.rmtree(args.output)
    raise
