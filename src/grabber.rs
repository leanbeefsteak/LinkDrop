//! Runs grab.py in the background. Owned by the plugin, so closing the window doesn't stop a download.

use crate::tv::State;
use std::{
    fs,
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
};
use windows::{
    Win32::{
        Foundation::HMODULE,
        System::{
            Com::CoTaskMemFree,
            LibraryLoader::{
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
                GetModuleHandleExW,
            },
            Threading::CREATE_NO_WINDOW,
        },
        UI::Shell::{
            FOLDERID_Music, FOLDERID_ProgramFilesCommonX64, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
        },
    },
    core::{GUID, PCWSTR, Result},
};

/// Carries on after a panic elsewhere, because stopping would take the DAW down too.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Job {
    child: Option<Child>,
    cancelled: bool,
    thread: Option<JoinHandle<()>>,
}

pub struct Grabber {
    /// Goes up with every change, so the window can tell when to look again
    state: Mutex<(u64, State)>,
    job: Mutex<Job>,
}

impl Default for Grabber {
    fn default() -> Self {
        Self { state: Mutex::new((1, say("Paste a link to a song or video."))), job: Mutex::default() }
    }
}

fn say(status: &str) -> State {
    State { status: status.into(), ..Default::default() }
}

impl Grabber {
    pub fn version(&self) -> u64 {
        lock(&self.state).0
    }

    pub fn state(&self) -> State {
        lock(&self.state).1.clone()
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        let mut state = lock(&self.state);
        state.0 += 1;
        change(&mut state.1);
    }

    fn fail(&self, why: &str) {
        self.update(|s| {
            s.busy = false;
            s.failed = true;
            s.status = why.into();
        });
    }

    pub fn start(self: &Arc<Self>, link: &str) {
        if self.state().busy {
            return;
        }
        self.wait();

        let link = link.trim().to_string();
        let start = link.get(..8).unwrap_or(&link).to_ascii_lowercase();
        let valid = (start.starts_with("https://") || start.starts_with("http://"))
            && !link.contains(|c: char| c.is_whitespace() || c == '"');

        if !valid {
            self.update(|s| {
                *s = State { failed: true, ..say("That isn't a web link. Copy a link, then press Paste.") };
            });
            return;
        }

        self.update(|s| *s = State { busy: true, ..say("Starting...") });
        let mut job = lock(&self.job);
        job.cancelled = false;
        let me = Arc::clone(self);
        job.thread = Some(std::thread::spawn(move || me.run(&link)));
    }

    pub fn cancel(&self) {
        let mut job = lock(&self.job);
        job.cancelled = true;
        if let Some(child) = &mut job.child {
            let _ = child.kill();
        }
    }

    fn wait(&self) {
        let thread = lock(&self.job).thread.take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    /// Before the plugin goes away: a thread that's still running after that would crash the DAW.
    pub fn stop(&self) {
        self.cancel();
        self.wait();
    }

    fn run(&self, link: &str) {
        let mut child = match self.launch(link) {
            Ok(Some(output)) => output,
            Ok(None) => return self.update(|s| *s = say("Cancelled.")),
            Err(why) => return self.fail(&why),
        };

        let mut line = Vec::new();
        while child.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            self.handle(String::from_utf8_lossy(&line).trim_end());
            line.clear();
        }

        let mut job = lock(&self.job);
        if let Some(mut child) = job.child.take() {
            let _ = child.wait();
        }
        let cancelled = job.cancelled;
        drop(job);

        if cancelled {
            self.update(|s| *s = say("Cancelled."));
        } else if self.state().busy {
            self.fail("The download stopped unexpectedly. Try the link again.");
        }
    }

    /// Starts the script and gives what it prints, or nothing if it was cancelled first
    fn launch(&self, link: &str) -> std::result::Result<Option<impl BufRead + use<>>, String> {
        let home = data_folder().map_err(|e| e.message())?;
        let script = home.join("grab.py");
        fs::create_dir_all(&home)
            .and_then(|_| fs::write(&script, include_bytes!("grab.py")))
            .map_err(|_| format!("Couldn't write {}", script.display()))?;
        // Permanent, because a DAW may keep playing the dropped file from here.
        let folder = known_folder(&FOLDERID_Music).map_err(|e| e.message())?.join("Link Drop");

        let mut job = lock(&self.job);
        if job.cancelled {
            return Ok(None);
        }
        let mut child = Command::new(python())
            .args(["-X", "utf8"])
            .args([script.as_os_str(), link.as_ref(), folder.as_os_str()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env("NO_COLOR", "1") // or yt-dlp takes this for a terminal, and puts colour codes in its errors
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .map_err(|_| "Couldn't start the downloader. Run the Link Drop installer again.")?;
        let output = child.stdout.take().map(BufReader::new);
        job.child = Some(child);
        Ok(output)
    }

    fn handle(&self, line: &str) {
        let (tag, value) = line.split_once('\t').unwrap_or((line, ""));
        // Read it now: the script deletes the picture when it finishes.
        let cover = if tag == "cover" { fs::read(value).ok() } else { None };

        match tag {
            "error" => self.fail(value),
            "status" => self.update(|s| {
                s.status = value.into();
                s.progress = None;
            }),
            "progress" => self.update(|s| {
                s.status = "Downloading...".into();
                s.progress = value.parse().ok().map(|percent: f64| (percent / 100.0).clamp(0.0, 1.0));
            }),
            "cover" => self.update(|s| s.cover = cover.map(Arc::from)),
            "note" => self.update(|s| s.note = value.into()),
            "done" => self.update(|s| {
                s.file = Some(value.into());
                s.status = "Ready.".into();
                s.busy = false;
            }),
            _ => {}
        }
    }
}

fn known_folder(id: &GUID) -> Result<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let folder = path.to_hstring().to_os_string().into();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(folder)
    }
}

/// Where Link Drop keeps its own files
pub fn data_folder() -> Result<PathBuf> {
    Ok(known_folder(&FOLDERID_RoamingAppData)?.join("Link Drop"))
}

/// The plugin's own file, not the DAW's. For the standalone app, the app.
fn own_file() -> Result<PathBuf> {
    let mut module = HMODULE::default();
    let mut path = vec![0; 32768];
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(own_file as *const () as *const u16),
            &mut module,
        )?;
        let length = GetModuleFileNameW(Some(module), &mut path);
        Ok(String::from_utf16_lossy(&path[..length as usize]).into())
    }
}

/// The installer puts Python, yt-dlp, ffmpeg and Deno inside the plugin's folder, and the standalone app shares them.
/// Without them (a copy built from source), use the Python on this PC.
fn python() -> PathBuf {
    let beside = own_file().ok().and_then(|file| Some(file.parent()?.with_file_name("Resources")));
    let installed =
        known_folder(&FOLDERID_ProgramFilesCommonX64).ok().map(|f| f.join("VST3/Link Drop.vst3/Contents/Resources"));
    [beside, installed]
        .into_iter()
        .flatten()
        .map(|resources| resources.join("python/python.exe"))
        .find(|python| python.is_file())
        .unwrap_or_else(|| "python".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_script() {
        let g = Arc::new(Grabber::default());
        for bad in ["", "hello", "ftp://x.com", "https://x.com/a b", "https://x.com/\"", "ｈttps://x"] {
            g.start(bad);
            assert!(g.state().failed && !g.state().busy, "{bad}");
        }

        g.update(|s| *s = State { busy: true, ..Default::default() });
        g.handle("progress\t42");
        assert_eq!(g.state().headline(), "Downloading... 42%");
        g.handle("status\tConverting to WAV…");
        assert_eq!(g.state().headline(), "Converting to WAV…");
        g.handle("note\tClosest match: A");
        g.handle("something else entirely");
        g.handle("done\tC:\\Music\\Song  [live] at 1.5x [abc].wav");
        let s = g.state();
        assert_eq!(s.headline(), "Song  [live] at 1.5x");
        assert_eq!(s.detail().collect::<Vec<_>>(), ["Drag the picture onto a track", "Closest match: A"]);
        assert!(!s.busy && !s.failed && s.file.is_some());

        g.handle("error\tVideo unavailable");
        assert!(g.state().failed);
    }
}
