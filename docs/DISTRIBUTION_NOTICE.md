# RustySnip 0.3.1 — Distribution notice

The original RustySnip application source remains licensed under the MIT
License (see LICENSE, copyright 2026 RustySnip contributors). Third-party
components retain their own copyright and licensing terms.

## Linux and macOS binaries

The combined RustySnip executable linking FFmpeg and x264 is distributed
under the GNU General Public License, version 3 or (at your option) any
later version. This is the license of the combined Unix binary distribution,
not a change to the original MIT-licensed source files.

The pinned FFmpeg 9.1 shared libraries are built with `--enable-gpl
--enable-version3 --enable-libx264 --disable-autodetect` and the minimal
H.264/AAC/MP4 configuration. The actual effective FFmpeg configuration and
license, x264 exact source revision and full GPL license texts are included
in the media-provenance directory alongside the third-party notices.
No libzvbi, x265 or nonfree codec is enabled in the pinned media build.
See https://ffmpeg.org/legal.html and https://www.gnu.org/licenses/gpl-3.0.html.

For the official v0.3.1 release, the corresponding source of the
distributed binary is made available without charge alongside the binaries
at https://github.com/Rocan2007yt/RustySnip/releases/tag/v0.3.1 :

- [Exact application source](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/RustySnip-0.3.1-source.tar.gz)
- [Locked Rust source and source-access material](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/RustySnip-0.3.1-rust-sources.tar.gz)
- [Pinned Unix media source](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/RustySnip-0.3.1-unix-media-sources.tar.gz)
- [Linux native source and recipes](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/RustySnip-0.3.1-linux-native-sources.tar.gz)
- [macOS Intel native source and recipes](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/RustySnip-0.3.1-macos-x64-native-sources.tar.gz)
- [macOS Apple Silicon native source and recipes](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/RustySnip-0.3.1-macos-arm64-native-sources.tar.gz)
- [Source manifest](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/RustySnip-0.3.1-source-manifest.json)
- [SHA-256 checksums](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/SHA256SUMS.txt)

The source manifest identifies the exact application commit, corresponding
source and source locations for each platform. Equivalent source access
must remain available while the corresponding binary is offered. A
temporary CI artifact alone is not an official release or substitute for
corresponding source availability.

## Windows binaries

The Windows application uses Windows Media Foundation and OCR platform
APIs, not the linked Unix FFmpeg/x264 build. RustySnip's original code
remains MIT-licensed, subject to the applicable individual third-party
component licenses included with the package. The Setup.exe uses NSIS with
zlib compression; its upstream COPYING is provided with the installed app.
The exact [NSIS installer source material](https://github.com/Rocan2007yt/RustySnip/releases/download/v0.3.1/RustySnip-0.3.1-windows-installer-sources.tar.gz)
and original application source are supplied with the official release.

## Other terms

No additional restriction on rights granted by the applicable software
licenses is intended. Warranty/liability terms are in the applicable
licenses and remain subject to mandatory law. Codec-related patents are
separate from copyright licenses; this notice is not a representation
that all jurisdictions or particular commercial uses are royalty-free.

See THIRD_PARTY_NOTICES.md for component details and LICENSE for the
original MIT-licensed source.
