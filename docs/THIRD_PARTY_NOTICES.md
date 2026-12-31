# RustySnip: third-party components and release checklist

RustySnip's own source is distributed under the MIT license (see LICENSE).
Dependencies and packaged binaries have their own licensing obligations.
The Linux/macOS combined binaries are conveyed under GPLv3-or-later;
Windows does not link the Unix FFmpeg build. See DISTRIBUTION_NOTICE.md
for source access, platform scope and preservation of the MIT source licence.
This notice is an inventory aid, not a declaration that all
distribution requirements are fulfilled.

## Installer tooling

- The Windows Setup.exe is built with pinned NSIS 3.13 and its zlib
  compressor. See the [NSIS licence](https://nsis.sourceforge.io/License).
  Its zlib/libpng terms permit commercial use subject to the applicable
  notices. The setup payload includes the upstream COPYING document.
  Exact compiler ZIP SHA-256 and source references are in
  RELEASE_WORKFLOW.md. No paid installer compiler is used.

## Native components

- **FFmpeg / ffmpeg-next** (macOS, Linux): RustySnip links the FFmpeg
  libraries directly for H.264/AAC recording and GIF decoding. No external
  `ffmpeg` executable is needed at runtime.
  The pinned Unix media library intentionally enables GPLv3-or-later
  and libx264, and excludes libzvbi and other unneeded external codecs.
  Exact source archives, checksums, configure and effective license are
  archived separately; the complete corresponding-source and owner review
  gates still apply before release.
  FFmpeg's effective license depends on the build configuration; GPL
  components, including libx264 where enabled, change the terms applicable
  to a combined executable. See https://ffmpeg.org/legal.html and
  https://ffmpeg.org/doxygen/trunk/md_LICENSE.html .
- **Tesseract OCR** and its language models (macOS, Linux): Apache-2.0
  licensing; see https://tesseract-ocr.github.io/tessdoc/Installation.html
  and https://github.com/tesseract-ocr/tessdata_fast/blob/4.1.0/LICENSE .
  Tesseract also links Leptonica and other native dependencies.
- **Homebrew / MacPorts / Ubuntu packages:** the packaged shared libraries
  retain the licenses from their corresponding package builds. The validation
  build information records the installed package versions, link dependencies
  and traineddata checksums. Consult package recipes and source archives for
  the exact binary version rather than assuming a dependency's license.
- **Rust crates:** Cargo.lock records the versions from the source build.
  Each third-party crate must be audited for copyright/license notices.
  Refer to the crate metadata and source at https://crates.io/ .

## Before publishing official releases

1. Preserve this inventory and all license/copyright notices supplied by
   native libraries, language data and Rust crates, including transitive
   dependencies. Include any required license texts in the installer.
2. Check FFmpeg's actual configure flags, especially `--enable-gpl`,
   `--enable-version3`, `--enable-nonfree` and enabled encoders. Do not
   distribute a build marked nonfree. If GPL components are linked, review
   the combined distribution's GPL obligations rather than describing it
   as MIT-only or LGPL-only.
3. Preserve exact corresponding sources (including required modifications,
   patches, build scripts and package recipes) and provide them in the
   manner required by applicable licenses. A link to upstream HEAD alone
   is not sufficient. Record the exact tested source SHA.
4. Verify the licenses and source availability for every embedded shared
   library and model, and any codec/patent obligations relevant to the
   intended distribution. Do not publish until this audit is complete.

No paid services or certificates are needed for validation. No public release
is authorized by the presence of this document.
