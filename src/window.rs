//! Link Drop's window, the same one in a DAW and in the standalone app.

use crate::{
    access::{Access, Wish},
    gfx::{Canvas, Factories, Rect},
    grabber::Grabber,
    link::LinkBox,
    tv::{self, Control, Glitches, HEIGHT, Random, View, WIDTH},
};
use baseview::{
    Event, EventStatus, HandlerError, MouseButton, MouseCursor, MouseEvent, ScrollDelta, TimerHandle, WindowContext,
    WindowEvent, WindowHandler, WindowSettings, dpi::LogicalSize,
};
use keyboard_types::{Key, KeyState, KeyboardEvent, Modifiers, NamedKey};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            D2DERR_RECREATE_TARGET, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HGLOBAL, HWND, POINT,
            S_OK,
        },
        Graphics::{
            Direct2D::{Common::D2D_SIZE_U, *},
            Gdi::{
                BeginPaint, EndPaint, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PAINTSTRUCT,
            },
        },
        System::{
            Com::IDataObject,
            DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DoDragDrop, IDropSource, IDropSource_Impl},
            SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{GetDoubleClickTime, ReleaseCapture},
            Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
            WindowsAndMessaging::GetCursorPos,
        },
    },
    core::{BOOL, HRESULT, HSTRING, Interface, Result, implement},
};

/// What outlives the window
#[derive(Clone)]
pub struct Shared {
    pub grabber: Arc<Grabber>,
    pub glitching: Arc<AtomicBool>,
}

impl Default for Shared {
    fn default() -> Self {
        Self { grabber: Arc::default(), glitching: Arc::new(AtomicBool::new(true)) }
    }
}

/// Smaller on short screens, such as a 1080p laptop at 150%, leaving room for the title bars around it
pub fn size_to_fit() -> LogicalSize<f64> {
    let fit = unsafe {
        let mut mouse = POINT::default();
        let _ = GetCursorPos(&mut mouse);
        let monitor = MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (96, 96);
        if GetMonitorInfoW(monitor, &mut info).as_bool()
            && GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same).is_ok()
        {
            let height = (info.rcWork.bottom - info.rcWork.top) as f32 * 96.0 / dpi as f32;
            ((height - 60.0) / HEIGHT).clamp(0.5, 1.0)
        } else {
            1.0
        }
    };
    LogicalSize::new((WIDTH * fit).round() as f64, (HEIGHT * fit).round() as f64)
}

pub fn settings(size: LogicalSize<f64>) -> WindowSettings {
    WindowSettings::new().with_title("Link Drop").with_size(size).with_resizable(false)
}

/// What the window is drawn on, and the parts that rarely change. Windows can take these away at any time.
struct Target {
    screen: ID2D1HwndRenderTarget,
    canvas: Canvas,
    cabinet: ID2D1Bitmap,
    reflections: ID2D1Bitmap,
    panel: Option<(Box<dyn PanelKey>, ID2D1Bitmap)>,
}

/// Lets `Target` keep a key whose type only `View` knows
trait PanelKey {
    fn same(&self, view: &View) -> bool;
}

struct KeyOf<T: PartialEq>(T, fn(&View) -> T);

impl<T: PartialEq> PanelKey for KeyOf<T> {
    fn same(&self, view: &View) -> bool {
        self.0 == (self.1)(view)
    }
}

/// What the mouse button is being held on
#[derive(Clone, Copy)]
struct Press {
    control: Control,
    at: (f32, f32),
    /// A knob's position when it was grabbed
    value: f32,
}

pub struct TvWindow {
    window: WindowContext,
    hwnd: HWND,
    shared: Shared,
    factories: Rc<Factories>,
    target: RefCell<Option<Target>>,
    view: Rc<RefCell<View>>,
    seen: Cell<u64>,
    glitches: RefCell<Glitches>,
    random: RefCell<Random>,
    access: Access,
    link: LinkBox,
    mouse: Cell<(f32, f32)>,
    press: Cell<Option<Press>>,
    cursor: Cell<MouseCursor>,
    /// When a knob was last clicked, to notice double-clicks
    clicked: Cell<Option<(Control, Instant)>>,
    pasted: Cell<Option<Instant>>,
}

fn double_click() -> Duration {
    Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
}

impl TvWindow {
    pub fn new(window: WindowContext, shared: Shared) -> std::result::Result<Self, HandlerError> {
        let RawWindowHandle::Win32(handle) =
            window.window_handle().map_err(|e| std::io::Error::other(e.to_string()))?.as_raw()
        else {
            return Err(std::io::Error::other("not a Windows window").into());
        };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        let view = Rc::new(RefCell::new(View { glitching: shared.glitching.load(Relaxed), ..Default::default() }));
        let seed = std::time::UNIX_EPOCH.elapsed().map_or(1, |t| t.as_nanos() as u64);
        let link = LinkBox::new(hwnd)?;
        let me = Self {
            // After the link box, which also listens to this window's messages: they must be undone in reverse.
            access: Access::new(hwnd, &view),
            link,
            hwnd,
            shared,
            factories: Rc::new(Factories::new()?),
            target: RefCell::default(),
            view,
            seen: Cell::default(),
            glitches: RefCell::default(),
            random: RefCell::new(Random(seed)),
            mouse: Cell::default(),
            press: Cell::default(),
            cursor: Cell::new(MouseCursor::Default),
            clicked: Cell::default(),
            pasted: Cell::default(),
            window,
        };
        me.window.create_timer(Duration::from_millis(50))?;
        me.placed();
        me.refresh();
        Ok(me)
    }

    fn scale(&self) -> f32 {
        self.window.size().physical.width as f32 / WIDTH
    }

    fn placed(&self) {
        let scale = self.scale();
        let words = tv::LINK_WORDS;
        self.link
            .place(Rect::new(words.x * scale, words.y * scale, words.w * scale, words.h * scale), tv::LINK_HEIGHT * scale);
        self.access.set_scale(scale);
        self.target.replace(None);
        self.window.request_redraw();
    }

    fn change(&self, change: impl FnOnce(&mut View)) {
        change(&mut self.view.borrow_mut());
        self.window.request_redraw();
        self.access.update(&self.view);
    }

    fn tick(&self) {
        for wish in self.access.wishes() {
            match wish {
                Wish::Press(control) => self.act(control),
                Wish::Focus(control) => self.focus(control),
                Wish::Set(control, value) => self.turn(control, value),
                Wish::Type(text) => {
                    self.link.set(&text);
                    self.change(|v| v.link = text);
                }
            }
        }

        self.read_link();
        if self.link.entered() {
            self.submit();
        }
        if self.view.borrow().focus == Some(Control::Link) && !self.link.is_open() {
            self.change(|v| v.focus = None);
        }

        self.refresh();

        let glitching = self.shared.glitching.load(Relaxed);
        if self.view.borrow().glitching != glitching {
            self.change(|v| v.glitching = glitching); // a project was loaded while the window was open
        }

        let moved = {
            let mut view = self.view.borrow_mut();
            let view = &mut *view;
            let moved =
                self.glitches.borrow_mut().tick(glitching, &mut self.random.borrow_mut(), &mut view.tears, &mut view.slip);
            moved || (view.state.busy && view.cover.is_none())
        };
        if moved {
            self.window.request_redraw();
        }
    }

    fn refresh(&self) {
        let version = self.shared.grabber.version();
        if self.seen.replace(version) == version {
            return;
        }
        let state = self.shared.grabber.state();
        self.change(|v| {
            let same = match (&v.state.cover, &state.cover) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
            if !same {
                v.cover = None;
            }
            v.state = state;
        });
        self.point();
    }

    fn read_link(&self) {
        if let Some(text) = self.link.typed() {
            self.change(|v| v.link = text);
        }
    }

    fn submit(&self) {
        let link = self.view.borrow().link.clone();
        self.shared.grabber.start(&link);
        self.refresh();
    }

    /// Does what pressing a control does
    fn act(&self, control: Control) {
        self.read_link();
        if !self.view.borrow().enabled(control) {
            return;
        }

        match control {
            Control::Paste => {
                let busy = self.shared.grabber.state().busy;
                if !busy {
                    let link = clipboard(self.hwnd).unwrap_or_default().trim().to_string();
                    self.link.set(&link);
                    self.change(|v| v.link = link);
                    self.submit();
                    self.pasted.set(Some(Instant::now()));
                } else if self.pasted.get().is_none_or(|t| t.elapsed() > double_click()) {
                    // not the second half of a double-click
                    self.shared.grabber.cancel();
                }
            }
            Control::Enter => self.submit(),
            Control::Glitch => {
                self.shared.glitching.fetch_xor(true, Relaxed);
            }
            Control::Folder => {
                let file = self.view.borrow().state.file.clone();
                if let Some(file) = file {
                    show_in_folder(&file);
                }
            }
            _ => {}
        }
    }

    fn turn(&self, control: Control, value: f32) {
        let value = value.clamp(-1.0, 1.0);
        self.change(|v| match control {
            Control::Hold => v.hold = value,
            Control::Bright => v.bright = value,
            _ => {}
        });
    }

    fn value(&self, control: Control) -> f32 {
        let view = self.view.borrow();
        if control == Control::Hold { view.hold } else { view.bright }
    }

    fn focus(&self, control: Control) {
        self.change(|v| v.focus = Some(control));
        if control == Control::Link {
            self.link.open();
        } else {
            let _ = self.window.focus();
        }
    }

    /// Moves the keyboard to the next control that works, or the one before
    fn focus_next(&self, step: i32) {
        const ORDER: [Control; 7] = [
            Control::Link,
            Control::Enter,
            Control::Hold,
            Control::Bright,
            Control::Glitch,
            Control::Folder,
            Control::Paste,
        ];
        let next = {
            let view = self.view.borrow();
            let mut i =
                ORDER.iter().position(|c| view.focus == Some(*c)).map_or(if step > 0 { -1 } else { 0 }, |i| i as i32);
            loop {
                i = (i + step).rem_euclid(ORDER.len() as i32);
                if view.enabled(ORDER[i as usize]) {
                    break ORDER[i as usize];
                }
            }
        };
        self.focus(next);
    }

    fn key(&self, event: &KeyboardEvent) -> EventStatus {
        if event.state != KeyState::Down {
            return EventStatus::Ignored;
        }
        let focus = self.view.borrow().focus;
        let knob = focus.filter(|c| matches!(c, Control::Hold | Control::Bright));
        let space = event.key == Key::Character(" ".into());

        match (&event.key, focus) {
            (Key::Named(NamedKey::Tab), _) => {
                self.focus_next(if event.modifiers.contains(Modifiers::SHIFT) { -1 } else { 1 });
            }
            (Key::Named(NamedKey::Escape), Some(_)) => {
                self.change(|v| v.focus = None);
                self.link.give_back();
            }
            (Key::Named(NamedKey::ArrowUp | NamedKey::ArrowRight), _) if let Some(knob) = knob => {
                self.turn(knob, self.value(knob) + 0.05)
            }
            (Key::Named(NamedKey::ArrowDown | NamedKey::ArrowLeft), _) if let Some(knob) = knob => {
                self.turn(knob, self.value(knob) - 0.05)
            }
            (Key::Named(NamedKey::Home), _) if let Some(knob) = knob => self.turn(knob, 0.0),
            (key, Some(control)) if (space || *key == Key::Named(NamedKey::Enter)) && !event.repeat => self.act(control),
            _ => return EventStatus::Ignored,
        }
        EventStatus::Captured
    }

    fn control_at(&self, at: (f32, f32)) -> Option<Control> {
        Control::ALL.into_iter().find(|c| c.area().contains(at))
    }

    /// Lights up what's under the mouse and changes the pointer to match
    fn point(&self) {
        let over = self.control_at(self.mouse.get());
        let (changed, ready) = {
            let view = self.view.borrow();
            (view.over != over, view.state.file.is_some())
        };
        if changed {
            self.change(|v| v.over = over);
        }

        let held = self.press.get().map(|p| p.control);
        let cursor = match held.or(over) {
            Some(Control::Hold | Control::Bright) => MouseCursor::NsResize,
            Some(Control::Link) => MouseCursor::Text,
            Some(Control::Screen) if ready => MouseCursor::Hand,
            _ => MouseCursor::Default,
        };
        if self.cursor.replace(cursor) != cursor {
            let _ = self.window.set_mouse_cursor(cursor);
        }
    }

    fn mouse_moved(&self, at: (f32, f32)) {
        self.mouse.set(at);
        self.point();
        let Some(press) = self.press.get() else {
            return;
        };
        let (dx, dy) = (at.0 - press.at.0, at.1 - press.at.1);

        match press.control {
            Control::Hold | Control::Bright => self.turn(press.control, press.value + (dx - dy) / 125.0),
            Control::Screen if dx.hypot(dy) >= 5.0 => {
                // Let go first: Windows runs the whole drag inside this call, and keeps the button's release.
                self.press.set(None);
                self.change(|v| v.down = None);
                let file = self.view.borrow().state.file.clone();
                if let Some(file) = file {
                    let _ = drag_out(&file);
                }
            }
            _ => {}
        }
    }

    fn pressed(&self) {
        let at = self.mouse.get();
        let Some(control) = self.control_at(at) else {
            return self.link.close();
        };
        if control == Control::Link {
            return self.focus(control);
        }
        // Clicking never takes the keyboard, so Space still plays and stops the DAW.
        self.read_link();
        self.link.close();

        if matches!(control, Control::Hold | Control::Bright) {
            let twice = self.clicked.replace(Some((control, Instant::now())));
            if twice.is_some_and(|(before, when)| before == control && when.elapsed() < double_click()) {
                self.clicked.set(None);
                self.turn(control, 0.0);
            }
        }

        self.press.set(Some(Press { control, at, value: self.value(control) }));
        self.change(|v| v.down = Some(control));
    }

    fn released(&self) {
        let Some(press) = self.press.take() else {
            return;
        };
        self.change(|v| v.down = None);
        if press.control.area().contains(self.mouse.get()) {
            self.act(press.control);
        }
        self.point();
    }

    fn make_target(&self) -> Result<Target> {
        let size = self.window.size().physical;
        let dpi = 96.0 * self.scale();
        let properties = D2D1_RENDER_TARGET_PROPERTIES { dpiX: dpi, dpiY: dpi, ..Default::default() };
        let window = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: self.hwnd,
            pixelSize: D2D_SIZE_U { width: size.width, height: size.height },
            presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY, // never make the DAW's window wait for the monitor
        };
        let screen = unsafe { self.factories.d2d.CreateHwndRenderTarget(&properties, &window)? };
        let canvas = Canvas::new(self.factories.clone(), &screen.cast()?)?;
        let cabinet = canvas.layer(tv::cabinet)?;
        let reflections = canvas.layer(tv::reflections)?;
        self.view.borrow_mut().cover = None; // it belonged to the old target
        Ok(Target { screen, canvas, cabinet, reflections, panel: None })
    }

    fn paint(&self) -> Result<()> {
        let mut target = self.target.borrow_mut();
        if target.is_none() {
            *target = Some(self.make_target()?);
        }
        let Some(Target { screen, canvas, cabinet, reflections, panel }) = target.as_mut() else {
            return Ok(());
        };
        let mut view = self.view.borrow_mut();

        if view.cover.is_none()
            && let Some(file) = view.state.cover.clone()
        {
            match canvas.load(&file) {
                Ok(cover) => view.cover = Some(cover),
                Err(_) => view.state.cover = None, // a bonus: carry on without it
            }
        }

        if !panel.as_ref().is_some_and(|(key, _)| key.same(&view)) {
            *panel = Some((panel_key(&view), canvas.layer(|c| tv::panel(c, &view))?));
        }

        unsafe { screen.BeginDraw() };
        canvas.show_layer(cabinet);
        let drawn = tv::screen(canvas, &view, &mut self.random.borrow_mut());
        canvas.show_layer(reflections);
        if let Some((_, panel)) = panel {
            canvas.show_layer(panel);
        }
        unsafe { screen.EndDraw(None, None)? };
        drawn
    }
}

fn panel_key(view: &View) -> Box<dyn PanelKey> {
    Box::new(KeyOf(view.panel_key(), View::panel_key))
}

impl WindowHandler for TvWindow {
    fn draw(&self) -> std::result::Result<(), HandlerError> {
        // baseview leaves this out. Without it Windows asks for a new picture nonstop when the DAW's window cuts part of this one off.
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            BeginPaint(self.hwnd, &mut paint);
            let _ = EndPaint(self.hwnd, &paint);
        }
        if let Err(e) = self.paint() {
            self.target.replace(None);
            if e.code() == D2DERR_RECREATE_TARGET {
                self.window.request_redraw(); // the graphics driver restarted, say
            }
        }
        Ok(())
    }

    fn resized(&self, _: baseview::WindowSize) -> std::result::Result<(), HandlerError> {
        self.placed();
        Ok(())
    }

    fn on_timer(&self, _: &TimerHandle) {
        self.tick();
    }

    fn on_event(&self, event: Event) -> EventStatus {
        match event {
            Event::Mouse(MouseEvent::CursorMoved { position, .. }) => {
                let scale = self.scale();
                self.mouse_moved((position.x as f32 / scale, position.y as f32 / scale));
            }
            Event::Mouse(MouseEvent::CursorLeft) => {
                self.mouse.set((-1.0, -1.0));
                self.point();
            }
            Event::Mouse(MouseEvent::ButtonPressed { button: MouseButton::Left, .. }) => self.pressed(),
            Event::Mouse(MouseEvent::ButtonReleased { button: MouseButton::Left, .. }) => self.released(),
            Event::Mouse(MouseEvent::WheelScrolled { delta, .. }) => {
                let lines = match delta {
                    ScrollDelta::Lines { y, .. } => y,
                    ScrollDelta::Pixels { y, .. } => y / 40.0,
                };
                match self.control_at(self.mouse.get()) {
                    Some(knob @ (Control::Hold | Control::Bright)) => self.turn(knob, self.value(knob) + 0.1 * lines),
                    _ => return EventStatus::Ignored,
                }
            }
            Event::Keyboard(event) => return self.key(&event),
            Event::Window(WindowEvent::Focused) => match self.link.tabbed() {
                0 => return EventStatus::Ignored,
                step => {
                    self.read_link();
                    self.focus_next(step);
                }
            },
            Event::Window(WindowEvent::Unfocused) => {
                let focus = self.view.borrow().focus;
                if focus.is_some_and(|c| c != Control::Link) {
                    self.change(|v| v.focus = None);
                }
            }
            _ => return EventStatus::Ignored,
        }
        EventStatus::Captured
    }
}

/// Text on the clipboard
fn clipboard(hwnd: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|data| {
            let data = HGLOBAL(data.0);
            let start = GlobalLock(data) as *const u16;
            if start.is_null() {
                return None;
            }
            let wide = std::slice::from_raw_parts(start, GlobalSize(data) / 2);
            let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
            let text = String::from_utf16_lossy(&wide[..end]);
            let _ = GlobalUnlock(data);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Without a picture on the mouse: SHDoDragDrop, which is shorter, adds a big one well above it, which hides where the
/// sound will land. Returns when the mouse button is let go.
fn drag_out(file: &Path) -> Result<()> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file), None)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let source: IDropSource = DragSource.into();

        // While this window holds the mouse, the drag gets positions in this window's units. Those differ from the DAW's
        // when it has Windows enlarge plugin windows, as Ableton's Auto-Scale does, and the sound would land above and
        // left of the mouse.
        let _ = ReleaseCapture();
        DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut DROPEFFECT::default()).ok()
    }
}

#[implement(IDropSource)]
struct DragSource;

impl IDropSource_Impl for DragSource_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, buttons: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if !buttons.contains(MK_LBUTTON) {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

fn show_in_folder(file: &Path) {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut select = std::ffi::OsString::from("/select,\"");
    select.push(file);
    select.push("\"");
    let _ = Command::new(Path::new(&windows).join("explorer.exe")).raw_arg(select).spawn();
}
