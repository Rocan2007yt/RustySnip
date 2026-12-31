#!/usr/bin/env python3
"""Collect the resolved target's Cargo source/licence inventory without fetching.

Validation builds may report incomplete evidence; only --archive requires
all resolved crates and their original SHA-256-verified source archives.
That option stages source material separately, never uploads or publishes it.
"""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("destination", type=Path)
parser.add_argument("--archive", type=Path, help="directory for exact .crate source archives")
args = parser.parse_args()
root = Path.cwd()
out = args.destination
out.mkdir(parents=True, exist_ok=True)
cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
packages = {(p["name"], p["version"]): p for p in lock["package"] if "source" in p}

# cargo tree only resolves the actual build target; keep dev-only inactive
# dependencies out of the mandatory archive list. Never silently claim a
# fallback scan is complete if Cargo's offline resolver refuses.
target = ""
coverage = []
try:
    host = subprocess.check_output(["rustc", "-vV"], text=True)
    target = next(line.split(": ", 1)[1] for line in host.splitlines() if line.startswith("host: "))
    env = dict(os.environ, CARGO_TERM_COLOR="never")
    tree = subprocess.run(
        ["cargo", "tree", "--locked", "--offline", "--target", target,
         "--edges", "normal,build", "--prefix", "none", "--format", "{p}"],
        check=True, text=True, capture_output=True, env=env,
    )
    keys = {
        (match.group(1), match.group(2))
        for line in tree.stdout.splitlines()
        if (match := re.match(r"^([\w-]+) v(\S+)", line))
        and (match.group(1), match.group(2)) in packages
    }
    if not keys:
        raise ValueError("no resolved registry packages")
    coverage.append(f"Resolved target: {target}; {len(keys)} registry packages.")
    complete = True
except (OSError, ValueError, StopIteration, subprocess.CalledProcessError) as error:
    keys = set(packages)
    coverage.append(f"Incomplete offline target resolution: {error}")
    coverage.append("Fallback scans already downloaded Cargo.lock entries; not release-ready.")
    complete = False

fields = ["crate", "version", "declared_license", "license_file", "source_url",
          "sha256", "notices_copied", "coverage"]
rows = []
missing = []
if args.archive:
    args.archive.mkdir(parents=True, exist_ok=True)
for name, version in sorted(keys):
    package = packages[(name, version)]
    src = package["source"]
    filename = f"{name}-{version}"
    checksum = package.get("checksum", "")
    url = (f"https://static.crates.io/crates/{name}/{filename}.crate"
           if src == "registry+https://github.com/rust-lang/crates.io-index" else src)
    row = dict(zip(fields, (name, version, "", "", url, checksum, 0, "missing")))
    candidates = sorted(cargo.glob(f"registry/src/*/{filename}/Cargo.toml"))
    if candidates:
        manifest = tomllib.loads(candidates[0].read_text(encoding="utf-8"))
        meta = manifest.get("package", {})
        row["declared_license"] = str(meta.get("license", ""))
        row["license_file"] = str(meta.get("license-file", ""))
        crate = candidates[0].parent.resolve()
        dest = out / filename
        paths = {
            file for file in crate.iterdir()
            if file.is_file() and file.name.upper().startswith(
                ("LICENSE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"))
        }
        if row["license_file"]:
            file = (crate / row["license_file"]).resolve()
            if file.is_relative_to(crate) and file.is_file():
                paths.add(file)
        for file in sorted(paths):
            resolved = file.resolve()
            if not resolved.is_relative_to(crate):
                continue
            dest.mkdir(exist_ok=True)
            rel = resolved.relative_to(crate)
            (dest / rel).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(resolved, dest / rel)
            row["notices_copied"] += 1
        row["coverage"] = "metadata captured"
        if not row["declared_license"] and not row["license_file"]:
            coverage.append(f"REVIEW missing declared license: {filename}")
        if not row["notices_copied"]:
            coverage.append(f"REVIEW missing notice text: {filename}")
    else:
        missing.append(filename)
        if complete:
            coverage.append(f"REVIEW resolved crate source not found: {filename}")
    if args.archive and complete:
        archives = sorted(cargo.glob(f"registry/cache/*/{filename}.crate"))
        if not archives or not checksum:
            missing.append(f"{filename}.crate")
        else:
            archive = archives[0]
            with archive.open("rb") as stream:
                actual = hashlib.file_digest(stream, "sha256").hexdigest()
            if actual != checksum:
                missing.append(f"{filename}.crate checksum mismatch")
            else:
                shutil.copyfile(archive, args.archive / archive.name)
    rows.append(row)

with (out / "rust-crates.tsv").open("w", newline="", encoding="utf-8") as file:
    writer = csv.DictWriter(file, fieldnames=fields, delimiter="\t")
    writer.writeheader()
    writer.writerows(rows)
coverage.append(f"Missing cache entries: {len(missing)}")
coverage.append("Inventory only; manually verify all effective license obligations before publication.")
(out / "coverage.txt").write_text("\n".join(coverage) + "\n", encoding="utf-8")
print(coverage[0])
if args.archive and (not complete or missing):
    raise SystemExit("Corresponding-source archive incomplete: " + ", ".join(missing[:20]))
