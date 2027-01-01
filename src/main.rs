#![cfg_attr(not(test), windows_subsystem = "windows")]
#![allow(non_snake_case)]
use std::{
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::*, Threading::*},
    UI::{
        Accessibility::*, Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*,
        WindowsAndMessaging::*,
    },
};
mod folders;
mod i18n;
mod layout;
mod order;
mod paint;
mod panel;
mod settings;
mod updater;
use folders::Action;
use order::*;
use settings::{Feature::*, Features};
include!("app.rs");
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn hwnd(id: usize) -> HWND {
    id as HWND
}
static UI: AtomicUsize = AtomicUsize::new(0);
static TASKBAR: AtomicUsize = AtomicUsize::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
static ALT_ASYNC_OK: AtomicBool = AtomicBool::new(true);
static LALT_DOWN: AtomicBool = AtomicBool::new(false);
static RALT_DOWN: AtomicBool = AtomicBool::new(false);
static CTRL_DOWN: AtomicBool = AtomicBool::new(false);
static SHIFT_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static ENABLED: AtomicBool = AtomicBool::new(true);
static EAT_TAB: AtomicBool = AtomicBool::new(false);
static IN_MODAL: AtomicBool = AtomicBool::new(false);
const STEP: u32 = WM_APP + 1;
const FINISH: u32 = WM_APP + 2;
const TRAY: u32 = WM_APP + 3;
const LOST: u32 = WM_APP + 4;
const QUIT: u32 = WM_APP + 5;
const READY: u32 = WM_APP + 6;
const FOREGROUND: u32 = WM_APP + 7;
const TASKBAR_RECREATED: u32 = WM_APP + 8;
const TRAY_CLICK: u32 = WM_APP + 9;
const UPDATE_EVENT: u32 = WM_APP + 10;
unsafe fn down(v: u16) -> bool {
    GetAsyncKeyState(v as i32) < 0
}
unsafe fn send(m: u32, x: usize, y: isize) {
    PostMessageW(hwnd(UI.load(SeqCst)), m, x, y);
}
unsafe extern "system" fn keys(code: i32, wp: usize, lp: isize) -> isize {
    if code == 0 && ENABLED.load(SeqCst) {
        let k = &*(lp as *const KBDLLHOOKSTRUCT);
        let key = k.vkCode as u16;
        let up = k.flags & LLKHF_UP != 0;
        let is_alt = matches!(key, VK_MENU | VK_LMENU | VK_RMENU);
        let alt_flag = k.flags & LLKHF_ALTDOWN != 0;
        match key {
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => CTRL_DOWN.store(!up, SeqCst),
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT => SHIFT_DOWN.store(!up, SeqCst),
            VK_LWIN | VK_RWIN => WIN_DOWN.store(!up, SeqCst),
            VK_LMENU => LALT_DOWN.store(!up, SeqCst),
            VK_RMENU => RALT_DOWN.store(!up, SeqCst),
            VK_MENU => {
                LALT_DOWN.store(!up, SeqCst);
                if up {
                    RALT_DOWN.store(false, SeqCst);
                }
            }
            _ => {}
        }
        // Self-heal stale Alt state if an elevated hook or UAC desktop swallowed Alt key-up.
        if !up && !is_alt && !alt_flag {
            LALT_DOWN.store(false, SeqCst);
            RALT_DOWN.store(false, SeqCst);
        }
        if !IN_MODAL.load(SeqCst) {
            if key == VK_TAB && up && EAT_TAB.swap(false, SeqCst) {
                return 1;
            }
            if !up && key == VK_TAB && wp == WM_SYSKEYDOWN as usize && alt_flag {
                // Security/anti-keylogger drivers can zero out GetAsyncKeyState for unsigned
                // binaries while LLKHF_ALTDOWN + hook Alt tracking still report Alt accurately.
                let async_ok = down(VK_MENU) || down(VK_LMENU) || down(VK_RMENU);
                let hook_alt = LALT_DOWN.load(SeqCst) || RALT_DOWN.load(SeqCst);
                if hook_alt || async_ok {
                    let ctrl = if async_ok {
                        down(VK_CONTROL)
                    } else {
                        CTRL_DOWN.load(SeqCst)
                    };
                    let win = if async_ok {
                        down(VK_LWIN) || down(VK_RWIN)
                    } else {
                        WIN_DOWN.load(SeqCst)
                    };
                    if !ctrl && !win {
                        let shift = if async_ok {
                            down(VK_SHIFT)
                        } else {
                            SHIFT_DOWN.load(SeqCst)
                        };
                        ALT_ASYNC_OK.store(async_ok, SeqCst);
                        HELD.store(true, SeqCst);
                        EAT_TAB.store(true, SeqCst);
                        send(STEP, 0, if shift { -1 } else { 1 });
                        return 1;
                    }
                }
            }
            if HELD.load(SeqCst) {
                if up && is_alt {
                    if HELD.compare_exchange(true, false, SeqCst, SeqCst).is_ok() {
                        send(FINISH, 1, 0);
                    }
                } else if !up {
                    match key {
                        VK_ESCAPE | VK_RETURN => {
                            if HELD.compare_exchange(true, false, SeqCst, SeqCst).is_ok() {
                                send(FINISH, (key == VK_RETURN) as usize, 0);
                            }
                            return 1;
                        }
                        VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT if alt_flag => {
                            send(
                                STEP,
                                1,
                                match key {
                                    VK_LEFT => -1,
                                    VK_RIGHT => 1,
                                    VK_UP => -100,
                                    VK_PRIOR => -200,
                                    VK_NEXT => 200,
                                    _ => 100,
                                },
                            );
                            return 1;
                        }
                        _ if !is_alt && !alt_flag => {
                            if HELD.compare_exchange(true, false, SeqCst, SeqCst).is_ok() {
                                send(FINISH, 1, 0);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}
unsafe fn hook() {
    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), GetModuleHandleW(null()), 0);
    if hook.is_null() {
        send(READY, 0, 0);
        return;
    }
    send(READY, 1, 0);
    let mut m = zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        DispatchMessageW(&m);
    }
    UnhookWindowsHookEx(hook);
}
#[derive(Clone, Default)]
struct Item {
    id: usize,
    key: String,
    title: String,
    icon: usize,
}
unsafe extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    obj: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND
        && obj == OBJID_WINDOW
        && child == CHILDID_SELF as i32
        && !h.is_null()
        && ENABLED.load(SeqCst)
    {
        send(FOREGROUND, h as usize, 0);
    }
}
unsafe fn inspect_window(h: HWND) -> Option<Item> {
    if h.is_null() || IsWindow(h) == 0 {
        return None;
    }
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
    if IsWindowVisible(h) == 0
        || (ex & WS_EX_APPWINDOW == 0
            && (ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
                || !GetWindow(h, GW_OWNER).is_null()))
    {
        return None;
    }
    let mut b = [0u16; 512];
    let n = GetWindowTextW(h, b.as_mut_ptr(), 512);
    if n <= 0 {
        return None;
    }
    let title = String::from_utf16_lossy(&b[..n as usize]);
    let n = GetClassNameW(h, b.as_mut_ptr(), 512);
    let class = String::from_utf16_lossy(&b[..n.max(0) as usize]);
    if matches!(
        class.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "Loop.Panel.RS"
    ) {
        return None;
    }
    let mut cloak: u32 = 0;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4);
    if cloak != 0 {
        return None;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid == GetCurrentProcessId() {
        return None;
    }
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    let mut path = [0u16; 2048];
    let mut len = 2048;
    let key = if !p.is_null() && QueryFullProcessImageNameW(p, 0, path.as_mut_ptr(), &mut len) != 0
    {
        String::from_utf16_lossy(&path[..len as usize]).to_lowercase()
    } else {
        format!("#{}", class)
    };
    if !p.is_null() {
        CloseHandle(p);
    }
    let icon = GetClassLongPtrW(h, GCLP_HICON);
    Some(Item {
        id: h as usize,
        key,
        title,
        icon,
    })
}
unsafe fn resolve_window(h: HWND) -> Option<Item> {
    if let Some(item) = inspect_window(h) {
        return Some(item);
    }
    let root = GetAncestor(h, GA_ROOTOWNER);
    if !root.is_null() && root != h {
        return inspect_window(root);
    }
    None
}
unsafe extern "system" fn collect(h: HWND, lp: isize) -> i32 {
    if let Some(item) = inspect_window(h) {
        let out = &mut *(lp as *mut Vec<Item>);
        out.push(item);
    }
    1
}
unsafe fn scan() -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    EnumWindows(Some(collect), (&mut out as *mut Vec<Item>) as isize);
    out
}
#[derive(Default)]
struct State {
    h: usize,
    menu: usize,
    tray_host: usize,
    in_modal: bool,
    path: PathBuf,
    order: Order,
    features: Features,
    actions: Vec<(String, Action)>,
    menu_page: usize,
    menu_hover: Option<usize>,
    items: Vec<Item>,
    ids: Vec<usize>,
    sel: usize,
    shown: bool,
    editing: bool,
    menu_at: Option<usize>,
    press: Option<(usize, i32, i32)>,
    drag: bool,
    drop_target: Option<(usize, Option<Action>)>,
    cols: i32,
    rows: i32,
    scale: f32,
    origin: (i32, i32),
    width: i32,
    height: i32,
    thumbs: Vec<(usize, isize)>,
    shown_page: usize,
    error: bool,
    changed: bool,
    ini_dirty: bool,
    persist_notified: bool,
    menu_tracking: bool,
    hover: Option<usize>,
    hover_close: Option<usize>,
    press_close: Option<usize>,
    last_foreground: usize,
    recent: Vec<usize>,
    icon: usize,
    tray_ready: bool,
    bg_blur: Vec<u32>,
    backdrop: std::cell::RefCell<Vec<u32>>,
    menu_origin: (i32, i32),
    demo: bool,
    pending: Option<(usize, usize, u32, u8)>,
    restoring: Option<panel::FolderRestore>,
    update_ready: Option<bool>,
    last_activity: Option<std::time::Instant>,
    held_released_at: Option<std::time::Instant>,
}
