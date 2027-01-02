//! Link Drop as an app of its own, for DAWs that can't load VST3 plugins.
#![windows_subsystem = "windows"]

use baseview::WindowContext;
use link_drop::{
    grabber::data_folder,
    window::{Shared, TvWindow, settings, size_to_fit},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{fs, sync::atomic::Ordering::Relaxed};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::PCWSTR,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Safe: this is a program of its own, with no other windows.
    unsafe { baseview::assume_standalone_in_process() };

    let shared = Shared::default();
    let folder = data_folder()?;
    let remembered = folder.join("glitches off");
    shared.glitching.store(!remembered.exists(), Relaxed);

    let inside = shared.clone();
    let create = move |window: WindowContext| {
        show_icon(&window);
        TvWindow::new(window, inside)
    };
    baseview::Window::create(settings(size_to_fit()), create)?.run_until_closed()?;

    shared.grabber.stop();
    if shared.glitching.load(Relaxed) {
        let _ = fs::remove_file(remembered);
    } else {
        let _ = fs::create_dir_all(folder).and_then(|_| fs::write(remembered, ""));
    }
    Ok(())
}

/// The app's own icon on its title bar and taskbar button. Without it Windows shows a plain one.
fn show_icon(window: &WindowContext) {
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    let first = PCWSTR(std::ptr::without_provenance(1)); // the number build.rs gives it
    for (kind, size) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        unsafe {
            let size = GetSystemMetrics(size);
            let app = GetModuleHandleW(None).ok().map(Into::into);
            if let Ok(icon) = LoadImageW(app, first, IMAGE_ICON, size, size, LR_SHARED) {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }
    }
}
