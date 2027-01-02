//! Link Drop as a VST3 plugin. Sound passes through it untouched.

use crate::window::{Shared, TvWindow, settings, size_to_fit};
use baseview::{HandlerError, WindowContext, dpi::LogicalSize};
use nice_plug::{
    context::gui::GuiContext,
    editor::{EditorHandle, HostCallbacks, HostMainThreadCaller, HostMethods, SpawnedEditor, dpi::NativeSize},
    prelude::*,
};
use std::{
    error::Error,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
};

pub struct LinkDrop {
    shared: Shared,
    settings: Arc<Settings>,
}

/// Saved with the project
#[derive(Params)]
struct Settings {
    #[persist = "glitching"]
    glitching: Arc<AtomicBool>,
}

impl Default for LinkDrop {
    fn default() -> Self {
        let shared = Shared::default();
        let settings = Arc::new(Settings { glitching: Arc::clone(&shared.glitching) });
        Self { shared, settings }
    }
}

impl Drop for LinkDrop {
    fn drop(&mut self) {
        self.shared.grabber.stop();
    }
}

const fn channels(count: u32) -> AudioIOLayout {
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(count),
        main_output_channels: NonZeroU32::new(count),
        ..AudioIOLayout::const_default()
    }
}

impl Plugin for LinkDrop {
    const NAME: &'static str = "Link Drop";
    const VENDOR: &'static str = "Link Drop";
    const URL: &'static str = "https://github.com/leanbeefsteak/LinkDrop";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = match option_env!("LINKDROP_VERSION") {
        Some(version) => version, // from the build script
        None => env!("CARGO_PKG_VERSION"),
    };
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[channels(2), channels(1)];

    type Editor = TvEditor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.settings.clone()
    }

    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Self::Editor> {
        let looks =
            Looks { size: Mutex::new(size_to_fit()), scale: AtomicU64::new(1.0f64.to_bits()), open: AtomicBool::default() };
        Some(TvEditor { shared: self.shared.clone(), looks: Arc::new(looks) })
    }

    fn process(&mut self, _: &mut Buffer, _: &mut AuxiliaryBuffers, _: &mut impl ProcessContext<Self>) -> ProcessStatus {
        ProcessStatus::Normal
    }
}

impl Vst3Plugin for LinkDrop {
    // Never change this: it's how a DAW finds the plugin again when it opens a project.
    const VST3_CLASS_ID: [u8; 16] = *b"\xab\xcd\xef\x01\x91\x82\xfa\xebLnkdDrp1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nice_export_vst3!(LinkDrop);

struct Host(Box<dyn HostCallbacks>);

impl baseview::host::HostCallbacks for Host {
    fn request_resize(&mut self, size: baseview::WindowSize) -> Result<(), HandlerError> {
        self.0.request_resize(size.physical.into(), size.scale_factor).map_err(HandlerError::from_boxed)
    }
    fn destroyed(&mut self) {
        self.0.destroyed();
    }
}

struct MainThread(Box<dyn HostMainThreadCaller>);

impl baseview::host::HostMainThreadCaller for MainThread {
    fn call_main_thread(&mut self) {
        self.0.call_main_thread();
    }
}

/// How big the window is, for telling the DAW
struct Looks {
    size: Mutex<LogicalSize<f64>>,
    scale: AtomicU64,
    open: AtomicBool,
}

impl Looks {
    fn size(&self) -> LogicalSize<f64> {
        let Ok(mut size) = self.size.lock() else {
            return size_to_fit();
        };
        if !self.open.load(Relaxed) {
            *size = size_to_fit(); // it may open on another screen this time
        }
        *size
    }
}

pub struct TvEditor {
    shared: Shared,
    looks: Arc<Looks>,
}

impl Editor for TvEditor {
    type Handle = TvHandle;

    fn spawn(
        &self,
        parent: Option<ParentWindowHandle>,
        wait_for_parent: bool,
        fallback_scale_factor: Option<f64>,
        _: GuiContext,
        host: Option<HostMethods>,
    ) -> Result<SpawnedEditor<Self::Handle>, Box<dyn Error>> {
        let host = host.map(|host| {
            baseview::host::Host::new()
                .with_callbacks(Host(host.callbacks))
                .with_main_thread(MainThread(host.main_thread_caller))
        });
        let (shared, looks) = (self.shared.clone(), Arc::clone(&self.looks));
        let window = baseview::Window::create_with_host(
            settings(self.looks.size())
                .with_parent(parent.as_ref())
                .with_wait_for_parent(wait_for_parent)
                .with_fallback_scale_factor(fallback_scale_factor),
            move |window: WindowContext| {
                looks.scale.store(window.size().scale_factor.to_bits(), Relaxed);
                TvWindow::new(window, shared)
            },
            host,
        )?;
        self.looks.open.store(true, Relaxed);
        Ok(SpawnedEditor { handle: TvHandle(Arc::clone(&self.looks)), window })
    }

    fn size(&self) -> NativeSize<u32> {
        NativeSize::from_size(self.looks.size().into(), f64::from_bits(self.looks.scale.load(Relaxed)))
    }

    fn resize_hint(&self) -> ResizeHint {
        ResizeHint::default()
    }

    unsafe fn assume_standalone_in_process(&self) {}
}

pub struct TvHandle(Arc<Looks>);

impl Drop for TvHandle {
    fn drop(&mut self) {
        self.0.open.store(false, Relaxed);
    }
}

impl EditorHandle for TvHandle {
    type Window = baseview::Window;
    type Error = baseview::Error;

    fn run_until_closed(window: Self::Window) -> Result<(), Self::Error> {
        window.run_until_closed()
    }
    fn set_parent(&self, parent: ParentWindowHandle, window: &Self::Window) -> Result<(), Self::Error> {
        window.set_parent(&parent)
    }
    fn show(&self, window: &Self::Window) -> Result<(), Self::Error> {
        window.show()
    }
    fn hide(&self, window: &Self::Window) -> Result<(), Self::Error> {
        window.hide()
    }
    fn host_main_thread_callback(&self, window: &Self::Window) {
        window.host_main_thread_callback();
    }
    fn set_size(&self, size: NativeSize<u32>, window: &Self::Window) -> Result<(), Self::Error> {
        window.resize(size)
    }
    fn set_fallback_scale_factor(&self, scale: f64, window: &Self::Window) -> Result<(), Self::Error> {
        self.0.scale.store(scale.to_bits(), Relaxed);
        window.suggest_fallback_scale_factor(scale)
    }
    fn adjust_size(&self, _: NativeSize<u32>, _: &Self::Window) -> Option<NativeSize<u32>> {
        None
    }
    fn on_virtual_key_from_host(&self, _: VirtualKeyCode, _: bool, _: Modifiers) -> bool {
        false
    }
    fn state_changed(&self) {}
    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
}
