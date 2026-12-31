# RustySnip releases

## Current candidate

- Latest previous public release: **v0.3.0**.
- Target version: **v0.3.1**. Official status is determined by the verified GitHub release; a CI validation artifact alone is not public publication.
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

CI artifact/archive names may have a `validation` suffix, but the contained files use the exact official versioned names above. Only the actual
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
   The owner selected GPL-3.0-only distribution for the combined Linux
   binaries (preserving the GPLv3-only tray library) and GPL-3.0-or-later
   distribution for combined macOS binaries, with corresponding source and
   the original MIT source licence preserved. The platform-specific notice is in DISTRIBUTION_NOTICE.md.
   Do not relabel GPL-linked binaries as MIT-only or silently alter the
   RustySnip source licence.
3. Verify that the remaining source/licence and release gates are cleared
   and that the owner's explicit approval covers the release and applicable
   terms or limitations. The platform-specific GPL choice does not itself settle third-party
   rights or source completeness. Free unsigned/ad-hoc builds do not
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

### Manual exact-asset staging (no automatic publisher)

The read-only candidate workflow builds and validates artifacts; it must
never publish itself. After an exact run succeeds and after the component
source review, use `scripts/prepare-official-release.py` to prepare a local
directory without mutating GitHub.

1. Save genuine GitHub API JSON for the exact run, latest jobs and artifacts:
   `/repos/Rocan2007yt/RustySnip/actions/runs/<RUN>`,
   `.../jobs` and `.../artifacts` respectively. Download each of the
   six package artifact archives by its numeric ID into `artifact-zips/<ID>.zip`.
   They are Actions transport ZIPs; the helper extracts their one specific
   expected inner file. Do not mix runs or rename/recompress contents.
2. Stage the seven named supplemental source archives and the exact
   `RustySnip-0.3.1-source-manifest.json` in a separate directory. This is
   the source/licence review, not a way to label an incomplete audit as
   complete. The manifest must include release version, source commit, run
   ID, component source/license inventory, checksum+size for each source
   archive and review state (approved, unresolved empty, combined Linux
   GPL-3.0-only, combined macOS GPL-3.0-or-later, original application
   source MIT). The source access
   links inside the package notice must identify those exact assets.
3. Run the staging helper, with the approved full SHA and run ID:

   ```bash
   python3 scripts/prepare-official-release.py \
     --version 0.3.1 --commit <FULL_SHA> --run-id <RUN_ID> \
     --run-json run.json --jobs-json jobs.json --artifacts-json artifacts.json \
     --artifact-zips artifact-zips --source-assets source-assets \
     --output exact-release
   ```

   It refuses unsuccessful/mismatched runs, unexpected installer or
   source-asset inventory, missing notices, archive/checksum mismatches and
   overwrite. It creates a separate release manifest, exact six installers,
   supplemental corresponding-source archives, distribution notice and
   checksum file. A successful local stage is not publication permission.
4. Only after source/license and owner release gates are satisfied, verify
   the remote main SHA and unused v0.3.1 tag/release. Advance main exactly to
   the validated commit only if authorized and safe (no force), then create
   that new tag pointing at precisely the validated commit. Create one draft
   release for that verified tag, attach the staged files, and verify every
   uploaded byte SHA and public asset name before publishing it. Do not
   overwrite/remove any prior release or asset. No tag-trigger publisher is
   available. After publishing, independently verify all six binary URLs,
   source URLs, notice and checksums from a signed-out client.
