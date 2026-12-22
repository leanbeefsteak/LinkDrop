# Third-party notices

Link Drop's own code is free software under the GNU Affero General Public License, version 3 (LICENSE).
It uses the components below, each under its own licence. The installer puts the full licence texts in
`Link Drop.vst3\Contents\Resources\licences`, and those of the Python packages beside each package in
`Resources\python\Lib\site-packages`.

## Built into the plugin and app

| Component | Licence |
|---|---|
| [JUCE](https://juce.com) 9.0.7 | AGPL-3.0 (or JUCE's own licence, which Link Drop doesn't use) |
| [VST3 SDK](https://github.com/steinbergmedia/vst3sdk) (inside JUCE) | MIT |
| HarfBuzz, SheenBidi, LunaSVG, PlutoVG, zlib, libpng, the Independent JPEG Group's jpeglib, libwebp, FLAC, Ogg, Vorbis, Opus (inside JUCE) | MIT, Apache-2.0, Zlib, libpng, IJG and BSD-3-Clause |

JUCE's full list, with versions, is its [JUCE.spdx.json](https://github.com/juce-framework/JUCE/blob/9.0.7/JUCE.spdx.json).
This software is based in part on the work of the Independent JPEG Group.

## Separate programs in the installer

| Component | Used for | Licence |
|---|---|---|
| [Python](https://www.python.org) 3.13.17 | Runs the downloader | PSF License |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) and yt-dlp-ejs | Finds and downloads the audio | Unlicense; yt-dlp-ejs also has MIT and ISC parts |
| [Mutagen](https://github.com/quodlibet/mutagen) | Used by yt-dlp | GPL-2.0-or-later |
| [certifi](https://github.com/certifi/python-certifi) | Used by yt-dlp | MPL-2.0 |
| [Requests](https://github.com/psf/requests) | Used by yt-dlp | Apache-2.0 |
| Brotli, charset-normalizer, idna, PyCryptodome, urllib3, websockets | Used by yt-dlp | MIT, BSD and public domain |
| [pip](https://pip.pypa.io) | Fetches newer versions of yt-dlp | MIT |
| [FFmpeg](https://ffmpeg.org) 8.1 | Converts audio and pictures | LGPL-3.0-or-later |
| [Deno](https://deno.com) 2.9.9 | Runs the JavaScript some sites need | MIT |

When a download fails, Link Drop fetches the newest yt-dlp and the packages it needs from the Python package site
into the person's own `AppData\Roaming\Link Drop` folder.

FFmpeg is the unmodified [win64 LGPL shared build by BtbN](https://github.com/BtbN/FFmpeg-Builds/releases/tag/autobuild-2026-11-30-12-45),
which has no GPL parts. Its source is [FFmpeg commit 945159fc5b](https://github.com/FFmpeg/FFmpeg/commit/945159fc5b), and
the scripts that built it are in the same [BtbN repository](https://github.com/BtbN/FFmpeg-Builds/tree/autobuild-2026-11-30-12-45).

VST is a trademark of Steinberg Media Technologies GmbH.
