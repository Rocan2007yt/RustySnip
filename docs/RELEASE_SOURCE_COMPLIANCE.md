# Release-source inventory and preparation

The RustySnip source remains under its existing MIT license. The owner
selected GPL-3.0-only distribution of the combined Linux binaries and
GPL-3.0-or-later distribution of the combined macOS binaries, with
corresponding source and all app functionality preserved. Nothing here relicenses original source code or
certifies that a distribution is compliant. See DISTRIBUTION_NOTICE.md.
Official Linux/macOS binaries link FFmpeg. **Do not publish the new binaries
until license review, corresponding-source availability and owner approval
are complete.**

## Evidence from previous validation runs

These were observed in the actual CI logs, not inferred from crate versions.
Repeat verification for the final tested commit, since package managers can
update builds. In particular `ffmpeg-next` crate version is **not** the native
FFmpeg version.

| Target / validation | Native FFmpeg | Encoder libraries | Licensing evidence |
| --- | --- | --- | --- |
| macOS Intel #3, 52937998550 | MacPorts 9.1_1+gpl2+vmaf | x264 0.165.3222_0, x265 4.2_0 | Port install output explicitly identifies GPLv2 or later; dylibbundler copies both |
| macOS ARM #3, 52937998550 | Homebrew 9.1_1 arm64_sequoia bottle | x264 r3222, x265 4.4 | Actual dylibs copied; official matching Homebrew formula declares GPL-3.0-or-later |
| Linux #4, 52946718035 | Ubuntu `libavcodec60` 7:6.1.1-3ubuntu5 | x264 2:0.164.3108+git31e19f9-1, x265 3.5-2build1 | APT log confirms exact packages; Ubuntu declares dependency on x264. Confirm effective linked-library license/config in next validation. |

Sources: [MacPorts FFmpeg](https://ports.macports.org/port/ffmpeg/details/),
[Homebrew FFmpeg](https://formulae.brew.sh/formula/ffmpeg),
[Ubuntu Noble libavcodec60](https://packages.ubuntu.com/noble/libavcodec60),
[FFmpeg licensing](https://ffmpeg.org/legal.html).

The MIT application source may remain MIT; combined binaries incorporating
GPL FFmpeg components need a compliant combined-work distribution plan.
A GPLv3-compatible route is preferred for evaluation because Tesseract and
its data are Apache-2.0, compatible with GPLv3 but not GPLv2 according to the
[Apache Foundation](https://www.apache.org/licenses/GPL-compatibility.html).
Do not assume all transitive libraries are GPLv3-compatible; check for
GPL-2.0-only terms and incompatible licenses. The selected combined-binary license is GPL-3.0-only on Linux and GPL-3.0-or-later on macOS; actual distribution still requires completed review and corresponding source.
Full relevant license texts, copyright notices and corresponding source
must be available before distribution. See [GNU GPLv3, sections 1, 5 and 6](https://www.gnu.org/licenses/gpl-3.0.html).

## Exact initial source references for the observed packages

These are version-matching source references from the official repositories.
They are **not a complete source bundle** and not proof that the final build
uses identical packaging recipes. The new validation captures the installed
recipe/receipt and original library paths so these references can be compared
against final evidence.

- FFmpeg 9.1 source: https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
  SHA256 `1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433`
  from both matching official recipes.
- MacPorts recipe snapshot that matches the observed FFmpeg version/revision,
  x264 and x265 versions:
  [9588e9b8a2a3eb396a672739fb9a47d1a98131a1](https://github.com/macports/macports-ports/tree/9588e9b8a2a3eb396a672739fb9a47d1a98131a1/multimedia).
  [FFmpeg Portfile](https://raw.githubusercontent.com/macports/macports-ports/9588e9b8a2a3eb396a672739fb9a47d1a98131a1/multimedia/ffmpeg/Portfile)
  SHA256 `f98077e83cbd3744cb530502cdc2af109d6e363bce8366334df7d36c6d39b325`.
  [x264 Portfile](https://raw.githubusercontent.com/macports/macports-ports/9588e9b8a2a3eb396a672739fb9a47d1a98131a1/multimedia/x264/Portfile)
  pins [commit b35605ace3ddf7c1a5d67a2eb553f034aef41d55](https://code.videolan.org/videolan/x264/-/commit/b35605ace3ddf7c1a5d67a2eb553f034aef41d55)
  and its distfile SHA256 `6eeb82934e69fd51e043bd8c5b0d152839638d1ce7aa4eea65a3fedcf83ff224`.
  [x265 Portfile](https://raw.githubusercontent.com/macports/macports-ports/9588e9b8a2a3eb396a672739fb9a47d1a98131a1/multimedia/x265/Portfile)
  pins upstream 4.2 tarball SHA256 `40b1ea0453e0309f0eba934e0ddf533f8f6295966679e8894e8f1c1c8d5e1210`.
  Preserve all referenced patches and PortGroups.
- Matching Homebrew recipe snapshot
  [10e2251b1c8577a136a5b165a667934125e9aa5d](https://github.com/Homebrew/homebrew-core/tree/10e2251b1c8577a136a5b165a667934125e9aa5d/Formula):
  [FFmpeg](https://raw.githubusercontent.com/Homebrew/homebrew-core/10e2251b1c8577a136a5b165a667934125e9aa5d/Formula/f/ffmpeg.rb)
  SHA256 `a59287a84c87a22ab8ad16570705d82ecb181c7c6590b678e233ff2cb5ae3332`;
  [x264](https://raw.githubusercontent.com/Homebrew/homebrew-core/10e2251b1c8577a136a5b165a667934125e9aa5d/Formula/x/x264.rb)
  SHA256 `a5f2fd471e74af134a25be2d72d1b0b40939194802f4ea8441dc98c65b612d87`
  pins the same x264 commit as MacPorts;
  [x265](https://raw.githubusercontent.com/Homebrew/homebrew-core/10e2251b1c8577a136a5b165a667934125e9aa5d/Formula/x/x265.rb)
  SHA256 `a40a8072e578caf2cdd71f8989056227fc0187596a0becec88d17990eec41ce1`
  pins https://github.com/Multicorewareinc/x265/releases/download/4.4/x265_4.4.tar.gz
  with SHA256 `b33b181351b004994cc02a92b4d24f389c2d666caf5edb8a96a43422e0989aee`.
- Ubuntu source package descriptors (including distro patches and upstream
  tarball checksums), accessible when checked:
  [ffmpeg 6.1.1-3ubuntu5](https://archive.ubuntu.com/ubuntu/pool/universe/f/ffmpeg/ffmpeg_6.1.1-3ubuntu5.dsc);
  [x264 0.164.3108+git31e19f9-1](https://archive.ubuntu.com/ubuntu/pool/universe/x/x264/x264_0.164.3108+git31e19f9-1.dsc);
  [x265 3.5-2build1](https://archive.ubuntu.com/ubuntu/pool/universe/x/x265/x265_3.5-2build1.dsc).
  Use authenticated `apt-get source --download-only package=sourceVersion`
  during the final build with matching deb-src repositories. Retain the .dsc,
  original tarballs and Debian patches; verify signed source metadata and
  checksums, and archive before the mirror may remove the version.

## Reproducible, no-cost source-delivery plan

Preserve the six installer formats as specified, and attach source archives
and checksum files separately. GitHub's [release documentation](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)
allows up to 1000 assets per release, each below 2 GiB, without a stated total
size/bandwidth cap. Divide the source archives per platform or library group
if needed. Do not use expiring CI artifacts as the published source location.

1. For the exact tested commit, preserve a source archive built from the
   matching Git tree, Cargo.lock, build scripts, packaging recipes and
   source hashes. Include any generated source/build inputs needed by
   recipients. The release tag must point to the exact tested commit.
2. On each final target runner, use
   `python3 scripts/collect-rust-notices.py notices --archive corresponding-source/rust-crates`
   (Windows: `python`). The archive option copies the exact original registry
   .crate archives from the build cache, checking each Cargo.lock SHA-256
   and refusing an incomplete resolution. Review every declared and
   effective crate license; include copyright/license files. Build a
   reproducible local vendor tree if needed for offline rebuilding and
   verify that it can build with the locked sources.
3. For Linux, use the generated `native-owners.tsv`: map each included
   shared library and model to the exact source package/version, verify
   the final AppImage file inventory after linuxdeploy and resolve any
   additional plugin/runtime libraries. Emit the authenticated apt
   source sets for **all** relevant packages, not just FFmpeg. Include
   linuxdeploy/AppImage runtime source and notices where required by
   their licenses and exact versions/patches.
4. For macOS, use `native-provenance/native-owners.tsv` from the exact
   dylibbundler invocation. The accompanying installed Homebrew
   `.brew/*.rb` + receipts and MacPorts Portfiles/patches record specific
   versions; resolve all `UNRESOLVED` owners before publishing. Archive
   corresponding distfiles, patches, resources, PortGroups and build
   instructions with recorded checksums. For formulae with git sources,
   archive the pinned revisions themselves (including required submodules),
   not moving HEAD links. Do not trust a package recipe from a later update.
   Include the OCR language-model source and release/license notices.
5. Produce platform source manifests containing component name, version,
   license expression, source URL/revision, SHA-256, patch/recipe checksums,
   and exact final installer hashes. Rebuild representative components with
   these source bundles and document how to rebuild/replace linked libraries.
6. Have the owner review distribution terms and any H.264/AAC patent
   considerations for intended redistribution; no paid option is assumed.
   Final packages must carry complete required notices and full license
   texts. Publish source bundles simultaneously with the binaries under
   appropriate terms and link them from the release notes and landing page.
   Verify the source and binary URLs signed out and keep source accessible
   whenever the binary is offered. No official release until all this is done.

## Alternative LGPL-only route

FFmpeg can be built reproducibly without GPL/nonfree modules and, where
appropriate, with LGPLv3. This requires an actual separately audited build,
not relabeling the present binaries. Its [codec documentation](https://ffmpeg.org/ffmpeg-codecs.html)
shows the libx264 and libopenh264 encoders are configured separately;
[OpenH264 source](https://github.com/cisco/openh264/blob/master/LICENSE)
has its own BSD-style license and the [Cisco binary releases](https://github.com/cisco/openh264/releases)
have separate binary terms. Do not assume a self-built/rebundled OpenH264
binary inherits Cisco's patent arrangements. macOS VideoToolbox is another
possible OS-backed encoder, but Linux software/hardware support and output
compatibility would still need proof. Do not remove H.264, require particular
hardware, weaken existing functionality, or substitute an untested external
binary merely to avoid GPL obligations. For this open-source project's
existing linked build, the verified corresponding-source route is generally
the smaller engineering change, subject to complete license review and
owner approval of distribution terms.

## Pinned minimal Unix media candidate

The previous Ubuntu validation #5 actually linked full FFmpeg with
`--enable-libzvbi`: libzvbi 0.2.42-2 includes GPL-2.0-only packet sources.
That prevents assuming a GPLv3-compatible combined distribution with Apache
2.0 Tesseract. Do not promote that binary. The new validation route builds
FFmpeg 9.1 and VideoLAN x264 commit
`b35605ace3ddf7c1a5d67a2eb553f034aef41d55` from the exact hashed archives
above, with `--disable-autodetect --enable-gpl --enable-version3`, no
libzvbi/nonfree/extra external codecs, and only H.264/AAC MP4 capabilities.
See `scripts/build-minimal-media.sh` for the precise configure invocation.

Each Unix CI job saves the real effective codec license, configure, linked
closure, upstream license texts, original archives and SHA-256 manifest in
a separate media-source artifact. Its C fixture encodes and decodes actual
H.264/AAC MP4 without invoking any CLI; Rust integration tests export the
synthetic video to GIF. Linux DEB privately embeds these libraries instead of
substituting the distro's FFmpeg, and AppImage/DMG include them too.

The media source artifact covers these two custom libraries only, **not**
all corresponding source for the combined application. The remaining
crate/native dependency license audit and complete source capture still
apply as above. Do not alter the MIT source license by implication. Final
combined-distribution terms, H.264/AAC patent considerations, all source
and notices remain explicit pre-release gates requiring owner review.


## Pinned AppImage runtime

The Linux packaging workflow pins the exact upstream Type-2 runtime used by
the successful preceding validation: commit
[**fedfad51acc2860b2916a1eef32ba4a500ff31ef**](https://github.com/AppImage/type2-runtime/tree/fedfad51acc2860b2916a1eef32ba4a500ff31ef),
build [39320578745](https://github.com/AppImage/type2-runtime/actions/runs/39320578745),
original raw SHA256 `617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46`.
The original verified runtime is passed via `LDAI_RUNTIME_FILE` rather than
silently allowing a moving runtime download. Validation checks the delivered
ELF prefix is identical except for the expected 16-byte `.digest_md5`
payload-specific section, and verifies the 944632-byte runtime offset and
embedded commit string.

Preserve the exact runtime file and corresponding source in the Linux
source asset: Type-2 runtime source, patched libfuse 3.15.0, squashfuse 0.5.2,
and the exact archived Alpine build recipes and source patches for zstd
1.5.6-r2, zlib 1.3.2-r1, mimalloc2 2.1.7-r0 and musl 1.2.5-r11.
The source snapshot matching the upstream build is Alpine aports commit
`8f01bd5af18e4f66b7df105bdd7cab10de2ee1fa`. Keep source and licenses with
the release, and rebuild against that exact runtime, not a future moving
continuous tag. The historical link command and source provenance are
part of the source audit.


## Targeted Linux runtime security updates

The preceding successful #7 AppImage actually bundled 108 ELF files. Its
93 distro binary package owners (76 distinct source packages) included
several older runner-preinstalled libraries since superseded in the
Ubuntu noble archive; notably OpenSSL 3.0.13-0ubuntu3.16
([USN-9466-1](https://ubuntu.com/security/notices/USN-9466-1)), zstd
1.5.5+dfsg2-2build1.1 ([USN-9627-1](https://ubuntu.com/security/notices/USN-9627-1)),
OpenJPEG 2.5.0-2ubuntu0.5
([USN-9722-1](https://ubuntu.com/security/notices/USN-9722-1)), nghttp2
1.59.0-1ubuntu0.4 ([USN-8495-2](https://ubuntu.com/security/notices/USN-8495-2))
and Kerberos 1.20.1-6ubuntu2.12
([USN-9887-1](https://ubuntu.com/security/notices/USN-9887-1)).

Before building the final candidate, update only installed packages in
the observed runtime closure using the normal authenticated Ubuntu APT
repositories, not a general OS upgrade. Record installed-before/after and
APT candidate versions, enforce the verified security/regression version
floors, and inventory every actual bundled ELF file after the AppImage
is extracted. Its recorded native owner/version must match the installed
authenticated candidate. Preserve the final exact source package versions
and signed source archive hashes in the release source material. This
addresses the identified stale packages; it is not a blanket claim that
no vulnerabilities remain.


## Linux tray closure licence scope

Validation #7's extracted Linux AppImage contains libayatana-indicator3-7
0.9.4-1build1, required by the GTK tray library. Its exact Debian copyright
metadata and source archive identify compiled source files
`src/indicator-ng.c` and `src/indicator-object.c` under GPL version 3 only.
The archived Ubuntu source package was independently verified against the
signed Ubuntu snapshot's SHA256 source index.

The owner chose to preserve the existing tray and other features. The
combined Linux distribution is therefore GPL-3.0-only, which is compatible
with GPLv3-or-later FFmpeg and x264 GPLv2-or-later. The combined macOS
distribution remains GPL-3.0-or-later; the separately licensed original
application source remains MIT. Do not relabel GPL-3.0-only component code
as granting later-version permissions. Preserve the exact platform-native
licenses, copyright and corresponding-source materials.
