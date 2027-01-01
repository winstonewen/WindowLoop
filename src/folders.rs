use super::*;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Pin(usize),
    Create(usize),
    Join(usize, u32),
    Remove(usize, u32),
    Dissolve(u32),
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
                let name = slot.key.rsplit('\\').next().unwrap_or(&slot.key);
                if i18n::is_zh() {
                    format!("{name}（未打开）")
                } else {
                    format!("{name} (Closed)")
                }
            })
    }
    pub fn context_actions(&self, i: usize) -> Vec<(String, Action)> {
        let id = self.ids[i];
        let mut list = Vec::new();
        if !self.order.ignore_pins {
            list.push((
                if self.order.pinned(id) {
                    i18n::tr("取消固定", "Unpin")
                } else {
                    i18n::tr("固定此位置", "Pin here")
                }
                .to_owned(),
                Pin(id),
            ));
        }
        if self.features.on(Folders) {
            let n = self.order.folder(id);
            if n == 0 {
                list.push((i18n::tr("新建文件夹", "New Folder").into(), Create(id)));
                for (&k, name) in &self.order.names {
                    let prefix = i18n::tr("加入", "Add to");
                    list.push((format!("{prefix}  {name}"), Join(id, k)));
                }
            } else {
                list.push((
                    i18n::tr("解散文件夹", "Ungroup Folder").into(),
                    Dissolve(n),
                ));
                for (idx, slot) in self.order.slots.iter().enumerate() {
                    if slot.folder == n {
                        let prefix = i18n::tr("移出", "Remove");
                        list.push((format!("{prefix}  {}", self.label(idx)), Remove(idx, n)));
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
        let more = i18n::tr("更多", "More");
        list.push((
            format!("{more}  ·  {}/{}    ›", self.menu_page + 1, pages),
            More,
        ));
        list
    }
    pub fn menu_height(&self) -> i32 {
        10 + self.menu_rows().len() as i32 * ROW
    }
    // A drop at the center merges. Moving across a card never changes membership.
    pub fn drop_action(&self, from: usize, to: usize, x: i32, y: i32) -> Option<Action> {
        if from == to || !self.features.on(Folders) {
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
                self.order.toggle(id)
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
            notify(i18n::tr(
                "文件夹或排序保存失败，请检查定序目录写入权限。",
                "Unable to save folders or order. Please check write permissions for the WindowLoop directory.",
            ));
        }
    }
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
        }
        let folder_actions: Vec<_> = s.context_actions(0).into_iter().map(|(_, a)| a).collect();
        let free_actions: Vec<_> = s.context_actions(1).into_iter().map(|(_, a)| a).collect();
        assert!(folder_actions.contains(&Dissolve(1)));
        assert_eq!(
            folder_actions
                .iter()
                .filter(|a| matches!(a, Remove(..)))
                .count(),
            2
        );
        assert!(free_actions.contains(&Join(3, 1)));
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
                        } else if i == 1 {
                            480
                        } else if i == 3 {
                            280
                        } else {
                            320
                        },
                        if fullscreen {
                            GetSystemMetrics(SM_CYSCREEN)
                        } else if i == 1 {
                            360
                        } else if i == 3 {
                            200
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
                hwnd(ids[3]),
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
            assert_eq!(interrupted, [3, 4, 1, 0, 2]);
            assert_eq!(repaired, [3, 1, 0, 2, 4]);
            for z in layers {
                assert_eq!(z, [3, 1, 0, 2], "front to back: {z:?}");
            }
        }
    }
}
