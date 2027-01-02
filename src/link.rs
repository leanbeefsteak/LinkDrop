//! The box the link is typed in: a Windows text box, there only while it's being typed in.

use crate::gfx::Rect;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::*,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Threading::GetCurrentThreadId,
        },
        UI::{
            Accessibility::{CAccPropServices, IAccPropServices, PROPID_ACC_NAME},
            Controls::EM_SETSEL,
            Input::KeyboardAndMouse::*,
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::{Result, w},
};

const TEXT: COLORREF = COLORREF(0xd6dad9); // Windows wants blue first
const BACK: COLORREF = COLORREF(0x181514);

/// What happened in the box since the window last looked
#[derive(Default)]
struct Shared {
    entered: Cell<bool>,
    tabbed: Cell<i32>,
    /// What had the keyboard before, such as the DAW. It gets it back afterwards.
    before: Cell<HWND>,
    hook: Cell<HHOOK>,
}

pub struct LinkBox {
    edit: HWND,
    parent: HWND,
    shared: Rc<Shared>,
    font: Cell<HFONT>,
    last: RefCell<String>,
}

impl LinkBox {
    pub fn new(parent: HWND) -> Result<Self> {
        unsafe {
            // So that drawing the window can't cover the box
            let style = GetWindowLongPtrW(parent, GWL_STYLE);
            SetWindowLongPtrW(parent, GWL_STYLE, style | WS_CLIPCHILDREN.0 as isize);
            SetWindowSubclass(parent, Some(parent_proc), 1, 0).ok()?;

            let style = WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
            let edit =
                CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), None, style, 0, 0, 10, 10, Some(parent), None, None, None)?;
            name_for_screen_readers(edit);
            let shared = Rc::<Shared>::default();
            // Given back when the box is destroyed
            SetWindowSubclass(edit, Some(edit_proc), 1, Rc::into_raw(shared.clone()) as usize).ok()?;
            Ok(Self { edit, parent, shared, font: Cell::default(), last: RefCell::default() })
        }
    }

    /// `area` is where the text goes, in the window's own pixels
    pub fn place(&self, area: Rect, text_height: f32) {
        unsafe {
            let font = CreateFontW(
                -text_height.round() as i32,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Bahnschrift"),
            );
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            let _ = DeleteObject(self.font.replace(font).into());
            let height = (text_height * 1.25).ceil();
            let y = area.y + ((area.h - height) / 2.0).round();
            let _ = MoveWindow(self.edit, area.x as i32, y as i32, area.w as i32, height as i32, true);
        }
    }

    pub fn is_open(&self) -> bool {
        unsafe { GetFocus() == self.edit }
    }

    pub fn open(&self) {
        unsafe {
            let _ = ShowWindow(self.edit, SW_SHOW);
            let before = SetFocus(Some(self.edit)).unwrap_or_default();
            if before != self.edit && before != self.parent {
                self.shared.before.set(before);
            }
            SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }

    pub fn close(&self) {
        if self.is_open() {
            give_back(self.edit, &self.shared);
        }
    }

    /// The keyboard goes back to whatever had it before this window
    pub fn give_back(&self) {
        give_back(self.edit, &self.shared);
    }

    pub fn set(&self, text: &str) {
        self.last.replace(text.into());
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        unsafe {
            let _ = SetWindowTextW(self.edit, windows::core::PCWSTR(wide.as_ptr()));
        }
    }

    /// The text, if it was changed by typing
    pub fn typed(&self) -> Option<String> {
        let text = unsafe {
            let mut wide = vec![0; GetWindowTextLengthW(self.edit) as usize + 1];
            let length = GetWindowTextW(self.edit, &mut wide);
            String::from_utf16_lossy(&wide[..length as usize])
        };
        if *self.last.borrow() == text {
            return None;
        }
        self.last.replace(text.clone());
        Some(text)
    }

    /// Whether Enter was pressed in the box
    pub fn entered(&self) -> bool {
        self.shared.entered.take()
    }

    /// 1 if Tab was pressed in the box, -1 for Shift+Tab
    pub fn tabbed(&self) -> i32 {
        self.shared.tabbed.take()
    }
}

impl Drop for LinkBox {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.edit);
            let _ = DeleteObject(self.font.get().into());
        }
    }
}

/// Windows only names a text box after a label beside it, and this label is drawn. Without a name it still works.
fn name_for_screen_readers(edit: HWND) {
    unsafe {
        let _ = CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER).and_then(|names: IAccPropServices| {
            names.SetHwndPropStr(edit, OBJID_CLIENT.0 as u32, CHILDID_SELF, PROPID_ACC_NAME, w!("Link"))
        });
    }
}

fn give_back(edit: HWND, shared: &Shared) {
    unsafe {
        let before = shared.before.take();
        let to = if IsWindow(Some(before)).as_bool() { before } else { GetParent(edit).unwrap_or_default() };
        let _ = SetFocus(Some(to));
    }
}

unsafe extern "system" fn parent_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        match msg {
            WM_CTLCOLOREDIT => {
                let dc = HDC(w.0 as *mut _);
                SetTextColor(dc, TEXT);
                SetBkColor(dc, BACK);
                SetDCBrushColor(dc, BACK);
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(parent_proc), 1);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, data: usize) -> LRESULT {
    unsafe {
        let shared = &*(data as *const Shared);
        match msg {
            WM_KEYDOWN => match VIRTUAL_KEY(w.0 as u16) {
                VK_RETURN => {
                    shared.entered.set(true);
                    give_back(hwnd, shared);
                    return LRESULT(0);
                }
                VK_ESCAPE => {
                    give_back(hwnd, shared);
                    return LRESULT(0);
                }
                VK_TAB => {
                    shared.tabbed.set(if GetKeyState(VK_SHIFT.0 as i32) < 0 { -1 } else { 1 });
                    let _ = SetFocus(GetParent(hwnd).ok());
                    return LRESULT(0);
                }
                _ => {}
            },
            WM_CHAR => match w.0 as u8 as char {
                // Windows would beep at these
                '\r' | '\n' | '\t' | '\x1b' if w.0 < 32 => return LRESULT(0),
                '\x01' if w.0 == 1 => {
                    // Ctrl+A
                    SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    return LRESULT(0);
                }
                _ => {}
            },
            WM_GETDLGCODE => return LRESULT(DLGC_WANTALLKEYS as isize),
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(None, IDC_IBEAM).ok());
                return LRESULT(1);
            }
            WM_SETFOCUS => {
                if shared.hook.get().is_invalid() {
                    let hook = SetWindowsHookExW(WH_GETMESSAGE, Some(keep_keys), None, GetCurrentThreadId());
                    shared.hook.set(hook.unwrap_or_default());
                }
            }
            WM_KILLFOCUS => {
                unhook(shared);
                let done = DefSubclassProc(hwnd, msg, w, l);
                let _ = ShowWindow(hwnd, SW_HIDE);
                return done;
            }
            WM_NCDESTROY => {
                unhook(shared);
                let _ = RemoveWindowSubclass(hwnd, Some(edit_proc), 1);
                drop(Rc::from_raw(data as *const Shared));
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

fn unhook(shared: &Shared) {
    let hook = shared.hook.take();
    if !hook.is_invalid() {
        unsafe {
            let _ = UnhookWindowsHookEx(hook);
        }
    }
}

/// Only while the box has the keyboard: handle its keys before the DAW can use them as shortcuts.
unsafe extern "system" fn keep_keys(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let msg = l.0 as *mut MSG;
        if code == HC_ACTION as i32
            && w.0 == PM_REMOVE.0 as usize
            && matches!((*msg).message, WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_DEADCHAR)
            && (*msg).hwnd == GetFocus()
        {
            let mine = *msg;
            *msg = MSG { message: WM_NULL, ..Default::default() };
            let _ = TranslateMessage(&mine);
            DispatchMessageW(&mine);
            return LRESULT(0);
        }
        CallNextHookEx(None, code, w, l)
    }
}
