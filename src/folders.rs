use super::*;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Pin(usize, bool),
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
        let pinned = self.order.pinned(id);
        let mut list = vec![(
            if pinned {
                i18n::tr("取消固定", "Unpin")
            } else {
                i18n::tr("固定此位置", "Pin here")
            }
            .to_owned(),
            Pin(id, !pinned),
        )];
        if self.features.on(Folders) {
            let n = self.order.folder(id);
            if n == 0 {
                list.push((i18n::tr("新建文件夹", "New Folder").into(), Create(id)));
                for (&k, name) in &self.order.names {
                    let prefix = i18n::tr("加入", "Add to");
                    list.push((format!("{prefix}  {name}"), Join(id, k)));
                }
            } else {
                list.push((i18n::tr("解散文件夹", "Ungroup Folder").into(), Dissolve(n)));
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
        let mut order_dirty = false;
        let changed = match action {
            Pin(id, pin) => {
                focus = id;
                if self.order.ignore_pins {
                    self.features.set(PinMru, false);
                    self.ini_dirty = true;
                    self.order.ignore_pins = false;
                    self.order.sort_recent = false;
                    order_dirty = self.order.set_pin(id, pin);
                    self.order.normalize();
                    self.backdrop.borrow_mut().clear();
                    true
                } else {
                    order_dirty = self.order.set_pin(id, pin);
                    order_dirty
                }
            }
            _ if !self.features.on(Folders) => false,
            Create(id) => {
                focus = id;
                order_dirty = self.order.create_folder(id);
                order_dirty
            }
            Join(id, n) => {
                focus = id;
                order_dirty = self.order.join(id, n);
                order_dirty
            }
            Merge(a, b) => {
                focus = b;
                order_dirty = self.order.merge(a, b);
                order_dirty
            }
            Remove(i, n) => {
                order_dirty = self.order.remove_member(i, n);
                order_dirty
            }
            Dissolve(n) => {
                order_dirty = self.order.dissolve(n);
                order_dirty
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
        if order_dirty {
            self.changed = true;
        }
        if self.shown {
            self.editing = true;
            self.previews();
        } else {
            self.persist_and_notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn menu_and_drop_zones() {
        let mut s = State {
            cols: 3,
            rows: 1,
            ..Default::default()
        };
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

    #[test]
    fn pin_in_recent_mode_switches_to_fixed_order_and_pins() {
        let mut s = State {
            demo: true,
            ..Default::default()
        };
        s.update(
            (1..=3)
                .map(|id| Item {
                    id,
                    title: format!("App {id}"),
                    key: format!("app{id}"),
                    icon: 0,
                })
                .collect(),
        );
        // Pin card 1 first, then enable global recent-sorting mode.
        s.order.toggle(1);
        s.features.set(PinMru, true);
        s.apply_features();
        assert!(s.order.ignore_pins);
        // Right-click menu still exposes explicit Pin(id, true) action in recent-sorting mode.
        assert_eq!(s.context_actions(0)[0].1, Pin(s.ids[0], true));
        assert_eq!(s.context_actions(2)[0].1, Pin(s.ids[2], true));

        // Clicking Pin on unpinned card 3 exits recent mode and pins card 3.
        unsafe { s.manage(Pin(3, true)) };
        assert!(!s.features.on(PinMru));
        assert!(!s.order.ignore_pins);
        assert!(!s.order.sort_recent);
        assert!(s.order.pinned(3));
        assert!(s.order.pinned(1));

        // Re-enable recent mode and click Pin on already-pinned card 1:
        // must exit recent mode and keep card 1 pinned (never accidentally unpin it).
        s.features.set(PinMru, true);
        s.apply_features();
        unsafe { s.manage(Pin(1, true)) };
        assert!(!s.features.on(PinMru));
        assert!(!s.order.ignore_pins);
        assert!(s.order.pinned(1));
    }

    #[test]
    fn mixed_pin_folder_pin_here_in_recent_mode_pins_all_members() {
        let mut s = State {
            demo: true,
            ..Default::default()
        };
        s.update(
            (1..=3)
                .map(|id| Item {
                    id,
                    title: format!("App {id}"),
                    key: format!("app{id}"),
                    icon: 0,
                })
                .collect(),
        );
        // A=1 is pinned, C=3 is unpinned.
        assert!(s.order.set_pin(1, true));
        s.features.set(PinMru, true);
        s.apply_features();
        // Drag pinned A(1) into unpinned C(3) to form a folder in recent mode.
        unsafe { s.manage(Merge(1, 3)) };
        let folder_idx = s.ids.iter().position(|&id| id == 3).unwrap();
        // Context menu on C shows "Pin here" with explicit target state true.
        assert_eq!(s.context_actions(folder_idx)[0].1, Pin(3, true));
        // Clicking "Pin here" must pin BOTH A(1) and C(3) and exit recent mode.
        unsafe { s.manage(s.context_actions(folder_idx)[0].1) };
        assert!(!s.features.on(PinMru));
        assert!(!s.order.ignore_pins);
        assert!(!s.order.sort_recent);
        assert!(s.order.pinned(1));
        assert!(s.order.pinned(3));
        assert_eq!(s.order.folder(1), s.order.folder(3));
        assert_ne!(s.order.folder(3), 0);
    }

    #[test]
    fn pin_new_card_in_recent_mode_keeps_existing_pinned_order() {
        let mut s = State {
            demo: true,
            ..Default::default()
        };
        s.update(
            (1..=3)
                .map(|id| Item {
                    id,
                    title: format!("App {id}"),
                    key: format!("app{id}"),
                    icon: 0,
                })
                .collect(),
        );
        assert!(s.order.set_pin(1, true));
        assert!(s.order.set_pin(2, true));
        s.ids = s.order.active();
        assert_eq!(s.ids, [1, 2, 3]);

        // Recent order is [2, 1, 3].
        s.recent = vec![2, 1, 3];
        s.features.set(PinMru, true);
        s.apply_features();
        assert_eq!(s.ids, [2, 1, 3]);

        // Pin card 3 in recent mode -> exits recent mode with original pinned order preserved: [1, 2, 3].
        unsafe { s.manage(Pin(3, true)) };
        assert!(!s.features.on(PinMru));
        assert_eq!(s.ids, [1, 2, 3]);
        assert!(s.order.pinned(1) && s.order.pinned(2) && s.order.pinned(3));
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
