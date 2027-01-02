"""
Fetch the best available audio behind a link and save it as a 24-bit WAV.

    python -X utf8 grab.py URL OUTDIR      (python grab.py --test runs the self-check)

Prints one "tag<TAB>text" line per event for the plugin: status, progress, cover, note, done, error.
"""

import ctypes
import filecmp
import html
import importlib
import importlib.metadata
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path
from urllib.parse import quote, urlparse

# Installed copies come with ffmpeg and Deno in a "bin" folder beside Python. Use those before any on the PC.
BIN = Path(sys.executable).parent.parent / "bin"
if (BIN / "ffmpeg.exe").exists():
    os.environ["PATH"] = f"{BIN}{os.pathsep}{os.environ.get('PATH', '')}"
    os.chdir(BIN)       # Windows looks in the current folder first, which could be a downloaded project with its own ffmpeg.exe

# Newer copies of yt-dlp go here, one folder per version, because the installed one can't be changed.
ENGINE = Path(os.environ.get("APPDATA") or tempfile.gettempdir()) / "Link Drop" / "yt-dlp"

# These services encrypt their audio, so the same song is looked up by name elsewhere.
LOCKED = ("spotify.com", "spotify.link", "music.apple.com", "tidal.com", "deezer.com", "music.amazon.")


def say(tag, text):
    # Only what would break the line: a file's name can have double or unusual spaces, and must arrive unchanged.
    print(tag, re.sub(r"[\t\r\n]+", " ", str(text)), sep="\t", flush=True)


def is_locked(url):
    host = "." + (urlparse(url).hostname or "")
    return any("." + name in host for name in LOCKED)


def song_name(title, page_url):
    """'Song - Song, Lyrics... by Artist | Spotify' -> 'Song Artist'. None if it isn't a single song."""
    if not re.search(r"/(track|song)/|[?&]i=\d", page_url):
        return None
    title = html.unescape(title).replace("\u200e", "").replace("\xa0", " ").strip()
    title = re.sub(r"\s+(\||-|on)\s+(Spotify|Apple Music|TIDAL|Deezer)\b.*$", "", title, flags=re.I)
    title = re.sub(r"\s+-\s+(song|single)\b.*?\bby\s+", " ", title, flags=re.I)
    return None if title.lower() in ("", "spotify", "apple music", "tidal", "deezer", "amazon music") else title


def find_song(url):
    request = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(request, timeout=20) as page:
        text = page.read(3_000_000).decode("utf-8", "replace")
        title = re.search(r"<title[^>]*>(.*?)</title>", text, re.S)
        name = song_name(title[1], page.url) if title else None
    if not name:
        raise RuntimeError("Couldn't read a song name from that link. Use a link to a single song, "
                           "or paste a link to the song or video from another site.")
    return name


# Crop to the TV screen's shape, then fade the colour and add fringing, softness, grain and dark corners.
OLD_TV = ("scale=640:500:force_original_aspect_ratio=increase,crop=640:500,hue=s=0.4,lutyuv=y=(val-128)*1.15+128,"
          "colorbalance=gm=0.06:bm=0.05,rgbashift=rh=-4:bh=4,gblur=sigma=1.2,noise=alls=24,vignette")


def show_cover(url, path):
    """The picture is a bonus: if it can't be fetched, carry on without it."""
    if not str(url).startswith(("http://", "https://")):
        return
    try:
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", url, "-vf", OLD_TV, "-frames:v", "1", str(path)],
                       stdin=subprocess.DEVNULL, capture_output=True, timeout=5, check=True)     # the song waits for this
        say("cover", path)
    except (OSError, subprocess.SubprocessError):
        pass


def no_live(info, *, incomplete):
    if info.get("is_live"):
        raise RuntimeError("That's a live stream, which never ends. Use a link to a finished song or video.")


def stop_together():
    """Join a Windows job that ends with this process, so Cancel also stops the ffmpeg, Deno or pip it started."""
    kernel = ctypes.WinDLL("kernel32")
    kernel.CreateJobObjectW.restype = kernel.GetCurrentProcess.restype = ctypes.c_void_p
    job = ctypes.c_void_p(kernel.CreateJobObjectW(None, None))      # never closed: Windows does that when we end
    limits = (ctypes.c_uint32 * 36)()       # JOBOBJECT_EXTENDED_LIMIT_INFORMATION on 64-bit Windows
    limits[4] = 0x2000                      # LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    kernel.SetInformationJobObject(job, 9, limits, ctypes.sizeof(limits))
    kernel.AssignProcessToJobObject(job, ctypes.c_void_p(kernel.GetCurrentProcess()))


def keep(made, outdir):
    """Move a finished WAV into outdir. Never replaces a different file, because a project may be using it."""
    outdir.mkdir(parents=True, exist_ok=True)
    # Under another name until it's all there: on another drive this is a copy, and Cancel can stop it halfway.
    part = outdir / f"linkdrop-{os.getpid()}.part"
    shutil.move(made, part)
    final, n = outdir / made.name, 1
    while True:
        try:
            os.rename(part, final)      # on Windows this fails if the name is taken
            return final
        except FileExistsError:
            if filecmp.cmp(part, final, shallow=False):
                part.unlink()
                return final
            n += 1
            final = outdir / f"{made.stem} ({n}){made.suffix}"


def grab(url, outdir):
    import yt_dlp

    if urlparse(url).scheme not in ("http", "https"):
        raise RuntimeError("That isn't a web link.")

    locked = is_locked(url)
    if locked:
        say("status", "Looking up the song…")
        name = find_song(url)
        url = f"https://music.youtube.com/search?q={quote(name)}#songs"

    cover = []

    def hook(d):
        if not cover:       # once, as soon as we know what the link points to
            cover.append(d["info_dict"].get("thumbnail"))
            show_cover(cover[0], Path(work) / "cover.png")
        total = d.get("total_bytes") or d.get("total_bytes_estimate")
        done = d.get("downloaded_bytes") or 0
        if d.get("status") == "downloading" and total:
            say("progress", min(100, int(done * 100 / total)))
        elif d.get("status") == "downloading":
            say("status", f"Downloading… {done // 1_000_000} MB")

    def post(d):
        if d.get("status") == "started" and d.get("postprocessor") == "ExtractAudio":
            say("status", "Converting to WAV…")

    # Cancelling kills this script before it can tidy up, so clear out old leftovers here.
    for old in Path(tempfile.gettempdir()).glob("linkdrop-*"):
        if time.time() - old.stat().st_mtime > 86400:
            shutil.rmtree(old, ignore_errors=True)
    for old in outdir.glob("linkdrop-*.part"):
        if time.time() - old.stat().st_mtime > 86400:
            old.unlink()

    # Work in temp, so a cancelled download can't leave a half-written WAV that looks finished.
    with tempfile.TemporaryDirectory(prefix="linkdrop-", ignore_cleanup_errors=True) as work:
        opts = {
            # Many DAWs reject surround files: prefer a stereo or mono stream, and fold down if there isn't one.
            "format": "bestaudio[audio_channels<=?2]/bestaudio/best",
            "postprocessors": [{"key": "FFmpegExtractAudio", "preferredcodec": "wav"}],
            # A plain WAV can't go over 4 GB, about 4 hours. RF64 is the same thing without that limit, used only when needed.
            "postprocessor_args": {"extractaudio": ["-af", "aformat=channel_layouts=mono|stereo", "-c:a", "pcm_s24le",
                                                    "-rf64", "auto"]},
            "match_filter": no_live,
            "progress_hooks": [hook],
            "postprocessor_hooks": [post],
            "outtmpl": str(Path(work) / "%(title).80s [%(id).40s].%(ext)s"),
            "windowsfilenames": True,
            "quiet": True, "no_warnings": True, "noprogress": True, "noplaylist": True, "playlist_items": "1",
            # Some sites need a JavaScript runtime; yt-dlp only looks for deno unless told otherwise.
            "js_runtimes": {"deno": {}, "node": {}},
        }
        say("status", "Finding the best audio…")
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(url, download=True)
        playlist = "entries" in info and info.get("playlist_count") != 1
        while "entries" in info:
            info = next(iter(info["entries"]), None)
            if info is None:
                raise RuntimeError("Nothing to download was found at that link.")

        final = keep(Path(info["requested_downloads"][0]["filepath"]), outdir)

    if locked:
        artist = info.get("artist") or info.get("uploader") or info.get("channel")
        say("note", "Closest match: " + " by ".join(filter(None, [info.get("title"), artist])))
    elif playlist:
        say("note", "That's a playlist: this is its first song.")
    say("done", final)


def number(version):
    return tuple(int(n) for n in re.findall(r"\d+", version))


def version():
    return importlib.metadata.version("yt-dlp")


def use_newest():
    """Use the newest downloaded yt-dlp, unless the one that came with Link Drop is at least as new."""
    newest = max(ENGINE.glob("20*"), key=lambda d: number(d.name), default=None)
    if newest and number(newest.name) > number(version()):
        sys.path.insert(0, str(newest))


def due(stamp):
    """True at most once a day, so a dead link can't trigger an update every time."""
    if stamp.exists() and time.time() - stamp.stat().st_mtime < 86400:
        return False
    stamp.touch()
    return True


def update():
    """Fetch the newest yt-dlp. True if it's newer than the one in use, so trying the link again is worthwhile."""
    stamp = Path(tempfile.gettempdir()) / "linkdrop_last_update"
    if not due(stamp):
        return False
    say("status", "Updating the downloader…")
    ENGINE.mkdir(parents=True, exist_ok=True)
    for leftover in ENGINE.glob("new-*"):
        shutil.rmtree(leftover, ignore_errors=True)
    part = tempfile.mkdtemp(prefix="new-", dir=ENGINE)
    run = lambda *args: subprocess.run([sys.executable, *args], stdin=subprocess.DEVNULL, capture_output=True,
                                       timeout=180, check=True)
    try:
        try:
            run("-m", "pip", "install", "-q", "--no-input", "--only-binary", ":all:", "--retries", "1",
                "--timeout", "10", "--target", part, "yt-dlp[default]")
        except subprocess.CalledProcessError:
            stamp.unlink(missing_ok=True)       # offline, say: that doesn't count as today's try
            raise
        run("-c", "import sys; sys.path.insert(0, sys.argv[1]); import yt_dlp", part)      # never keep a broken one
        found = next(iter(importlib.metadata.distributions(name="yt-dlp", path=[part]))).version
        if number(found) <= number(version()):
            return False
        os.rename(part, ENGINE / found)     # all or nothing, so cancelling can't leave half a copy
    except (OSError, subprocess.SubprocessError, StopIteration):
        return False
    finally:
        shutil.rmtree(part, ignore_errors=True)
    for old in ENGINE.glob("20*"):
        if old.name != found:
            shutil.rmtree(old, ignore_errors=True)
    for name in [m for m in sys.modules if m.startswith("yt_dlp")]:     # so the next import loads the new one
        del sys.modules[name]
    sys.path.insert(0, str(ENGINE / found))
    importlib.invalidate_caches()
    return True


def grab_or_update(url, outdir):
    try:
        grab(url, outdir)
    except Exception as e:
        # By name, because updating replaces the class itself. Sites change often; a newer yt-dlp is the usual fix.
        if type(e).__name__ != "DownloadError" or not update():
            raise
        grab(url, outdir)


def plain_error(e):
    """First line of the error, without yt-dlp's "[site] id:" prefix, site name or advice for people using it directly."""
    text = re.sub(r"^ERROR:\s*(\[[^\]]+\]\s*(\S+:\s+)?)?|\s*\(caused by.*$|[;.]? please report this issue on.*$|\.? Use --.*$",
                  "", (str(e) or repr(e)).splitlines()[0], flags=re.I)
    return re.sub(r"(?<![\w./])youtube\b(?!\.)", "the site", text, flags=re.I)[:300]


def test():
    spotify, apple = "https://open.spotify.com/track/x", "https://music.apple.com/us/album/x/1?i=2"
    assert song_name("Song A - Song, Lyrics, and Music Video by Bob | Spotify", spotify) == "Song A Bob"
    assert song_name("\u200eSong A - Song with Lyrics by Bob - Apple\xa0Music", apple) == "Song A Bob"
    assert song_name("Rock &amp; Roll by Bob on TIDAL", "https://tidal.com/track/1") == "Rock & Roll by Bob"
    assert song_name("Hits - Album by Bob | Spotify", "https://open.spotify.com/album/x") is None
    assert song_name("Amazon Music", "https://music.amazon.com/tracks/x") is None
    assert is_locked(spotify) and is_locked("https://music.amazon.co.uk/x") and is_locked("https://tidal.com/x")
    assert not is_locked("https://notspotify.com/x") and not is_locked("https://example.com/x?u=spotify.com")
    assert plain_error("ERROR: [youtube] abc123: Video unavailable") == "Video unavailable"
    assert plain_error("ERROR: Sign in to YouTube (caused by X)") == "Sign in to the site"
    assert plain_error("ERROR: [a] b: No title; please report this issue on  https://x , filling out") == "No title"
    assert plain_error("ERROR: [a] b: Sign in first. Use --cookies for the authentication") == "Sign in first"
    assert number("2026.12.12") > number("2026.9.30")
    with tempfile.TemporaryDirectory() as d:
        stamp = Path(d) / "stamp"
        assert due(stamp) and not due(stamp)
        os.utime(stamp, (0, 0))
        assert due(stamp)
    print("ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        test()
    else:
        try:
            stop_together()
            use_newest()
            grab_or_update(sys.argv[1], Path(sys.argv[2]))
        except ImportError:
            say("error", 'yt-dlp is missing. Run: python -m pip install -U "yt-dlp[default]"')
            sys.exit(1)
        except Exception as e:
            say("error", plain_error(e))
            sys.exit(1)
