# Link Drop

A VST3 plugin for Windows. Paste a link to a song or video, get a 24-bit WAV, and drag it onto a track.

![Link Drop's window, styled like an old TV, showing a finished download](screenshot.png)

## Install it

1. Download `Link-Drop-Setup` from the [Releases page](../../releases) and open it.
   Windows may say it protected your PC, because the installer isn't signed: click **More info**, then **Run anyway**.
2. Restart your DAW, or rescan its plugins.

Everything it needs is included. It takes about 400 MB, mostly ffmpeg and the helper that some sites need.

## Use it

1. Add **Link Drop** to any audio track. It doesn't change the sound.
2. Copy a link, press **Paste**, and wait for the picture. Or type a link and press the enter key beside it.
3. Drag the TV screen onto a track.

Files are kept in `Music\Link Drop`. Don't delete ones your projects use.

The **Glitch** switch turns the screen glitches on or off, and is saved with your project.

If a download fails, Link Drop fetches the newest version of [yt-dlp](https://github.com/yt-dlp/yt-dlp), which does the
downloading, and tries again. It does that at most once a day.

## What works

- Most sites that yt-dlp supports download directly. The WAV can't sound better than the site's own audio.
- Spotify, Apple Music, Tidal and Deezer are encrypted, so the same song is found by name on another site.
  Check the "Closest match" line: it can pick a different version.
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
