use super::*;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Pin(usize),
    Create(usize),
    Join(usize, u32),
    Remove(usize, u32),
    Dissolve(u32),
    Rename(u32),
    Merge(usize, usize),
    More,
}
use Action::*;

pub const MENU_W: i32 = 224;
pub const ROW: i32 = 36;
pub const PER_PAGE: usize = 5;

impl State {
    fn label(&self, index: usize) -> String {
        let slot = &self.order.slots[index];
        self.items
            .iter()
            .find(|v| v.id == slot.id)
            .map(|v| v.title.clone())
            .unwrap_or_else(|| {
                format!(
                    "{}（未打开）",
                    slot.key.rsplit('\\').next().unwrap_or(&slot.key)
                )
            })
    }
    pub fn context_actions(&self, i: usize) -> Vec<(String, Action)> {
        let id = self.ids[i];
        let mut list = vec![];
        if self.features.on(Pins) {
            list.push((
                if self.order.pinned(id) {
                    "取消固定"
                } else {
                    "固定此位置"
                }
                .to_owned(),
                Pin(id),
            ));
        }
        if self.features.on(Folders) {
            let n = self.order.folder(id);
            if n == 0 {
                list.push(("新建文件夹".into(), Create(id)));
                for (&k, name) in &self.order.names {
                    list.push((format!("加入  {name}"), Join(id, k)));
                }
            } else {
                list.push(("解散文件夹".into(), Dissolve(n)));
                for (idx, slot) in self.order.slots.iter().enumerate() {
                    if slot.folder == n {
                        list.push((format!("移出  {}", self.label(idx)), Remove(idx, n)));
                    }
                }
            }
        }
        list
    }
    pub fn menu_rows(&self) -> Vec<(String, Action)> {
        if self.actions.len() <= PER_PAGE + 1 {
            return self.actions.clone();
        }
        let pages = self.actions.len().div_ceil(PER_PAGE);
        let mut list: Vec<_> = self
            .actions
            .iter()
            .skip(self.menu_page * PER_PAGE)
            .take(PER_PAGE)
            .cloned()
            .collect();
        list.push((
            format!("更多  ·  {}/{}    ›", self.menu_page + 1, pages),
            More,
        ));
        list
    }
    pub fn menu_height(&self) -> i32 {
        10 + self.menu_rows().len() as i32 * ROW
    }
    // A drop at the center merges. Moving across a card never changes membership.
    pub fn drop_action(&self, from: usize, to: usize, x: i32, y: i32) -> Option<Action> {
        if from == to || !self.features.on(Folders) || !self.features.on(MergeDrag) {
            return None;
        }
        let (left, top) = self.xy(to);
        if !(32..204).contains(&(x - left)) || !(26..142).contains(&(y - top)) {
            return None;
        }
        let (a, b) = (self.ids[from], self.ids[to]);
        match (self.order.folder(a), self.order.folder(b)) {
            (0, 0) => Some(Merge(a, b)),
            (0, n) => Some(Join(a, n)),
            _ => None,
        }
    }
    pub unsafe fn manage(&mut self, action: Action) {
        let selected = self.ids.get(self.sel).copied().unwrap_or(0);
        let mut focus = selected;
        let changed = match action {
            Pin(id) => {
                focus = id;
                self.features.on(Pins) && self.order.toggle(id)
            }
            _ if !self.features.on(Folders) => false,
            Create(id) => {
                focus = id;
                self.order.create_folder(id)
            }
            Join(id, n) => {
                focus = id;
                self.order.join(id, n)
            }
            Merge(a, b) => {
                focus = b;
                self.order.merge(a, b)
            }
            Remove(i, n) => self.order.remove_member(i, n),
            Dissolve(n) => self.order.dissolve(n),
            Rename(n) => {
                let Some(old) = self.order.names.get(&n) else {
                    return;
                };
                let Some(name) = rename(old) else {
                    return;
                };
                self.order.names.insert(n, name);
                true
            }
            More => return,
        };
        if !changed {
            return;
        }
        self.ids = self.order.active();
        self.sel = self
            .ids
            .iter()
            .position(|&v| v == self.order.leader(focus))
            .unwrap_or_else(|| self.sel.min(self.ids.len().saturating_sub(1)));
        self.hover = None;
        self.hover_close = None;
        self.changed = true;
        self.persist();
        if self.shown {
            self.editing = true;
            self.previews();
        } else if self.error {
            notify("文件夹或排序保存失败，请检查定序目录写入权限。");
        }
    }

    pub unsafe fn folder_menu(&self, parent: HMENU) -> Vec<Action> {
        let mut actions = Vec::new();
        let menu = CreatePopupMenu();
        let popup = |owner: HMENU, title: &str, m: HMENU, enabled: bool| {
            AppendMenuW(
                owner,
                MF_POPUP | if enabled { 0 } else { MF_GRAYED },
                m as usize,
                w(&title.replace('&', "&&")).as_ptr(),
            );
        };
        let mut entry = |m: HMENU, title: &str, action: Action| {
            AppendMenuW(
                m,
                MF_STRING,
                1000 + actions.len(),
                w(&title
                    .chars()
                    .take(52)
                    .collect::<String>()
                    .replace('&', "&&"))
                .as_ptr(),
            );
            actions.push(action);
        };
        let free: Vec<_> = self
            .order
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.folder == 0 && s.id != 0)
            .collect();
        let new = CreatePopupMenu();
        for &(i, slot) in &free {
            entry(new, &self.label(i), Create(slot.id));
        }
        popup(menu, "新建文件夹，选择首个窗口", new, !free.is_empty());
        for (&n, name) in &self.order.names {
            let m = CreatePopupMenu();
            let add = CreatePopupMenu();
            for &(i, slot) in &free {
                entry(add, &self.label(i), Join(slot.id, n));
            }
            popup(m, "添加窗口", add, !free.is_empty());
            let remove = CreatePopupMenu();
            for (i, slot) in self.order.slots.iter().enumerate() {
                if slot.folder == n {
                    entry(remove, &self.label(i), Remove(i, n));
                }
            }
            popup(m, "移出窗口", remove, GetMenuItemCount(remove) > 0);
            entry(m, "重命名…", Rename(n));
            entry(m, "解散文件夹", Dissolve(n));
            popup(menu, name, m, true);
        }
        popup(parent, "窗口文件夹", menu, self.features.on(Folders));
        actions
    }
}

unsafe extern "system" fn name_proc(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_COMMAND if matches!(wp & 0xffff, 1 | 2) => {
            SetWindowLongPtrW(h, GWLP_USERDATA, (wp & 0xffff) as isize);
            ShowWindow(h, SW_HIDE);
            0
        }
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
unsafe fn rename(old: &str) -> Option<String> {
    let class = w("Loop.FolderName.RS");
    let module = GetModuleHandleW(null());
    let mut wc: WNDCLASSW = zeroed();
    wc.lpfnWndProc = Some(name_proc);
    wc.hInstance = module;
    wc.lpszClassName = class.as_ptr();
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.hbrBackground = (COLOR_BTNFACE + 1) as HBRUSH;
    RegisterClassW(&wc);
    let dpi = GetDpiForSystem() as i32;
    let px = |v: i32| v * dpi / 96;
    let h = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_DLGMODALFRAME,
        class.as_ptr(),
        w("重命名文件夹").as_ptr(),
        WS_CAPTION | WS_SYSMENU,
        (GetSystemMetrics(SM_CXSCREEN) - px(354)) / 2,
        (GetSystemMetrics(SM_CYSCREEN) - px(152)) / 2,
        px(354),
        px(152),
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if h.is_null() {
        return None;
    }
    let font = CreateFontW(
        -px(15),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w("Microsoft YaHei UI").as_ptr(),
    );
    let child = |kind: &str, title: &str, id: usize, x, y, width, style| {
        let c = CreateWindowExW(
            if id == 3 { WS_EX_CLIENTEDGE } else { 0 },
            w(kind).as_ptr(),
            w(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
            px(x),
            px(y),
            px(width),
            px(31),
            h,
            id as HMENU,
            module,
            null(),
        );
        SendMessageW(c, WM_SETFONT, font as usize, 1);
        c
    };
    let edit = child("EDIT", old, 3, 16, 15, 312, ES_AUTOHSCROLL as u32);
    child("BUTTON", "确定", 1, 150, 62, 84, BS_DEFPUSHBUTTON as u32);
    child("BUTTON", "取消", 2, 244, 62, 84, 0);
    SendMessageW(edit, 0x00c5, 32, 0); // EM_SETLIMITTEXT
    SendMessageW(edit, 0x00b1, 0, -1); // EM_SETSEL
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    SetFocus(edit);
    let mut msg: MSG = zeroed();
    while IsWindowVisible(h) != 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.message == WM_KEYDOWN
            && (msg.wParam == VK_RETURN as usize || msg.wParam == VK_ESCAPE as usize)
        {
            if msg.wParam == VK_RETURN as usize && GetFocus() != GetDlgItem(h, 2) {
                SetWindowLongPtrW(h, GWLP_USERDATA, 1);
            }
            break;
        }
        if IsDialogMessageW(h, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let ok = GetWindowLongPtrW(h, GWLP_USERDATA) == 1;
    let mut text = [0u16; 65];
    let len = GetWindowTextW(edit, text.as_mut_ptr(), 65);
    let name = String::from_utf16_lossy(&text[..len as usize])
        .trim()
        .replace(['\t', '\r', '\n'], " ");
    DestroyWindow(h);
    DeleteObject(font);
    (ok && !name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn menu_and_drop_zones() {
        let mut s = State::default();
        s.cols = 3;
        s.rows = 1;
        s.update(
            (1..=3)
                .map(|id| Item {
                    id,
                    title: format!("窗口 {id}"),
                    key: id.to_string(),
                    icon: 0,
                })
                .collect(),
        );
        assert_eq!(s.drop_action(0, 1, 380, 110), Some(Merge(1, 2)));
        assert_eq!(s.drop_action(0, 1, 270, 110), None);
        assert_eq!(s.drop_action(0, 0, 100, 110), None);
        s.demo = true;
        unsafe {
            s.manage(Merge(1, 2));
            let menu = CreatePopupMenu();
            let actions = s.folder_menu(menu);
            assert!(actions.contains(&Join(3, 1)));
            assert!(actions.contains(&Rename(1)));
            assert!(actions.contains(&Dissolve(1)));
            assert_eq!(
                actions.iter().filter(|a| matches!(a, Remove(..))).count(),
                2
            );
            DestroyMenu(menu);
        }
        assert_eq!(s.ids, [2, 3]);
        assert_eq!(s.order.members(2), [2, 1]);
        assert_eq!(s.drop_action(1, 0, 240, 110), Some(Join(3, 1)));
        assert_eq!(s.hit_close(354, 74), None);
        s.actions = (0..14).map(|n| (n.to_string(), Dissolve(n))).collect();
        assert_eq!(s.menu_rows().last().unwrap().1, More);
        s.menu_page = 2;
        assert_eq!(s.menu_rows()[0].1, Dissolve(10));
    }

    // Manually run with --ignored --exact folders::tests::restore_folder.
    // Child windows are transparent so the fullscreen fixture cannot obscure the desktop.
    #[test]
    #[ignore = "interactive desktop integration"]
    fn restore_folder() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            if let Ok(token) = std::env::var("WINDOWLOOP_FIXTURE_TOKEN") {
                for i in 0..5 {
                    let fullscreen = i == 2;
                    let h = CreateWindowExW(
                        WS_EX_APPWINDOW | WS_EX_LAYERED,
                        w("STATIC").as_ptr(),
                        w(&format!("{token}-{i}")).as_ptr(),
                        if fullscreen {
                            WS_POPUP
                        } else {
                            WS_OVERLAPPEDWINDOW
                        },
                        if fullscreen { 0 } else { 60 + i * 36 },
                        if fullscreen { 0 } else { 60 + i * 36 },
                        if fullscreen {
                            GetSystemMetrics(SM_CXSCREEN)
                        } else {
                            320
                        },
                        if fullscreen {
                            GetSystemMetrics(SM_CYSCREEN)
                        } else {
                            240
                        },
                        null_mut(),
                        null_mut(),
                        GetModuleHandleW(null()),
                        null(),
                    );
                    assert!(!h.is_null());
                    assert_ne!(SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA), 0);
                    if i == 0 {
                        ShowWindow(h, SW_SHOWMAXIMIZED);
                    }
                    ShowWindow(h, SW_SHOWMINNOACTIVE);
                }
                let mut msg: MSG = zeroed();
                let timeout = SetTimer(null_mut(), 0, 12000, None);
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    if msg.message == WM_TIMER && msg.hwnd.is_null() && msg.wParam == timeout {
                        break;
                    }
                    DispatchMessageW(&msg);
                }
                return;
            }
            let token = format!("LoopRestoreTest-{}", std::process::id());
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "folders::tests::restore_folder"])
                .env("WINDOWLOOP_FIXTURE_TOKEN", &token)
                .spawn()
                .unwrap();
            let start = Instant::now();
            let items = loop {
                let mut items: Vec<_> = scan()
                    .into_iter()
                    .filter(|v| v.title.starts_with(&token) && IsIconic(hwnd(v.id)) != 0)
                    .collect();
                if items.len() == 5 {
                    items.sort_by_key(|v| v.title.clone());
                    break items;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "test windows did not appear"
                );
                std::thread::sleep(Duration::from_millis(30));
            };
            let mut s = State::default();
            s.update(items);
            let ids = s.ids.clone();
            assert!(s.order.merge(ids[1], ids[0]));
            let folder = s.order.folder(ids[0]);
            assert!(s.order.join(ids[2], folder));
            assert!(s.order.join(ids[3], folder));
            s.ids = s.order.active();
            let mut layers = Vec::new();
            // Exercise both restoring from minimized and switching while already open.
            for _ in 0..2 {
                s.shown = true;
                s.finish(true);
                for _ in 0..5 {
                    std::thread::sleep(Duration::from_millis(70));
                    s.check_folder_stack();
                }
                let order: Vec<_> = scan()
                    .iter()
                    .filter_map(|w| ids[..4].iter().position(|id| *id == w.id))
                    .collect();
                layers.push(order);
            }
            let maximized = IsZoomed(hwnd(ids[0])) != 0;
            let unchanged = s.order.members(ids[0]) == ids[..4];
            let minimized: Vec<_> = ids.iter().map(|&id| IsIconic(hwnd(id)) != 0).collect();
            // Put a visible non-member directly behind the lead. Filtering to
            // only the four members would incorrectly report success here.
            let visible_order = || -> Vec<_> {
                scan()
                    .into_iter()
                    .filter(|w| IsIconic(hwnd(w.id)) == 0)
                    .filter_map(|w| ids.iter().position(|id| *id == w.id))
                    .collect()
            };
            ShowWindowAsync(hwnd(ids[4]), SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd(ids[4]),
                hwnd(ids[1]),
                0,
                0,
                0,
                0,
                SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
            std::thread::sleep(Duration::from_millis(120));
            let interrupted = visible_order();
            s.shown = true;
            s.finish(true);
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(70));
                s.check_folder_stack();
            }
            let repaired = visible_order();
            let alive = ids.iter().all(|&id| IsWindow(hwnd(id)) != 0);
            for id in ids {
                PostMessageW(hwnd(id), WM_CLOSE, 0, 0);
            }
            let _ = child.kill();
            let _ = child.wait();
            assert!(alive);
            assert!(unchanged);
            assert!(maximized);
            assert_eq!(minimized, [false, false, false, false, true]);
            assert_eq!(interrupted, [1, 4, 3, 0, 2]);
            assert_eq!(repaired, [1, 3, 0, 2, 4]);
            for z in layers {
                assert_eq!(z.len(), 4);
                assert!(
                    z[..2].contains(&1) && z[..2].contains(&3),
                    "front to back: {z:?}"
                );
            }
        }
    }
}
