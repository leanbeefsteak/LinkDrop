"""
Checks an installed Link Drop. Run it with the Python that came with it:
    "...\\Link Drop.vst3\\Contents\\Resources\\python\\python.exe" tests\\check_installed.py CHECK_EXE PLUGIN APP

Every link is served from this PC, so the result doesn't depend on another site being up. It uses the clipboard.
"""
import functools
import http.server
import importlib.util
import os
import subprocess
import sys
import shutil
import tempfile
import threading
import time
from pathlib import Path
from urllib.parse import quote

check_exe, plugin, app = map(Path, sys.argv[1:4])
resources = plugin / "Contents" / "Resources"
assert Path(sys.executable).is_relative_to(resources), "run this with the Python inside the plugin"

# Hide everything else on this PC, so a missing part can't be covered up by the PC's own copy.
os.environ["PATH"] = os.path.join(os.environ["SystemRoot"], "System32")
spec = importlib.util.spec_from_file_location("grab", Path(__file__).parents[1] / "Source" / "grab.py")
grab = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(grab)
grab.test()


def output(*command):
    return subprocess.run([str(c) for c in command], capture_output=True, text=True, check=True).stdout.strip()


class Site(http.server.SimpleHTTPRequestHandler):
    pieces = 0      # of the long stream, fetched so far

    def do_GET(self):
        if self.path in ("/live.m3u8", "/long.m3u8"):       # without an end marker, it's a live stream
            body = "#EXTM3U\n#EXT-X-TARGETDURATION:1\n" + "".join(f"#EXTINF:1.0,\npiece.ts?{i}\n" for i in range(1000))
            body += "#EXT-X-ENDLIST\n" if self.path == "/long.m3u8" else ""
            self.send_response(200)
            self.send_header("Content-Type", "application/vnd.apple.mpegurl")
            self.end_headers()
            self.wfile.write(body.encode())
        elif self.path == "/feed.xml":
            songs = "".join(f"<item><title>{n}</title><enclosure url='http://{self.headers['Host']}/{n}/beat.flac' type='audio/flac'/></item>"
                            for n in (1, 2))
            self.send_response(200)
            self.send_header("Content-Type", "application/rss+xml")
            self.end_headers()
            self.wfile.write(f"<?xml version='1.0'?><rss version='2.0'><channel><title>x</title>{songs}</channel></rss>".encode())
        elif self.path == "/nosize.flac":       # doesn't say how big it is
            self.send_response(200)
            self.send_header("Content-Type", "audio/flac")
            self.end_headers()
            self.wfile.write((Path(self.directory) / "direct.flac").read_bytes())
        else:
            if self.path.startswith("/piece.ts"):
                Site.pieces += 1
                time.sleep(0.1)     # so there's time to cancel
            super().do_GET()

    def log_message(self, *args):
        pass


def wait_until(ready, seconds=40):
    end = time.time() + seconds
    while not ready() and time.time() < end:
        time.sleep(0.2)
    return ready()


with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
    temp = Path(temp)
    web, out = temp / "web", temp / "out"
    web.mkdir()
    output("ffmpeg", "-v", "error", "-f", "lavfi", "-i", "sine=duration=3", "-c:a", "flac", web / "direct.flac")
    for name in ("plugin", "app"):
        (web / f"linkdrop-check-{name}.flac").write_bytes((web / "direct.flac").read_bytes())
    output("ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=800x600", "-frames:v", "1", web / "cover.png")
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Site, directory=str(web)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    site = f"http://127.0.0.1:{server.server_port}"

    def check_wav(path):
        sound = output("ffprobe", "-v", "error", "-show_entries", "stream=codec_name,duration", "-of", "csv=p=0", path)
        assert sound.startswith("pcm_s24le,3.0"), f"{path.name}: {sound}"

    def told(link, folder, **options):
        """Everything the plugin is told, ending with ["done", path] or ["error", why]."""
        run = subprocess.run([sys.executable, "-X", "utf8", grab.__file__, f"{site}/{quote(link)}", str(folder)],
                             capture_output=True, encoding="utf-8", timeout=60, **options)
        return [line.split("\t", 1) for line in run.stdout.rstrip("\n").split("\n")]

    grab.grab(f"{site}/direct.flac", out)
    check_wav(next(out.glob("*.wav")))
    print("OK  A link becomes a 24-bit WAV")

    odd = "two  spaces and\u3000a\u00a0few more"
    (web / f"{odd}.flac").write_bytes((web / "direct.flac").read_bytes())
    tag, path = told(f"{odd}.flac", temp / "odd")[-1]
    assert tag == "done" and Path(path).exists(), (tag, path)
    print("OK  The plugin gets the right path when a name has unusual spaces")

    planted = temp / "project"
    planted.mkdir()
    for name in ("ffmpeg", "ffprobe", "deno"):
        shutil.copy(Path(os.environ["SystemRoot"]) / "System32" / "hostname.exe", planted / f"{name}.exe")
    usual = {k: v for k, v in os.environ.items() if k.lower() != "nodefaultcurrentdirectoryinexepath"}
    tag, path = told("direct.flac", temp / "planted", cwd=planted, env=usual)[-1]
    assert tag == "done", path
    print("OK  Programs in the folder the DAW was started from are ignored")

    for seconds in (1, 2):
        (web / str(seconds)).mkdir()
        output("ffmpeg", "-v", "error", "-f", "lavfi", "-i", f"sine=duration={seconds}", web / f"{seconds}/beat.flac")
    for folder in (1, 2, 1, 2):
        grab.grab(f"{site}/{folder}/beat.flac", temp / "same")
    lengths = {f.name: output("ffprobe", "-v", "error", "-show_entries", "stream=duration", "-of", "csv=p=0", f)[:3]
               for f in (temp / "same").iterdir()}
    assert lengths == {"beat [beat].wav": "1.0", "beat [beat] (2).wav": "2.0"}, lengths
    print("OK  Different files with the same name are both kept, once each")

    lines = told("feed.xml", temp / "feed")
    assert ["note", "That's a playlist: this is its first song."] in lines and lines[-1][0] == "done", lines
    print("OK  A playlist gets its first song, and says so")

    lines = told("nosize.flac", temp / "nosize")
    assert ["status", "Downloading… 0 MB"] in lines and lines[-1][0] == "done", lines
    print("OK  A download of unknown size shows that it's moving")

    def half_a_copy(source, target):
        Path(target).write_bytes(Path(source).read_bytes()[:1000])
        raise KeyboardInterrupt

    move, shutil.move = shutil.move, half_a_copy
    try:
        grab.grab(f"{site}/direct.flac", temp / "half")
    except KeyboardInterrupt:
        pass
    shutil.move = move
    assert not list((temp / "half").glob("*.wav")), "a half-copied WAV looks finished"
    print("OK  Stopping halfway through saving doesn't leave a broken WAV")

    output("ffmpeg", "-v", "error", "-f", "lavfi", "-i", "sine=duration=1", "-c:a", "aac", web / "piece.ts")
    script = subprocess.Popen([sys.executable, "-X", "utf8", grab.__file__, f"{site}/long.m3u8", str(temp / "long")],
                              stdout=subprocess.DEVNULL)
    started = wait_until(lambda: Site.pieces > 5)
    script.kill()       # what Cancel does
    script.wait()
    assert started, "the long stream didn't start"
    time.sleep(2)
    fetched = Site.pieces
    time.sleep(5)
    assert Site.pieces == fetched, "still downloading after Cancel"
    print("OK  Cancel stops everything, even a long stream")

    tag, why = told("live.m3u8", temp / "live")[-1]
    assert tag == "error" and "live stream" in why, (tag, why)
    print("OK  A live stream is refused, because it would never finish")

    grab.show_cover(f"{site}/cover.png", temp / "cover.png")
    size = output("ffprobe", "-v", "error", "-show_entries", "stream=width,height", "-of", "csv=p=0", temp / "cover.png")
    assert size == "640,500", size
    print("OK  Cover pictures get the old TV look")

    assert output("deno", "eval", "console.log(6 * 7)") == "42"
    print("OK  The JavaScript helper runs")

    os.environ["TEMP"] = tempfile.tempdir = str(temp)       # a fresh "last update" note
    grab.ENGINE = temp / "yt-dlp"
    came_with, real = grab.version(), grab.version
    grab.version = lambda: "0"                              # pretend ours is old
    os.environ["PIP_INDEX_URL"] = "http://127.0.0.1:9"      # and that we're offline
    assert not grab.update()
    del os.environ["PIP_INDEX_URL"]
    assert grab.update(), "couldn't fetch a newer yt-dlp"
    import yt_dlp
    assert Path(yt_dlp.__file__).is_relative_to(grab.ENGINE), yt_dlp.__file__
    print(f"OK  It can update itself (came with {came_with}, fetched {real()}), even after a try while offline")

    music = Path(os.path.expandvars(r"%USERPROFILE%")) / "Music" / "Link Drop"
    for kind, target in (("plugin", plugin), ("app", app)):
        saved = music / f"linkdrop-check-{kind} [linkdrop-check-{kind}].wav"
        saved.unlink(missing_ok=True)
        run = subprocess.run([str(check_exe), kind, str(target), f"{site}/linkdrop-check-{kind}.flac", str(saved)],
                             capture_output=True, text=True, timeout=180)
        print("   ", run.stdout.strip())
        assert run.returncode == 0, run.stderr
        check_wav(saved)
        saved.unlink()
        print(f"OK  Pressing Paste in the {kind} saves a 24-bit WAV")
print("All checks passed")
