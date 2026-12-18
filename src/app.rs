unsafe extern "system" fn proc(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        // Never self-post TRAY or TRAY_CLICK back to the same message ID; during modal loops
        // (TrackPopupMenu/MessageBoxW) DispatchMessageW may deliver queued messages here.
        TRAY | TRAY_CLICK => 0,
        n if n >= 0xc000 && n as usize == TASKBAR.load(SeqCst) => {
            send(TASKBAR_RECREATED, wp, lp);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_SYSCOMMAND if wp & 0xfff0 == SC_KEYMENU as usize => 0,
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            send(QUIT, 0, 0);
            0
        }
        WM_CAPTURECHANGED => {
            send(LOST, 0, 0);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
unsafe extern "system" fn tray_host_proc(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        TRAY => {
            // Explorer delivers tray notifications via SendNotifyMessageW directly to WndProc.
            // Filter strictly for click events and post distinct TRAY_CLICK to the main loop.
            let ev = (lp & 0xffff) as u32;
            if matches!(ev, WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU) && !IN_MODAL.load(SeqCst)
            {
                send(TRAY_CLICK, wp, lp);
            }
            0
        }
        TRAY_CLICK => 0,
        n if n >= 0xc000 && n as usize == TASKBAR.load(SeqCst) => {
            send(TASKBAR_RECREATED, wp, lp);
            0
        }
        WM_CLOSE => {
            send(QUIT, 0, 0);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
const TIMER_TRAY_RETRY: usize = 3;
const TIMER_FOLDER_RESTORE: usize = 4;
unsafe fn panel(menu: bool) -> usize {
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        w("Loop.Panel.RS").as_ptr(),
        w(if menu { "定序 Menu" } else { "定序" }).as_ptr(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if h.is_null() {
        return 0;
    }
    h as usize
}
unsafe fn tray_host() -> usize {
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        w("Loop.TrayHost.RS").as_ptr(),
        w("定序 Tray").as_ptr(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    h as usize
}
unsafe fn notify(msg: &str) {
    MessageBoxW(
        null_mut(),
        w(msg).as_ptr(),
        w("定序").as_ptr(),
        MB_OK | MB_ICONINFORMATION,
    );
}
unsafe fn tray(s: &State, op: u32) -> bool {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd(s.tray_host);
    n.uID = 7;
    n.uCallbackMessage = TRAY;
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.hIcon = s.icon as HICON;
    let tip = w(if ENABLED.load(SeqCst) {
        "定序  ·  Alt + Tab 切换，右键管理"
    } else {
        "定序  ·  已暂停"
    });
    n.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(op, &n) != 0
}
unsafe fn tray_menu(s: &mut State) {
    if s.in_modal || IN_MODAL.swap(true, SeqCst) {
        return;
    }
    s.in_modal = true;
    let menu = CreatePopupMenu();
    let mut p = zeroed();
    GetCursorPos(&mut p);
    let state = ENABLED.load(SeqCst);
    AppendMenuW(
        menu,
        MF_STRING,
        1,
        w(if state {
            "暂停，使用系统切换器"
        } else {
            "启用定序"
        })
        .as_ptr(),
    );
    s.features.menu(menu);
    s.update(scan());
    let actions = s.folder_menu(menu);
    settings::add_menu(menu, s.prefs);
    AppendMenuW(menu, MF_STRING, 2, w("操作说明").as_ptr());
    AppendMenuW(menu, MF_STRING, 3, w("清除固定与排序…").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, 4, w("退出定序").as_ptr());
    let h = hwnd(s.tray_host);
    SetForegroundWindow(h);
    let result = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
        p.x,
        p.y,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    PostMessageW(h, WM_NULL, 0, 0);
    match result {
        1 => s.toggle_feature(0),
        2=>notify("按住 Alt，按 Tab 选择，Shift + Tab 反向。松开 Alt 确认，Esc 取消。\n\n把卡片拖到另一张卡片中央可合并，拖到文件夹中央可加入。拖到边缘可排序。右键卡片可固定或分组。选择文件夹可同时恢复其中已打开的窗口。右键文件夹可移出成员或解散。整理时松开 Alt 不会切换。\n\n托盘的「窗口文件夹」可添加、移出成员或重命名。通过「功能开关」独立控制分组、固定、置前、拖动、预览等功能。"),
        3=>if MessageBoxW(null_mut(),w("清除固定和排序？文件夹及其中的窗口会保留。").as_ptr(),w("定序").as_ptr(),MB_YESNO|MB_DEFBUTTON2)==IDYES{
            for slot in &mut s.order.slots {slot.pin=false;}
            s.order.slots.retain(|slot|slot.folder!=0);
            s.update(scan());
            s.persist();
        },
        4=>send(QUIT,0,0),
        5=>settings::toggle_startup(),
        100..=299=>settings::apply(s,result as usize),
        300..=399=>s.toggle_feature(result as usize-300),
        n if n>=1000=>if let Some(&action)=actions.get(n as usize-1000){s.manage(action);},
        _=>{}
    }
    s.in_modal = false;
    IN_MODAL.store(false, SeqCst);
}
fn coords(s: &State, l: isize) -> (i32, i32) {
    (
        (l as i16 as f32 / s.scale) as i32,
        ((l >> 16) as i16 as f32 / s.scale) as i32,
    )
}
fn main() {
    unsafe { run() }
}
unsafe fn run() {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let demo = std::env::args().any(|v| v == "--verify");
    let resume = std::env::args().any(|v| v == "--resume");
    if resume && !settings::startup_enabled() {
        return;
    }
    // Task Scheduler can start the interactive switcher below normal priority.
    if resume && GetPriorityClass(GetCurrentProcess()) == BELOW_NORMAL_PRIORITY_CLASS {
        SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
    }
    let name = w("Loop.Panel.RS");
    let existing = FindWindowW(name.as_ptr(), w("定序").as_ptr());
    let existing = if existing.is_null() {
        FindWindowW(name.as_ptr(), w("WindowLoop").as_ptr())
    } else {
        existing
    };
    if !demo {
        // Keep the handle until process exit. A manual launch and a wake event
        // can both arrive before the first instance has created its panel.
        let mutex_name = w(r"Local\WindowLoop.Panel.RS");
        let instance = CreateMutexW(null(), 0, mutex_name.as_ptr());
        let duplicate = !instance.is_null() && GetLastError() == ERROR_ALREADY_EXISTS;
        if duplicate || !existing.is_null() {
            if !resume {
                notify("定序已运行。按 Alt + Tab 切换，右键托盘图标可暂停或退出。");
            }
            return;
        }
    }
    let mut c: WNDCLASSW = zeroed();
    c.lpfnWndProc = Some(proc);
    c.hInstance = GetModuleHandleW(null());
    c.lpszClassName = name.as_ptr();
    c.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    if RegisterClassW(&c) == 0 {
        return;
    }
    let tray_name = w("Loop.TrayHost.RS");
    let mut tc: WNDCLASSW = zeroed();
    tc.lpfnWndProc = Some(tray_host_proc);
    tc.hInstance = GetModuleHandleW(null());
    tc.lpszClassName = tray_name.as_ptr();
    if RegisterClassW(&tc) == 0 {
        return;
    }
    let path = std::env::current_exe()
        .unwrap()
        .with_file_name("WindowLoop.order");
    let mut s = State {
        h: panel(false),
        menu: panel(true),
        tray_host: tray_host(),
        scale: 1.,
        order: Order::load(&path),
        prefs: layout::Preferences::load(&path.with_extension("ini")),
        path,
        demo,
        ..Default::default()
    };
    if s.h == 0 || s.menu == 0 || s.tray_host == 0 {
        notify("无法创建窗口，请重新启动定序。");
        return;
    }
    UI.store(s.h, SeqCst);
    if demo {
        verify(&mut s);
        return;
    }
    s.features = Features::load(&s.path.with_extension("ini"));
    s.apply_features();
    s.icon = paint::app_icon() as usize;
    let created = RegisterWindowMessageW(w("TaskbarCreated").as_ptr());
    TASKBAR.store(created as usize, SeqCst);
    s.tray_ready = tray(&s, NIM_ADD);
    if !s.tray_ready {
        SetTimer(hwnd(s.h), TIMER_TRAY_RETRY, 1000, None);
    }
    s.update(scan());
    let fg = GetForegroundWindow();
    let root = GetAncestor(fg, GA_ROOTOWNER) as usize;
    s.last_foreground = s
        .order
        .leader(if s.items.iter().any(|v| v.id == fg as usize) {
            fg as usize
        } else if s.items.iter().any(|v| v.id == root) {
            root
        } else {
            0
        });
    let fg_hook = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        null_mut(),
        Some(foreground_changed),
        0,
        0,
        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
    );
    std::thread::spawn(|| hook());
    let mut m: MSG = zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        let menu = m.hwnd == hwnd(s.menu);
        match m.message {
            READY => {
                if m.wParam == 0 {
                    notify("无法启用 Alt + Tab，程序将退出。");
                    break;
                }
            }
            QUIT => break,
            TRAY_CLICK => {
                if !s.shown && !s.in_modal {
                    tray_menu(&mut s);
                }
            }
            STEP => {
                if m.wParam == 0 || s.shown {
                    s.next(m.lParam as i32)
                }
            }
            FINISH => s.finish(m.wParam != 0),
            FOREGROUND => s.on_foreground(hwnd(m.wParam)),
            WM_TIMER if m.wParam == 2 => s.retry_activation(),
            WM_TIMER if m.wParam == TIMER_FOLDER_RESTORE => s.check_folder_stack(),
            WM_TIMER if m.wParam == TIMER_TRAY_RETRY => {
                if !s.tray_ready {
                    if tray(&s, NIM_ADD) {
                        s.tray_ready = true;
                        KillTimer(hwnd(s.h), TIMER_TRAY_RETRY);
                    }
                } else {
                    KillTimer(hwnd(s.h), TIMER_TRAY_RETRY);
                }
            }
            WM_TIMER => {
                if !s.shown {
                    KillTimer(hwnd(s.h), 1);
                } else {
                    s.reveal();
                    if !down(VK_MENU) {
                        HELD.store(false, SeqCst);
                        s.finish(true)
                    }
                }
            }
            WM_PAINT => {
                ValidateRect(m.hwnd, null());
                if s.shown && (!menu || s.menu_at.is_some()) {
                    paint::render(&s, menu);
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN => {
                let (x, y) = coords(&s, m.lParam);
                s.mouse(menu, m.message, x, y);
            }
            WM_MOUSEWHEEL => {
                if s.shown && s.menu_at.is_none() && s.features.on(Wheel) {
                    s.turn_page(if (m.wParam >> 16) as i16 > 0 { -1 } else { 1 });
                }
            }
            LOST => {
                if (s.drag || s.press.is_some() || s.press_close.is_some())
                    && GetCapture() != hwnd(s.h)
                {
                    s.drag = false;
                    s.drop_target = None;
                    s.previews();
                    s.press = None;
                    s.press_close = None;
                    s.hover_close = None;
                    s.draw();
                }
            }
            TASKBAR_RECREATED => {
                if tray(&s, NIM_ADD) {
                    s.tray_ready = true;
                    KillTimer(hwnd(s.h), TIMER_TRAY_RETRY);
                } else {
                    s.tray_ready = false;
                    SetTimer(hwnd(s.h), TIMER_TRAY_RETRY, 1000, None);
                }
            }
            n if n == created => {
                if tray(&s, NIM_ADD) {
                    s.tray_ready = true;
                    KillTimer(hwnd(s.h), TIMER_TRAY_RETRY);
                } else {
                    s.tray_ready = false;
                    SetTimer(hwnd(s.h), TIMER_TRAY_RETRY, 1000, None);
                }
            }
            _ => {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    ENABLED.store(false, SeqCst);
    if !fg_hook.is_null() {
        UnhookWinEvent(fg_hook);
    }
    s.finish(false);
    KillTimer(hwnd(s.h), TIMER_TRAY_RETRY);
    if s.tray_ready {
        tray(&s, NIM_DELETE);
    }
    DestroyIcon(s.icon as HICON);
    DestroyWindow(hwnd(s.tray_host));
    DestroyWindow(hwnd(s.menu));
    DestroyWindow(hwnd(s.h));
}
unsafe fn verify(s: &mut State) {
    let count = scan().len();
    s.order = Order::default();
    s.update(
        ["浏览器", "日历", "工作笔记", "项目资料", "照片", "音乐"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| Item {
                title: name.to_string(),
                key: name.to_string(),
                id: i + 1,
                icon: 0,
            })
            .collect(),
    );
    s.shown = true;
    s.cols = 3;
    s.rows = 2;
    s.width = 772;
    s.height = 428;
    s.sel = 1;
    s.scale = 1.5;
    s.origin = (-15000, -15000);
    SetWindowPos(
        hwnd(s.h),
        HWND_TOPMOST,
        -15000,
        -15000,
        s.px(s.width),
        s.px(s.height),
        SWP_SHOWWINDOW | SWP_NOACTIVATE,
    );
    s.mouse(false, WM_RBUTTONDOWN, 64, 92);
    assert_eq!(s.menu_at, Some(0));
    s.mouse(true, WM_LBUTTONDOWN, 30, 20);
    assert!(s.order.pinned(1));
    s.mouse(false, WM_LBUTTONDOWN, 310, 112);
    s.mouse(false, WM_MOUSEMOVE, 520, 120);
    s.mouse(false, WM_LBUTTONUP, 520, 120);
    assert_eq!(s.ids, [1, 3, 2, 4, 5, 6]);
    s.sel = 1;
    s.hover = None;
    let t0 = std::time::Instant::now();
    s.draw();
    let frame_cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = std::time::Instant::now();
    s.draw();
    let frame_warm_ms = t1.elapsed().as_secs_f64() * 1000.0;
    s.context(0, 64, 92);
    let mut k: KBDLLHOOKSTRUCT = zeroed();
    k.vkCode = VK_LMENU as u32;
    k.flags = LLKHF_UP;
    HELD.store(true, SeqCst);
    keys(
        0,
        WM_SYSKEYUP as usize,
        (&k as *const KBDLLHOOKSTRUCT) as isize,
    );
    let mut req: MSG = zeroed();
    assert_ne!(
        PeekMessageW(&mut req, hwnd(s.h), FINISH, FINISH, PM_REMOVE),
        0
    );
    assert!(!HELD.load(SeqCst));
    s.finish(req.wParam != 0);
    assert!(
        s.menu_at.is_none()
            && IsWindowVisible(hwnd(s.h)) == 0
            && IsWindowVisible(hwnd(s.menu)) == 0
    );
    s.rows = 1;
    s.sel = 1;
    s.shown = true;
    s.drag = true;
    s.editing = true;
    s.press = Some((1, 310, 110));
    s.turn_page(1);
    assert_eq!(s.sel, 4);
    s.mouse(false, WM_LBUTTONUP, 272, 110);
    assert_eq!(s.ids, [1, 2, 4, 5, 3, 6]);
    s.finish(false);
    s.rows = 2;
    s.shown = true;
    s.sel = 0;
    s.mouse(false, WM_LBUTTONDOWN, 318, 113);
    s.mouse(false, WM_MOUSEMOVE, 634, 140);
    assert_eq!(s.drop_target, Some((2, Some(Action::Merge(2, 4)))));
    assert!(s.order.names.is_empty());
    s.mouse(false, WM_LBUTTONUP, 634, 140);
    assert_eq!(s.ids, [1, 4, 5, 3, 6]);
    assert_eq!(s.order.members(4), [4, 2]);
    assert_eq!(s.hit_close(480, 74), None);
    s.mouse(false, WM_LBUTTONDOWN, 620, 113);
    s.mouse(false, WM_MOUSEMOVE, 380, 140);
    s.mouse(false, WM_LBUTTONUP, 380, 140);
    assert_eq!(s.order.members(4), [4, 2, 5]);
    assert_eq!(s.ids, [1, 4, 3, 6]);
    s.draw();
    let _ = std::fs::copy("sample.bgra", "folder.bgra");
    s.mouse(false, WM_RBUTTONDOWN, 380, 140);
    s.mouse(true, WM_LBUTTONDOWN, 64, 5 + 3 * folders::ROW + 10);
    assert_eq!(s.order.members(4), [4, 5]);
    s.mouse(false, WM_RBUTTONDOWN, 380, 140);
    s.mouse(true, WM_LBUTTONDOWN, 64, 5 + folders::ROW + 10);
    assert!(s.order.names.is_empty());
    assert_eq!(s.ids.len(), 6);
    s.finish(false);
    s.changed = false;
    s.demo = false;
    s.order = Order::default();
    s.next(1);
    s.origin = (-15000, -15000);
    HELD.store(true, SeqCst);
    s.reveal();
    let previews = s.thumbs.len();
    if s.shown {
        let orig = s.sel;
        s.next(-1);
        s.next(1);
        assert_eq!(orig, s.sel);
        s.finish(false);
        assert!(s.thumbs.is_empty());
    }
    HELD.store(false, SeqCst);
    let ex = GetWindowLongPtrW(hwnd(s.h), GWL_EXSTYLE) as u32;
    let layered = (ex & WS_EX_LAYERED) != 0;
    std::fs::write(
        "verify.txt",
        format!(
            "ok: scan={} pin, edge sort, merge, join, remove, dissolve, Alt release panel + context, DWM={previews}, layered={layered}, frame_ms=({frame_cold_ms:.2},{frame_warm_ms:.2})",
            count
        ),
    )
    .unwrap();
}

#[cfg(test)]
mod app_tests {
    use super::*;

    #[test]
    fn tray_and_taskbar_never_self_post() {
        unsafe {
            let cls = w("Loop.TestHost.RS");
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(tray_host_proc);
            wc.hInstance = GetModuleHandleW(null());
            wc.lpszClassName = cls.as_ptr();
            RegisterClassW(&wc);
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                cls.as_ptr(),
                w("TestHost").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!h.is_null());
            UI.store(h as usize, SeqCst);

            // Drain any existing messages
            let mut m: MSG = zeroed();
            while PeekMessageW(&mut m, h, 0, 0, PM_REMOVE) != 0 {}

            // 1. TRAY mousemove must NOT post TRAY or TRAY_CLICK
            IN_MODAL.store(false, SeqCst);
            assert_eq!(proc(h, TRAY, 7, WM_MOUSEMOVE as isize), 0);
            assert_eq!(tray_host_proc(h, TRAY, 7, WM_MOUSEMOVE as isize), 0);
            assert_eq!(PeekMessageW(&mut m, h, TRAY, TRAY, PM_REMOVE), 0);
            assert_eq!(
                PeekMessageW(&mut m, h, TRAY_CLICK, TRAY_CLICK, PM_REMOVE),
                0
            );

            // 2. TRAY right/left click on tray_host_proc must post distinct TRAY_CLICK (never TRAY)
            for ev in [WM_RBUTTONUP, WM_LBUTTONUP, WM_CONTEXTMENU] {
                assert_eq!(tray_host_proc(h, TRAY, 7, ev as isize), 0);
                assert_eq!(PeekMessageW(&mut m, h, TRAY, TRAY, PM_REMOVE), 0);
                assert_ne!(
                    PeekMessageW(&mut m, h, TRAY_CLICK, TRAY_CLICK, PM_REMOVE),
                    0
                );
                assert_eq!(m.lParam as u32, ev);
            }

            // 3. Dispatching TRAY_CLICK to proc/tray_host_proc must NOT re-post anything
            assert_eq!(proc(h, TRAY_CLICK, 7, WM_RBUTTONUP as isize), 0);
            assert_eq!(tray_host_proc(h, TRAY_CLICK, 7, WM_RBUTTONUP as isize), 0);
            assert_eq!(
                PeekMessageW(&mut m, h, TRAY_CLICK, TRAY_CLICK, PM_REMOVE),
                0
            );

            // 4. While IN_MODAL is true, tray clicks are suppressed
            IN_MODAL.store(true, SeqCst);
            assert_eq!(tray_host_proc(h, TRAY, 7, WM_RBUTTONUP as isize), 0);
            assert_eq!(
                PeekMessageW(&mut m, h, TRAY_CLICK, TRAY_CLICK, PM_REMOVE),
                0
            );
            IN_MODAL.store(false, SeqCst);

            // 5. TASKBAR delivered to proc / tray_host_proc must post TASKBAR_RECREATED (distinct ID)
            let fake_tb = 0xc123u32;
            TASKBAR.store(fake_tb as usize, SeqCst);
            assert_eq!(tray_host_proc(h, fake_tb, 0, 0), 0);
            assert_eq!(PeekMessageW(&mut m, h, fake_tb, fake_tb, PM_REMOVE), 0);
            assert_ne!(
                PeekMessageW(&mut m, h, TASKBAR_RECREATED, TASKBAR_RECREATED, PM_REMOVE),
                0
            );

            // 6. Dispatching TASKBAR_RECREATED to proc / tray_host_proc must NOT re-post anything
            assert_eq!(proc(h, TASKBAR_RECREATED, 0, 0), 0);
            assert_eq!(tray_host_proc(h, TASKBAR_RECREATED, 0, 0), 0);
            assert_eq!(
                PeekMessageW(&mut m, h, TASKBAR_RECREATED, TASKBAR_RECREATED, PM_REMOVE),
                0
            );

            // 7. in_modal guard prevents re-entering tray_menu
            let mut s = State::default();
            s.in_modal = true;
            tray_menu(&mut s);
            assert!(s.in_modal);

            // 8. panel windows use WS_EX_LAYERED for unconditional per-pixel alpha liquid glass
            let pcls = w("Loop.Panel.RS");
            let mut pc: WNDCLASSW = zeroed();
            pc.lpfnWndProc = Some(proc);
            pc.hInstance = GetModuleHandleW(null());
            pc.lpszClassName = pcls.as_ptr();
            RegisterClassW(&pc);
            let ph = panel(false);
            assert_ne!(ph, 0);
            let pex = GetWindowLongPtrW(hwnd(ph), GWL_EXSTYLE) as u32;
            assert_ne!(pex & WS_EX_LAYERED, 0);
            DestroyWindow(hwnd(ph));

            UI.store(0, SeqCst);
            DestroyWindow(h);
        }
    }
}
