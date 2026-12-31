#!/usr/bin/env python3
"""Map copied dylibs to their original package recipes, licences and versions.

Reads the dylibbundler log of the exact build rather than guessing from the
current upstream formula or port. Missing origins are flagged for release
review. This script neither fetches binaries nor publishes anything.
"""
import csv
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

log, dest = Path(sys.argv[1]), Path(sys.argv[2])
dest.mkdir(parents=True, exist_ok=True)
shutil.copyfile(log, dest / "dylibbundler.log")
origins = sorted(set(re.findall(r'cp -n "([^"]+)"', log.read_text(errors="replace"))))
rows, notes = [], []
recorded = set()

def capture(cmd):
    try:
        result = subprocess.run(cmd, text=True, capture_output=True)
    except OSError:
        return ""
    return result.stdout.strip() if result.returncode == 0 else ""

def copy_licences(root, target):
    if not root.is_dir():
        return
    for file in root.iterdir():
        if file.is_file() and file.name.upper().startswith(
            ("LICENSE", "COPYING", "NOTICE", "COPYRIGHT")):
            target.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, target / file.name)

for origin in origins:
    path = Path(origin)
    resolved = path.resolve()
    owner = ""
    media = os.environ.get("RUSTYSNIP_MEDIA_PREFIX")
    if media and resolved.is_relative_to(Path(media).resolve() / "lib"):
        if resolved.name.startswith(("libav", "libsw")):
            owner = "pinned-media:ffmpeg@9.1"
        elif resolved.name.startswith("libx264"):
            owner = "pinned-media:x264@b35605ace3ddf7c1a5d67a2eb553f034aef41d55"
    elif str(resolved).startswith("/opt/homebrew/Cellar/"):
        parts = resolved.parts
        if len(parts) >= 7:
            formula, version = parts[4:6]
            keg = Path(*parts[:6])
            owner = f"homebrew:{formula}@{version}"
            if owner not in recorded:
                target = dest / "homebrew" / formula / version
                target.mkdir(parents=True, exist_ok=True)
                receipt = keg / "INSTALL_RECEIPT.json"
                if receipt.is_file():
                    shutil.copyfile(receipt, target / receipt.name)
                else:
                    notes.append(f"REVIEW receipt missing: {owner}")
                recipes = list((keg / ".brew").glob("*.rb"))
                for recipe in recipes:
                    shutil.copyfile(recipe, target / recipe.name)
                if not recipes:
                    notes.append(f"REVIEW installed formula missing: {owner}")
                copy_licences(keg, target / "licenses")
                recorded.add(owner)
    elif str(resolved).startswith("/opt/local/"):
        port = "/opt/local/bin/port"
        provided = capture([port, "provides", str(path)]) or capture([port, "provides", str(resolved)])
        match = re.search(r"is provided by:\s+([^\s]+)", provided)
        if match:
            name = match.group(1)
            installed = capture([port, "-q", "installed", name])
            owner = f"macports:{name}"
            if owner not in recorded:
                target = dest / "macports" / name
                target.mkdir(parents=True, exist_ok=True)
                (target / "installed.txt").write_text(installed + "\n")
                portfile = Path(capture([port, "file", name]))
                if portfile.is_file():
                    shutil.copyfile(portfile, target / "Portfile")
                    files = portfile.parent / "files"
                    if files.is_dir():
                        for patch in files.rglob("*"):
                            if patch.is_file() and patch.resolve().is_relative_to(files.resolve()):
                                local = target / "files" / patch.relative_to(files)
                                local.parent.mkdir(parents=True, exist_ok=True)
                                shutil.copyfile(patch, local)
                            elif patch.is_symlink():
                                notes.append(f"REVIEW external patch symlink: {patch.name} ({owner})")
                    # Preserve PortGroup implementations referenced by this recipe.
                    groups = portfile.parents[2] / "_resources/port1.0/group"
                    for group, version in re.findall(
                        r"(?m)^\s*PortGroup\s+(\S+)\s+(\S+)", portfile.read_text()
                    ):
                        script = groups / f"{group}-{version}.tcl"
                        if script.is_file():
                            (target / "PortGroups").mkdir(exist_ok=True)
                            shutil.copyfile(script, target / "PortGroups" / script.name)
                        else:
                            notes.append(f"REVIEW missing PortGroup {group}-{version}: {owner}")
                else:
                    notes.append(f"REVIEW Portfile missing: {owner}")
                # Package-owned notice files, not unrelated system documents.
                for line in capture([port, "contents", name]).splitlines():
                    file = Path(line.strip())
                    if file.is_absolute() and file.is_file() and file.name.upper().startswith(
                        ("LICENSE", "COPYING", "NOTICE", "COPYRIGHT")
                    ):
                        local = target / "licenses" / str(file).lstrip("/")
                        local.parent.mkdir(parents=True, exist_ok=True)
                        shutil.copyfile(file, local)
                recorded.add(owner)
            owner += " " + installed.replace("\n", " ")
    if not owner:
        owner = "UNRESOLVED"
        notes.append(f"REVIEW package owner unresolved: {origin}")
    rows.append((path.name, origin, str(resolved), owner))
with (dest / "native-owners.tsv").open("w", newline="", encoding="utf-8") as file:
    writer = csv.writer(file, delimiter="\t")
    writer.writerow(("library", "original_path", "resolved_path", "package"))
    writer.writerows(rows)
notes.insert(0, f"Original dylibs recorded: {len(origins)}")
if not origins:
    notes.append("REVIEW no copied library paths detected; evidence incomplete")
notes.append("Review package recipes, exact source archives, and any missing notices before release.")
(dest / "coverage.txt").write_text("\n".join(notes) + "\n", encoding="utf-8")
