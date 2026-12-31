# RustySnip releases

## Current candidate

- Latest previous public release: **v0.3.0**.
- Candidate version: **v0.3.1** (not an official release yet).
- Six desktop installers, no Android.

The version in Cargo.toml must match the RustySnip package in Cargo.lock,
the Windows application manifest, NSIS version metadata and the version fallback
for the old PowerShell installer. Build outputs derive the version from
Cargo.toml; macOS CFBundleVersion and Debian package Version must match it.
Avoid changing any old release or tag.

## Single build route

Use the GitHub Actions workflow **Validate installers**. The previous
`build.yml` workflow, which also reacted to tags and produced obsolete
packages, is retired. The canonical workflow builds validation artifacts
on the repair branches or via workflow_dispatch, with read-only repository
permissions. It never writes a tag or publishes a release. Do not start a
second workflow on an existing active run.

The final build must pass NSIS migration guard, install, upgrade, app startup and uninstall with user data preserved, installed DEB window
startup, verified AppImage keyboard/tray runtime dependencies and visible
window, synthetic Linux capture / PNG / clipboard / actual OCR /
MP4 H.264 + AAC / GIF, and both native macOS DMG builds. Record untested
native interactions and permissions rather than declaring them verified.
The installed app and installer metadata must be 0.3.1 for this candidate.

| System | Artifact contents for official release |
| --- | --- |
| Windows x64 | RustySnip-0.3.1-windows-x64-Setup.exe |
| Windows x64 portable | RustySnip-0.3.1-portable.zip |
| Linux x64 | RustySnip-0.3.1-linux-x64.deb |
| Linux x64 portable | RustySnip-0.3.1-linux-x64.AppImage |
| macOS Intel x64 | RustySnip-0.3.1-macos-x64.dmg |
| macOS Apple Silicon arm64 | RustySnip-0.3.1-macos-arm64.dmg |

CI artifact/archive names may have a `validation` suffix. Only the actual
tested binaries inside those archives may become the official assets,
not the temporary Actions ZIP containers. Renaming a verified file must not
change its contents or SHA-256. Produce a final manifest and SHA256SUMS.

## Windows installer migration

The canonical compiler is NSIS 3.13, from
https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip
with SHA-256 `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8`.
The installer uses zlib compression and ships the upstream COPYING. No paid
Inno Setup licence is required. The old Inno installer is historical and
must not be used by the canonical workflow.

Existing v0.3.0 Inno (or old PowerShell) installations are explicitly
detected. The new installer refuses silent or interactive replacement;
the user must close RustySnip, back up any personally stored installation
folder files, and uninstall the earlier copy via Windows installed apps
before running v0.3.1. Never execute the previous uninstaller from an
unverified registry string. Subsequent NSIS upgrades preserve the same
per-user directory, and settings, screenshots and recordings are not
deleted by the new uninstaller.

## Publication gate

1. Confirm all six artifacts were generated from the exact tested commit.
   Extract their real files and record version, architecture, filename,
   size, SHA-256 and test evidence. Check the intended tag is unused.
2. Complete [the source and licence audit](RELEASE_SOURCE_COMPLIANCE.md),
   including the real effective FFmpeg licence and the exact corresponding
   source assets required by the linked components. Use auxiliary source
   archives and license/notice files separate from the six installers.
   Do not relabel GPL-linked binaries as MIT-only or silently alter the
   RustySnip source licence.
3. Obtain the project owner's explicit approval of the release and any
   distribution terms or limitations. Free unsigned/ad-hoc builds do not
   imply paid code-signing or notarization.
4. Only then merge/tag the exact tested commit and attach the verified
   binaries, sources and checksums to a new GitHub release. The tag must
   point to the tested commit, not a different tree. No automated tag
   build/publisher exists to introduce duplicate or untested artifacts.
   Verify published downloads and source links with a signed-out client.
5. Update download pages and documentation only after successful release
   verification. Preserve all prior releases and tags.

Linux requires a compatible host graphics stack; the DEB declares
runtime-loaded keyboard, X11/Wayland, GL/EGL and GTK tray libraries.
The AppImage embeds the coherent keyboard and tray-indicator libraries
but relies on the host's supported graphics driver stack.
