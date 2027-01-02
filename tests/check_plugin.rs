//! Checks the finished plugin the way a DAW and a person would use it.
//!   check plugin "...\Link Drop.vst3" URL WAV      load it, check the sound is untouched, type a link, then press Paste
//!   check app "...\Link Drop.exe" URL WAV          start the standalone app, then press Paste
//! WAV is the file that pressing Paste should save.

use std::{
    ffi::{CStr, c_void},
    path::Path,
    process::Command,
    ptr::null_mut,
    time::{Duration, Instant},
};
use vst3::{
    ComPtr,
    Steinberg::{Vst::*, *},
};
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HANDLE, HMODULE, HWND, LPARAM, RECT, WPARAM},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            LibraryLoader::{GetProcAddress, LoadLibraryW},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{CF_UNICODETEXT, OleInitialize},
            SystemServices::MK_LBUTTON,
        },
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, s, w},
};

type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn ok(result: tresult, what: &str) -> Check {
    if result == kResultOk { Ok(()) } else { Err(format!("{what} failed ({result:#x})").into()) }
}

/// Handles messages for a while, as a DAW does. Returns how many keys the DAW would have taken as shortcuts.
fn wait(ms: u64) -> usize {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut keys = 0;
    while Instant::now() < end {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if matches!(message.message, WM_KEYDOWN | WM_CHAR) {
                keys += 1;
            } else {
                unsafe { DispatchMessageW(&message) };
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    keys
}

/// Whether the plugin's window stops asking to be drawn. If it doesn't, the DAW is kept busy and its timers stop.
fn settles() -> bool {
    let mut message = MSG::default();
    (0..2000).any(|_| {
        let waiting = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool();
        if waiting {
            unsafe { DispatchMessageW(&message) };
        }
        !waiting
    })
}

fn copy(text: &str) -> Check {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        while OpenClipboard(None).is_err() {
            wait(50);
        }
        EmptyClipboard()?;
        let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
        GlobalLock(memory).cast::<u16>().copy_from_nonoverlapping(wide.as_ptr(), wide.len());
        let _ = GlobalUnlock(memory);
        SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0)))?;
        CloseClipboard()?;
    }
    Ok(())
}

/// `x` and `y` are places in the 700 x 680 window, which is drawn smaller on short screens
fn click(window: HWND, x: f64, y: f64) -> Check {
    unsafe {
        let mut area = RECT::default();
        GetClientRect(window, &mut area)?;
        let scale = area.right as f64 / 700.0;
        let at = LPARAM(((y * scale) as isize) << 16 | (x * scale) as isize);
        PostMessageW(Some(window), WM_MOUSEMOVE, WPARAM(0), at)?;
        PostMessageW(Some(window), WM_LBUTTONDOWN, WPARAM(MK_LBUTTON.0 as usize), at)?;
        PostMessageW(Some(window), WM_LBUTTONUP, WPARAM(0), at)?;
    }
    Ok(())
}

fn press_paste(window: HWND, url: &str) -> Check {
    copy(url)?;
    for _ in 0..2 {
        // twice, because people double-click, and Paste turns into Cancel
        click(window, 626.0, 611.0)?;
        wait(150);
    }
    Ok(())
}

fn saves(wav: &Path) -> bool {
    let end = Instant::now() + Duration::from_secs(60);
    while !wav.is_file() && Instant::now() < end {
        wait(500);
    }
    wait(1000);
    wav.is_file()
}

fn load(plugin: &Path) -> Check<(HMODULE, ComPtr<IPluginFactory>)> {
    let name = plugin.file_name().ok_or("that isn't a plugin")?;
    unsafe {
        let library = LoadLibraryW(&HSTRING::from(plugin.join("Contents/x86_64-win").join(name).as_path()))?;
        if let Some(init) = GetProcAddress(library, s!("InitDll")) {
            let init: unsafe extern "system" fn() -> bool = std::mem::transmute(init);
            if !init() {
                return Err("InitDll failed".into());
            }
        }
        let factory = GetProcAddress(library, s!("GetPluginFactory")).ok_or("no GetPluginFactory")?;
        let factory: unsafe extern "system" fn() -> *mut IPluginFactory = std::mem::transmute(factory);
        Ok((library, ComPtr::from_raw(factory()).ok_or("no factory")?))
    }
}

fn check_sound(component: &ComPtr<IComponent>, rate: f64) -> Check {
    const LENGTH: usize = 512;
    let processor: ComPtr<IAudioProcessor> = component.cast().ok_or("it isn't an audio plugin")?;
    let noise = |seed: usize| (0..LENGTH).map(|i| ((i * 7919 + seed) % 1000) as f32 / 1000.0 - 0.5).collect::<Vec<f32>>();
    let before = [noise(1), noise(2)];
    let (mut input, mut output) = (before.clone(), [vec![9.0f32; LENGTH], vec![9.0; LENGTH]]);

    let mut inputs = [input[0].as_mut_ptr(), input[1].as_mut_ptr()];
    let mut outputs = [output[0].as_mut_ptr(), output[1].as_mut_ptr()];
    let bus = |channels: &mut [*mut f32; 2]| AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 { channelBuffers32: channels.as_mut_ptr() },
    };
    let (mut bus_in, mut bus_out) = (bus(&mut inputs), bus(&mut outputs));

    unsafe {
        let mut setup =
            ProcessSetup { processMode: 0, symbolicSampleSize: 0, maxSamplesPerBlock: LENGTH as i32, sampleRate: rate };
        ok(processor.setupProcessing(&mut setup), "setupProcessing")?;
        for direction in [BusDirections_::kInput, BusDirections_::kOutput] {
            ok(component.activateBus(MediaTypes_::kAudio, direction, 0, 1), "activateBus")?;
        }
        ok(component.setActive(1), "setActive")?;
        processor.setProcessing(1);
        let mut data = ProcessData {
            processMode: 0,
            symbolicSampleSize: 0,
            numSamples: LENGTH as i32,
            numInputs: 1,
            numOutputs: 1,
            inputs: &mut bus_in,
            outputs: &mut bus_out,
            inputParameterChanges: null_mut(),
            outputParameterChanges: null_mut(),
            inputEvents: null_mut(),
            outputEvents: null_mut(),
            processContext: null_mut(),
        };
        ok(processor.process(&mut data), "process")?;
        processor.setProcessing(0);
        ok(component.setActive(0), "setActive")?;
    }
    if output == before { Ok(()) } else { Err("the plugin changed the sound".into()) }
}

fn check_window(component: &ComPtr<IComponent>, url: &str, wav: &Path) -> Check {
    let controller: ComPtr<IEditController> = component.cast().ok_or("no controller")?;
    unsafe {
        let view = ComPtr::from_raw(controller.createView(c"editor".as_ptr())).ok_or("the plugin has no window")?;
        let mut size = std::mem::zeroed::<ViewRect>();
        ok(view.getSize(&mut size), "getSize")?;
        let style = WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN;
        let daw = CreateWindowExW(
            WS_EX_TOPMOST,
            w!("Static"),
            None,
            style,
            60,
            20,
            size.right,
            size.bottom,
            None,
            None,
            None,
            None,
        )?;
        ok(view.attached(daw.0, c"HWND".as_ptr()), "opening the window")?;
        let window = GetWindow(daw, GW_CHILD).map_err(|_| "the plugin's window didn't open")?;
        let mut inside = RECT::default();
        GetClientRect(window, &mut inside)?;
        for height in [inside.bottom / 2, inside.bottom] {
            // half first, as when someone makes the DAW's window for the plugin smaller
            SetWindowPos(daw, None, 0, 0, inside.right, height, SWP_NOMOVE | SWP_NOZORDER)?;
            if !settles() {
                return Err("the plugin's window never stops redrawing".into());
            }
        }
        wait(1000);

        // Typing goes in the link box, not to the DAW as shortcuts.
        click(window, 180.0, 611.0)?;
        wait(200);
        let link = GetFocus();
        for key in "hi".encode_utf16() {
            PostMessageW(Some(link), WM_CHAR, WPARAM(key as usize), LPARAM(1))?;
        }
        let taken = wait(200);
        let mut text = [0; 50];
        let length = GetWindowTextW(link, &mut text) as usize;
        if taken > 0 || String::from_utf16_lossy(&text[..length]) != "hi" {
            return Err(format!("typing in the link box didn't work ({taken} keys went to the DAW)").into());
        }

        press_paste(window, url)?;
        if GetFocus() == link {
            return Err("the link box kept the keyboard after pressing Paste".into());
        }
        if !saves(wav) {
            return Err("pressing Paste in the plugin didn't save a WAV".into());
        }
        ok(view.removed(), "closing the window")?;
        DestroyWindow(daw)?;
    }
    Ok(())
}

fn check_plugin(plugin: &Path, url: &str, wav: &Path) -> Check {
    unsafe {
        let (library, factory) = load(plugin)?;
        let mut class = std::mem::zeroed::<PClassInfo>();
        ok(factory.getClassInfo(0, &mut class), "getClassInfo")?;
        // How DAWs find the plugin again in saved projects, the same since version 1.0.0
        let id = class.cid.map(|byte| format!("{:02x}", byte as u8)).concat();
        if factory.countClasses() != 1 || id != "01efcdab8291ebfa4c6e6b6444727031" {
            return Err(format!("saved projects wouldn't find this plugin ({id})").into());
        }
        println!("Loaded {}", CStr::from_ptr(class.name.as_ptr()).to_string_lossy());

        for rate in [44100.0, 96000.0] {
            let mut made: *mut c_void = null_mut();
            ok(factory.createInstance(class.cid.as_ptr(), IComponent_iid.as_ptr(), &mut made), "createInstance")?;
            let component = ComPtr::from_raw(made as *mut IComponent).ok_or("no plugin")?;
            ok(component.initialize(null_mut()), "initialize")?;
            check_sound(&component, rate)?;
            if rate > 90000.0 {
                check_window(&component, url, wav)?;
            }
            component.terminate();
        }

        // Unloading crashes if the plugin left something running.
        drop(factory);
        if let Some(exit) = GetProcAddress(library, s!("ExitDll")) {
            let exit: unsafe extern "system" fn() -> bool = std::mem::transmute(exit);
            exit();
        }
        FreeLibrary(library)?;
        wait(1000);
    }
    println!("The plugin loads, leaves the sound alone, opens its window and takes typing");
    Ok(())
}

/// By program, because a folder open in File Explorer can also be called Link Drop
fn window_of(program: u32) -> Option<HWND> {
    let mut window = None;
    loop {
        window = unsafe { FindWindowExW(None, window, None, w!("Link Drop")) }.ok();
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(window?, Some(&mut owner)) };
        if owner == program {
            return window;
        }
    }
}

fn check_app(app: &Path, url: &str, wav: &Path) -> Check {
    let mut running = Command::new(app).spawn()?;
    let result = (|| -> Check {
        let end = Instant::now() + Duration::from_secs(20);
        let window = loop {
            match window_of(running.id()) {
                Some(window) => break window,
                None if Instant::now() > end => return Err("the app has no window".into()),
                None => _ = wait(200),
            }
        };
        wait(1000);
        press_paste(window, url)?;
        if !saves(wav) {
            return Err("pressing Paste in the app didn't save a WAV".into());
        }
        unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0))? };
        wait(2000);
        match running.try_wait()? {
            Some(end) if end.success() => Ok(()),
            Some(end) => Err(format!("the app ended badly ({end})").into()),
            None => Err("the app didn't close".into()),
        }
    })();
    let _ = running.kill();
    result?;
    println!("The app starts, opens its window and closes");
    Ok(())
}

fn main() -> Check {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [kind, path, url, wav] = args.as_slice() else {
        return Err("expected: plugin|app, path, URL, WAV".into());
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?; // as DAWs do
        OleInitialize(None)?;
    }
    match kind.as_str() {
        "plugin" => check_plugin(Path::new(path), url, Path::new(wav)),
        _ => check_app(Path::new(path), url, Path::new(wav)),
    }
}
