<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="logo/logo-on-dark.svg">
    <img src="logo/logo-on-light.svg" alt="Link Drop" height="120">
  </picture>
</h1>

A VST3 plugin for Windows. Paste a link to a song or video, get a 24-bit WAV, and drag it onto a track.

![Link Drop's window, styled like an old TV, showing a finished download](screenshot.png)

## Install it

1. Download `Link-Drop-Setup` from the [Releases page](../../releases) and open it.
   Windows may say it protected your PC, because the installer isn't signed: click **More info**, then **Run anyway**.
2. Restart your DAW, or rescan its plugins.

Everything it needs is included. It takes about 340 MB: see [why it's so big](#why-its-so-big-and-whats-inside).

## Use it

1. Add **Link Drop** to any audio track. It doesn't change the sound.
2. Copy a link, press **Paste**, and wait for the picture. Or type a link and press the enter key beside it.
3. Drag the TV screen onto a track.

Files are kept in `Music\Link Drop`. Don't delete ones your projects use.

The **Glitch** switch turns the screen glitches on or off, and is saved with your project.

If a download fails, Link Drop fetches the newest version of [yt-dlp](https://github.com/yt-dlp/yt-dlp), which does the
downloading, and tries again. It does that at most once a day.

## Why it's so big, and what's inside

Link Drop itself is only about 18 MB. The rest is well-known free software that does the downloading and converting.
You'd normally have to install each one yourself, so the installer brings them all. They only run while you're getting a
link, and they stay in Link Drop's own folders: they don't replace or change anything else on your PC.

| What | Why it's there | Installed size | Official site | The exact version used |
|---|---|---|---|---|
| **FFmpeg** (`ffmpeg.exe`, `ffprobe.exe` and their `.dll` files) | Turns the audio into a 24-bit WAV and gives the cover picture its old TV look | 161 MB | [ffmpeg.org](https://ffmpeg.org) | [8.1, built by BtbN](https://github.com/BtbN/FFmpeg-Builds/releases/tag/autobuild-2026-11-30-12-45) (the `n8.1.3` `win64-lgpl-shared` file), one of the Windows builds [ffmpeg.org links to](https://ffmpeg.org/download.html) |
| **Deno** (`deno.exe`) | Runs the JavaScript that some sites need before they give out their audio ([yt-dlp explains why](https://github.com/yt-dlp/yt-dlp/wiki/EJS)) | 97 MB | [deno.com](https://deno.com) | [2.9.9](https://github.com/denoland/deno/releases/tag/v2.9.9) |
| **Python** | Runs yt-dlp | 22 MB | [python.org](https://www.python.org) | [3.13.17, "embeddable package (64-bit)"](https://www.python.org/downloads/release/python-31317/) |
| **yt-dlp**, the packages it uses, and pip | Finds the audio behind a link and downloads it. pip fetches newer versions of yt-dlp | 45 MB | [github.com/yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp) | [2026.12.12](https://pypi.org/project/yt-dlp/2026.12.12/), and [the full list](installer/requirements.txt) |
| **Link Drop** (the plugin and the standalone app) | The part you see | 18 MB | This page | Made with [JUCE](https://juce.com) [9.0.7](https://github.com/juce-framework/JUCE/releases/tag/9.0.7) |

FFmpeg is the biggest because it can read nearly every audio and video format there is.

### Check it yourself

You don't have to take my word for any of this:

- **See how it's made.** The installer is built on GitHub's computers, not mine, by [this workflow](.github/workflows/build.yml)
  and [this script](installer/build_windows.ps1). The script lists where every download comes from.
- **Check who made it.** `deno.exe` and `python.exe` are digitally signed by their makers. Right-click one, then choose
  **Properties > Digital Signatures**: you should see Deno Land Inc. or the Python Software Foundation. FFmpeg's Windows
  builds, and Link Drop itself, aren't signed.
- **Compare the files.** FFmpeg, Deno and Python are straight from the links above. The only file changed is Python's
  small settings file (`python313._pth`), which tells it where yt-dlp is. The script checks each of the three against a
  checksum (a fingerprint of the file) and stops if it doesn't match. To compare one yourself, download it from its link,
  then run this in PowerShell on both copies. The two results should be the same:

      Get-FileHash "C:\Program Files\Common Files\VST3\Link Drop.vst3\Contents\Resources\bin\deno.exe"

- **Look inside.** Everything except Link Drop itself is in `C:\Program Files\Common Files\VST3\Link Drop.vst3\Contents\Resources`, with
  its licences in the `licences` folder.
- **Build your own.** Follow [Build it](#build-it) and skip my installer.

## What works

- Most sites that yt-dlp supports download directly. The WAV can't sound better than the site's own audio.
- Spotify, Apple Music, Tidal and Deezer are encrypted, so the same song is found by name on another site.
  Check the "Closest match" line: it can pick a different version.
- A playlist link gets its first song only. Live streams don't work, because they never end.
- Amazon Music and Bandcamp links don't work at the moment.
- Pro Tools can't load VST3. The standalone app is an alternative, but dragging from it into Pro Tools is untested.

## Build it

You need Visual Studio with its C++ and CMake tools, Python, Git and [Inno Setup 6](https://jrsoftware.org/isinfo.php).
This makes `dist\Link-Drop-Setup-1.0.0.exe`, and downloads JUCE and everything else it needs:

    powershell -ExecutionPolicy Bypass -File installer\build_windows.ps1 -Version 1.0.0

On GitHub, the **Build installer** workflow does the same, tests the result and saves it as a draft release.

To work on the plugin alone, run `cmake -B build\plugin -A x64` and `cmake --build build\plugin --config Release`. A copy
built this way uses the Python, yt-dlp, ffmpeg, and Node or Deno on your PC.

## Your responsibility

Only download audio you own or have permission to use, and follow the terms of the site it comes from.
Link Drop isn't connected to or endorsed by any site or service named here.

## Licence

Copyright (C) 2026 LeanBeefSteak. Free software under the [GNU AGPLv3](LICENSE), with no warranty.
It includes other people's work under their own licences: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
