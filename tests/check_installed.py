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
import tempfile
import threading
from pathlib import Path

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


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
    temp = Path(temp)
    web, out = temp / "web", temp / "out"
    web.mkdir()
    output("ffmpeg", "-v", "error", "-f", "lavfi", "-i", "sine=duration=3", "-c:a", "flac", web / "direct.flac")
    for name in ("plugin", "app"):
        (web / f"linkdrop-check-{name}.flac").write_bytes((web / "direct.flac").read_bytes())
    output("ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=800x600", "-frames:v", "1", web / "cover.png")
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=str(web)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    site = f"http://127.0.0.1:{server.server_port}"

    def check_wav(path):
        sound = output("ffprobe", "-v", "error", "-show_entries", "stream=codec_name,duration", "-of", "csv=p=0", path)
        assert sound.startswith("pcm_s24le,3.0"), f"{path.name}: {sound}"

    grab.grab(f"{site}/direct.flac", out)
    check_wav(next(out.glob("*.wav")))
    print("OK  A link becomes a 24-bit WAV")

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
    assert grab.update(), "couldn't fetch a newer yt-dlp"
    import yt_dlp
    assert Path(yt_dlp.__file__).is_relative_to(grab.ENGINE), yt_dlp.__file__
    print(f"OK  It can update itself (came with {came_with}, fetched {real()})")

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
