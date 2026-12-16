use super::*;
impl State {
    pub fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    pub fn cap(&self) -> usize {
        (self.rows * self.cols).max(1) as usize
    }
    pub fn page(&self) -> usize {
        self.sel / self.cap()
    }
    pub fn item(&self, i: usize) -> &Item {
        self.items.iter().find(|v| v.id == self.ids[i]).unwrap()
    }
    pub fn xy(&self, i: usize) -> (i32, i32) {
        let j = i % self.cap();
        let row = j / self.cols as usize;
        let last =
            (self.ids.len() - (i - j + row * self.cols as usize)).min(self.cols as usize) as i32;
        (
            20 + (self.cols - last) * 124 + (j as i32 % self.cols) * 248,
            56 + row as i32 * 180,
        )
    }
    pub fn range(&self) -> std::ops::Range<usize> {
        let a = self.page() * self.cap();
        a..(a + self.cap()).min(self.ids.len())
    }
    pub fn close_rect(&self, i: usize) -> (i32, i32, i32, i32) {
        let (l, t) = self.xy(i);
        (l + 206, t + 9, 22, 22)
    }
    pub fn hit_close(&self, x: i32, y: i32) -> Option<usize> {
        self.range().find(|&i| {
            let (l, t, w, h) = self.close_rect(i);
            x >= l && x < l + w && y >= t && y < t + h
        })
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.range().find(|&i| {
            let (l, t) = self.xy(i);
            x >= l && x < l + 236 && y >= t && y < t + 168
        })
    }
    pub fn update(&mut self, items: Vec<Item>) {
        self.items = items;
        self.order.sync(
            &self
                .items
                .iter()
                .map(|s| (s.id, s.key.clone()))
                .collect::<Vec<_>>(),
        );
        self.ids = self.order.active();
    }
    pub fn persist(&mut self) {
        if self.demo {
            return;
        }
        self.error = self.order.save(&self.path).is_err();
        self.changed = self.error;
    }
    unsafe fn layout(&mut self) {
        let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut mi);
        let r = mi.rcWork;
        let (sw, sh) = (r.right - r.left, r.bottom - r.top);
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (self.scale, self.cols, self.rows) = self.prefs.grid(self.ids.len() as i32, sw, sh, dx);
        self.width = self.cols * 248 + 28;
        self.height = self.rows * 180 + 68;
        self.origin = center_in_work_area(r, self.px(self.width), self.px(self.height));
    }
    unsafe fn clear_thumbs(&mut self) {
        for (_, t) in self.thumbs.drain(..) {
            DwmUnregisterThumbnail(t);
        }
    }
    pub unsafe fn previews(&mut self) {
        self.clear_thumbs();
        self.shown_page = self.page();
        if self.demo {
            return;
        }
        for i in self.range() {
            let mut t = 0;
            if DwmRegisterThumbnail(hwnd(self.h), hwnd(self.ids[i]), &mut t) != 0 {
                continue;
            }
            let mut z: SIZE = zeroed();
            if DwmQueryThumbnailSourceSize(t, &mut z) != 0 || z.cx < 1 || z.cy < 1 {
                DwmUnregisterThumbnail(t);
                continue;
            }
            let (x, y) = self.xy(i);
            let factor = (self.px(216) as f32 / z.cx as f32).min(self.px(116) as f32 / z.cy as f32);
            let (a, b) = ((z.cx as f32 * factor) as i32, (z.cy as f32 * factor) as i32);
            let (left, top) = (self.px(x + 118) - a / 2, self.px(y + 100) - b / 2);
            let mut prop: DWM_THUMBNAIL_PROPERTIES = zeroed();
            prop.rcDestination = RECT {
                left,
                top,
                right: left + a,
                bottom: top + b,
            };
            prop.fVisible = 1;
            prop.opacity = 255;
            prop.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY;
            if DwmUpdateThumbnailProperties(t, &prop) == 0 {
                self.thumbs.push((i, t))
            } else {
                DwmUnregisterThumbnail(t);
            }
        }
    }
    pub unsafe fn draw(&self) {
        paint::render(self, false);
        ValidateRect(hwnd(self.h), null());
    }
    unsafe fn dismiss_menu(&mut self) {
        self.menu_at = None;
        ShowWindow(hwnd(self.menu), SW_HIDE);
    }
    pub unsafe fn reveal(&mut self) {
        if !self.shown || !HELD.load(SeqCst) || IsWindowVisible(hwnd(self.h)) != 0 {
            return;
        }
        let pw = self.px(self.width);
        let ph = self.px(self.height);
        if !self.demo {
            self.bg_blur =
                paint::capture_blurred_backdrop(self.origin.0, self.origin.1, pw, ph, self.scale);
            self.bg_blur_size = if self.bg_blur.len() == (pw.max(0) * ph.max(0)) as usize {
                (pw, ph)
            } else {
                (0, 0)
            };
        } else {
            self.bg_blur.clear();
            self.bg_blur_size = (0, 0);
        }
        self.draw();
        SetWindowPos(
            hwnd(self.h),
            HWND_TOPMOST,
            self.origin.0,
            self.origin.1,
            pw,
            ph,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        self.previews();
    }
    pub unsafe fn next(&mut self, delta: i32) {
        if !self.shown {
            FOCUS_EPOCH.fetch_add(1, SeqCst);
            self.pending = None;
            KillTimer(hwnd(self.h), 2);
            let fg = GetForegroundWindow();
            self.update(scan());
            if self.ids.is_empty() {
                return;
            }
            let root = GetAncestor(fg, GA_ROOTOWNER) as usize;
            let current = if self.ids.contains(&(fg as usize)) {
                fg as usize
            } else if self.ids.contains(&root) {
                root
            } else {
                0
            };
            if current != 0 && current != self.last_foreground {
                self.last_foreground = current;
                if self.order.promote_unpinned(current) {
                    self.ids = self.order.active();
                    self.changed = true;
                }
            }
            self.sel = first(&self.order, &self.ids, current, delta).unwrap();
            self.layout();
            self.shown = true;
            self.hover = None;
            self.hover_close = None;
            self.press_close = None;
            self.editing = false;
            SetTimer(hwnd(self.h), 1, 35, None);
            return;
        }
        self.dismiss_menu();
        if delta.abs() == 200 {
            self.turn_page(delta.signum());
            return;
        }
        self.editing = false;
        if self.press.take().is_some() || self.press_close.take().is_some() {
            ReleaseCapture();
            self.drag = false;
        }
        let n = if delta.abs() == 100 {
            self.cols * delta.signum()
        } else {
            delta
        };
        self.sel = step(&self.ids, self.ids[self.sel], n).unwrap();
        if IsWindowVisible(hwnd(self.h)) == 0 {
            self.reveal();
            return;
        }
        if self.page() != self.shown_page {
            self.previews();
        }
        self.draw();
    }
    pub unsafe fn turn_page(&mut self, dir: i32) {
        let pages = self.ids.len().div_ceil(self.cap());
        if pages <= 1 {
            return;
        }
        let page = (self.page() as i32 + dir).rem_euclid(pages as i32) as usize;
        let start = page * self.cap();
        let stop = (start + self.cap()).min(self.ids.len());
        let idx = (start + self.sel % self.cap()).min(stop - 1);
        if self.drag {
            if let Some((from, x, y)) = self.press {
                let from_pin = self.order.pinned(self.ids[from]);
                let Some(to) = (start..stop)
                    .filter(|&k| self.order.pinned(self.ids[k]) == from_pin)
                    .min_by_key(|k| k.abs_diff(idx))
                else {
                    return;
                };
                self.order.drag(from, to);
                self.ids = self.order.active();
                self.sel = to;
                self.press = Some((to, x, y));
                self.changed = true;
            }
        } else {
            self.sel = idx;
            self.editing = false;
        }
        self.hover = None;
        self.hover_close = None;
        self.previews();
        self.draw();
    }
    unsafe fn activate(&mut self, target: HWND) {
        let before = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(target, &mut pid);
        if pid == 0 {
            return;
        }
        if IsIconic(target) != 0 {
            ShowWindowAsync(target, SW_RESTORE);
        }
        let dest = destination(target);
        SetForegroundWindow(dest);
        if GetForegroundWindow() != dest || IsIconic(target) != 0 {
            self.pending = Some((target as usize, before as usize, pid, 0));
            SetTimer(hwnd(self.h), 2, 38, None);
        }
    }
    pub unsafe fn retry_activation(&mut self) {
        let h = hwnd(self.h);
        KillTimer(h, 2);
        let Some((id, prev, owner, tries)) = self.pending.take() else {
            return;
        };
        let t = hwnd(id);
        let mut pid = 0;
        GetWindowThreadProcessId(t, &mut pid);
        if self.shown || pid != owner || IsWindowVisible(t) == 0 {
            return;
        }
        let fg = GetForegroundWindow();
        let dest = destination(t);
        if fg == dest && IsIconic(t) == 0 {
            return;
        }
        if !fg.is_null() && fg != hwnd(prev) && fg != t && fg != dest && fg != h {
            return;
        }
        if IsIconic(t) != 0 {
            ShowWindowAsync(t, SW_RESTORE);
        }
        SetForegroundWindow(dest);
        if tries == 0 && GetForegroundWindow() != dest {
            focus_on_worker(dest, fg);
        }
        if tries < 3 && (GetForegroundWindow() != dest || IsIconic(t) != 0) {
            self.pending = Some((id, prev, owner, tries + 1));
            SetTimer(h, 2, 45, None);
        }
    }
    pub unsafe fn on_foreground(&mut self, fg: HWND) {
        if self.shown || !ENABLED.load(SeqCst) || fg.is_null() || IsWindow(fg) == 0 {
            return;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return;
        }
        let root = GetAncestor(fg, GA_ROOTOWNER);
        let target_id = if self.ids.contains(&(fg as usize)) {
            fg as usize
        } else if !root.is_null() && self.ids.contains(&(root as usize)) {
            root as usize
        } else {
            match resolve_window(fg) {
                Some(item) => {
                    let id = item.id;
                    if let Some(existing) = self.items.iter_mut().find(|v| v.id == id) {
                        *existing = item.clone();
                    } else {
                        self.items.push(item.clone());
                    }
                    self.order.sync(
                        &self
                            .items
                            .iter()
                            .map(|s| (s.id, s.key.clone()))
                            .collect::<Vec<_>>(),
                    );
                    self.ids = self.order.active();
                    if self.ids.contains(&id) {
                        id
                    } else {
                        return;
                    }
                }
                None => return,
            }
        };
        if target_id == self.last_foreground {
            return;
        }
        self.last_foreground = target_id;
        if self.order.promote_unpinned(target_id) {
            self.ids = self.order.active();
            self.persist();
        }
    }
    pub unsafe fn close_card(&mut self, i: usize, x: i32, y: i32) {
        let Some(&target_id) = self.ids.get(i) else {
            return;
        };
        let selected_id = self.ids.get(self.sel).copied();
        if !self.demo {
            let target = hwnd(target_id);
            if IsWindow(target) != 0 {
                PostMessageW(target, WM_CLOSE, 0, 0);
            }
        }
        self.editing = true;
        self.dismiss_menu();
        self.items.retain(|item| item.id != target_id);
        self.order.remove_live(target_id);
        self.ids = self.order.active();
        if self.last_foreground == target_id {
            self.last_foreground = 0;
        }
        self.changed = true;
        self.persist();
        if self.ids.is_empty() {
            HELD.store(false, SeqCst);
            self.finish(false);
            return;
        }
        if let Some(sel_id) = selected_id {
            if let Some(pos) = self.ids.iter().position(|&id| id == sel_id) {
                self.sel = pos;
            } else {
                self.sel = i.min(self.ids.len() - 1);
            }
        } else {
            self.sel = self.sel.min(self.ids.len() - 1);
        }
        self.hover = self.hit(x, y);
        self.hover_close = self.hit_close(x, y);
        self.previews();
        self.draw();
    }
    pub unsafe fn finish(&mut self, commit: bool) {
        if !self.shown {
            return;
        }
        let target_id = self.ids.get(self.sel).copied().unwrap_or(0);
        let target = hwnd(target_id);
        self.shown = false;
        KillTimer(hwnd(self.h), 1);
        self.dismiss_menu();
        self.clear_thumbs();
        self.press = None;
        self.press_close = None;
        self.hover = None;
        self.hover_close = None;
        self.drag = false;
        if GetCapture() == hwnd(self.h) {
            ReleaseCapture();
        }
        ShowWindow(hwnd(self.h), SW_HIDE);
        self.bg_blur.clear();
        self.bg_blur_size = (0, 0);
        if commit && !self.editing && target_id != 0 && (self.demo || IsWindow(target) != 0) {
            if self.order.promote_unpinned(target_id) {
                self.ids = self.order.active();
                self.changed = true;
            }
            self.last_foreground = target_id;
            if !self.demo {
                self.activate(target);
            }
        }
        if self.changed {
            self.persist()
        }
    }
    pub unsafe fn context(&mut self, i: usize, x: i32, y: i32) {
        self.menu_at = Some(i);
        self.editing = true;
        self.hover = Some(i);
        let l = x.clamp(6, self.width - 174);
        let t = y.clamp(6, self.height - 54);
        self.menu_origin = (self.origin.0 + self.px(l), self.origin.1 + self.px(t));
        self.draw();
        paint::render(self, true);
        SetWindowPos(
            hwnd(self.menu),
            HWND_TOPMOST,
            self.menu_origin.0,
            self.menu_origin.1,
            self.px(168),
            self.px(48),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    pub unsafe fn mouse(&mut self, menu: bool, msg: u32, x: i32, y: i32) {
        if !self.shown {
            return;
        }
        if menu {
            if msg == WM_LBUTTONDOWN {
                if let Some(i) = self.menu_at {
                    if let Some(&target_id) = self.ids.get(i) {
                        if self.order.toggle(target_id) {
                            self.ids = self.order.active();
                            if let Some(pos) = self.ids.iter().position(|&id| id == target_id) {
                                self.sel = pos;
                            }
                            self.changed = true;
                            self.persist();
                            self.hover = None;
                            self.hover_close = None;
                            self.previews();
                        }
                    }
                }
                self.dismiss_menu();
                self.draw();
            }
            return;
        }
        let hit = self.hit(x, y);
        let close_hit = self.hit_close(x, y);
        match msg {
            WM_RBUTTONDOWN => {
                self.dismiss_menu();
                if let Some(i) = hit {
                    self.context(i, x, y)
                }
            }
            WM_LBUTTONDOWN => {
                if self.menu_at.is_some() {
                    self.dismiss_menu();
                    self.draw();
                    return;
                }
                if let Some(i) = close_hit {
                    self.press_close = Some(i);
                    self.hover = hit;
                    self.hover_close = Some(i);
                    SetCapture(hwnd(self.h));
                    self.draw();
                    return;
                }
                if let Some(i) = hit {
                    self.press = Some((i, x, y));
                    SetCapture(hwnd(self.h));
                }
            }
            WM_MOUSEMOVE => {
                if self.menu_at.is_some() {
                    return;
                }
                if let Some(pressed) = self.press_close {
                    let next_close = (close_hit == Some(pressed)).then_some(pressed);
                    if self.hover_close != next_close || self.hover != hit {
                        self.hover = hit;
                        self.hover_close = next_close;
                        self.draw();
                    }
                    return;
                }
                if let Some((from, a, b)) = self.press {
                    if !self.drag && ((x - a).abs() > 5 || (y - b).abs() > 5) {
                        self.drag = true;
                        self.editing = true;
                        self.sel = from;
                        self.hover_close = None;
                        self.draw();
                    }
                    if self.drag {
                        SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                        if let Some(to) = hit {
                            if to != from
                                && self.order.pinned(self.ids[to])
                                    == self.order.pinned(self.ids[from])
                            {
                                self.order.drag(from, to);
                                self.ids = self.order.active();
                                self.sel = to;
                                self.press = Some((to, x, y));
                                self.changed = true;
                                self.hover = None;
                                self.hover_close = None;
                                self.previews();
                                self.draw();
                            }
                        }
                        return;
                    }
                }
                if self.hover != hit || self.hover_close != close_hit {
                    self.hover = hit;
                    self.hover_close = close_hit;
                    self.draw();
                }
            }
            WM_LBUTTONUP => {
                if let Some(pressed) = self.press_close.take() {
                    ReleaseCapture();
                    if close_hit == Some(pressed) {
                        self.close_card(pressed, x, y);
                    } else {
                        self.hover = hit;
                        self.hover_close = close_hit;
                        self.draw();
                    }
                    return;
                }
                if let Some((from, _, _)) = self.press.take() {
                    ReleaseCapture();
                    if self.drag {
                        self.drag = false;
                        self.persist();
                        self.draw();
                    } else if hit == Some(from) {
                        self.sel = from;
                        self.editing = false;
                        HELD.store(false, SeqCst);
                        self.finish(true);
                    }
                }
            }
            _ => {}
        }
    }
}
unsafe fn destination(owner: HWND) -> HWND {
    let pop = GetLastActivePopup(owner);
    if IsWindowEnabled(owner) == 0
        && !pop.is_null()
        && IsWindowVisible(pop) != 0
        && IsWindowEnabled(pop) != 0
    {
        pop
    } else {
        owner
    }
}

// Keep UI Automation provider calls off both keyboard and window message threads.
static FOCUS_EPOCH: AtomicUsize = AtomicUsize::new(0);
unsafe fn focus_on_worker(dest: HWND, prev: HWND) {
    use windows_sys::Win32::{System::Com::*, UI::Accessibility::*};
    let epoch = FOCUS_EPOCH.load(SeqCst);
    let (dest, prev) = (dest as usize, prev as usize);
    let start = std::time::Instant::now();
    let _ = std::thread::Builder::new()
        .name("Window focus".into())
        .spawn(move || unsafe {
            if CoInitializeEx(null(), COINIT_MULTITHREADED as u32) < 0 {
                return;
            }
            let mut node = null_mut();
            if UiaNodeFromHandle(hwnd(dest), &mut node) >= 0 && !node.is_null() {
                let fg = GetForegroundWindow();
                if (fg == hwnd(prev) || fg.is_null())
                    && FOCUS_EPOCH.load(SeqCst) == epoch
                    && !HELD.load(SeqCst)
                    && start.elapsed().as_millis() < 350
                    && IsWindowVisible(hwnd(dest)) != 0
                {
                    UiaSetFocus(node);
                }
                UiaNodeRelease(node);
            }
            CoUninitialize();
        });
}

pub fn center_in_work_area(work: RECT, pw: i32, ph: i32) -> (i32, i32) {
    let work_w = (work.right - work.left).max(0);
    let work_h = (work.bottom - work.top).max(0);
    let max_x = (work.right - pw).max(work.left);
    let max_y = (work.bottom - ph).max(work.top);
    let x = (work.left + (work_w - pw) / 2).clamp(work.left, max_x);
    let y = (work.top + (work_h - ph) / 2).clamp(work.top, max_y);
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_in_primary_4k_with_right_secondary() {
        let primary = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
        };
        let (scale, cols, rows) = layout::Preferences::default().grid(6, 3840, 2160, 144);
        let pw = ((cols * 248 + 28) as f32 * scale).round() as i32;
        let ph = ((rows * 180 + 68) as f32 * scale).round() as i32;
        let (x, y) = center_in_work_area(primary, pw, ph);
        assert!(x >= primary.left && x + pw <= primary.right);
        assert!(y >= primary.top && y + ph <= primary.bottom);
        assert_eq!(x, (3840 - pw) / 2);
        assert_eq!(y, (2160 - ph) / 2);
    }

    #[test]
    fn center_never_spills_into_negative_left_secondary_or_oversize() {
        let primary = RECT {
            left: 0,
            top: 40,
            right: 2560,
            bottom: 1440,
        };
        let (x, y) = center_in_work_area(primary, 3000, 1600);
        assert_eq!((x, y), (primary.left, primary.top));
        assert!(x >= 0, "must not spill into negative-coordinate left monitor");
    }

    #[test]
    fn center_respects_high_dpi_and_work_area_offset() {
        let primary = RECT {
            left: 64,
            top: 48,
            right: 3840,
            bottom: 2100,
        };
        for dpi in [96u32, 120, 144, 192] {
            let sw = primary.right - primary.left;
            let sh = primary.bottom - primary.top;
            let (scale, cols, rows) = layout::Preferences::default().grid(12, sw, sh, dpi);
            let pw = ((cols * 248 + 28) as f32 * scale).round() as i32;
            let ph = ((rows * 180 + 68) as f32 * scale).round() as i32;
            let (x, y) = center_in_work_area(primary, pw, ph);
            assert!(x >= primary.left && x + pw <= primary.right);
            assert!(y >= primary.top && y + ph <= primary.bottom);
        }
    }

    #[test]
    fn layout_always_targets_primary_monitor() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            assert_ne!(GetMonitorInfoW(m, &mut mi), 0);
            let mut s = State::default();
            s.ids = vec![1, 2, 3, 4, 5, 6];
            s.layout();
            let pw = s.px(s.width);
            let ph = s.px(s.height);
            assert!(s.origin.0 >= mi.rcWork.left && s.origin.0 + pw <= mi.rcWork.right);
            assert!(s.origin.1 >= mi.rcWork.top && s.origin.1 + ph <= mi.rcWork.bottom);
        }
    }
}
